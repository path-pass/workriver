//! The harness process (sidecar.md 2.4): started in `dir` as the leader of a new session and
//! process group, with pipes for its input, output and errors. Threads read its output and
//! errors line by line and wait for its exit without reaping it; the loop gets each as one
//! input.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Stdio};

use tokio::sync::mpsc::{self, Receiver, UnboundedSender};

use super::Ev;
use super::input::Pipe;
use crate::adapter::{Command, Environment};
use crate::core::Input;
use crate::protocol::CloseOutcome;
use crate::launch::{AGENT_TOKEN, HARNESS_FILE, HOME, HarnessFile, Launch, MARKER, PORT, SIDECAR_TOKEN, TOKEN, USER};
use crate::process;

/// A line of the harness longer than this is not read as a frame (3.1's bound on a frame).
pub const LINE: usize = 64 * 1024 * 1024;

pub struct Harness {
    pub child: Child,
    pub pid: u32,
    /// Whether its pid is still its own; every reap and every signal to it take its lock.
    pub hold: process::ChildHold,
    /// Its start time; none when it could not be read (an identity not known, never 0).
    pub start: Option<u64>,
    /// The boot it was started under; none when it could not be read (2.4).
    pub boot: Option<String>,
    input: Pipe,
    /// One line may wait between the two readers and the loop. A full pipe
    /// must never hold up write acknowledgements or the child's exit.
    pub output: Receiver<Input>,
}

impl Harness {
    /// Both readers have finished and the loop has taken their last lines.
    pub fn drained(&self) -> bool {
        self.output.is_closed() && self.output.is_empty()
    }

    /// Queues bytes for the harness's input, which carry out `entry` if they name one (its
    /// [`Ev::Written`] follows when they are written whole); with `ack`, waits until they
    /// are written, and says whether they were.
    pub fn write(&self, bytes: Vec<u8>, entry: Option<String>, ack: bool) -> bool {
        if ack {
            self.input.write_acked(bytes, entry)
        } else {
            self.input.write(bytes, entry);
            true
        }
    }

    /// The fence (6.1 step 1): nothing more is written to the harness; its input stays open.
    pub fn fence(&mut self) {
        self.input.close();
    }

    /// Reaps the harness, under the lock every signal to it takes, **only once its exit was
    /// seen**: its pid is nobody's after that, and nothing is sent to it. One whose wait
    /// failed (lost) is not known to have exited: it is waited for by a thread of its own,
    /// never on the caller's, and nothing is sent to it meanwhile.
    pub fn reap(mut self) {
        let mut g = self.hold.lock();
        match *g {
            process::ChildState::Exited => {
                let _ = self.child.wait();
                *g = process::ChildState::Reaped;
            }
            process::ChildState::Reaped => {}
            process::ChildState::Running | process::ChildState::Lost => {
                *g = process::ChildState::Lost;
                drop(g);
                wait_apart(self.child);
            }
        }
    }

    /// Closes the harness's input (6.1 step 4), the fence first.
    pub fn close_input(&mut self) {
        self.input.end();
    }

    /// Step 4 with `leave`'s bytes (`Pipe::leave`), none written yet: whether the input is
    /// closed now.
    pub fn leave(&mut self, bytes: Vec<u8>) -> bool {
        self.input.leave(bytes)
    }

    /// `leave` written on (`Pipe::go_on_leaving`): whether the input is closed now.
    pub fn go_on_leaving(&mut self) -> bool {
        self.input.go_on_leaving()
    }

    pub fn leaving(&self) -> bool {
        self.input.leaving()
    }
}

fn save(dir: &Path, value: &HarnessFile) -> std::io::Result<()> {
    let tmp = dir.join(format!("{HARNESS_FILE}.tmp"));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(value)?)?;
    f.sync_all()?;
    std::fs::rename(&tmp, dir.join(HARNESS_FILE))?;
    std::fs::File::open(dir)?.sync_all()
}

