//! The terminal's shell (client.md 4, decision 139): a pty owned by the client's process, with
//! the account's login shell in it, as a terminal application gives one. Nothing here takes a
//! program, an argument, an environment or a directory from anyone (check 4): the shell is the
//! account's, started as a login shell in its home, with the client's own environment less
//! everything of workriver's (check 6). Its bytes go to the one document that opened it, as the
//! replies of that document's reads, and nowhere else (check 5).
//!
//! One shell at a time, numbered: a number is asked for first ([`Ptys::ask`], what the
//! document's open does at once), and the shell is made under it ([`Ptys::open`]) only while it
//! is still the one wanted. Opening, closing, forgetting (a reload, the client's end) are one at
//! a time (`ops`): an open that finishes after its number was closed or forgotten, or after
//! another was asked for, is ended by the close or the open that comes after it.
//!
//! **A process is signalled only through its handle while it is unreaped, never by a
//! remembered number.** The shell's child lives in one place, [`Proc`], under one lock with its
//! state; every signal to it and its reaping happen under that lock, so its process number is
//! never signalled once the system may give it to another process. A thread of its own, made
//! before the shell is, waits for it to exit (without reaping it), then reaps it and retires its
//! shell at once, under the same locks: from then on no number of it is anyone's. The job in the
//! terminal's foreground is reached through the terminal only: `TIOCSIG` on the pty's master,
//! which signals the group in its foreground at that moment, in the kernel, while the shell (its
//! session's leader) is still held.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

/// An environment: names and values, in order.
pub type Env = Vec<(OsString, OsString)>;

/// What the client sets in the shell's environment beyond its own, and nothing else (client.md
/// 4, check 6): a terminal's type, always; a character set that reads Chinese and Japanese, only
/// when the client has no locale of its own (as Terminal.app does; it changes no language).
pub const TERM: (&str, &str) = ("TERM", "xterm-256color");
pub const COLORTERM: (&str, &str) = ("COLORTERM", "truecolor");
pub const CTYPE: (&str, &str) = ("LC_CTYPE", "UTF-8");

/// How long closing waits for the terminal's session to end (the shell reaped, and nothing
/// holding its terminal) after hanging it up, before it kills what is left: one deadline for
/// all of it.
pub const GRACE: Duration = Duration::from_millis(1500);
/// How long a killed shell has to be reaped.
const KILLED_WITHIN: Duration = Duration::from_millis(500);
/// How often closing looks at the terminal's foreground while it waits.
const LOOK_EVERY: Duration = Duration::from_millis(10);
/// The most output kept for the document before the shell's output is read no further: the
/// rest waits in the terminal, and the shell waits for it.
pub const OUT_LIMIT: usize = 256 * 1024;
/// The most one read of the document takes at once.
const READ_MOST: usize = 256 * 1024;

/// `TIOCSIG` of macOS's `<sys/ttycom.h>`, `_IO('t', 95)`: on a pty's master, signal the
/// process group in the terminal's foreground (the signal is the argument's value).
const TIOCSIG: libc::c_ulong = 0x2000_745f;
/// What `tcgetpgrp` answers on macOS for a terminal with no foreground group (`NO_PID`).
const NO_PID: libc::pid_t = 100_000;

/// The shell's environment: `own` less every `WORKRIVER_*`, with [`TERM`], [`COLORTERM`], and
/// [`CTYPE`] when `own` has no locale. (The pty library adds `SHELL`, the program it runs, when
/// `own` has none: client.md 4, check 6.)
pub fn environment(own: &Env) -> Env {
    let mut env: Env = own.iter().filter(|(k, _)| !k.as_bytes().starts_with(b"WORKRIVER_") && k != TERM.0 && k != COLORTERM.0).cloned().collect();
    env.push((TERM.0.into(), TERM.1.into()));
    env.push((COLORTERM.0.into(), COLORTERM.1.into()));
    if !env.iter().any(|(k, _)| k == "LC_ALL" || k == "LC_CTYPE" || k == "LANG") {
        env.push((CTYPE.0.into(), CTYPE.1.into()));
    }
    env
}

