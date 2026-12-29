use std::path::Path;
use std::process::Command;

use crate::*;

fn sh(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "agent-a")
        .env("GIT_AUTHOR_EMAIL", "a@example.invalid")
        .env("GIT_COMMITTER_NAME", "agent-a")
        .env("GIT_COMMITTER_EMAIL", "a@example.invalid")
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn write(dir: &Path, path: &str, text: &str) {
    let p = dir.join(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// Runs the test `name` once more, alone, in a child of this test binary whose PATH starts with
/// `<dir>/bin`, and there `body` with that `dir` (it puts its own `git` there: [`own_git`]). So
/// a read's git goes through the test's, and nothing of this process changes (its PATH is
/// shared by the tests running beside it, and a script one writes while another forks can be
/// held open in the fork and refused to run).
fn in_child_with_own_git(name: &str, body: impl FnOnce(&Path)) {
    const DIR: &str = "SCAN_TEST_OWN_GIT";
    if let Ok(dir) = std::env::var(DIR) {
        own_git(Path::new(&dir));
        return body(Path::new(&dir));
    }
    let tmp = tempfile::tempdir().unwrap();
    let path = format!("{}:{}", tmp.path().join("bin").display(), std::env::var("PATH").unwrap());
    let out = Command::new(std::env::current_exe().unwrap()).args(["--exact", &format!("tests::{name}"), "--test-threads=1", "--nocapture"]).env(DIR, tmp.path()).env("PATH", path).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("test result: ok. 1 passed"), "{said}");
}

/// The test's own `git`, first on the PATH of [`in_child_with_own_git`]: while `<dir>/on`
/// exists, each call counts itself in `<dir>/n`, points `<dir>/include` at `quiet.cfg` on an odd
/// count and at `armed.cfg` on an even one, and logs `<quiet|armed> prompt=<GIT_TERMINAL_PROMPT>
/// <its words>` in `<dir>/calls`; then it runs the real git.
fn own_git(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let d = dir.display();
    write(dir, "bin/git", &format!("#!/bin/sh\nd='{d}'\nif [ -e \"$d/on\" ]; then\n  n=$(($(cat \"$d/n\") + 1)); echo $n > \"$d/n\"\n  s=quiet; [ $((n % 2)) = 0 ] && s=armed\n  ln -sfn \"$d/$s.cfg\" \"$d/include\"\n  printf '%s prompt=%s %s\\n' \"$s\" \"$GIT_TERMINAL_PROMPT\" \"$*\" >> \"$d/calls\"\nfi\nPATH=${{PATH#*:}} exec git \"$@\"\n"));
    std::fs::set_permissions(dir.join("bin/git"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// What `read` gave and the calls of git it made through [`own_git`], the count started at `n`
/// (0: the first call sees `quiet.cfg`; 1: `armed.cfg`).
fn calls_of<T>(dir: &Path, n: u8, read: impl FnOnce() -> T) -> (T, Vec<String>) {
    std::fs::write(dir.join("n"), n.to_string()).unwrap();
    std::fs::write(dir.join("on"), "").unwrap();
    let got = read();
    std::fs::remove_file(dir.join("on")).unwrap();
    let calls = lines(&dir.join("calls"));
    let _ = std::fs::remove_file(dir.join("calls"));
    (got, calls)
}

/// The code view's plain first page (`views/diff.rs`, `line`) is nine gits: the branch
/// resolved, where it meets its base (its upstream looked for, both resolved, their merge
/// base), what changed, the sizes and the patch, the newest commits. Each has the fixed
/// words and never asks; a patch is plumbing's, with no external diff and no textconv, and
/// its attributes are its commit's. Counted by the test's own git ([`own_git`]).
#[test]
fn a_code_views_first_page_is_nine_gits_with_the_fixed_words() {
    in_child_with_own_git("a_code_views_first_page_is_nine_gits_with_the_fixed_words", |root| {
        let repo = root.join("repo");
        std::fs::create_dir(&repo).unwrap();
        sh(&repo, &["init", "-q", "-b", "main"]);
        write(&repo, "a.txt", "one\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "base"]);
        sh(&repo, &["switch", "-q", "-c", "f"]);
        write(&repo, "a.txt", "one\ntwo\n");
        sh(&repo, &["commit", "-q", "-am", "two"]);

        let ((page, commits, to), calls) = calls_of(root, 0, || {
            let to = resolve(&repo, "f").unwrap();
            let from = merge_base(&repo, "main", &to).unwrap().unwrap();
            let entries = changed(&repo, &from, &to).unwrap();
            let page = patches(&repo, Diffed::Range { from: &from, to: &to }, &entries, 0, 50, 4 << 20).unwrap();
            (page, newest(&repo, &from, &to, 11).unwrap(), to)
        });
        assert_eq!((page.len(), page[0].add, commits.len()), (1, 1, 1));
        assert_eq!(calls.len(), 9, "{calls:#?}");
        for call in calls {
            let words: Vec<_> = call.split_whitespace().collect();
            assert!(words.contains(&"prompt=0") && words.contains(&"--no-lazy-fetch") && words.contains(&"--no-optional-locks") && words.contains(&"--no-replace-objects"), "{call}");
            for setting in ["core.fsmonitor=false", "log.showsignature=false"] {
                assert!(words.windows(2).any(|w| w[0] == "-c" && w[1].eq_ignore_ascii_case(setting)), "{call}");
            }
            assert!(!words.contains(&"config") && !words.contains(&"log") && !words.contains(&"show"), "plumbing only: {call}");
            if words.contains(&"-p") {
                assert!(words.contains(&"diff-tree") && words.contains(&"--no-ext-diff") && words.contains(&"--no-textconv") && words.contains(&format!("--attr-source={to}").as_str()), "{call}");
            }
        }
    });
}

/// A program the repository's own config names: a script that marks its name in `marks` each
/// time it runs and ends at once (a filter passes its input on, a textconv its file).
fn trap(bin: &Path, marks: &Path, name: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let then = match name {
        "clean" | "smudge" => "exec cat",
        "textconv" | "subtextconv" => "exec cat \"$1\"",
        "gpg" => "cat >/dev/null; exit 1",
        "extdiff" | "drvdiff" | "subext" => "exit 0",
        _ => "exit 1",
    };
    let path = bin.join(name);
    std::fs::write(&path, format!("#!/bin/sh\necho \"$*\" >> '{}'\n{then}\n", marks.join(name).display())).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

/// git's output for `args` with `input` on its stdin, trimmed.
fn git_out(dir: &Path, args: &[&str], input: &str) -> String {
    use std::io::Write;
    let mut c = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_AUTHOR_NAME", "agent-a").env("GIT_AUTHOR_EMAIL", "a@example.invalid").env("GIT_COMMITTER_NAME", "agent-a").env("GIT_COMMITTER_EMAIL", "a@example.invalid").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = c.wait_with_output().unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// The marks made so far, each with what its program was given, sorted by name.
fn marks_in(marks: &Path) -> Vec<String> {
    let mut made: Vec<String> = std::fs::read_dir(marks).unwrap().map(|e| e.unwrap().path()).map(|p| format!("{}: {}", p.file_name().unwrap().to_string_lossy(), std::fs::read_to_string(&p).unwrap().trim().replace('\n', " | "))).collect();
    made.sort();
    made
}

/// The security audit's finding: a repository's own config (which an agent can write) names
/// programs that git starts while reading: an fsmonitor hook, a promisor remote's upload-pack
/// (a lazy fetch of a missing blob), a signature check, filters (clean, here from an include
/// whose content changes from one git to the next; smudge; process), diff drivers (a driver's
/// command, diff.external, textconv) and, with diff.submodule=diff, a submodule's own
/// diff.external and textconv on a commit that moves its pointer. A real repository armed with
/// all of them, each first shown live with git as anyone runs it; then every read
/// workriver-scan offers, with the submodule's external diff set and unset: none of them starts
/// a program. The include changes at each git a read starts ([`own_git`]), and each read runs
/// twice, the second time the other way round, so every one of its gits once sees it armed.
#[test]
fn a_repositorys_config_starts_no_program() {
    in_child_with_own_git("a_repositorys_config_starts_no_program", |root| {
        let (bin, marks, sub, repo) = (root.join("bin"), root.join("marks"), root.join("sub"), root.join("repo"));
        for d in [&marks, &sub, &repo] {
            std::fs::create_dir(d).unwrap();
        }
        let repo = repo.as_path();
        sh(&sub, &["init", "-q", "-b", "main"]);
        write(&sub, ".gitattributes", "*.txt diff=sd\n");
        write(&sub, "s.txt", "one\n");
        sh(&sub, &["add", "."]);
        sh(&sub, &["commit", "-q", "-m", "sub"]);
        sh(repo, &["init", "-q", "-b", "main"]);
        write(repo, ".gitattributes", "*.txt filter=mark diff=mark\n*.dat filter=pr'o$c*\n");
        write(repo, "a.txt", "one\n");
        write(repo, "b.dat", "one\n");
        write(repo, "plain.md", "one\n");
        sh(repo, &["add", "."]);
        sh(repo, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub.to_string_lossy(), "sub"]);
        sh(repo, &["commit", "-q", "-m", "base"]);
        let base = rev(repo, "HEAD");
        // The change: each kind of file, and the submodule's pointer moved.
        write(repo, "sub/s.txt", "two\n");
        sh(&repo.join("sub"), &["commit", "-q", "-am", "moved"]);
        for f in ["a.txt", "b.dat", "plain.md"] {
            write(repo, f, "one\ntwo\n");
        }
        sh(repo, &["commit", "-q", "-am", "two\n\nTask: u1#1"]);
        let main = rev(repo, "HEAD");
        // A signed commit (any signature: only checking it takes a program).
        let top = rev(repo, "HEAD^{tree}");
        let who = "agent-a <a@example.invalid> 1700000000 +0000";
        let signed = git_out(repo, &["hash-object", "-t", "commit", "-w", "--stdin"], &format!("tree {top}\nparent {main}\nauthor {who}\ncommitter {who}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n iQ==\n -----END PGP SIGNATURE-----\n\nsigned\n"));
        sh(repo, &["update-ref", "refs/heads/signed", &signed]);
        // A commit whose blob is not here, as in a partial clone.
        let gone = "ab".repeat(20);
        let missing = git_out(repo, &["mktree", "--missing"], &format!("100644 blob {gone}\tgone.txt\n"));
        let lazy = git_out(repo, &["commit-tree", &missing, "-p", &main, "-m", "lazy"], "");
        sh(repo, &["update-ref", "refs/heads/lazy", &lazy]);
        // Work in the tree, of the same size as before: only a filter can tell it changed.
        write(repo, "a.txt", "one\ntwX\n");
        write(repo, "b.dat", "one\ntwX\n");

        let trap = |name: &str| trap(&bin, &marks, name);
        // The include: what it says changes from one git to the next (the test's git points it).
        let include = root.join("include");
        write(root, "quiet.cfg", "[core]\n\tquotePath = true\n");
        write(root, "armed.cfg", &format!("[filter \"mark\"]\n\tclean = {}\n", trap("clean")));
        std::os::unix::fs::symlink(root.join("armed.cfg"), &include).unwrap();
        let origin = sub.to_string_lossy();
        for (k, v) in [
            ("include.path", include.to_string_lossy().into_owned()),
            ("core.fsmonitor", trap("fsmonitor")),
            ("core.repositoryformatversion", "1".into()),
            ("extensions.partialClone", "origin".into()),
            ("remote.origin.url", origin.to_string()),
            ("remote.origin.promisor", "true".into()),
            ("remote.origin.uploadpack", trap("uploadpack")),
            ("log.showSignature", "true".into()),
            ("gpg.program", trap("gpg")),
            ("filter.mark.smudge", trap("smudge")),
            // A name the shell must take as it is.
            ("filter.pr'o$c*.process", trap("proc")),
            ("diff.mark.command", trap("drvdiff")),
            ("diff.mark.textconv", trap("textconv")),
            ("diff.external", trap("extdiff")),
            ("diff.submodule", "diff".into()),
        ] {
            sh(repo, &["config", k, &v]);
        }
        let in_sub = |args: &[&str]| sh(&repo.join("sub"), args);
        in_sub(&["config", "diff.sd.textconv", &trap("subtextconv")]);
        in_sub(&["config", "diff.external", &trap("subext")]);

        // Each is live: git as anyone runs it starts it (one at a time: a process filter that
        // fails ends the git it runs in).
        let plain = |args: &[&str]| {
            Command::new("git").arg("-C").arg(repo).args(args).stdin(std::process::Stdio::null()).output().unwrap();
        };
        plain(&["--no-optional-locks", "status", "--", "a.txt"]);
        plain(&["--no-optional-locks", "diff", "HEAD", "--raw", "--", "a.txt"]);
        plain(&["--no-optional-locks", "diff", "HEAD", "--raw", "--", "b.dat"]);
        plain(&["cat-file", "-p", &gone]);
        plain(&["log", "-1", "signed"]);
        plain(&["log", "-p", "-1", &main, "--", "a.txt"]);
        plain(&["diff", &base, &main, "--", "a.txt"]);
        plain(&["diff", &base, &main, "--", "plain.md"]);
        plain(&["show", &main, "--", "sub"]);
        in_sub(&["config", "--unset", "diff.external"]);
        plain(&["show", &main, "--", "sub"]);
        let names: Vec<String> = marks_in(&marks).into_iter().map(|m| m.split(':').next().unwrap().to_string()).collect();
        assert_eq!(names, ["clean", "drvdiff", "extdiff", "fsmonitor", "gpg", "proc", "smudge", "subext", "subtextconv", "textconv", "uploadpack"]);
        for e in std::fs::read_dir(&marks).unwrap() {
            std::fs::remove_file(e.unwrap().path()).unwrap();
        }

        let (range, one, to_lazy) = (Diffed::Range { from: &base, to: &main }, Diffed::Commit(&main), Diffed::Range { from: &main, to: &lazy });
        let reads: [(&str, &dyn Fn() -> Result<()>); 8] = [
            ("resolve", &|| resolve(repo, "signed").map(drop)),
            ("merge_base", &|| merge_base(repo, "main", "signed").map(drop)),
            ("newest", &|| newest(repo, &base, &signed, 10).map(drop)),
            ("what_each_changed", &|| newest(repo, &base, &signed, 10).and_then(|l| what_each_changed(repo, &l)).map(drop)),
            ("in_range", &|| in_range(repo, &base, &signed, &main).map(drop)),
            ("changed, patches, whole", &|| changed(repo, &base, &main).and_then(|l| (0..l.len()).try_for_each(|k| whole(repo, range, &l, k).map(drop)).and(patches(repo, range, &l, 0, 50, 4 << 20))).map(drop)),
            ("changed_in, patches, whole", &|| changed_in(repo, &main).and_then(|l| (0..l.len()).try_for_each(|k| whole(repo, one, &l, k).map(drop)).and(patches(repo, one, &l, 0, 50, 4 << 20))).map(drop)),
            // The missing blob: listed, and git fails to read it rather than fetch it.
            ("a missing blob", &|| {
                let listed = changed(repo, &main, &lazy)?;
                assert!(listed.iter().any(|r| r.path == "gone.txt" && r.ids[1] == gone), "{listed:?}");
                let k = listed.iter().position(|r| r.path == "gone.txt").unwrap();
                for e in [patches(repo, to_lazy, &listed, 0, 50, 4 << 20).map(drop).unwrap_err(), whole(repo, to_lazy, &listed, k).map(drop).unwrap_err()] {
                    assert_eq!(e.to_string(), format!("object {gone} is not in the repository"));
                }
                Ok(())
            }),
        ];
        let mut failed = vec![];
        for external in [true, false] {
            if external {
                in_sub(&["config", "diff.external", &trap("subext")]);
            } else {
                in_sub(&["config", "--unset", "diff.external"]);
            }
            for (what, read) in reads {
                let (first, then) = (calls_of(root, 0, read), calls_of(root, 1, read));
                for r in [first.0, then.0] {
                    if let Err(e) = r {
                        failed.push(format!("{what}: {e}"));
                    }
                }
                // The same gits both times; the include quiet, armed, quiet… the first time and
                // armed, quiet, armed… the second.
                assert!(!first.1.is_empty() && first.1.len() == then.1.len(), "{what}: {first:?} {then:?}", first = first.1, then = then.1);
                for (k, (a, b)) in first.1.iter().zip(&then.1).enumerate() {
                    let ((was, call), (was_then, call_then)) = (a.split_once(' ').unwrap(), b.split_once(' ').unwrap());
                    let armed_first = k % 2 == 1;
                    assert_eq!((was, was_then, call), (if armed_first { "armed" } else { "quiet" }, if armed_first { "quiet" } else { "armed" }, call_then), "{what}, git {k}");
                }
            }
        }
        assert_eq!(marks_in(&marks), Vec::<String>::new(), "programs run; reads that failed: {failed:?}");
        assert_eq!(failed, Vec::<String>::new());
    });
}

/// The code view's reads of a repository in a folder with a space and a quote, and a file
/// with a space.
#[test]
fn reads_a_repository_whatever_its_names() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("it's a repo");
    std::fs::create_dir(&repo).unwrap();
    let repo = repo.as_path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    sh(repo, &["switch", "-q", "-c", "f"]);
    write(repo, "b c.txt", "new\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "add \"b c\"\n\nTask: u1#2"]);

    let to = resolve(repo, "f").unwrap();
    let from = merge_base(repo, "main", &to).unwrap().unwrap();
    assert_eq!(from, rev(repo, "main"));
    let c = newest(repo, &from, &to, 10).unwrap();
    assert_eq!((c.len(), c[0].task.as_deref(), c[0].subject.as_str()), (1, Some("u1#2"), "add \"b c\""));
    let listed = changed(repo, &from, &to).unwrap();
    let page = patches(repo, Diffed::Range { from: &from, to: &to }, &listed, 0, 50, 4 << 20).unwrap();
    assert_eq!((page.len(), page[0].path.as_str(), page[0].add), (1, "b c.txt", 1));
    assert!(in_range(repo, &from, &to, &to).unwrap());
}

/// What `git diff --no-renames --name-only` gives, sorted.
fn git_names(repo: &Path, args: &[&str]) -> Vec<String> {
    let out = Command::new("git").arg("-C").arg(repo).args(["diff", "--no-renames", "--name-only"]).args(args).output().unwrap().stdout;
    let mut names: Vec<String> = String::from_utf8(out).unwrap().lines().map(str::to_string).collect();
    names.sort();
    names
}

fn rev(repo: &Path, r: &str) -> String {
    String::from_utf8(Command::new("git").arg("-C").arg(repo).args(["rev-parse", r]).output().unwrap().stdout).unwrap().trim().to_string()
}

/// The branch's change against its base is from where they meet, as `git diff base...tip`:
/// a base that reached the branch through another branch (made from a newer base) is not
/// the branch's change, while that branch's own work is; a merge of the base itself brought
/// the base in, a merge of the other branch did not.
#[test]
fn the_change_is_from_where_the_branch_meets_its_base() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "root.txt", "root\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "root"]);
    sh(repo, &["switch", "-q", "-c", "feature"]);
    write(repo, "feature.txt", "own\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Own\n\nTask: u1#1"]);
    sh(repo, &["switch", "-q", "main"]);
    write(repo, "base-only.txt", "new base file\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Advance base"]);
    sh(repo, &["switch", "-q", "-c", "side"]);
    write(repo, "side.txt", "side work\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Side work"]);
    sh(repo, &["switch", "-q", "feature"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Bring side with a newer base\n\nTask: u1#2", "side"]);
    let base_at = merge_base(repo, "main", "feature").unwrap().unwrap();
    assert_eq!(base_at, rev(repo, "main"), "they meet where side left main");
    let names = |from: &str| {
        let mut n: Vec<String> = changed(repo, from, &rev(repo, "feature")).unwrap().into_iter().map(|f| f.path).collect();
        n.sort();
        n
    };
    assert_eq!(names(&base_at), git_names(repo, &["main...feature"]));
    assert_eq!(names(&base_at), ["feature.txt", "side.txt"]);
    // The base itself merged in.
    sh(repo, &["switch", "-q", "main"]);
    write(repo, "base-two.txt", "two\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Base two"]);
    sh(repo, &["switch", "-q", "feature"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Sync\n\nTask: u1#3", "main"]);
    let base_at = merge_base(repo, "main", "feature").unwrap().unwrap();
    assert_eq!(base_at, rev(repo, "main"), "the base merged in: they meet at it");
    assert_eq!(names(&base_at), git_names(repo, &["main...feature"]));
    // The base's upstream ahead of it and merged into the branch: they meet there.
    sh(repo, &["switch", "-q", "-c", "up", "main"]);
    write(repo, "up.txt", "up\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Upstream"]);
    sh(repo, &["branch", "-q", "--set-upstream-to=up", "main"]);
    sh(repo, &["switch", "-q", "feature"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Upstream in", "up"]);
    assert_eq!(merge_base(repo, "main", "feature").unwrap().unwrap(), rev(repo, "up"));
}

/// A read happens in its place and nowhere above it: a place that is no repository (its .git
/// gone) inside another repository reads nothing of that one.
#[test]
fn nothing_is_read_above_the_place() {
    let tmp = tempfile::tempdir().unwrap();
    let outer = tmp.path().join("outer");
    std::fs::create_dir(&outer).unwrap();
    sh(&outer, &["init", "-q", "-b", "main"]);
    write(&outer, "a.txt", "one\n");
    sh(&outer, &["add", "."]);
    sh(&outer, &["commit", "-q", "-m", "base"]);
    sh(&outer, &["branch", "feat/x"]);
    let inner = outer.join("inner");
    std::fs::create_dir(&inner).unwrap();
    let hash = resolve(&outer, "feat/x").unwrap();
    assert!(resolve(&inner, "feat/x").is_err());
    assert!(changed_in(&inner, &hash).is_err());
    assert!(newest(&inner, &hash, &hash, 1).is_err());
    assert!(in_range(&inner, &hash, &hash, &hash).is_err());
    // A failed read is never an answer.
    let gone = "0123456789012345678901234567890123456789".to_string();
    assert!(changed_in(&outer, &gone).is_err(), "a commit that cannot be read");
    assert!(changed_in(&outer, &hash).is_ok(), "a commit that can");
}

/// A stored ref reaches git only as a verified commit id: a base or a branch spelt as an
/// option is no commit, never an option of the git call that uses it.
#[test]
fn a_stored_ref_is_never_an_option() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    sh(repo, &["switch", "-q", "-c", "f"]);
    write(repo, "a.txt", "two\n");
    sh(repo, &["commit", "-q", "-am", "two"]);
    assert!(merge_base(repo, "--octopus", "f").is_err());
    assert!(merge_base(repo, "main", "--octopus").is_err());
    assert!(resolve(repo, "--all").is_err());
    assert_eq!(merge_base(repo, "main", "f").unwrap(), Some(resolve(repo, "main").unwrap()));
}

/// A commit's own change is against its first parent, a root commit's against nothing; the
/// newest commits of a range, newest first, at most as many as asked.
#[test]
fn a_commits_parent_and_the_newest_of_a_range() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "root"]);
    let root = resolve(repo, "HEAD").unwrap();
    let mut made = vec![];
    for n in 0..5 {
        write(repo, "a.txt", &format!("{n}\n"));
        sh(repo, &["commit", "-q", "-am", &format!("c{n}")]);
        made.push(resolve(repo, "HEAD").unwrap());
    }
    assert_eq!(changed_in(repo, &made[0]).unwrap(), changed(repo, &root, &made[0]).unwrap());
    assert_eq!(changed_in(repo, &root).unwrap().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    let got: Vec<String> = newest(repo, &root, &made[4], 3).unwrap().into_iter().map(|n| n.hash).collect();
    assert_eq!(got, [made[4].clone(), made[3].clone(), made[2].clone()]);
    assert_eq!(newest(repo, &root, &made[4], 10).unwrap().len(), 5);
}

/// Each commit of a list says whether it is a merge, and what it changed: its files and the lines
/// added and removed, a root's and an empty one's too, in the list's order; a binary file and one
/// over the size limit of a text have no lines counted. One git call for the whole list.
#[test]
fn what_each_commit_of_a_list_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "root"]);
    let root = rev(repo, "HEAD");
    sh(repo, &["switch", "-q", "-c", "side"]);
    write(repo, "s\tt \u{e9}.txt", "s\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "side"]);
    sh(repo, &["switch", "-q", "main"]);
    write(repo, "a.txt", "1\n2\n");
    std::fs::write(repo.join("bin"), [0u8, 1]).unwrap();
    write(repo, "big.txt", &"y\n".repeat(300 * 1024));
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "two\n\nTask: i1#2\nCo-Authored-By: b <b@example.invalid>"]);
    sh(repo, &["commit", "-q", "--allow-empty", "-m", "nothing\n\nTask: i1#3\n  and more"]);
    sh(repo, &["merge", "-q", "--no-edit", "side"]);
    let head = rev(repo, "HEAD");
    // The merge, the empty one and the change; the root by itself, which is before them.
    let list = newest(repo, &root, &head, 10).unwrap();
    assert_eq!(list.iter().map(|c| (c.merge, c.task.as_deref())).collect::<Vec<_>>(), [(true, None), (false, Some("i1#3 and more")), (false, Some("i1#2"))]);
    let first = Named { hash: root.clone(), ..list[2].clone() };
    let all: Vec<Named> = list.into_iter().chain([first]).collect();
    let did = what_each_changed(repo, &all).unwrap();
    let said: Vec<Vec<(&str, u32, u32)>> = did.iter().map(|c| c.iter().map(|f| (f.path.as_str(), f.add, f.del)).collect()).collect();
    assert_eq!(said, [vec![("s\tt \u{e9}.txt", 1, 0)], vec![], vec![("a.txt", 2, 1), ("big.txt", 0, 0), ("bin", 0, 0)], vec![("a.txt", 1, 0)]]);
    assert!(what_each_changed(repo, &[]).unwrap().is_empty());
}