/// The harness's environment (5.1), built once by the host: `WORKRIVER_TOKEN` (the agent's
/// token), `WORKRIVER_AGENT` (the marker), `WORKRIVER_HOME`, `WORKRIVER_PORT`, and the final
/// `PATH`, this executable's directory before the launch's (2.1).
pub fn environment(launch: &Launch, agent_token: &str) -> Environment {
    let own = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let path = match own {
        Some(d) => format!("{}:{}", d.display(), launch.path),
        None => launch.path.clone(),
    };
    Environment::new(vec![
        (TOKEN.into(), agent_token.into()),
        (MARKER.into(), launch.marker.clone()),
        (HOME.into(), launch.home.display().to_string()),
        (PORT.into(), launch.port.to_string()),
        ("PATH".into(), path),
    ])
}

/// A start that failed: why, what its end ended of the harness's group, the harness's hold
/// when one was started (its state says whether it is known gone), and its end's deadline;
/// none of the two when nothing was started.
#[derive(Debug)]
pub struct Failed {
    pub reason: String,
    pub group: CloseOutcome,
    pub leader: Option<process::ChildHold>,
    pub by: Option<std::time::Instant>,
}

impl Failed {
    /// A start that failed before any harness was started.
    fn before_spawn(reason: String) -> Box<Failed> {
        Box::new(Failed { reason, group: CloseOutcome::default(), leader: None, by: None })
    }
}

/// Starts the harness. `harness.json` says "a harness of this generation is being started"
/// before, and names the process right after (2.4). `fail`: the fail point (host::FAIL);
/// `start:output`, `start:errors` or `start:exit` makes that helper's start fail, once a file
/// `member` is in `dir` (the test's harness writes it when it has started a process of its
/// group), so the failure comes with the harness's group already more than its leader.
pub fn start(dir: &Path, launch: &Launch, command: &Command, environment: &Environment, ev: UnboundedSender<Ev>, fail: Option<&str>) -> Result<Harness, Box<Failed>> {
    save(dir, &HarnessFile { generation: launch.generation, ..HarnessFile::default() }).map_err(|e| Failed::before_spawn(format!("cannot write {HARNESS_FILE}: {e}")))?;
    let mut cmd = std::process::Command::new(&command.program);
    cmd.args(&command.args)
        .current_dir(&launch.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .envs(environment.vars().iter().map(|(n, v)| (n, v)))
        .env_remove(USER)
        .env_remove(SIDECAR_TOKEN)
        .env_remove(AGENT_TOKEN);
    for v in &command.remove {
        cmd.env_remove(v);
    }
    let mut streams = process::StandardStreams::new().map_err(|e| Failed::before_spawn(format!("cannot list the descriptors a harness must not inherit: {e}")))?;
    // SAFETY: setsid, proc_pidinfo and fcntl are system calls; nothing is allocated between
    // fork and exec (the list's room was made above).
    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            streams.apply()
        });
    }
    let mut child = cmd.spawn().map_err(|e| Failed::before_spawn(format!("cannot start {}: {e}", command.program.display())))?;
    let pid = child.id();
    let start = process::start(pid);
    let boot = process::boot().ok();
    let hold = process::ChildHold::new(pid);
    match ready(&mut child, dir, launch, start, boot.clone(), ev, fail, hold.clone()) {
        Ok((input, output)) => Ok(Harness { child, pid, hold, start, boot, input, output }),
        // Until everything the harness needs exists, a failure ends it here, and the start
        // failed: a harness whose pipes nobody reads, or whose exit nobody waits for, is
        // never left behind, nor anything its launch ties (6.1 step 3), each process by a
        // signal of its own (A5).
        Err(reason) => {
            let (group, by) = end_failed(child, hold.clone(), start, launch, dir);
            Err(Box::new(Failed { reason, group, leader: Some(hold), by: Some(by) }))
        }
    }
}

