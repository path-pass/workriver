// The checked git calls every read goes through, each bound to its place.
use std::io::PipeReader;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Output, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use crate::*;

/// Runs git in `dir`, bound to it as a place ([`bound_git`]); exit codes in `ok` besides 0
/// count as success. Optional locks are off so reading never rewrites the index.
pub(crate) fn run(dir: &Path, args: &[&str], ok: &[i32]) -> Result<Vec<u8>> {
    run_with(dir, args, ok, None)
}

/// **A read happens in its place and nowhere above it**: git is bound to the place itself
/// (`--git-dir`), never left to look for a repository from there. The place is one when it
/// holds its own `.git` (a folder, or a linked work tree's file) or is a bare repository: this
/// shell decides which in the place, and git refuses anything else as no
/// repository. It leaves git with its options in `$G`, for a script that goes on with the
/// place as `$1` (shifted away) and its own words after. **Objects are read as they are**
/// (`--no-replace-objects`): a replacement ref changes nothing of what two ids give.
pub(crate) fn bound_git() -> String {
    format!(r#"export GIT_TERMINAL_PROMPT=0; cd -- "$1" || exit 128; shift; G="{GIT} --git-dir=."; if [ -e .git ]; then G="{GIT} --git-dir=.git --work-tree=."; fi"#)
}

/// The fixed words of every git a read runs: no fsmonitor hook, no lazy fetch of a promisor
/// remote, no signature checked by a program (with `GIT_TERMINAL_PROMPT=0`: nothing asked).
/// What else of the place's config could start a program is not read by these reads: a
/// patch is plumbing's (`diff-tree -p`, no external diff, no textconv, its commit's
/// attributes), nothing reads the work tree.
pub(crate) const GIT: &str = "git --no-lazy-fetch --no-optional-locks --no-replace-objects -c core.fsmonitor=false -c log.showSignature=false";

/// The process that runs git with `args` in `dir`, bound to it as a place ([`bound_git`]).
pub(crate) fn command(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("sh");
    c.env("LC_ALL", "C").args(["-c", &format!("{}; exec $G \"$@\"", bound_git()), "sh"]).arg(dir).args(args);
    c
}

/// The oldest git with every option [`GIT`] names.
pub const REQUIRED: &str = "2.45";

/// Whether git, from what it said, rejects the first fixed option (in the C locale). This and not
/// its number says that it is too old: an option can be brought back to an older one.
fn rejects(err: &str) -> bool {
    err.lines().next().is_some_and(|line| line.eq_ignore_ascii_case("unknown option: --no-lazy-fetch"))
}

/// The version of a git too old to read with, from what it said: no extra call for another.
pub(crate) fn too_old(err: &str) -> Option<String> {
    if !rejects(err) { return None }
    version(&said(&["--version"], Duration::from_secs(5)).ok()??).ok()?
}

/// The git that every read and push of this process runs.
#[derive(Debug, PartialEq, Eq)]
pub struct GitHere {
    pub version: String,
    /// It has what a read needs ([`REQUIRED`]).
    pub reads: bool,
}

/// It, asked now. None: there is none. A program of that name that only fails is none either:
/// Apple's is there without its developer tools. An error: it is not known, for one after `limit`.
pub fn git_version(limit: Duration) -> std::io::Result<Option<GitHere>> {
    let Some(mut out) = said(&["--no-lazy-fetch", "--version"], limit)? else { return Ok(None) };
    let reads = !rejects(&String::from_utf8_lossy(&out.stderr));
    if !reads {
        let Some(plain) = said(&["--version"], limit)? else { return Ok(None) };
        out = plain;
    }
    Ok(version(&out)?.map(|version| GitHere { version, reads }))
}

/// What git answers to `args`, in no repository. None: there is no such program.
fn said(args: &[&str], limit: Duration) -> std::io::Result<Option<Output>> {
    use std::io::ErrorKind;
    let mut git = Command::new("git");
    git.args(args);
    isolate(&mut git);
    match run_within(git, b"", limit) {
        Ok(out) => Ok(Some(out.ok_or(ErrorKind::TimedOut)?)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The version git answered with; none when it only failed.
fn version(out: &Output) -> std::io::Result<Option<String>> {
    if out.status.code().is_some_and(|code| code != 0) { return Ok(None) }
    let said = String::from_utf8_lossy(&out.stdout);
    let found = said.strip_prefix("git version ").and_then(|v| v.split_whitespace().next());
    found.map(|v| Some(v.into())).ok_or_else(|| std::io::Error::other("git did not say its version"))
}

/// Keeps `cmd`, a git, from every setting but its repository's own: the account's and the
/// system's configuration, where a hook could be named, and what this process has as `GIT_…`,
/// but for what `cmd` was given on purpose.
pub(crate) fn isolate(cmd: &mut Command) {
    use std::os::unix::ffi::OsStrExt;
    for (name, _) in std::env::vars_os().filter(|(name, _)| name.as_bytes().starts_with(b"GIT_")) {
        if !cmd.get_envs().any(|(set, _)| set == name) {
            cmd.env_remove(name);
        }
    }
    cmd.envs([("LC_ALL", "C"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_CONFIG_GLOBAL", "/dev/null"), ("GIT_CONFIG_NOSYSTEM", "1")]);
}

fn failure(dir: &Path, args: &[&str], err: &str) -> Error {
    if let Some(found) = too_old(err) {
        return Error::GitTooOld { found, required: REQUIRED };
    }
    Error::Git(format!("git {} in {}: {}", args.join(" "), dir.display(), err.trim()))
}

/// The same, with `input` on git's stdin.
pub(crate) fn run_with(dir: &Path, args: &[&str], ok: &[i32], input: Option<Vec<u8>>) -> Result<Vec<u8>> {
    let started = std::time::Instant::now();
    let mut cmd = command(dir, args);
    let out = match input {
        None => cmd.output()?,
        Some(bytes) => {
            let mut child = cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
            let mut stdin = child.stdin.take().expect("piped");
            let writer = std::thread::spawn(move || std::io::Write::write_all(&mut stdin, &bytes));
            let out = child.wait_with_output()?;
            let _ = writer.join();
            out
        }
    };
    let code = out.status.code().unwrap_or(-1);
    // What git was asked, without where (a path names the user's folders) or which files.
    let said: Vec<&str> = args.iter().map(|a| if a.contains('/') { "…" } else { *a }).take(8).collect();
    tracing::debug!(target: "perf", kind = "git", args = %said.join(" "), ms = started.elapsed().as_millis() as u64, code, bytes = out.stdout.len());
    if code != 0 && !ok.contains(&code) {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(failure(dir, args, &err));
    }
    Ok(out.stdout)
}

pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&run(dir, args, &[])?).into_owned())
}

/// Runs git in its place ([`bound_git`]) and reads its output line by line until `hit` says one
/// is what was looked for: then git is ended and the answer is yes. Nothing is held but the
/// line read. To the end without a hit, git's own end decides: no, or its failure.
pub(crate) fn run_until(dir: &Path, args: &[&str], mut hit: impl FnMut(&str) -> bool) -> Result<bool> {
    use std::io::BufRead;
    let mut child = command(dir, args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
    let stderr = child.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::BufReader::new(stderr), &mut text);
        text
    });
    let mut lines = std::io::BufReader::new(child.stdout.take().expect("piped"));
    let mut line = String::new();
    while lines.read_line(&mut line)? > 0 {
        if hit(line.trim_end_matches('\n')) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(true);
        }
        line.clear();
    }
    let status = child.wait()?;
    let err = errors.join().unwrap_or_default();
    if !status.success() {
        return Err(failure(dir, args, &err));
    }
    Ok(false)
}

/// The most a bounded run holds of each of git's two outputs.
const MOST: u64 = 64 << 20;
/// How long a process told to end has for it: git takes its lock files away in that time.
const GRACE: Duration = Duration::from_secs(2);

/// Runs `cmd` with `input` on its stdin, for `limit` at most: past it the answer is None. An
/// answer is whole: more than [`MOST`] of one, or a pipe that cannot be read, is an error. **On
/// every way out but an answer, all it started is ended** (it has a process group of its own),
/// what left the group by itself excepted.
pub(crate) fn run_within(cmd: Command, input: &[u8], limit: Duration) -> std::io::Result<Option<Output>> {
    run_capped(cmd, input, limit, MOST)
}

pub(crate) fn run_capped(cmd: Command, input: &[u8], limit: Duration, most: u64) -> std::io::Result<Option<Output>> {
    run_through(cmd, input, None, limit, most, |out| Box::new(out))
}

/// Ends the whole group once stdin closes: asked, and two seconds later made to.
const TIED: &str = r#"exec 3<&0
(read -r end <&3; trap '' TERM; kill -TERM 0; sleep 2; kill -KILL 0) 2>/dev/null & tie=$!
"$@" </dev/null 3<&-; code=$?
kill $tie 2>/dev/null; exit $code"#;

pub(crate) fn tied(git: &Command) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", TIED, "sh"]).arg(git.get_program()).args(git.get_args());
    cmd
}