/// A size in character cells; a zero is taken as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cells {
    pub cols: u16,
    pub rows: u16,
}

impl Cells {
    fn pty(self) -> PtySize {
        PtySize { rows: self.rows.max(1), cols: self.cols.max(1), pixel_width: 0, pixel_height: 0 }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The shell's process: its handle and whether it was reaped, under one lock.
struct Proc {
    s: Mutex<ProcState>,
    reaped: Condvar,
}

struct ProcState {
    /// The handle, until the shell is reaped.
    child: Option<Box<dyn portable_pty::Child + Send + Sync>>,
    pid: libc::pid_t,
}

impl Proc {
    fn is_reaped(&self) -> bool {
        lock(&self.s).child.is_none()
    }

    /// Waits until the shell is reaped or `until`; whether it was.
    fn wait_reaped(&self, until: Instant) -> bool {
        let mut s = lock(&self.s);
        while s.child.is_some() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            s = self.reaped.wait_timeout(s, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }

    /// Runs `f` with the shell's process number while the shell is held (not reaped): its
    /// number is its own until then, and the terminal's session is its. Nothing when reaped.
    fn held<T>(&self, f: impl FnOnce(libc::pid_t) -> T) -> Option<T> {
        let s = lock(&self.s);
        s.child.as_ref().map(|_| f(s.pid))
    }
}

/// The group in the foreground of the terminal whose master is `fd`, if it has one.
fn front(fd: libc::c_int) -> Option<libc::pid_t> {
    // SAFETY: a query of a descriptor this client holds.
    let g = unsafe { libc::tcgetpgrp(fd) };
    (g > 1 && g != NO_PID).then_some(g)
}

/// Signals the group in the foreground of the terminal whose master is `fd`, as the kernel finds
/// it now (`TIOCSIG`): no group's number is remembered or named.
fn signal_front(fd: libc::c_int, sig: libc::c_int) {
    // SAFETY: an ioctl on a descriptor this client holds; its argument is the signal's value.
    unsafe {
        libc::ioctl(fd, TIOCSIG, sig as libc::c_ulong);
    }
}

/// A shell's output on its way to the document: read from the terminal no faster than the
/// document takes it (at most [`OUT_LIMIT`] kept), and its end.
struct Out {
    s: Mutex<OutState>,
    changed: Condvar,
}

#[derive(Default)]
struct OutState {
    chunks: VecDeque<Vec<u8>>,
    kept: usize,
    /// What the document's read gets once nothing is kept: the end, or why the shell has none.
    end: Option<Result<(), String>>,
    /// A read is waiting.
    reading: bool,
    /// The terminal was let go by everything that held it (its output ended).
    released: bool,
}

impl Out {
    fn new() -> Arc<Out> {
        Arc::new(Out { s: Mutex::new(OutState::default()), changed: Condvar::new() })
    }

    /// Keeps `bytes` for the document, waiting until they fit within [`OUT_LIMIT`] with what is
    /// kept (a read larger than the limit waits until nothing is); once the output has ended for
    /// the document, they are dropped (the terminal is still read to its end).
    fn push(&self, bytes: &[u8]) {
        let mut s = lock(&self.s);
        while s.end.is_none() && s.kept > 0 && s.kept + bytes.len() > OUT_LIMIT {
            s = self.changed.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
        if s.end.is_none() {
            s.kept += bytes.len();
            s.chunks.push_back(bytes.to_vec());
            self.changed.notify_all();
        }
    }

    /// The document's output ends: `Ok` its end, `Err` why there is none. The first end stays.
    fn finish(&self, end: Result<(), String>) {
        let mut s = lock(&self.s);
        if s.end.is_none() {
            s.end = Some(end);
        }
        self.changed.notify_all();
    }

    /// Nothing holds the terminal any more.
    fn release(&self) {
        let mut s = lock(&self.s);
        s.released = true;
        if s.end.is_none() {
            s.end = Some(Ok(()));
        }
        self.changed.notify_all();
    }

    /// Waits until nothing holds the terminal, or `until`; whether nothing does.
    fn wait_released(&self, until: Instant) -> bool {
        let mut s = lock(&self.s);
        while !s.released {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            s = self.changed.wait_timeout(s, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }

    /// The document's read: what was kept (at most [`READ_MOST`]), waiting for some; `None` at
    /// the end. One read at a time.
    fn take(&self) -> Result<Option<Vec<u8>>, String> {
        let mut s = lock(&self.s);
        if s.reading {
            return Err("a read is under way".into());
        }
        s.reading = true;
        loop {
            if !s.chunks.is_empty() {
                let mut got = Vec::new();
                while let Some(c) = s.chunks.front() {
                    if !got.is_empty() && got.len() + c.len() > READ_MOST {
                        break;
                    }
                    let c = s.chunks.pop_front().unwrap_or_default();
                    s.kept -= c.len();
                    got.extend_from_slice(&c);
                }
                s.reading = false;
                self.changed.notify_all();
                return Ok(Some(got));
            }
            if let Some(end) = s.end.clone() {
                s.reading = false;
                return end.map(|()| None);
            }
            s = self.changed.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// A running shell.
struct Shell {
    number: u64,
    master: Box<dyn MasterPty + Send>,
    /// Apart from the shell, so that a write the shell does not take (it stopped reading) never
    /// keeps a close or a resize waiting.
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    proc: Arc<Proc>,
    out: Arc<Out>,
}

/// The numbers asked for.
#[derive(Default)]
struct Asked {
    last: u64,
    /// The number whose shell is wanted: the last asked for, until it is closed or forgotten.
    wanted: Option<u64>,
    /// The output of the last number asked for.
    out: Option<(u64, Arc<Out>)>,
    /// The last number whose open has finished, whatever it came to.
    done: u64,
    /// The last size given to the wanted number while its open was under way: its shell gets it.
    size: Option<(u64, Cells)>,
}

/// What was left of a shell when closing it gave up waiting: what closing could not end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// The shell was not reaped.
    pub shell: bool,
    /// Something still held its terminal.
    pub terminal: bool,
}

impl Left {
    pub fn nothing(self) -> bool {
        !self.shell && !self.terminal
    }
}

/// What opening a shell did: its process, and the shell it replaced with what was left of it.
#[derive(Debug, PartialEq, Eq)]
pub struct Opened {
    pub pid: u32,
    pub replaced: Option<(u64, Left)>,
}

/// The client's one shell, if any.
#[derive(Default)]
///
/// Locks are taken in one order: `ops`, `now`, `asked`, then a shell's [`Proc`]; the waiter of a
/// shell takes `now` then its `Proc`, so nothing ends a shell (which waits for its waiter) while
/// it holds `now`.
pub struct Ptys {
    /// Opening, closing and forgetting: one at a time.
    ops: Mutex<()>,
    /// The shell there is.
    now: Arc<Mutex<Option<Shell>>>,
    asked: Mutex<Asked>,
    /// `asked` changed: an open finished, or the wanted number changed.
    changed: Condvar,
}

impl Ptys {
    /// A number for the next shell, wanted from now on: the one before is no longer (its
    /// output ends for its reader, and opening this one ends its shell).
    pub fn ask(&self) -> u64 {
        let mut a = lock(&self.asked);
        a.last += 1;
        if let Some((_, out)) = a.out.take() {
            out.finish(Ok(()));
        }
        a.wanted = Some(a.last);
        a.out = Some((a.last, Out::new()));
        self.changed.notify_all();
        a.last
    }

    /// Starts shell `number` (asked for with [`Ptys::ask`]), the account's login shell in
    /// `home` with [`environment`] of `own`, at `size` (or the last size given to it meanwhile),
    /// after ending the one there was; nothing when `number` is no longer wanted. Until it
    /// finishes, input for `number` waits and a size is kept ([`Ptys::write`], [`Ptys::resize`]).
    /// A shell that ended before it could be published is not (its output says it ended).
    pub fn open(&self, number: u64, own: &Env, home: &Path, size: Cells) -> Result<Opened, String> {
        let _ops = lock(&self.ops);
        let out = {
            let mut a = lock(&self.asked);
            match &a.out {
                Some((n, out)) if a.wanted == Some(number) && *n == number => Arc::clone(out),
                _ => {
                    a.done = a.done.max(number);
                    self.changed.notify_all();
                    return Err("closed before it started".into());
                }
            }
        };
        // Taken out first, so that `now` is not held while it ends (its waiter needs it).
        let before = lock(&self.now).take();
        let replaced = before.map(|s| (s.number, end(s)));
        let started = self.start(number, own, home, size, &out);
        #[cfg(test)]
        if let Ok((shell, _)) = &started
            && HOLD_PUBLICATION.get()
        {
            // A test's ordering: the shell exits and is reaped before it is published.
            assert!(shell.proc.wait_reaped(Instant::now() + Duration::from_secs(5)));
        }
        // Published, and the open told finished, at once under both locks: input and a size
        // see either the open under way or its outcome.
        let mut slot = lock(&self.now);
        let mut a = lock(&self.asked);
        a.done = a.done.max(number);
        let kept = a.size.take().filter(|(n, _)| *n == number);
        self.changed.notify_all();
        match started {
            Ok((shell, pid)) => {
                if let Some((_, cells)) = kept
                    && let Err(e) = shell.master.resize(cells.pty())
                {
                    eprintln!("the terminal's shell {number} keeps its first size: {e}");
                }
                // Its waiter retires it only once it is published: one reaped already is not.
                let gone = if shell.proc.is_reaped() { Some(shell) } else { slot.replace(shell) };
                drop((a, slot));
                drop(gone);
                Ok(Opened { pid, replaced })
            }
            Err(e) => {
                drop((a, slot));
                out.finish(Err(e.clone()));
                Err(e)
            }
        }
    }

    fn start(&self, number: u64, own: &Env, home: &Path, size: Cells, out: &Arc<Out>) -> Result<(Shell, u32), String> {
        // The two threads first: once the shell runs, nothing can fail to make its waiter.
        let (to_reaper, reaper_gets) = mpsc::channel::<Arc<Proc>>();
        let now = Arc::clone(&self.now);
        std::thread::Builder::new().name("shell-wait".into()).spawn(move || reap(&now, number, reaper_gets)).map_err(|e| format!("the shell cannot be waited for: {e}"))?;
        let (to_pump, pump_gets) = mpsc::channel::<(Box<dyn Read + Send>, Arc<Out>)>();
        std::thread::Builder::new()
            .name("shell-out".into())
            .spawn(move || {
                if let Ok((reader, out)) = pump_gets.recv() {
                    pump(reader, &out);
                }
            })
            .map_err(|e| format!("the shell's output cannot be read: {e}"))?;
        let pair = native_pty_system().openpty(size.pty()).map_err(|e| format!("no terminal: {e}"))?;
        let mut cmd = CommandBuilder::new_default_prog();
        cmd.env_clear();
        for (k, v) in environment(own) {
            cmd.env(k, v);
        }
        cmd.cwd(home.as_os_str());
        let child = pair.slave.spawn_command(cmd).map_err(|e| format!("the shell did not start: {e}"))?;
        drop(pair.slave);
        let Some(pid) = child.process_id() else {
            // A child std gave no number: it cannot be waited for by number, so by its handle.
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return Err("the shell has no process".into());
        };
        let proc = Arc::new(Proc { s: Mutex::new(ProcState { child: Some(child), pid: pid as libc::pid_t }), reaped: Condvar::new() });
        if let Err(mpsc::SendError(proc)) = to_reaper.send(Arc::clone(&proc)) {
            // The waiter is gone (it cannot be): kill and reap the shell here, by its handle.
            let mut s = lock(&proc.s);
            if let Some(mut c) = s.child.take() {
                // SAFETY: the shell's own number while its handle is held, unreaped.
                unsafe { libc::kill(s.pid, libc::SIGKILL) };
                let _ = c.wait();
            }
            return Err("the shell cannot be waited for".into());
        }
        let parts = pair.master.try_clone_reader().and_then(|r| Ok((r, pair.master.take_writer()?)));
        let (reader, writer) = match parts {
            Ok(p) => p,
            Err(e) => {
                // SAFETY: as in `held`: the shell's own number while it is unreaped.
                proc.held(|pid| unsafe { libc::kill(pid, libc::SIGKILL) });
                return Err(format!("the terminal cannot be read: {e}"));
            }
        };
        if to_pump.send((reader, Arc::clone(out))).is_err() {
            // SAFETY: as above.
            proc.held(|pid| unsafe { libc::kill(pid, libc::SIGKILL) });
            return Err("the shell's output cannot be read".into());
        }
        Ok((Shell { number, master: pair.master, writer: Arc::new(Mutex::new(writer)), proc, out: Arc::clone(out) }, pid))
    }

    /// The document's read of shell `number`'s output: what it printed since the last read
    /// (waiting for some), `None` at its end, or why there is none (it did not start).
    pub fn read(&self, number: u64) -> Result<Option<Vec<u8>>, String> {
        let out = {
            let a = lock(&self.asked);
            match &a.out {
                Some((n, out)) if *n == number => Arc::clone(out),
                _ => return Err("no such shell".into()),
            }
        };
        out.take()
    }

    /// Writes `bytes` to shell `number`; while its open is under way, once it finished.
    pub fn write(&self, number: u64, bytes: &[u8]) -> Result<(), String> {
        let writer = loop {
            let now = lock(&self.now);
            if let Some(s) = now.as_ref().filter(|s| s.number == number) {
                break Arc::clone(&s.writer);
            }
            let a = lock(&self.asked);
            drop(now);
            if a.wanted != Some(number) || a.done >= number {
                return Err("no such shell".into());
            }
            drop(self.changed.wait(a).unwrap_or_else(PoisonError::into_inner));
        };
        let mut w = lock(&writer);
        w.write_all(bytes).and_then(|()| w.flush()).map_err(|e| e.to_string())
    }

    /// Gives shell `number`'s terminal `size` (the shell is told, `SIGWINCH`); while its open is
    /// under way, the size is kept for it.
    pub fn resize(&self, number: u64, size: Cells) -> Result<(), String> {
        let now = lock(&self.now);
        if let Some(s) = now.as_ref().filter(|s| s.number == number) {
            return s.master.resize(size.pty()).map_err(|e| e.to_string());
        }
        let mut a = lock(&self.asked);
        if a.wanted != Some(number) || a.done >= number {
            return Err("no such shell".into());
        }
        a.size = Some((number, size));
        Ok(())
    }

    /// Ends shell `number`, once an open of it under way has finished: closing the pane.
    /// Answers what was left of it.
    pub fn close(&self, number: u64) -> Result<Left, String> {
        {
            let mut a = lock(&self.asked);
            if a.wanted == Some(number) {
                a.wanted = None;
                self.changed.notify_all();
            }
            if let Some((n, out)) = &a.out
                && *n == number
            {
                out.finish(Ok(()));
            }
        }
        let _ops = lock(&self.ops);
        let taken = {
            let mut now = lock(&self.now);
            if now.as_ref().is_none_or(|s| s.number != number) {
                return Err("no such shell".into());
            }
            now.take()
        };
        Ok(taken.map(end).unwrap_or_default())
    }

    /// No shell asked for so far is wanted any more: what reloading the terminal's document and
    /// the client's end do, at once (a document that loads after it asks anew). Answers the last
    /// number asked for, for [`Ptys::end_up_to`].
    pub fn forget(&self) -> u64 {
        let mut a = lock(&self.asked);
        a.wanted = None;
        self.changed.notify_all();
        if let Some((_, out)) = &a.out {
            out.finish(Ok(()));
        }
        a.last
    }

    /// Ends the shell there is when its number is `last` or before (once an open under way has
    /// finished): the end of what [`Ptys::forget`] gave up. Answers its number and what was left.
    pub fn end_up_to(&self, last: u64) -> Option<(u64, Left)> {
        let _ops = lock(&self.ops);
        let taken = {
            let mut now = lock(&self.now);
            if now.as_ref().is_some_and(|s| s.number <= last) { now.take() } else { None }
        };
        taken.map(|s| (s.number, end(s)))
    }

    /// The number of the shell there is, if any: a shell that ended and was reaped is none.
    pub fn current(&self) -> Option<u64> {
        lock(&self.now).as_ref().map(|s| s.number)
    }
}

/// Waits for shell `number`'s exit without reaping it (its number stays its own), then reaps it
/// and retires its shell at once, under the locks every signal to it takes.
fn reap(now: &Mutex<Option<Shell>>, number: u64, gets: mpsc::Receiver<Arc<Proc>>) {
    let Ok(proc) = gets.recv() else { return };
    let pid = lock(&proc.s).pid;
    loop {
        // SAFETY: waits on a child of this process; WNOWAIT leaves it to be reaped below.
        let r = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT)
        };
        if r == -1 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        let retired = {
            let mut slot = lock(now);
            let mut s = lock(&proc.s);
            let done = match s.child.as_mut().map(|c| c.try_wait()) {
                Some(Ok(Some(_))) | Some(Err(_)) | None => true,
                Some(Ok(None)) => false,
            };
            if !done {
                // Not exited after all (cannot be, after waitid): wait again.
                if r == -1 {
                    // waitid failed for another reason: nothing to wait for by number.
                    eprintln!("the shell {pid} cannot be waited for: {}", std::io::Error::last_os_error());
                    return;
                }
                continue;
            }
            s.child = None;
            proc.reaped.notify_all();
            if slot.as_ref().is_some_and(|sh| sh.number == number) { slot.take() } else { None }
        };
        // Its master and writer closed outside the locks.
        drop(retired);
        return;
    }
}

/// Copies the terminal's output to `out` until nothing holds the terminal: a document that
/// stopped reading leaves it to be read and dropped. A read that fails (the library already
/// takes the terminal's ordinary hang-up for its end) is the document's error, not an end.
fn pump(mut reader: Box<dyn Read + Send>, out: &Out) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.push(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                out.finish(Err(format!("the terminal's output cannot be read: {e}")));
                break;
            }
        }
    }
    drop(reader);
    out.release();
}

/// Ends `s`: its terminal hung up, as when a terminal's window closes: the group in its
/// foreground gets `SIGHUP` through the terminal, and again each time another comes to the
/// front (the shell, once its job ended), while the shell is held. Within [`GRACE`] the session
/// should be gone (the shell reaped, nothing holding the terminal); what is not is killed then
/// (the foreground group through the terminal, the shell by its handle), and what is left after
/// that is answered.
fn end(s: Shell) -> Left {
    let Shell { master, writer, proc, out, .. } = s;
    out.finish(Ok(()));
    let deadline = Instant::now() + GRACE;
    let Some(fd) = master.as_raw_fd() else {
        // No terminal to hang up: the shell by its handle.
        // SAFETY: the shell's own number while it is unreaped.
        proc.held(|pid| unsafe { libc::kill(pid, libc::SIGKILL) });
        proc.wait_reaped(Instant::now() + KILLED_WITHIN);
        return Left { shell: !proc.is_reaped(), terminal: false };
    };
    let mut hung: Option<Option<libc::pid_t>> = None;
    loop {
        let front_now = proc.held(|_| {
            let g = front(fd);
            if hung != Some(g) {
                signal_front(fd, libc::SIGHUP);
            }
            g
        });
        match front_now {
            None => break,
            Some(g) => hung = Some(g),
        }
        if Instant::now() >= deadline {
            break;
        }
        proc.wait_reaped((Instant::now() + LOOK_EVERY).min(deadline));
    }
    if !proc.is_reaped() {
        proc.held(|pid| {
            signal_front(fd, libc::SIGKILL);
            // SAFETY: the shell's own number while it is unreaped (under its lock).
            unsafe { libc::kill(pid, libc::SIGKILL) };
        });
        proc.wait_reaped(Instant::now() + KILLED_WITHIN);
    }
    // The client's ends of the terminal; the output's reader lets go of its own at the end.
    drop(writer);
    drop(master);
    let released = out.wait_released(deadline.max(Instant::now() + KILLED_WITHIN));
    Left { shell: !proc.is_reaped(), terminal: !released }
}

#[cfg(test)]
thread_local! {
    /// Holds [`Ptys::open`] on its thread until its shell is reaped, before it is published.
    static HOLD_PUBLICATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> Env {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    fn names(e: &Env) -> Vec<String> {
        let mut n: Vec<String> = e.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
        n.sort();
        n
    }

    #[test]
    fn the_shells_environment_is_the_clients_without_workrivers_and_three_more() {
        let own = env_of(&[("HOME", "/h"), ("PATH", "/usr/bin"), ("WORKRIVER_USER", "1"), ("WORKRIVER_TOKEN", "agent"), ("WORKRIVER_NEXT_DATA", "/d"), ("TERM", "dumb")]);
        let e = environment(&own);
        assert_eq!(names(&e), ["COLORTERM", "HOME", "LC_CTYPE", "PATH", "TERM"]);
        assert!(e.contains(&("TERM".into(), "xterm-256color".into())), "the terminal's type replaces the client's");
        // A client with a locale of its own keeps it, and gets no character set.
        let e = environment(&env_of(&[("LANG", "zh_CN.UTF-8")]));
        assert_eq!(names(&e), ["COLORTERM", "LANG", "TERM"]);
        assert!(names(&environment(&env_of(&[("LC_ALL", "C")]))).iter().all(|n| n != "LC_CTYPE"));
    }

    #[test]
    fn the_output_is_kept_within_its_limit_and_read_in_order_to_its_end() {
        let out = Out::new();
        let o = Arc::clone(&out);
        let writer = std::thread::spawn(move || {
            for i in 0..40u8 {
                o.push(&[i; 16 * 1024]);
            }
            o.release();
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(lock(&out.s).kept <= OUT_LIMIT, "no more than the limit is kept while nobody reads");
        let mut got = Vec::new();
        while let Some(b) = out.take().unwrap() {
            assert!(b.len() <= READ_MOST);
            got.extend(b);
        }
        writer.join().unwrap();
        assert_eq!(got.len(), 40 * 16 * 1024);
        assert!(got.chunks(16 * 1024).enumerate().all(|(i, c)| c.iter().all(|b| *b == i as u8)), "in order");
        // Ended for the document: what comes after is dropped, and the writer is not held.
        let out = Out::new();
        out.finish(Ok(()));
        out.push(&[1; OUT_LIMIT * 2]);
        out.push(&[1; 10]);
        assert_eq!(out.take(), Ok(None));
        let out = Out::new();
        out.finish(Err("no shell".into()));
        assert_eq!(out.take(), Err("no shell".into()));
    }
}

/// A shell's readiness, its publication and replacement,
/// the output's bound and a failed read.
#[cfg(test)]
mod schedules {
    use super::*;

    const SIZE: Cells = Cells { cols: 80, rows: 24 };

    fn env(home: &Path, shell: &str) -> Env {
        [("HOME", home.as_os_str()), ("ZDOTDIR", home.as_os_str()), ("PATH", "/usr/bin:/bin".as_ref()), ("SHELL", shell.as_ref())].into_iter().map(|(k, v)| (k.into(), v.into())).collect()
    }

    /// A home with a zsh profile that sets a known prompt and nothing else.
    fn home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join(".zshrc"), "PROMPT='wr> '\nunsetopt PROMPT_SP\n").unwrap();
        home
    }

    fn read_until(p: &Ptys, n: u64, want: &str) -> String {
        let until = Instant::now() + Duration::from_secs(10);
        let mut seen = String::new();
        while !seen.contains(want) {
            assert!(Instant::now() < until, "{want:?} did not come; seen {seen:?}");
            match p.read(n).unwrap() {
                Some(b) => seen.push_str(&String::from_utf8_lossy(&b)),
                None => panic!("the output ended before {want:?}; seen {seen:?}"),
            }
        }
        seen
    }

    #[test]
    fn uneven_reads_keep_no_more_than_the_limit() {
        let o = Out::new();
        for _ in 0..3 {
            o.push(&vec![0; 64 * 1024]);
        }
        o.push(&vec![0; 64 * 1024 - 1]);
        let (sent, got) = mpsc::channel();
        let other = Arc::clone(&o);
        let t = std::thread::spawn(move || {
            other.push(&vec![0; 64 * 1024]);
            let _ = sent.send(());
        });
        let _ = got.recv_timeout(Duration::from_millis(250));
        let kept = lock(&o.s).kept;
        // Read, the waiting push goes on, still within the limit.
        let first = o.take().unwrap().unwrap().len();
        t.join().unwrap();
        assert!(kept <= OUT_LIMIT, "{kept} bytes kept, limit {OUT_LIMIT}");
        assert_eq!(first, 4 * 64 * 1024 - 1);
        assert!(lock(&o.s).kept <= OUT_LIMIT);
        assert_eq!(o.take().unwrap().unwrap().len(), 64 * 1024);
    }

    #[test]
    fn input_and_a_size_given_while_the_shell_starts_reach_it() {
        let h = home();
        let p = Arc::new(Ptys::default());
        let n = p.ask();
        // A size given before the shell is there is kept for it; input waits for it.
        assert_eq!(p.resize(n, Cells { cols: 100, rows: 30 }), Ok(()));
        let q = Arc::clone(&p);
        let typed = std::thread::spawn(move || q.write(n, b"stty size; echo $((6*7))\r"));
        std::thread::sleep(Duration::from_millis(100));
        p.open(n, &env(h.path(), "/bin/zsh"), h.path(), SIZE).unwrap();
        assert_eq!(typed.join().unwrap(), Ok(()));
        let seen = read_until(&p, n, "42\r\n");
        assert!(seen.contains("30 100\r\n"), "{seen:?}");
        p.close(n).unwrap();
        // Input for a shell closed before it started is refused, and waits for nothing.
        let m = p.ask();
        let q = Arc::clone(&p);
        let typed = std::thread::spawn(move || q.write(m, b"x"));
        std::thread::sleep(Duration::from_millis(50));
        assert!(p.close(m).is_err());
        assert!(typed.join().unwrap().is_err());
        assert!(p.open(m, &env(h.path(), "/bin/zsh"), h.path(), SIZE).is_err());
        assert!(p.resize(m, SIZE).is_err());
    }

    #[test]
    fn a_shell_reaped_before_it_is_published_is_not_current() {
        let h = tempfile::tempdir().unwrap();
        let p = Ptys::default();
        let n = p.ask();
        HOLD_PUBLICATION.set(true);
        let opened = p.open(n, &env(h.path(), "/usr/bin/true"), h.path(), SIZE);
        HOLD_PUBLICATION.set(false);
        assert!(opened.is_ok(), "{opened:?}");
        assert_eq!(p.current(), None);
        assert!(p.close(n).is_err(), "nothing to close");
    }

    #[test]
    fn replacing_a_shell_at_its_prompt_is_quick_and_says_what_was_left() {
        let h = home();
        let p = Ptys::default();
        let e = env(h.path(), "/bin/zsh");
        let n = p.ask();
        p.open(n, &e, h.path(), SIZE).unwrap();
        read_until(&p, n, "wr> ");
        let m = p.ask();
        let start = Instant::now();
        let opened = p.open(m, &e, h.path(), SIZE).unwrap();
        let took = start.elapsed();
        p.close(m).unwrap();
        assert!(took < GRACE, "replacing took {took:?}");
        assert_eq!(opened.replaced, Some((n, Left::default())));
    }

    #[test]
    fn a_failed_read_of_the_terminal_reaches_the_document() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("fixture read failure"))
            }
        }
        let out = Out::new();
        pump(Box::new(Broken), &out);
        let got = out.take();
        assert!(matches!(&got, Err(e) if e.contains("fixture read failure")), "{got:?}");
        assert!(lock(&out.s).released, "and the terminal is let go");
    }
}
