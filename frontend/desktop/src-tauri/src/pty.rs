//! The terminal's shell (client.md 4, decision 139): a pty owned by the client's process, with
//! the account's login shell in it, as a terminal application gives one. Nothing here takes a
//! program, an argument, an environment or a directory from anyone (check 4): the shell is the
//! account's, started as a login shell in its home, with the client's own environment less
//! everything of workriver's (check 6). Its bytes go to the one document that opened it, over
//! that document's channel, and nowhere else (check 5).
//!
//! One shell at a time: opening ends the one before (a reload of the terminal's document, which
//! cannot reach the old one: each shell has its own number, and a write, a resize or a close
//! naming another number is refused). Ending it is a hang-up: the shell and the job in the
//! terminal's foreground get `SIGHUP`, as when a terminal's window closes, and the shell is
//! reaped. A job the user detached on purpose (`disown`, `nohup`, a session of its own) is not
//! promised to end.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::login::{Env, without_workrivers};

/// What the client sets in the shell's environment beyond its own, and nothing else (client.md
/// 4, check 6): a terminal's type, always; a character set that reads Chinese and Japanese, only
/// when the client has no locale of its own (as Terminal.app does; it changes no language).
pub const TERM: (&str, &str) = ("TERM", "xterm-256color");
pub const COLORTERM: (&str, &str) = ("COLORTERM", "truecolor");
pub const CTYPE: (&str, &str) = ("LC_CTYPE", "UTF-8");

/// How long a hung-up shell has to end before it is killed.
const GRACE: Duration = Duration::from_millis(1500);

