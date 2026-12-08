//! The harness's input: a thread writes what the loop queues, so the loop never waits for
//! the harness to read.
//!
//! **Closing the pipe is the fence** (6.1 step 1: from the close on nothing is written to
//! the harness): [`Pipe::close`] stops the thread at once, a write blocked on a full pipe
//! included, drops what is still queued, and returns only when the thread is done, so that
//! [`Pipe::written`] after it is final. The harness's input itself stays open: it is closed
//! by [`Pipe::end`] (6.1 step 4), which the loop performs later, after what a close does
//! while the harness lives. The descriptors are non-blocking and the thread waits in `poll`
//! on the input and on a wake-up pipe of its own.
//!
//! Everything the pipe needs is made before its thread starts, and each failure is returned:
//! a pipe that could not be set up was never one.
//!
//! A write that fails (the harness closed its input) is reported once, through the
//! `failed` callback; the pipe is unusable from then on and nothing more is written.
//!
//! A write that names an entry is reported through the `done` callback when its last
//! byte went into the harness's input (sidecar.md 14.1.3, "The removal", *Added*); one
//! dropped before that (the fence, a failed pipe, the harness's end) reports nothing.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// One write; `ack` is told whether it was written whole; the entry it carries out, if any.
type Queued = (Vec<u8>, Option<mpsc::SyncSender<bool>>, Option<String>);

/// The write under way: its bytes, how many are written, its `ack` and its entry.
type Current = (Vec<u8>, usize, Option<mpsc::SyncSender<bool>>, Option<String>);

struct Shared {
    queue: VecDeque<Queued>,
    closed: bool,
}

impl Shared {
    /// Nothing more is written: every write still waiting is told it was not.
    fn shut(&mut self) {
        self.closed = true;
        for (_, ack, _) in self.queue.drain(..) {
            if let Some(a) = ack {
                let _ = a.send(false);
            }
        }
    }
}

pub struct Pipe {
    shared: Arc<Mutex<Shared>>,
    /// Writing a byte here wakes the thread.
    wake: Option<OwnedFd>,
    /// The harness's input, open until [`Pipe::end`]. The thread writes to it by its number;
    /// it is closed only after the thread is joined.
    input: Option<OwnedFd>,
    written: Arc<AtomicU64>,
    /// The fence cut a write in its middle: the harness's next line is already torn.
    torn: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// `leave`'s bytes still to write, and how many are written (6.1 step 4).
    leaving: Option<(Vec<u8>, usize)>,
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: the descriptor is owned by the caller; fcntl takes no ownership.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags == -1 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// A pipe of the process's own for waking the thread: its read end and its write end.
fn wake_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: pipe fills two fresh descriptors on success, each then owned once.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])))
    }
}

impl Pipe {
    /// A pipe over the harness's input `input`. `failed` is called once if a write fails;
    /// `done` with the entry of each write that names one, once it is written whole.
    /// Fails, with nothing started, when its descriptors cannot be made or set up.
    pub fn new(input: impl Into<OwnedFd>, failed: Box<dyn Fn(String) + Send>, done: Box<dyn Fn(String) + Send>) -> io::Result<Pipe> {
        let input: OwnedFd = input.into();
        let (wake_rd, wake_wr) = wake_pair()?;
        set_nonblocking(input.as_raw_fd())?;
        set_nonblocking(wake_rd.as_raw_fd())?;
        // A wake-up never waits: a full wake pipe already holds one.
        set_nonblocking(wake_wr.as_raw_fd())?;
        let shared = Arc::new(Mutex::new(Shared { queue: VecDeque::new(), closed: false }));
        let written = Arc::new(AtomicU64::new(0));
        let torn = Arc::new(AtomicBool::new(false));
        let (sh, count, fd, cut) = (shared.clone(), written.clone(), input.as_raw_fd(), torn.clone());
        let thread = std::thread::Builder::new().name("harness input".into()).spawn(move || {
            let mut current: Option<Current> = None;
            loop {
                // What to do next: stop at a close, else take the next write.
                {
                    let mut s = sh.lock().unwrap();
                    if s.closed {
                        s.shut();
                        if let Some((b, at, a, _)) = current.take() {
                            if at > 0 && at < b.len() {
                                cut.store(true, Ordering::SeqCst);
                            }
                            if let Some(a) = a {
                                let _ = a.send(false);
                            }
                        }
                        return;
                    }
                    if current.is_none() {
                        current = s.queue.pop_front().map(|(b, a, e)| (b, 0, a, e));
                    }
                }
                let mut fds = [libc::pollfd { fd: wake_rd.as_raw_fd(), events: libc::POLLIN, revents: 0 }, libc::pollfd { fd, events: libc::POLLOUT, revents: 0 }];
                let n = if current.is_some() { 2 } else { 1 };
                // SAFETY: `fds` is valid for `n` entries during the call.
                unsafe { libc::poll(fds.as_mut_ptr(), n, -1) };
                if fds[0].revents != 0 {
                    let mut buf = [0u8; 64];
                    // SAFETY: reads into a local buffer from a descriptor this thread owns.
                    while unsafe { libc::read(wake_rd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
                    continue;
                }
                let Some((bytes, at, ack, entry)) = current.as_mut() else { continue };
                // SAFETY: writes from a live buffer to the input, which outlives this thread.
                let k = unsafe { libc::write(fd, bytes[*at..].as_ptr().cast(), bytes.len() - *at) };
                if k >= 0 {
                    *at += k as usize;
                    count.fetch_add(k as u64, Ordering::SeqCst);
                    if *at == bytes.len() {
                        if let Some(a) = ack.take() {
                            let _ = a.send(true);
                        }
                        if let Some(e) = entry.take() {
                            done(e);
                        }
                        current = None;
                    }
                    continue;
                }
                let e = io::Error::last_os_error();
                if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) {
                    continue;
                }
                failed(format!("a write to the harness's input failed: {e}"));
                sh.lock().unwrap().shut();
                if let Some((_, _, Some(a), _)) = current.take() {
                    let _ = a.send(false);
                }
                return;
            }
        })?;
        Ok(Pipe { shared, wake: Some(wake_wr), input: Some(input), written, torn, thread: Some(thread), leaving: None })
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
            // SAFETY: writes one byte from a local to a descriptor this value owns. It does not
            // wait: when the wake pipe is full a wake-up is already there.
            unsafe { libc::write(w.as_raw_fd(), [1u8].as_ptr().cast(), 1) };
        }
    }