/// What a running harness needs before it counts as started: `harness.json` naming it, its
/// input, and the threads that read its output and errors and wait for its exit.
fn ready(child: &mut Child, dir: &Path, launch: &Launch, start: Option<u64>, boot: Option<String>, ev: UnboundedSender<Ev>, fail: Option<&str>, hold: process::ChildHold) -> Result<(Pipe, Receiver<Input>), String> {
    let pid = child.id();
    // A test's fail point (`files`, sidecar.md 14.1.2 H3): killed while `unrecorded-<generation>`
    // is in `dir`, between the harness's start and the record that names it.
    if fail == Some("files") && dir.join(format!("unrecorded-{}", launch.generation)).exists() {
        // SAFETY: signals this very process.
        unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
    }
    // A start or a boot that could not be read is left out: the daemon reads such a record as
    // an identity it cannot check, never as a process that is gone (2.6).
    save(dir, &HarnessFile { generation: launch.generation, pid: Some(pid), start, pgid: Some(pid), sid: Some(pid), boot }).map_err(|e| format!("cannot write {HARNESS_FILE}: {e}"))?;
    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let stdin = child.stdin.take().expect("piped");
    let (failed, written) = (ev.clone(), ev.clone());
    let input = Pipe::new(
        stdin,
        Box::new(move |e| {
            let _ = failed.send(Ev::InputFailed(e));
        }),
        Box::new(move |entry| {
            let _ = written.send(Ev::Written(entry));
        }),
    )
    .map_err(|e| format!("cannot set up the harness's input: {e}"))?;
    let helper = |name: &str, f: Box<dyn FnOnce() + Send>| {
        if fail == Some(format!("start:{name}").as_str()) {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !dir.join("member").exists() && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            return Err(format!("cannot start the harness's {name} reader: fail point"));
        }
        std::thread::Builder::new().name(name.into()).spawn(f).map(drop).map_err(|e| format!("cannot start the harness's {name} reader: {e}"))
    };
    let (out, output) = mpsc::channel(1);
    let err = out.clone();
    helper(
        "output",
        Box::new(move || {
            lines(stdout, |line| {
                let _ = out.blocking_send(Input::Line(line));
            });
        }),
    )?;
    helper(
        "errors",
        Box::new(move || {
            lines(stderr, |line| {
                let _ = err.blocking_send(Input::Stderr(String::from_utf8_lossy(&line).into_owned()));
            });
        }),
    )?;
    helper(
        "exit",
        Box::new(move || {
            // Held and reaped stay two facts: a wait that may reap takes the lock every
            // signal to the child takes, and says so under it; a wait that failed is no
            // evidence that it is still held, and nothing is sent to it after that either.
            let status = match process::wait_exit(pid, || hold.lock()) {
                Ok(process::Waited::Held(s)) => {
                    let mut g = hold.lock();
                    if *g == process::ChildState::Running {
                        *g = process::ChildState::Exited;
                    }
                    s
                }
                Ok(process::Waited::Reaped(s, mut g)) => {
                    *g = process::ChildState::Reaped;
                    s
                }
                Err(e) => {
                    // No exit was seen: lost, never reaped and never ended (A4).
                    *hold.lock() = process::ChildState::Lost;
                    format!("its exit cannot be read: {e}")
                }
            };
            let _ = ev.send(Ev::LeaderExited(status));
        }),
    )?;
    Ok((input, output))
}