/// [`run_within`] of a [`tied`] command: it ends with the writing end of `tie`, too.
pub(crate) fn run_tied(cmd: Command, tie: PipeReader, limit: Duration) -> std::io::Result<Option<Output>> {
    run_through(cmd, b"", Some(tie), limit, MOST, |out| Box::new(out))
}

type Pipe = Box<dyn std::io::Read + Send>;

/// [`run_capped`], reading stdout through `pipe`: where a test makes it fail.
pub(crate) fn run_through(mut cmd: Command, input: &[u8], tie: Option<PipeReader>, limit: Duration, most: u64, pipe: fn(ChildStdout) -> Pipe) -> std::io::Result<Option<Output>> {
    use std::io::{Error, Read, Write};
    use std::os::unix::process::CommandExt;
    let end = Instant::now() + limit;
    let child = cmd.process_group(0).stdin(tie.map_or_else(Stdio::piped, Stdio::from)).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut group = Group { child, held: true };
    let stdin = group.child.stdin.take();
    let pipes: [Pipe; 2] = [pipe(group.child.stdout.take().expect("piped")), Box::new(group.child.stderr.take().expect("piped"))];
    if let Some(mut stdin) = stdin {
        let input = input.to_vec();
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let (told, read) = std::sync::mpsc::channel();
    for (k, pipe) in pipes.into_iter().enumerate() {
        let told = told.clone();
        std::thread::spawn(move || {
            let mut bytes = vec![];
            // One byte more than is held: only the end itself says that all of it was read.
            let got = pipe.take(most + 1).read_to_end(&mut bytes).and_then(|n| match n as u64 > most {
                true => Err(Error::other("it printed more than is read")),
                false => Ok(bytes),
            });
            let _ = told.send((k, got));
        });
    }
    let mut said = [vec![], vec![]];
    let mut open = 2;
    while open > 0 {
        match read.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok((k, Ok(bytes))) => said[k] = bytes,
            Ok((_, Err(e))) => {
                group.end(&read, usize::MAX);
                return Err(e);
            }
            // Its time is over, or it has ended and what it left still holds a pipe.
            Err(_) => {
                group.end(&read, open);
                return Ok(None);
            }
        }
        open -= 1;
    }
    if !group.exits_by(end)? {
        group.end(&read, 0);
        return Ok(None);
    }
    let [stdout, stderr] = said;
    Ok(Some(Output { status: group.reap()?, stdout, stderr }))
}