    /// Queues bytes for the harness, which carry out `entry` if they name one.
    pub fn write(&self, bytes: Vec<u8>, entry: Option<String>) {
        self.push((bytes, None, entry));
    }

    /// Writes bytes and waits until they are written whole; whether they were.
    pub fn write_acked(&self, bytes: Vec<u8>, entry: Option<String>) -> bool {
        let (tx, rx) = mpsc::sync_channel(1);
        if !self.push((bytes, Some(tx), entry)) {
            return false;
        }
        rx.recv().unwrap_or(false)
    }

    /// The fence (6.1 step 1): what is queued, and a write under way, are dropped, and this
    /// returns when nothing more can be written. The harness's input stays open.
    pub fn close(&mut self) {
        self.shared.lock().unwrap().closed = true;
        self.poke();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.wake = None;
    }

    /// Closes the harness's input (6.1 step 4), after [`Pipe::close`]: the harness reads its
    /// end. What of `leave` is unwritten is dropped.
    pub fn end(&mut self) {
        self.close();
        self.leaving = None;
        self.input = None;
    }

    /// Step 4 with `leave`'s bytes ("`leave`, bounded", sidecar.md 14.1.3), after the fence:
    /// the one write after it, the host's. **Nothing is written here**: every byte of it is
    /// written by [`Pipe::go_on_leaving`], which the host calls only after the end's moment
    /// said it is not yet time to signal. Whether the input is closed now: at once with no
    /// bytes, and when the fence cut a write in its middle (a `leave` behind a torn line
    /// would be read as part of it). The host closes it at the harness's exit or the TERM.
    pub fn leave(&mut self, bytes: Vec<u8>) -> bool {
        self.close();
        if bytes.is_empty() || self.torn.load(Ordering::SeqCst) || self.input.is_none() {
            self.end();
            return true;
        }
        self.leaving = Some((bytes, 0));
        false
    }

    /// Writes what it can of `leave` without waiting; whether the input is closed now: when
    /// it is written whole or the write fails.
    pub fn go_on_leaving(&mut self) -> bool {
        let (Some((bytes, at)), Some(input)) = (self.leaving.as_mut(), self.input.as_ref()) else {
            self.end();
            return true;
        };
        while *at < bytes.len() {
            // SAFETY: writes from a live buffer to a descriptor this value owns, which does
            // not block.
            let k = unsafe { libc::write(input.as_raw_fd(), bytes[*at..].as_ptr().cast(), bytes.len() - *at) };
            if k >= 0 {
                *at += k as usize;
                self.written.fetch_add(k as u64, Ordering::SeqCst);
                continue;
            }
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => return false,
                // The harness closed its input: there is nobody to ask.
                _ => break,
            }
        }
        self.end();
        true
    }

    /// Whether `leave` is still being written.
    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }

    /// The bytes written into the pipe so far.
    pub fn written(&self) -> u64 {
        self.written.load(Ordering::SeqCst)
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.end();
    }
}