/// A stand-in for ssh that runs each command here and watches it: every command, one line
/// each, in `ran`; what each `cat-file --batch` was asked to read, in `read`.
fn lines(p: &Path) -> Vec<String> {
    std::fs::read_to_string(p).unwrap_or_default().lines().map(str::to_string).collect()
}

/// The read is bound to the place itself, whatever its path holds: a place inside a folder
/// whose name has a colon, with no repository of its own, reads nothing of the repository
/// around it; a place with an empty .git is none either. A linked work tree and a bare
/// repository are places.
#[test]
fn a_place_is_read_as_itself_whatever_its_path() {
    let tmp = tempfile::tempdir().unwrap();
    let outer = tmp.path().join("with:colon");
    std::fs::create_dir(&outer).unwrap();
    sh(&outer, &["init", "-q", "-b", "main"]);
    write(&outer, "a.txt", "one\n");
    sh(&outer, &["add", "."]);
    sh(&outer, &["commit", "-q", "-m", "base"]);
    let head = resolve(&outer, "main").unwrap();
    let inner = outer.join("inner");
    std::fs::create_dir(&inner).unwrap();
    let empty = outer.join("empty");
    std::fs::create_dir_all(empty.join(".git")).unwrap();
    sh(&outer, &["worktree", "add", "-q", "-b", "w", tmp.path().join("linked:tree").to_str().unwrap()]);
    let bare = tmp.path().join("bare:repo.git");
    assert!(Command::new("git").args(["clone", "-q", "--bare"]).arg(&outer).arg(&bare).status().unwrap().success());
    assert!(resolve(&inner, "main").is_err());
    assert!(resolve(&empty, "main").is_err());
    assert!(changed_in(&inner, &head).is_err());
    assert!(changed_in(&empty, &head).is_err());
    assert_eq!(resolve(&tmp.path().join("linked:tree"), "w").unwrap(), head);
    assert_eq!(resolve(&bare, "main").unwrap(), head);
}

