// Where git runs (here, or over ssh) and the checked git calls every read goes through.
use std::path::Path;
use std::process::Command;

use crate::*;

/// Where git runs: on this machine, or on another one over ssh (the same commands).
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Runner {
    #[default]
    Local,
    Ssh {
        /// `ssh`, or a stand-in in tests.
        program: String,
        /// Options before the target.
        options: Vec<String>,
        /// Anything ssh takes as a destination: a Host of the user's config, `user@host`.
        target: String,
    },
}

/// One argument as a POSIX shell word: ssh hands the remote shell one string.
pub(crate) fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl Runner {
    /// The process that runs `words` (a program and its arguments) there.
    pub fn command(&self, words: &[&str]) -> Command {
        match self {
            Runner::Local => {
                let mut c = Command::new(words[0]);
                c.args(&words[1..]);
                c
            }
            Runner::Ssh { program, options, target } => {
                let mut c = Command::new(program);
                c.args(options).arg("--").arg(target).arg(words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "));
                c.stdin(std::process::Stdio::null());
                c
            }
        }
    }
}

/// Runs git in `dir`, bound to it as a place ([`bound_git`]); exit codes in `ok` besides 0
/// count as success. Optional locks are off so reading never rewrites the index.
pub(crate) fn run(at: &Runner, dir: &Path, args: &[&str], ok: &[i32]) -> Result<Vec<u8>> {
    run_with(at, dir, args, ok, None)
}

/// **A read happens in its place and nowhere above it**: git is bound to the place itself
/// (`--git-dir`), never left to look for a repository from there. The place is one when it
/// holds its own `.git` (a folder, or a linked work tree's file) or is a bare repository: this
/// shell decides which in the place, here as over ssh, and git refuses anything else as no
/// repository. It leaves git with its options in `$G`, for a script that goes on with the
/// place as `$1` (shifted away) and its own words after. **Objects are read as they are**
/// (`--no-replace-objects`): a replacement ref changes nothing of what two ids give.
pub(crate) fn bound_git() -> String {
    format!(r#"export GIT_TERMINAL_PROMPT=0; cd -- "$1" || exit 128; shift; G="{GIT} --git-dir=."; if [ -e .git ]; then G="{GIT} --git-dir=.git --work-tree=."; fi"#)
}

/// The fixed words of every git a read runs: no fsmonitor hook, no lazy fetch of a promisor
/// remote, no signature checked by a program (with `GIT_TERMINAL_PROMPT=0`: nothing asked).
/// What else of the place's config could start a program is not read by these reads: a
/// patch is plumbing's (`diff-tree -p`, no external diff, no textconv), nothing reads the
/// work tree.
const GIT: &str = "git --no-optional-locks --no-replace-objects --no-lazy-fetch -c core.fsmonitor=false -c log.showSignature=false";

/// The words that run git with `args` in `dir`, bound to it as a place ([`bound_git`]).
fn words<'a>(dir: &'a str, args: &[&'a str], script: &'a str) -> Vec<&'a str> {
    ["sh", "-c", script, "sh", dir].into_iter().chain(args.iter().copied()).collect()
}

/// The same, with `input` on git's stdin.
pub(crate) fn run_with(at: &Runner, dir: &Path, args: &[&str], ok: &[i32], input: Option<Vec<u8>>) -> Result<Vec<u8>> {
    let dir_s = dir.to_string_lossy();
    let script = format!("{}; exec $G \"$@\"", bound_git());
    let started = std::time::Instant::now();
    let mut cmd = at.command(&words(&dir_s, args, &script));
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
    tracing::debug!(target: "perf", kind = "git", via = if matches!(at, Runner::Local) { "local" } else { "ssh" }, args = %said.join(" "), ms = started.elapsed().as_millis() as u64, code, bytes = out.stdout.len());
    if code != 0 && !ok.contains(&code) {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Git(format!("git {} in {}: {}", args.join(" "), dir.display(), err.trim())));
    }
    Ok(out.stdout)
}

pub(crate) fn git(at: &Runner, dir: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&run(at, dir, args, &[])?).into_owned())
}

/// Runs git in its place ([`bound_git`]) and reads its output line by line until `hit` says one
/// is what was looked for: then git is ended and the answer is yes. Nothing is held but the
/// line read. To the end without a hit, git's own end decides: no, or its failure.
pub(crate) fn run_until(at: &Runner, dir: &Path, args: &[&str], mut hit: impl FnMut(&str) -> bool) -> Result<bool> {
    use std::io::BufRead;
    let dir_s = dir.to_string_lossy();
    let script = format!("{}; exec $G \"$@\"", bound_git());
    let mut child = at.command(&words(&dir_s, args, &script)).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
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
        return Err(Error::Git(format!("git {} in {}: {}", args.join(" "), dir.display(), err.trim())));
    }
    Ok(false)
}