/// The shell's environment: `own` less every `WORKRIVER_*`, with [`TERM`], [`COLORTERM`], and
/// [`CTYPE`] when `own` has no locale.
pub fn environment(own: &Env) -> Env {
    let mut env: Env = without_workrivers(own.iter().cloned()).into_iter().filter(|(k, _)| k != TERM.0 && k != COLORTERM.0).collect();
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

/// A running shell.
struct Shell {
    number: u64,
    master: Box<dyn MasterPty + Send>,
    /// Apart from the shell, so that a write the shell does not take (it stopped reading) never
    /// keeps a close or a resize waiting.
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    pid: libc::pid_t,
    /// Ends (is dropped) once the shell was reaped.
    reaped: mpsc::Receiver<()>,
}

/// The client's one shell, if any.
#[derive(Default)]
pub struct Ptys {
    now: Mutex<Option<Shell>>,
    numbers: Mutex<u64>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Ptys {
    /// Starts the account's login shell in `home` with [`environment`] of `own`, at `size`,
    /// after ending the one there was. Its output goes to `out`, a chunk at a time, until the
    /// terminal is hung up; then `out` is dropped (the document's channel ends). Returns the
    /// shell's number and its process.
    pub fn open(&self, own: &Env, home: &Path, size: Cells, out: impl FnMut(Vec<u8>) -> bool + Send + 'static) -> Result<(u64, u32), String> {
        self.close_any();
        let pair = native_pty_system().openpty(size.pty()).map_err(|e| format!("no terminal: {e}"))?;
        let mut cmd = CommandBuilder::new_default_prog();
        cmd.env_clear();
        for (k, v) in environment(own) {
            cmd.env(k, v);
        }
        cmd.cwd(home.as_os_str());
        let mut child = pair.slave.spawn_command(cmd).map_err(|e| format!("the shell did not start: {e}"))?;
        drop(pair.slave);
        let pid = child.process_id().ok_or("the shell has no process")? as libc::pid_t;
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string());
        let writer = pair.master.take_writer().map_err(|e| e.to_string());
        let (reader, writer) = match (reader, writer) {
            (Ok(r), Ok(w)) => (r, w),
            (Err(e), _) | (_, Err(e)) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        let (done, reaped) = mpsc::channel();
        // The shell is reaped by a thread of its own, whatever its output does.
        let waited = std::thread::Builder::new().name("shell-wait".into()).spawn(move || {
            let _ = child.wait();
            drop(done);
        });
        if let Err(e) = waited {
            hang_up(pid, None);
            return Err(format!("the shell cannot be waited for: {e}"));
        }
        std::thread::Builder::new().name("shell-out".into()).spawn(move || pump(reader, out)).map_err(|e| {
            hang_up(pid, None);
            format!("the shell's output cannot be read: {e}")
        })?;
        let number = {
            let mut n = lock(&self.numbers);
            *n += 1;
            *n
        };
        *lock(&self.now) = Some(Shell { number, master: pair.master, writer: Arc::new(Mutex::new(writer)), pid, reaped });
        Ok((number, pid as u32))
    }

    /// Writes `bytes` to shell `number`.
    pub fn write(&self, number: u64, bytes: &[u8]) -> Result<(), String> {
        let writer = lock(&self.now).as_ref().filter(|s| s.number == number).map(|s| Arc::clone(&s.writer)).ok_or("no such shell")?;
        let mut w = lock(&writer);
        w.write_all(bytes).and_then(|()| w.flush()).map_err(|e| e.to_string())
    }

    /// Gives shell `number`'s terminal `size` (the shell is told, `SIGWINCH`).
    pub fn resize(&self, number: u64, size: Cells) -> Result<(), String> {
        let now = lock(&self.now);
        let s = now.as_ref().filter(|s| s.number == number).ok_or("no such shell")?;
        s.master.resize(size.pty()).map_err(|e| e.to_string())
    }

    /// Ends shell `number`: [`Ptys::close_any`] when it is the one there is.
    pub fn close(&self, number: u64) -> Result<(), String> {
        let taken = {
            let mut now = lock(&self.now);
            if now.as_ref().is_none_or(|s| s.number != number) {
                return Err("no such shell".into());
            }
            now.take()
        };
        if let Some(s) = taken {
            end(s);
        }
        Ok(())
    }

    /// The number of the shell there is, if any.
    pub fn current(&self) -> Option<u64> {
        lock(&self.now).as_ref().map(|s| s.number)
    }

    /// Ends the shell there is, if any, and waits (a bounded time) for it to be reaped: what
    /// closing the pane, reloading its document and quitting the client do.
    pub fn close_any(&self) {
        let taken = lock(&self.now).take();
        if let Some(s) = taken {
            end(s);
        }
    }
}

/// Copies the terminal's output to `out` until the terminal ends or `out` says stop.
fn pump(mut reader: Box<dyn Read + Send>, mut out: impl FnMut(Vec<u8>) -> bool) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if !out(buf[..n].to_vec()) {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

/// The hang-up of a terminal: `SIGHUP` to the shell and to the job in the terminal's
/// foreground (`fg`, its process group), as the system sends when a terminal closes.
fn hang_up(shell: libc::pid_t, fg: Option<libc::pid_t>) {
    // SAFETY: signals to the shell this client started and to the process group its terminal
    // names in the foreground; a process already gone makes these fail, which is fine.
    unsafe {
        if let Some(g) = fg.filter(|g| *g > 1 && *g != shell) {
            libc::kill(-g, libc::SIGHUP);
        }
        libc::kill(shell, libc::SIGHUP);
    }
}

/// Ends `s`: a hang-up, then its terminal closed; a shell still there after [`GRACE`] is killed
/// with its foreground job, and is reaped by its own thread.
fn end(s: Shell) {
    let fg = s.master.process_group_leader();
    hang_up(s.pid, fg);
    let Shell { master, writer, pid, reaped, .. } = s;
    drop(writer);
    drop(master);
    if let Err(mpsc::RecvTimeoutError::Timeout) = reaped.recv_timeout(GRACE) {
        // SAFETY: as in hang_up.
        unsafe {
            if let Some(g) = fg.filter(|g| *g > 1 && *g != pid) {
                libc::kill(-g, libc::SIGKILL);
            }
            libc::kill(pid, libc::SIGKILL);
        }
        let _ = reaped.recv_timeout(GRACE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::time::Instant;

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

    /// Without a window: a real pty with a shell of the test's own carries bytes both ways, a
    /// resize reaches the shell, and closing ends the shell and its foreground job.
    #[test]
    fn a_pty_carries_bytes_and_a_size_and_closing_ends_the_shell() {
        let home = tempfile::tempdir().unwrap();
        let own = env_of(&[("HOME", home.path().to_str().unwrap()), ("SHELL", "/bin/zsh"), ("ZDOTDIR", home.path().to_str().unwrap()), ("PATH", "/usr/bin:/bin")]);
        let ptys = Ptys::default();
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let (n, pid) = ptys.open(&own, home.path(), Cells { cols: 80, rows: 24 }, move |b| tx.send(b).is_ok()).unwrap();
        let read_until = |want: &str| {
            let until = Instant::now() + Duration::from_secs(10);
            let mut seen = String::new();
            while Instant::now() < until {
                if let Ok(b) = rx.recv_timeout(Duration::from_millis(100)) {
                    seen.push_str(&String::from_utf8_lossy(&b));
                    if seen.contains(want) {
                        return seen;
                    }
                }
            }
            panic!("{want:?} did not come; seen {seen:?}");
        };
        ptys.write(n, b"stty size; echo at-$(pwd -P); echo done-1\r").unwrap();
        read_until(&format!("at-{}\r\ndone-1\r\n", home.path().canonicalize().unwrap().display()));
        ptys.resize(n, Cells { cols: 100, rows: 30 }).unwrap();
        ptys.write(n, b"echo size-$(stty size)\r").unwrap();
        read_until("size-30 100");
        assert!(ptys.write(n + 1, b"x").is_err(), "another number reaches nothing");
        ptys.write(n, b"sleep 4567\r").unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let t = Instant::now();
        ptys.close(n).unwrap();
        assert!(t.elapsed() < GRACE, "the hang-up ended them, not the kill after it: {:?}", t.elapsed());
        // SAFETY: signal 0 checks the process only.
        assert!(unsafe { libc::kill(pid as i32, 0) } != 0, "the shell is gone");
        let out = std::process::Command::new("/usr/bin/pgrep").args(["-f", "sleep 4567"]).output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).trim().is_empty(), "its foreground job is gone");
        assert!(ptys.write(n, b"x").is_err());
        // A shell at its prompt, with no job: its own hang-up ends it.
        let (n, pid) = ptys.open(&own, home.path(), Cells { cols: 80, rows: 24 }, |_| true).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        let t = Instant::now();
        ptys.close(n).unwrap();
        assert!(t.elapsed() < GRACE, "the hang-up ended the shell at its prompt: {:?}", t.elapsed());
        // SAFETY: as above.
        assert!(unsafe { libc::kill(pid as i32, 0) } != 0);
    }
}
