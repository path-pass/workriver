// The checked git calls every read goes through, each bound to its place.
use std::path::Path;
use std::process::Command;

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
const GIT: &str = "git --no-lazy-fetch --no-optional-locks --no-replace-objects -c core.fsmonitor=false -c log.showSignature=false";

/// The process that runs git with `args` in `dir`, bound to it as a place ([`bound_git`]).
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("sh");
    c.env("LC_ALL", "C").args(["-c", &format!("{}; exec $G \"$@\"", bound_git()), "sh"]).arg(dir).args(args);
    c
}

/// Ask the version only when git rejects the first fixed option (in the C locale).
/// This also lets a git with the option backported read without an extra call.
fn failure(dir: &Path, args: &[&str], err: &str) -> Error {
    if err.lines().next().is_some_and(|line| line.eq_ignore_ascii_case("unknown option: --no-lazy-fetch"))
        && let Ok(out) = Command::new("git").env("LC_ALL", "C").arg("--version").output()
        && out.status.success()
        && let Ok(version) = std::str::from_utf8(&out.stdout)
        && let Some(found) = version.strip_prefix("git version ").and_then(|s| s.split_whitespace().next())
    {
        return Error::GitTooOld { found: found.into(), required: "2.45" };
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