/// Objects are read as they are: a replacement ref made between two reads changes nothing
/// of what two fixed ids give.
#[test]
fn objects_are_read_as_they_are() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    write(repo, "b.txt", "two\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "b"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    let before = changed(repo, &from, &to).unwrap();
    sh(repo, &["switch", "-q", "--orphan", "other"]);
    write(repo, "0.txt", "zero\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "other"]);
    sh(repo, &["replace", &to, "HEAD"]);
    assert_eq!(changed(repo, &from, &to).unwrap(), before);
    assert_eq!(resolve(repo, &to).unwrap(), to);
}

/// An upstream that does not resolve is no upstream: a tracking branch pruned since, and the
/// branch meets its base on the local one.
#[test]
fn a_pruned_upstream_is_no_upstream() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "shared.rs", "a\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    sh(repo, &["remote", "add", "origin", "https://example.invalid/r.git"]);
    sh(repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    sh(repo, &["branch", "-q", "--set-upstream-to=origin/main", "main"]);
    let fork = resolve(repo, "main").unwrap();
    sh(repo, &["switch", "-q", "-c", "f"]);
    write(repo, "f1.rs", "1\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "One"]);
    let tip = resolve(repo, "f").unwrap();
    sh(repo, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(merge_base(repo, "main", &tip).unwrap(), Some(fork));
}

/// A failed read is never an answer: an object the diff needs that is not there fails the
/// page and the whole file, instead of a file shown as too large or as empty.
#[test]
fn a_missing_object_fails_the_read() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    write(repo, "a.txt", "one\ntwo\n");
    sh(repo, &["commit", "-q", "-am", "two"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    let list = changed(repo, &from, &to).unwrap();
    let id = &list[0].ids[1];
    std::fs::remove_file(repo.join(".git/objects").join(&id[..2]).join(&id[2..])).unwrap();
    assert!(patches(repo, Diffed::Range { from: &from, to: &to }, &list, 0, 50, 4 << 20).is_err());
    assert!(whole(repo, Diffed::Range { from: &from, to: &to }, &list, 0).is_err());
}

/// Whether a commit is of a range is the range's answer however old the commit is, read as
/// a stream: the oldest of a range is, the commit it starts from and one off its first-parent
/// line are not.
#[test]
fn a_commit_is_of_its_range_however_old() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "0\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "root"]);
    let from = resolve(repo, "HEAD").unwrap();
    sh(repo, &["switch", "-q", "-c", "side"]);
    write(repo, "s.txt", "s\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "side"]);
    let side = resolve(repo, "HEAD").unwrap();
    sh(repo, &["switch", "-q", "main"]);
    let mut made = vec![];
    for n in 1..=30 {
        write(repo, "a.txt", &format!("{n}\n"));
        sh(repo, &["commit", "-q", "-am", &format!("c{n}")]);
        made.push(resolve(repo, "HEAD").unwrap());
    }
    sh(repo, &["merge", "-q", "--no-edit", "side"]);
    let to = resolve(repo, "HEAD").unwrap();
    assert!(in_range(repo, &from, &to, &made[0]).unwrap());
    assert!(in_range(repo, &from, &to, &to).unwrap());
    assert!(!in_range(repo, &from, &to, &from).unwrap());
    assert!(!in_range(repo, &from, &to, &side).unwrap(), "not on the first-parent line");
}

/// A root commit's change is read as git reads a root, whatever the hash: in a SHA-256
/// repository too; a merge's against its first parent.
#[test]
fn a_root_commits_change_is_read_as_git_reads_one() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main", "--object-format=sha256"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "root"]);
    let root = resolve(repo, "HEAD").unwrap();
    assert_eq!(root.len(), 64);
    assert_eq!(changed_in(repo, &root).unwrap().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    sh(repo, &["switch", "-q", "-c", "side"]);
    write(repo, "s.txt", "s\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "side"]);
    sh(repo, &["switch", "-q", "main"]);
    write(repo, "m.txt", "m\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "main"]);
    sh(repo, &["merge", "-q", "--no-edit", "side"]);
    let merge = resolve(repo, "HEAD").unwrap();
    assert_eq!(changed_in(repo, &merge).unwrap().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["s.txt"]);
}

/// A stored name is turned into an id once, and only the id is used after: every git call
/// that names the base is a `rev-parse`, and all of them come before any other call.
#[test]
fn a_stored_name_is_used_only_to_find_its_id() {
    in_child_with_own_git("a_stored_name_is_used_only_to_find_its_id", |root| {
        let repo = root.join("r");
        std::fs::create_dir(&repo).unwrap();
        sh(&repo, &["init", "-q", "-b", "trunk"]);
        write(&repo, "shared.rs", "a\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "base"]);
        sh(&repo, &["switch", "-q", "-c", "f"]);
        write(&repo, "f1.rs", "1\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "One"]);
        let tip = resolve(&repo, "f").unwrap();
        sh(&repo, &["switch", "-q", "trunk"]);
        sh(&repo, &["merge", "-q", "--no-ff", "--no-edit", "f"]);
        let (met, calls) = calls_of(root, 0, || merge_base(&repo, "trunk", &tip).unwrap());
        assert_eq!(met, Some(tip.clone()));
        let is_rev_parse = |c: &str| c.split_whitespace().any(|w| w == "rev-parse");
        let first_other = calls.iter().position(|c| !is_rev_parse(c)).unwrap_or(calls.len());
        assert!(calls.iter().any(|c| c.contains("trunk")), "{calls:#?}");
        for (k, c) in calls.iter().enumerate().filter(|(_, c)| c.contains("trunk")) {
            assert!(is_rev_parse(c) && k < first_other, "{c}");
        }
    });
}

// --- git's own patch of a window (`patches`): each kind of change, in a real repository ---

/// A repository whose first commit holds `base` (path, bytes) and whose second makes `change`
/// in it (run in the repository); the second commit's files with git's patch, read by
/// `patches` both as the range and as the commit's own change (which must agree).
fn patched(base: &[(&str, &[u8])], change: impl FnOnce(&Path)) -> Vec<FilePatch> {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    for (path, bytes) in base {
        let p = repo.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
    change(repo);
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "change"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    let range = patches(repo, Diffed::Range { from: &from, to: &to }, &changed(repo, &from, &to).unwrap(), 0, 50, 4 << 20).unwrap();
    let own = patches(repo, Diffed::Commit(&to), &changed_in(repo, &to).unwrap(), 0, 50, 4 << 20).unwrap();
    assert_eq!(range, own, "a commit's own change is the range from its parent");
    range
}

fn one(files: &[FilePatch]) -> (&str, &str, u32, u32, &str) {
    assert_eq!(files.len(), 1, "{files:?}");
    let f = &files[0];
    (f.path.as_str(), f.status.as_str(), f.add, f.del, f.patch.as_deref().expect("a patch"))
}

#[test]
fn a_patch_is_gits_own_with_its_counts() {
    let files = patched(&[("a.txt", b"1\n2\n3\n")], |r| write(r, "a.txt", "1\ntwo\n3\n4\n"));
    let (path, status, add, del, patch) = one(&files);
    assert_eq!((path, status, add, del), ("a.txt", "M", 2, 1));
    assert!(patch.starts_with("diff --git a/a.txt b/a.txt\n"), "{patch}");
    assert!(patch.ends_with("@@ -1,3 +1,4 @@\n 1\n-2\n+two\n 3\n+4\n"), "{patch}");
}

#[test]
fn a_binary_file_says_so_and_counts_nothing() {
    let files = patched(&[("bin.dat", b"a\0b")], |r| std::fs::write(r.join("bin.dat"), b"a\0c").unwrap());
    let (_, status, add, del, patch) = one(&files);
    assert_eq!((status, add, del), ("M", 0, 0));
    assert!(patch.contains("\nBinary files a/bin.dat and b/bin.dat differ\n"), "{patch}");
    assert!(!files[0].omitted);
}

#[test]
fn a_mode_change_alone_has_its_modes_and_no_hunk() {
    let files = patched(&[("run.sh", b"echo\n")], |r| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(r.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    });
    let (_, status, add, del, patch) = one(&files);
    assert_eq!((status, add, del), ("M", 0, 0));
    assert!(patch.contains("\nold mode 100644\nnew mode 100755\n") && !patch.contains("@@"), "{patch}");
}

#[test]
fn a_submodules_pointer_moves_as_its_commit_lines() {
    // A pointer is put in the index alone (`add -A` would take it out again: no checkout).
    let (one_id, two_id) = ("1".repeat(40), "2".repeat(40));
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    sh(repo, &["commit", "-q", "--allow-empty", "-m", "root"]);
    sh(repo, &["update-index", "--add", "--cacheinfo", &format!("160000,{one_id},sub")]);
    sh(repo, &["commit", "-q", "-m", "added"]);
    sh(repo, &["update-index", "--cacheinfo", &format!("160000,{two_id},sub")]);
    sh(repo, &["commit", "-q", "-m", "moved"]);
    let own = |rev: &str| {
        let c = resolve(repo, rev).unwrap();
        patches(repo, Diffed::Commit(&c), &changed_in(repo, &c).unwrap(), 0, 50, 4 << 20).unwrap()
    };
    let added = own("HEAD~1");
    let (_, status, add, del, patch) = one(&added);
    assert_eq!((status, add, del), ("A", 1, 0));
    assert!(patch.contains(&format!("+Subproject commit {one_id}\n")), "{patch}");
    let moved = own("HEAD");
    let (_, status, add, del, patch) = one(&moved);
    assert_eq!((status, add, del), ("M", 1, 1));
    assert!(patch.contains(&format!("-Subproject commit {one_id}\n+Subproject commit {two_id}\n")), "{patch}");
}

/// No renames are found (the entries are listed so too): a file moved is its old path
/// deleted and its new one added, with or without a change.
#[test]
fn a_rename_is_a_delete_and_an_add() {
    let files = patched(&[("old.txt", b"same\n"), ("was.txt", b"a\nb\n")], |r| {
        sh(r, &["mv", "old.txt", "new.txt"]);
        sh(r, &["mv", "was.txt", "now.txt"]);
        write(r, "now.txt", "a\nc\n");
    });
    let shape: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.add, f.del)).collect();
    assert_eq!(shape, [("new.txt", "A", 1, 0), ("now.txt", "A", 2, 0), ("old.txt", "D", 0, 1), ("was.txt", "D", 0, 2)]);
    assert!(files.iter().all(|f| !f.patch.as_deref().unwrap().contains("rename")));
}

#[test]
fn an_empty_file_added_has_no_hunk() {
    let files = patched(&[], |r| write(r, "empty.txt", ""));
    let (_, status, add, del, patch) = one(&files);
    assert_eq!((status, add, del), ("A", 0, 0));
    assert!(patch.contains("\nnew file mode 100644\n") && !patch.contains("@@"), "{patch}");
}

#[test]
fn no_newline_at_end_is_gits_line_and_no_count() {
    let files = patched(&[("n.txt", b"x")], |r| write(r, "n.txt", "y"));
    let (_, _, add, del, patch) = one(&files);
    assert_eq!((add, del), (1, 1));
    assert!(patch.ends_with("@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+y\n\\ No newline at end of file\n"), "{patch}");
}

/// A side over the size limit of a text is not read: the file keeps its path and state, with
/// no patch and no counts, and costs nothing of the page's bytes; the window's other files
/// keep their places in git's order.
#[test]
fn a_file_over_the_size_limit_has_no_patch() {
    let big = vec![b'a'; 512 * 1024 + 1];
    let files = patched(&[], |r| {
        write(r, "a.txt", "a\n");
        std::fs::write(r.join("big.txt"), &big).unwrap();
        write(r, "c.txt", "c\n");
    });
    let shape: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.omitted, f.patch.is_some(), f.add)).collect();
    assert_eq!(shape, [("a.txt", false, true, 1), ("big.txt", true, false, 0), ("c.txt", false, true, 1)]);
}

/// Names are text another wrote: literal pathspecs (a glob, a magic word, a leading dash), a
/// quote, a line break, other scripts, each patch at its own file in git's order; and a page
/// is cut by files and by its texts' bytes, at least one.
#[test]
fn names_are_taken_as_they_are_and_a_window_is_cut() {
    let names = ["*.txt", ":(glob)x", "-dash", "名 \"q\".txt", "line\nbreak", "a-b", "a.b", "a/b"];
    let files = patched(&[], |r| {
        for (k, n) in names.iter().enumerate() {
            write(r, n, &format!("{k}\n"));
        }
    });
    let mut sorted: Vec<&str> = names.to_vec();
    sorted.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), sorted);
    for f in &files {
        let k = names.iter().position(|n| *n == f.path).unwrap();
        assert!(f.patch.as_deref().unwrap().ends_with(&format!("@@ -0,0 +1 @@\n+{k}\n")), "{}: {:?}", f.path, f.patch);
    }
    // The window: as many files as asked, and within the bytes, at least one.
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    sh(repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
    write(repo, "a.txt", "0123456789\n");
    write(repo, "b.txt", "0123456789\n");
    write(repo, "c.txt", "0123456789\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "three"]);
    let to = resolve(repo, "HEAD").unwrap();
    let list = changed_in(repo, &to).unwrap();
    let paths = |most: usize, bytes: u64| patches(repo, Diffed::Commit(&to), &list, 0, most, bytes).unwrap().into_iter().map(|f| f.path).collect::<Vec<_>>();
    assert_eq!(paths(2, 1 << 20), ["a.txt", "b.txt"]);
    assert_eq!(paths(50, 22), ["a.txt", "b.txt"], "11 bytes a text");
    assert_eq!(paths(50, 0), ["a.txt"], "at least one");
    assert_eq!(patches(repo, Diffed::Commit(&to), &list, 2, 50, 1 << 20).unwrap()[0].path, "c.txt");
}

/// One file's patch with every line as context (the code view's "show" and "whole file",
/// page.md 5.2), read both ways a change is read (a range, a commit's own), which must agree.
fn wholed(base: &[(&str, &[u8])], change: impl FnOnce(&Path), path: &str) -> FilePatch {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    for (p, bytes) in base {
        std::fs::write(repo.join(p), bytes).unwrap();
    }
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
    change(repo);
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "change"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    let read = |of: Diffed<'_>, list: Vec<Raw>| whole(repo, of, &list, list.iter().position(|e| e.path == path).unwrap()).unwrap();
    let range = read(Diffed::Range { from: &from, to: &to }, changed(repo, &from, &to).unwrap());
    let own = read(Diffed::Commit(&to), changed_in(repo, &to).unwrap());
    assert_eq!(range, own, "a commit's own change is the range from its parent");
    range
}

fn numbered(n: usize, changed: &[usize]) -> String {
    (1..=n).map(|k| if changed.contains(&k) { format!("line {k} now\n") } else { format!("line {k}\n") }).collect()
}

#[test]
fn a_whole_file_is_one_hunk_of_every_line_with_the_same_counts() {
    let f = wholed(&[("a.txt", numbered(30, &[]).as_bytes())], |r| write(r, "a.txt", &numbered(30, &[2, 28])), "a.txt");
    let patch = f.patch.as_deref().unwrap();
    assert_eq!((f.status.as_str(), f.add, f.del, f.omitted), ("M", 2, 2, false));
    assert_eq!(patch.matches("\n@@ ").count(), 1, "{patch}");
    assert!(patch.contains("\n@@ -1,30 +1,30 @@\n line 1\n-line 2\n+line 2 now\n line 3\n"), "{patch}");
    assert!(patch.ends_with(" line 27\n-line 28\n+line 28 now\n line 29\n line 30\n"), "{patch}");
}

#[test]
fn a_whole_file_of_short_lines_is_whole_too() {
    // More lines than a byte each would be, if the context were counted in lines too few.
    let f = wholed(&[("e.txt", b"\n\n\n\n\n\n\n\n\n\nx\n")], |r| write(r, "e.txt", "\n\n\n\n\n\n\n\n\n\ny\n"), "e.txt");
    assert!(f.patch.as_deref().unwrap().contains("\n@@ -1,11 +1,11 @@\n"), "{f:?}");
}

#[test]
fn an_added_or_deleted_file_whole_is_its_patch() {
    let added = wholed(&[], |r| write(r, "n.txt", "a\nb\n"), "n.txt");
    assert!(added.patch.as_deref().unwrap().ends_with("@@ -0,0 +1,2 @@\n+a\n+b\n"), "{added:?}");
    let gone = wholed(&[("g.txt", b"a\nb\n")], |r| std::fs::remove_file(r.join("g.txt")).unwrap(), "g.txt");
    assert!(gone.patch.as_deref().unwrap().ends_with("@@ -1,2 +0,0 @@\n-a\n-b\n"), "{gone:?}");
}

#[test]
fn a_whole_file_over_the_size_limit_or_binary_is_said_so() {
    let big = vec![b'a'; MAX_TEXT + 1];
    let f = wholed(&[("big.txt", &big[..])], |r| std::fs::write(r.join("big.txt"), [&big[..], b"\n"].concat()).unwrap(), "big.txt");
    assert_eq!((f.omitted, f.patch.is_none(), f.add, f.del), (true, true, 0, 0));
    let b = wholed(&[("bin.dat", b"a\0b")], |r| std::fs::write(r.join("bin.dat"), b"a\0c").unwrap(), "bin.dat");
    assert!(b.patch.as_deref().unwrap().contains("\nBinary files a/bin.dat and b/bin.dat differ\n"), "{b:?}");
}

/// A path git has that is not UTF-8 is shown by its text with the unreadable bytes replaced, and
/// so it cannot be named back to git: listed, never asked, `omitted` on a page and whole; the
/// file beside it is read as ever. (Made in the index only: APFS takes no such name.)
#[test]
fn a_path_that_is_not_utf8_is_listed_and_not_read() {
    use std::os::unix::ffi::OsStrExt;
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "ok.txt", "a\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    write(repo, "ok.txt", "b\n");
    sh(repo, &["add", "-A"]);
    let blob = Command::new("git").current_dir(repo).args(["hash-object", "-w", "ok.txt"]).output().unwrap();
    let blob = String::from_utf8(blob.stdout).unwrap();
    let info = [format!("100644,{},", blob.trim()).as_bytes(), b"same\xff.txt"].concat();
    assert!(Command::new("git").current_dir(repo).args(["update-index", "--add", "--cacheinfo"]).arg(std::ffi::OsStr::from_bytes(&info)).status().unwrap().success());
    sh(repo, &["commit", "-q", "-m", "change"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    for (of, list) in [(Diffed::Range { from: &from, to: &to }, changed(repo, &from, &to).unwrap()), (Diffed::Commit(&to), changed_in(repo, &to).unwrap())] {
        assert_eq!(list.iter().map(|e| (e.path.as_str(), e.exact)).collect::<Vec<_>>(), vec![("ok.txt", true), ("same\u{fffd}.txt", false)]);
        let files = patches(repo, of, &list, 0, 50, 4 << 20).unwrap();
        assert_eq!(files.iter().map(|f| (f.path.as_str(), f.omitted, f.patch.is_some())).collect::<Vec<_>>(), vec![("ok.txt", false, true), ("same\u{fffd}.txt", true, false)]);
        let whole = whole(repo, of, &list, 1).unwrap();
        assert_eq!((whole.omitted, whole.patch), (true, None));
    }
}

/// A pathspec names a folder's files too: a file deleted and a folder of its name added (or
/// the reverse) would give git's patch of every file under it, those the size bound left out
/// included. Each other entry under an asked path is excluded by name, so git writes exactly the
/// files asked, on a page, at a window's end between the file and its folder, and whole; one
/// whose name cannot be given to git (not UTF-8) cannot be left out so, and the path above it is
/// not asked.
#[test]
fn a_file_and_a_folder_of_one_name_give_only_what_is_asked() {
    use std::os::unix::ffi::OsStrExt;
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a", "file a\n");
    write(repo, "a.txt", "one\n");
    write(repo, "b/x", "in b\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::fs::remove_file(repo.join("a")).unwrap();
    std::fs::remove_dir_all(repo.join("b")).unwrap();
    std::fs::create_dir(repo.join("a")).unwrap();
    std::fs::write(repo.join("a/big"), "x".repeat(700_000)).unwrap();
    write(repo, "a/small", "small\n");
    write(repo, "a.txt", "two\n");
    write(repo, "b", "now a file\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "change"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    for (of, list) in [(Diffed::Range { from: &from, to: &to }, changed(repo, &from, &to).unwrap()), (Diffed::Commit(&to), changed_in(repo, &to).unwrap())] {
        let names: Vec<(&str, &str)> = list.iter().map(|e| (e.path.as_str(), e.status.as_str())).collect();
        assert_eq!(names, vec![("a", "D"), ("a.txt", "M"), ("a/big", "A"), ("a/small", "A"), ("b", "A"), ("b/x", "D")]);
        let files = patches(repo, of, &list, 0, 50, 4 << 20).unwrap();
        let read: Vec<(&str, bool)> = files.iter().map(|f| (f.path.as_str(), f.omitted)).collect();
        assert_eq!(read, vec![("a", false), ("a.txt", false), ("a/big", true), ("a/small", false), ("b", false), ("b/x", false)]);
        // What git wrote: each file's own patch, the 700,000 bytes nowhere.
        let wrote: usize = files.iter().filter_map(|f| f.patch.as_ref()).map(String::len).sum();
        assert!(wrote < 2_000, "{wrote} bytes of patch");
        assert!(files[0].patch.as_ref().unwrap().contains("-file a") && !files[0].patch.as_ref().unwrap().contains("small"));
        // A window that ends between a file and its folder, and one that begins inside it.
        assert_eq!(patches(repo, of, &list, 0, 1, 4 << 20).unwrap().iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a"]);
        assert_eq!(patches(repo, of, &list, 3, 2, 4 << 20).unwrap().iter().map(|f| (f.path.as_str(), f.omitted)).collect::<Vec<_>>(), vec![("a/small", false), ("b", false)]);
        for k in [0, 4] {
            let w = whole(repo, of, &list, k).unwrap();
            assert!(!w.omitted && w.patch.as_ref().unwrap().matches("diff --git").count() == 1, "{w:?}");
        }
    }
    // A name under `a` git cannot be asked by: `a` itself is then not read.
    let blob = Command::new("git").current_dir(repo).args(["hash-object", "-w", "a.txt"]).output().unwrap();
    let info = [format!("100644,{},", String::from_utf8(blob.stdout).unwrap().trim()).as_bytes(), b"a/\xff"].concat();
    assert!(Command::new("git").current_dir(repo).args(["update-index", "--add", "--cacheinfo"]).arg(std::ffi::OsStr::from_bytes(&info)).status().unwrap().success());
    sh(repo, &["commit", "-q", "-m", "a name not UTF-8"]);
    let (from, to) = (resolve(repo, "HEAD~2").unwrap(), resolve(repo, "HEAD").unwrap());
    let list = changed(repo, &from, &to).unwrap();
    let files = patches(repo, Diffed::Range { from: &from, to: &to }, &list, 0, 50, 4 << 20).unwrap();
    assert_eq!(files.iter().map(|f| (f.path.as_str(), f.omitted)).collect::<Vec<_>>(), vec![("a", true), ("a.txt", false), ("a/big", true), ("a/small", false), ("a/\u{fffd}", true), ("b", false), ("b/x", false)]);
    assert!(whole(repo, Diffed::Range { from: &from, to: &to }, &list, 0).unwrap().omitted);
}

/// The review's case: a file replaced by a folder of 4,000 files of long names
/// (`dir/<125 a>/<125 b><k>`). Excluding each by name made an argument list over the system's
/// bound, so git never ran; the exclusions are collapsed to the shallowest folder under the
/// asked name that holds no asked path, one here. Asked with the first file under it, the
/// folder is excluded one level deeper and that file is still given.
#[test]
fn a_file_replaced_by_a_folder_of_thousands_of_long_names_is_read() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "dir", "file dir\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::fs::remove_file(repo.join("dir")).unwrap();
    let (a, b) = ("a".repeat(125), "b".repeat(125));
    std::fs::create_dir_all(repo.join("dir").join(&a)).unwrap();
    for k in 0..4_000 {
        std::fs::write(repo.join("dir").join(&a).join(format!("{b}{k}")), format!("{k}\n")).unwrap();
    }
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "change"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    let list = changed(repo, &from, &to).unwrap();
    assert_eq!((list.len(), list[0].path.as_str(), list[0].status.as_str()), (4_001, "dir", "D"));
    let of = Diffed::Range { from: &from, to: &to };
    let w = whole(repo, of, &list, 0).unwrap();
    let patch = w.patch.unwrap();
    assert!(patch.contains("-file dir") && patch.matches("diff --git").count() == 1, "{patch}");
    let files = patches(repo, Diffed::Range { from: &from, to: &to }, &list, 0, 2, 4 << 20).unwrap();
    assert_eq!(files.iter().map(|f| (f.path.as_str(), f.patch.as_ref().map(|p| p.matches("diff --git").count()))).collect::<Vec<_>>(), vec![("dir", Some(1)), (list[1].path.as_str(), Some(1))]);
    assert!(files[1].patch.as_ref().unwrap().contains(&format!("+{}\n", list[1].path.rsplit(&b).next().unwrap())));
}

/// A type change (a file made a symlink, a symlink a file, a file a submodule) is two of git's
/// sections for its one entry, a delete of the old kind and an add of the new: the file has
/// both, counted, on a page and whole; the entry says "T".
#[test]
fn a_type_change_is_both_of_its_sections() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "f", "one\ntwo\n");
    std::os::unix::fs::symlink("f", repo.join("l")).unwrap();
    write(repo, "s", "three\n");
    write(repo, "z", "after\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::fs::remove_file(repo.join("f")).unwrap();
    std::os::unix::fs::symlink("target", repo.join("f")).unwrap();
    std::fs::remove_file(repo.join("l")).unwrap();
    write(repo, "l", "now a file\n");
    write(repo, "z", "after all\n");
    sh(repo, &["add", "-A"]);
    std::fs::remove_file(repo.join("s")).unwrap();
    sh(repo, &["update-index", "--cacheinfo", &format!("160000,{},s", "1".repeat(40))]);
    sh(repo, &["commit", "-q", "-m", "kinds"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    for (of, list) in [(Diffed::Range { from: &from, to: &to }, changed(repo, &from, &to).unwrap()), (Diffed::Commit(&to), changed_in(repo, &to).unwrap())] {
        assert_eq!(list.iter().map(|e| (e.path.as_str(), e.status.as_str())).collect::<Vec<_>>(), vec![("f", "T"), ("l", "T"), ("s", "T"), ("z", "M")]);
        let files = patches(repo, of, &list, 0, 50, 4 << 20).unwrap();
        let got: Vec<(&str, u32, u32, usize)> = files.iter().map(|f| (f.path.as_str(), f.add, f.del, f.patch.as_deref().unwrap().matches("diff --git ").count())).collect();
        assert_eq!(got, vec![("f", 1, 2, 2), ("l", 1, 1, 2), ("s", 1, 1, 2), ("z", 1, 1, 1)]);
        assert!(files[0].patch.as_deref().unwrap().contains("deleted file mode 100644\n") && files[0].patch.as_deref().unwrap().contains("new file mode 120000\n"));
        assert!(files[2].patch.as_deref().unwrap().contains(&format!("+Subproject commit {}", "1".repeat(40))));
        for (k, file) in files.iter().enumerate().take(3) {
            let w = whole(repo, of, &list, k).unwrap();
            assert_eq!((w.omitted, w.add, w.del, w.patch.as_deref().unwrap().matches("diff --git ").count()), (false, file.add, file.del, 2), "{w:?}");
        }
    }
}

/// git's patch does not follow a repository's or the user's `diff.suppressBlankEmpty`: a blank
/// context line keeps its mark (a space), as the page's reader and the counts expect.
#[test]
fn a_blank_context_line_keeps_its_mark_whatever_git_is_set_to() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    sh(repo, &["config", "diff.suppressBlankEmpty", "true"]);
    write(repo, "f", "one\n\nthree\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    write(repo, "f", "one\n\nthree now\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "change"]);
    let (from, to) = (resolve(repo, "HEAD~1").unwrap(), resolve(repo, "HEAD").unwrap());
    let list = changed(repo, &from, &to).unwrap();
    for f in [patches(repo, Diffed::Range { from: &from, to: &to }, &list, 0, 50, 4 << 20).unwrap().remove(0), whole(repo, Diffed::Commit(&to), &list, 0).unwrap()] {
        assert!(f.patch.as_deref().unwrap().contains("\n one\n \n-three\n+three now\n"), "{:?}", f.patch);
    }
}

/// A patch of committed code is the commits' own: an attributes file in the work tree or the
/// index, which nobody committed, changes nothing of it; one the commit holds does. (What a
/// patch still takes from outside the commits is said at `git_patch`.)
#[test]
fn a_patch_follows_the_attributes_of_its_commit_and_not_the_work_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "f", "a\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "one"]);
    write(repo, "f", "b\n");
    sh(repo, &["commit", "-q", "-am", "two"]);
    let (from, to) = (rev(repo, "HEAD~1"), rev(repo, "HEAD"));
    let read = |from: &str, to: &str| -> Vec<(u32, u32, String)> {
        let (range, one) = (Diffed::Range { from, to }, Diffed::Commit(to));
        let (listed, own) = (changed(repo, from, to).unwrap(), changed_in(repo, to).unwrap());
        let (k, j) = (listed.iter().position(|e| e.path == "f").unwrap(), own.iter().position(|e| e.path == "f").unwrap());
        [patches(repo, range, &listed, k, 1, 4 << 20).unwrap().remove(0), whole(repo, range, &listed, k).unwrap(), patches(repo, one, &own, j, 1, 4 << 20).unwrap().remove(0), whole(repo, one, &own, j).unwrap()]
            .into_iter()
            .map(|f| (f.add, f.del, f.patch.unwrap()))
            .collect()
    };
    let text = read(&from, &to);
    assert!(text.iter().all(|(add, del, p)| (*add, *del) == (1, 1) && p.contains("-a\n+b\n")), "{text:?}");
    write(repo, ".gitattributes", "f -diff\n");
    assert_eq!(read(&from, &to), text, "an untracked attributes file");
    sh(repo, &["add", ".gitattributes"]);
    std::fs::remove_file(repo.join(".gitattributes")).unwrap();
    assert_eq!(read(&from, &to), text, "an attributes file in the index alone");
    sh(repo, &["checkout", "-q", "--", ".gitattributes"]);
    write(repo, "f", "c\n");
    sh(repo, &["commit", "-q", "-am", "three"]);
    let marked = read(&to, &rev(repo, "HEAD"));
    assert!(marked.iter().all(|(add, del, p)| (*add, *del) == (0, 0) && p.contains("Binary files a/f and b/f differ")), "{marked:?}");
}
