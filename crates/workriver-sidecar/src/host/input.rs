//! The harness's input: a thread writes what the loop queues, so the loop never waits for
//! the harness to read.
//!
//! **A close is a fence** (6.1 step 1: from the close on nothing is written to the
//! harness): [`Pipe::close`] stops the thread at once, a write blocked on a full pipe
//! included, drops what is still queued, closes the harness's input, and returns only when
//! the thread is done, so that [`Pipe::written`] after it is final. The descriptor is
//! non-blocking and the thread waits in `poll` on it and on a wake-up pipe of its own.
//!
//! A write that fails (the harness closed its input) is reported once, through the
//! `failed` callback; the pipe is unusable from then on and nothing more is written.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// One write; `ack` is told whether it was written whole.
type Queued = (Vec<u8>, Option<mpsc::SyncSender<bool>>);

struct Shared {
    queue: VecDeque<Queued>,
    closed: bool,
}

pub struct Pipe {
    shared: Arc<Mutex<Shared>>,
    /// Writing a byte here wakes the thread.
    wake: Option<OwnedFd>,
    written: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

fn set_nonblocking(fd: i32) -> io::Result<()> {
    // SAFETY: the descriptor is owned by the caller; fcntl takes no ownership.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags == -1 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

impl Pipe {
    /// A pipe over `w`. `failed` is called once if a write fails.
    pub fn new<W: Write + AsRawFd + Send + 'static>(mut w: W, failed: Box<dyn Fn(String) + Send>) -> Pipe {
        let shared = Arc::new(Mutex::new(Shared { queue: VecDeque::new(), closed: false }));
        let written = Arc::new(AtomicU64::new(0));
        let mut fds = [0; 2];
        // SAFETY: pipe fills two fresh descriptors, each then owned once.
        let (wake_rd, wake_wr) = unsafe {
            assert_eq!(libc::pipe(fds.as_mut_ptr()), 0, "a pipe for the writer's wake-up");
            (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))
        };
        let nb = set_nonblocking(w.as_raw_fd()).and_then(|_| set_nonblocking(wake_rd.as_raw_fd()));
        let (sh, count) = (shared.clone(), written.clone());
        let thread = std::thread::spawn(move || {
            if let Err(e) = nb {
                failed(format!("the harness's input cannot be made non-blocking: {e}"));
                return;
            }
            let mut current: Option<(Vec<u8>, usize, Option<mpsc::SyncSender<bool>>)> = None;
            loop {
                // What to do next: stop at a close, else take the next write.
                {
                    let mut s = sh.lock().unwrap();
                    if s.closed {
                        for (_, ack) in s.queue.drain(..) {
                            if let Some(a) = ack {
                                let _ = a.send(false);
                            }
                        }
                        if let Some((_, _, Some(a))) = current.take() {
                            let _ = a.send(false);
                        }
                        return;
                    }
                    if current.is_none() {
                        current = s.queue.pop_front().map(|(b, a)| (b, 0, a));
                    }
                }
                let mut fds = [libc::pollfd { fd: wake_rd.as_raw_fd(), events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: w.as_raw_fd(), events: libc::POLLOUT, revents: 0 }];
                let n = if current.is_some() { 2 } else { 1 };
                // SAFETY: `fds` is valid for `n` entries during the call.
                unsafe { libc::poll(fds.as_mut_ptr(), n, -1) };
                if fds[0].revents != 0 {
                    let mut buf = [0u8; 64];
                    // SAFETY: reads into a local buffer from a descriptor this thread owns.
                    while unsafe { libc::read(wake_rd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
                    continue;
                }
                let Some((bytes, at, ack)) = current.as_mut() else { continue };
                match w.write(&bytes[*at..]) {
                    Ok(k) => {
                        *at += k;
                        count.fetch_add(k as u64, Ordering::SeqCst);
                        if *at == bytes.len() {
                            if let Some(a) = ack.take() {
                                let _ = a.send(true);
                            }
                            current = None;
                        }
                    }
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                    Err(e) => {
                        failed(format!("a write to the harness's input failed: {e}"));
                        let mut s = sh.lock().unwrap();
                        s.closed = true;
                        if let Some((_, _, Some(a))) = current.take() {
                            let _ = a.send(false);
                        }
                        for (_, a) in s.queue.drain(..) {
                            if let Some(a) = a {
                                let _ = a.send(false);
                            }
                        }
                        return;
                    }
                }
            }
            // `w` is dropped with the thread: the harness reads the end of its input.
        });
        Pipe { shared, wake: Some(wake_wr), written, thread: Some(thread) }
    }

    fn push(&self, q: Queued) -> bool {
        {
            let mut s = self.shared.lock().unwrap();
            if s.closed {
                return false;
            }
            s.queue.push_back(q);
        }
        self.poke();
        true
    }

    fn poke(&self) {
        if let Some(w) = &self.wake {
            // SAFETY: writes one byte from a local to a descriptor this value owns.
            unsafe { libc::write(w.as_raw_fd(), [1u8].as_ptr().cast(), 1) };
        }
    }

    /// Queues bytes for the harness.
    pub fn write(&self, bytes: Vec<u8>) {
        self.push((bytes, None));
    }

    /// Writes bytes and waits until they are written whole; whether they were.
    pub fn write_acked(&self, bytes: Vec<u8>) -> bool {
        let (tx, rx) = mpsc::sync_channel(1);
        if !self.push((bytes, Some(tx))) {
            return false;
        }
        rx.recv().unwrap_or(false)
    }

    /// Closes the harness's input (6.1 step 4): what is queued, and a write under way, are
    /// dropped; it returns when nothing more can be written.
    pub fn close(&mut self) {
        self.shared.lock().unwrap().closed = true;
        self.poke();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.wake = None;
    }

    /// The bytes written into the pipe so far.
    pub fn written(&self) -> u64 {
        self.written.load(Ordering::SeqCst)
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.close();
    }
}