/// A child and the group it leads. **While it is not waited for, its id, the group's, is no
/// other's**: so it is looked at without being reaped (`WNOWAIT`, as the sidecar holds its own:
/// `workriver-sidecar`, `process::exited`), every signal comes before the one wait, and none
/// after it.
struct Group {
    child: Child,
    held: bool,
}

impl Group {
    /// Whether the child has exited, looked at until `due`.
    fn exits_by(&mut self, due: Instant) -> std::io::Result<bool> {
        loop {
            // SAFETY: waitid writes a siginfo_t to an initialized, valid pointer.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            let got = unsafe { libc::waitid(libc::P_PID, self.child.id() as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT | libc::WNOHANG) };
            if got == -1 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                // Someone else waited for it: its id may be another's now.
                self.held = false;
                return Err(e);
            }
            // SAFETY: si_pid is valid for a child's report, and zero when there is none. macOS
            // reports a stop to this wait too, which is no exit.
            if unsafe { info.si_pid() } != 0 && matches!(info.si_code, libc::CLD_EXITED | libc::CLD_KILLED | libc::CLD_DUMPED) {
                return Ok(true);
            }
            if Instant::now() >= due {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn signal(&self, signal: libc::c_int) {
        if self.held {
            // SAFETY: the child is not waited for, so the group's id is still its own.
            unsafe { libc::kill(-(self.child.id() as libc::pid_t), signal) };
        }
    }

    fn reap(&mut self) -> std::io::Result<std::process::ExitStatus> {
        self.held = false;
        self.child.wait()
    }

    /// Asks the group to end, gives it [`GRACE`], and ends what is left. It is over sooner when
    /// the child has exited and the `open` pipes were closed, which nothing of it then holds.
    fn end(&mut self, read: &Receiver<(usize, std::io::Result<Vec<u8>>)>, open: usize) {
        self.signal(libc::SIGTERM);
        let due = Instant::now() + GRACE;
        for _ in 0..open {
            if read.recv_timeout(due.saturating_duration_since(Instant::now())).is_err() {
                // No one is left to tell, or the time is over: a pipe not read to its end says
                // nothing of who still has it.
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                break;
            }
        }
        let _ = self.exits_by(due);
        // What is left goes as the group is dropped.
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        if self.held {
            self.signal(libc::SIGKILL);
            let _ = self.reap();
        }
    }
}