/// Ends what a harness whose start failed left, as every end is (2.4; 6.1): the
/// snapshot of what is tied to it while its leader is held, then TERM and KILL by the ending
/// machine's moments, one process a signal, each moment's rescan with it, until it is gone or
/// the forced end's time is up (never longer). The leader is reaped only once its exit
/// is seen; one still there at the deadline is reported `alive` and reaped by a thread of its
/// own when it exits, nothing more sent to it (lost). The outcome is the set's, with the end's
/// deadline; whether the harness is known gone is its hold's.
fn end_failed(mut child: Child, hold: process::ChildHold, start: Option<u64>, launch: &Launch, dir: &Path) -> (CloseOutcome, std::time::Instant) {
    let pid = child.id();
    // The forced end's clock runs from before the snapshot: the snapshot counts.
    let began = std::time::Instant::now();
    let by = began + super::ending::CLOSE_ALL;
    let table = super::tied::table(launch, dir, by);
    let mut set = super::tied::snapshot(&*table, super::tied::look(launch, super::tied::reader(None, launch, by), Some((hold.clone(), start)), super::tied::Moment::Close { leader_lives: true }, by), Some(began + super::ending::FIRST_LOOK));
    let exited = || {
        let how = process::exited(pid).ok().flatten()?;
        let mut g = hold.lock();
        if *g == process::ChildState::Running {
            *g = process::ChildState::Exited;
        }
        Some(how)
    };
    let wait = |d| {
        std::thread::sleep(d);
        std::time::Instant::now()
    };
    let (out, exit) = super::ending::drive(&*table, &mut set, began, std::time::Duration::ZERO, exited, wait);
    if exit.is_some() {
        let mut g = hold.lock();
        let _ = child.wait();
        *g = process::ChildState::Reaped;
    } else {
        // Still there: nothing more is sent to it, and its wait is its own thread's.
        *hold.lock() = process::ChildState::Lost;
        wait_apart(child);
    }
    (out, by)
}

/// Waits for `child` on a thread of its own: its exit was not seen, so a wait may block.
/// Where no thread can be made, the wait is not done and the child is left to the system
/// when this process ends (said on the error stream).
fn wait_apart(mut child: Child) {
    let pid = child.id();
    let made = std::thread::Builder::new().name("reap".into()).spawn(move || {
        let _ = child.wait();
    });
    if let Err(e) = made {
        eprintln!("the harness {pid} is not waited for: no thread for its wait: {e}");
    }
}

/// Each line of `r`, without its newline. A line longer than [`LINE`] is cut there (4.1):
/// its first [`LINE`] bytes are given as the line, once, and the rest of it up to the next
/// newline is skipped without being kept.
fn lines(r: impl Read, each: impl FnMut(Vec<u8>)) {
    lines_within(r, LINE, each)
}

fn lines_within(r: impl Read, bound: usize, mut each: impl FnMut(Vec<u8>)) {
    let mut r = BufReader::new(r);
    loop {
        let mut line = Vec::new();
        match (&mut r).take(bound as u64 + 1).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.last() != Some(&b'\n') && line.len() > bound {
            line.truncate(bound);
            each(line);
            // Skip the rest of a line that is too long, without keeping it.
            loop {
                let Ok(buf) = r.fill_buf() else { return };
                if buf.is_empty() {
                    return;
                }
                match buf.iter().position(|b| *b == b'\n') {
                    Some(i) => {
                        r.consume(i + 1);
                        break;
                    }
                    None => {
                        let n = buf.len();
                        r.consume(n);
                    }
                }
            }
            continue;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        each(line);
    }
}

#[cfg(test)]
mod tests {
    use super::lines_within;

    fn cut(input: &[u8], bound: usize) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        lines_within(input, bound, |l| out.push(l));
        out
    }

    #[test]
    fn a_line_up_to_the_bound_is_whole_and_a_longer_one_keeps_its_head_once() {
        // Below, at and one over the bound, then a short line: the long one gives its head.
        assert_eq!(cut(b"abc\nok\n", 4), vec![b"abc".to_vec(), b"ok".to_vec()]);
        assert_eq!(cut(b"abcd\nok\n", 4), vec![b"abcd".to_vec(), b"ok".to_vec()]);
        assert_eq!(cut(b"abcde\nok\n", 4), vec![b"abcd".to_vec(), b"ok".to_vec()]);
        assert_eq!(cut(b"abcdefghij\nok\n", 4), vec![b"abcd".to_vec(), b"ok".to_vec()]);
        // At the end of the output, with no newline: the same, and nothing after it.
        assert_eq!(cut(b"ok\nabcde", 4), vec![b"ok".to_vec(), b"abcd".to_vec()]);
        assert_eq!(cut(b"ok\nabcd", 4), vec![b"ok".to_vec(), b"abcd".to_vec()]);
        assert_eq!(cut(b"ok\nabc", 4), vec![b"ok".to_vec(), b"abc".to_vec()]);
    }
}
