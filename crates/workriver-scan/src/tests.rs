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

#[test]
fn reads_a_units_branch() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "app/a.ts", "one\n");
    write(repo, "README.md", "hi\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    sh(repo, &["switch", "-q", "-c", "feature"]);
    write(repo, "app/a.ts", "one\ntwo\n");
    write(repo, "app/b.ts", "new\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "feat: two\n\nTask: u1#1"]);
    std::fs::remove_file(repo.join("README.md")).unwrap();
    sh(repo, &["commit", "-q", "-am", "chore: drop readme"]);
    // Uncommitted: a change and an untracked file.
    write(repo, "app/a.ts", "one\ntwo\nthree\n");
    write(repo, "app/c.ts", "draft\n");

    let list: Vec<String> = names(&Runner::Local, repo, "main", "feature").unwrap().into_iter().map(|c| c.hash).collect();
    assert_eq!(list.len(), 2);
    let first = commit(&Runner::Local, repo, &list[0]).unwrap();
    assert_eq!(first.task.as_deref(), Some("u1#1"));
    assert_eq!(first.subject, "feat: two");
    assert_eq!(first.author, "agent-a");
    let a = first.files.iter().find(|f| f.path == "app/a.ts").unwrap();
    assert_eq!((a.status.as_str(), a.before.as_deref(), a.after.as_deref()), ("M", Some("one\n"), Some("one\ntwo\n")));
    let b = first.files.iter().find(|f| f.path == "app/b.ts").unwrap();
    assert_eq!((b.status.as_str(), b.before.as_deref()), ("A", None));

    let second = commit(&Runner::Local, repo, &list[1]).unwrap();
    assert_eq!(second.task, None, "no trailer: unregistered");
    assert_eq!(second.files[0].status, "D");
    assert_eq!(second.files[0].after, None);

    let mut now = live(&Runner::Local, repo, "feature").unwrap();
    now.sort_by(|x, y| x.path.cmp(&y.path));
    assert_eq!(now.len(), 2);
    assert_eq!(now[0].after.as_deref(), Some("one\ntwo\nthree\n"));
    assert_eq!((now[1].path.as_str(), now[1].status.as_str()), ("app/c.ts", "A"));
    assert!(live(&Runner::Local, repo, "main").unwrap().is_empty(), "main is checked out nowhere");
    assert!(names(&Runner::Local, repo, "main", "not-yet").unwrap().is_empty());

    let t = tree(&Runner::Local, repo).unwrap();
    assert_eq!((t.files, t.loc), (2, 3), "app/a.ts (2 lines) and app/b.ts (1) at HEAD");
    let app = &t.children.as_ref().unwrap()[0];
    assert_eq!((app.path.as_str(), app.files), ("app", 2));
}

/// What is handed to ssh: options, the target, and one shell-quoted command line.
#[test]
fn ssh_command_is_quoted_and_never_asks() {
    let at = Runner::ssh("me@box", Path::new("/data/wr"));
    let c = at.command(&["git", "-C", "/srv/it's here", "log", "--format=%h%x00%s"]);
    let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(c.get_program(), "ssh");
    for o in ["BatchMode=yes", "ForwardAgent=no", "StrictHostKeyChecking=yes", "ClearAllForwardings=yes"] {
        assert!(args.windows(2).any(|w| w == ["-o", o]), "{o} in {args:?}");
    }
    assert!(args.contains(&"ControlPath=/data/wr/ssh-%C".to_string()), "{args:?}");
    let n = args.len();
    assert_eq!(&args[n - 3..], ["--", "me@box", r#"'git' '-C' '/srv/it'\''s here' 'log' '--format=%h%x00%s'"#]);
}

/// Capture the arguments received by each git process, including both ends of a pipeline.
#[test]
fn git_reads_disable_repository_programs() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(dir, "bin/git", "#!/bin/sh\nprintf '%s %s\\n' \"prompt=$GIT_TERMINAL_PROMPT\" \"$*\" >> \"$GIT_CALLS\"\n");
    std::fs::set_permissions(dir.join("bin/git"), std::fs::Permissions::from_mode(0o700)).unwrap();
    let fake = fake_ssh(dir, r#"export PATH="$1/bin:$PATH" GIT_CALLS="$1/calls"
exec sh -c "$4"
"#);
    let at = Runner::Ssh { program: "/bin/sh".into(), options: vec![fake, dir.to_string_lossy().into_owned()], target: "box".into() };
    toplevel(&at, dir).unwrap();
    head(&at, dir).unwrap(); // Bare repository path.
    std::fs::create_dir(dir.join(".git")).unwrap();
    head(&at, dir).unwrap(); // Work-tree path.
    patch_id(&at, dir, "HEAD").unwrap();
    patch_ids(&at, dir, &["HEAD".into()]).unwrap();

    let calls = lines(&dir.join("calls"));
    // Four places, each with its filters read first: the place found, then 2 + 2 + 3 + 3.
    assert_eq!(calls.len(), 11, "{calls:?}");
    for call in calls {
        let words: Vec<_> = call.split_whitespace().collect();
        assert!(words.contains(&"prompt=0"), "{call}");
        assert!(words.contains(&"--no-lazy-fetch"), "{call}");
        for setting in ["core.fsmonitor=false", "log.showsignature=false"] {
            assert!(words.windows(2).any(|w| w[0] == "-c" && w[1].eq_ignore_ascii_case(setting)), "{call}");
        }
        if words.contains(&"log") || words.contains(&"show") {
            assert!(words.contains(&"--no-ext-diff") && words.contains(&"--no-textconv"), "{call}");
        }
    }
}

#[test]
fn named_file_ids_hash_the_bytes_workriver_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, ".gitattributes", "*.txt text eol=lf\n");
    sh(repo, &["add", ".gitattributes"]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    write(repo, "new.txt", "a\r\nb\r\n");

    let at = Runner::Local;
    let files = live_with(&at, repo, &mut Known::default(), &Want::Names(["new.txt".into()].into())).unwrap();
    let expected = git(&at, repo, &["hash-object", "--no-filters", "--", "new.txt"]).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].after_id, expected.trim());
}

/// A program the repository's own config names: a script that marks its name in `marks` each
/// time it runs and ends at once (a filter passes its input on, a textconv its file).
fn trap(bin: &Path, marks: &Path, name: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let then = match name {
        "clean" | "smudge" | "subclean" => "exec cat",
        "textconv" => "exec cat \"$1\"",
        "gpg" => "cat >/dev/null; exit 1",
        "extdiff" => "exit 0",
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
/// (a lazy fetch of a missing blob), a signature check, filters (clean, smudge, process; the
/// submodule's own too) and diff drivers (external, textconv). A real repository armed with
/// all of them, each git itself is first shown to run (so the trap is live); then every read
/// workriver-scan offers, here and through an ssh stand-in: none of them runs.
#[test]
fn a_repositorys_config_starts_no_program() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (bin, marks, sub, repo) = (root.join("bin"), root.join("marks"), root.join("sub"), root.join("repo"));
    for d in [&bin, &marks, &sub, &repo] {
        std::fs::create_dir(d).unwrap();
    }
    let repo = repo.as_path();
    sh(&sub, &["init", "-q", "-b", "main"]);
    write(&sub, ".gitattributes", "*.txt filter=mark\n");
    write(&sub, "s.txt", "one\n");
    sh(&sub, &["add", "."]);
    sh(&sub, &["commit", "-q", "-m", "sub"]);
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, ".gitattributes", "*.txt filter=mark diff=mark\n*.dat filter=pr'o$c* diff=mark\n");
    write(repo, "a.txt", "one\n");
    write(repo, "b.dat", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    sh(repo, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub.to_string_lossy(), "sub"]);
    sh(repo, &["commit", "-q", "-m", "sub"]);
    let base = rev(repo, "HEAD");
    write(repo, "a.txt", "one\ntwo\n");
    write(repo, "b.dat", "one\ntwo\n");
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
    // The submodule has work of its own; the work tree changed and has a new file.
    // Of the same size as before: only a filter can tell whether it changed.
    write(repo, "sub/s.txt", "two\n");
    write(repo, "a.txt", "one\ntwo\nthree\n");
    write(repo, "b.dat", "one\ntwX\n");
    write(repo, "c.txt", "new\n");

    let trap = |name: &str| trap(&bin, &marks, name);
    let origin = sub.to_string_lossy();
    for (k, v) in [
        ("core.fsmonitor", trap("fsmonitor")),
        ("core.repositoryformatversion", "1".into()),
        ("extensions.partialClone", "origin".into()),
        ("remote.origin.url", origin.to_string()),
        ("remote.origin.promisor", "true".into()),
        ("remote.origin.uploadpack", trap("uploadpack")),
        ("log.showSignature", "true".into()),
        ("gpg.program", trap("gpg")),
        ("filter.mark.clean", trap("clean")),
        ("filter.mark.smudge", trap("smudge")),
        // A name the shell that empties it must take as it is.
        ("filter.pr'o$c*.process", trap("proc")),
        ("diff.mark.command", trap("extdiff")),
        ("diff.mark.textconv", trap("textconv")),
        ("diff.external", trap("extdiff")),
    ] {
        sh(repo, &["config", k, &v]);
    }
    sh(&repo.join("sub"), &["config", "filter.mark.clean", &trap("subclean")]);

    // Each is live: git as anyone would run it starts it.
    let plain = |args: &[&str]| {
        Command::new("git").arg("-C").arg(repo).args(args).stdin(std::process::Stdio::null()).output().unwrap();
    };
    plain(&["--no-optional-locks", "status"]);
    // Apart: a process filter that fails ends the git it runs in.
    plain(&["--no-optional-locks", "diff", "HEAD", "--raw", "--", "sub"]);
    plain(&["cat-file", "-p", &gone]);
    plain(&["log", "-1", "signed"]);
    plain(&["--no-optional-locks", "diff", "HEAD", "--raw"]);
    plain(&["log", "-p", "-1", &main]);
    plain(&["--no-optional-locks", "diff", "--", "a.txt"]);
    let armed: Vec<String> = marks_in(&marks).into_iter().map(|m| m.split(':').next().unwrap().to_string()).collect();
    assert_eq!(armed, ["clean", "extdiff", "fsmonitor", "gpg", "proc", "smudge", "subclean", "textconv", "uploadpack"]);
    for e in std::fs::read_dir(&marks).unwrap() {
        std::fs::remove_file(e.unwrap().path()).unwrap();
    }

    let ssh = Runner::Ssh { program: "/bin/sh".into(), options: vec![fake_ssh(root, "while [ \"$1\" != \"--\" ]; do shift; done\nshift; shift\nexec sh -c \"$1\"\n")], target: "box".into() };
    let mut failed = vec![];
    for at in [Runner::Local, ssh] {
        let mut ok = |what: &str, r: Result<()>| {
            if let Err(e) = r {
                failed.push(format!("{what} ({at:?}): {e}"));
            }
        };
        ok("toplevel", toplevel(&at, repo).map(drop));
        ok("head", head(&at, repo).map(drop));
        ok("common_dir", common_dir(&at, repo).map(drop));
        ok("git_dirs", git_dirs(&at, repo).map(drop));
        assert!(has_rev(&at, repo, "signed"));
        ok("resolve", resolve(&at, repo, "signed").map(drop));
        ok("refs", refs(&at, repo).map(drop));
        ok("names", names(&at, repo, "main", "signed").map(drop));
        ok("branch", branch(&at, repo, "main", "signed", None, &|_| true).map(drop));
        ok("squashed", squashed(&at, repo, "main", "signed", &base).map(drop));
        ok("patch_id", patch_id(&at, repo, &main).map(drop));
        ok("patch_ids", patch_ids(&at, repo, &[main.clone(), signed.clone()]).map(drop));
        ok("commits", commits(&at, repo, &[main.clone(), signed.clone()]).map(drop));
        ok("diff", diff(&at, repo, &base, &main).map(drop));
        ok("merge_base", merge_base(&at, repo, "main", "signed").map(drop));
        ok("base_before", base_before(&at, repo, "main", &signed).map(drop));
        ok("is_ancestor", is_ancestor(&at, repo, &main, &signed).map(drop));
        ok("commit, brings_base", commit(&at, repo, &main).and_then(|c| brings_base(&at, repo, &c, &base)).map(drop));
        ok("changed_in", changed_in(&at, repo, &main).map(drop));
        ok("newest", newest(&at, repo, &base, &signed, 10).map(drop));
        ok("in_range", in_range(&at, repo, &base, &signed, &main).map(drop));
        let of = Diffed::Range { from: &base, to: &main };
        ok("changed, patches, whole", changed(&at, repo, &base, &main).and_then(|l| patches(&at, repo, of, &l, 0, 10, 1 << 20).and(whole(&at, repo, of, &l, 0))).map(drop));
        ok("live", live(&at, repo, "main").map(drop));
        ok("worktrees", worktrees(&at, repo).map(drop));
        ok("worktree_of", worktree_of(&at, repo, "main").map(drop));
        ok("live_in", live_in(&at, repo).map(drop));
        ok("live_with texts", live_with(&at, repo, &mut Known::default(), &Want::Texts).map(drop));
        let ids = Want::Names(["a.txt", "b.dat", "c.txt"].map(String::from).into());
        ok("live_with names", live_with(&at, repo, &mut Known::default(), &ids).map(drop));
        ok("ignored", ignored(&at, repo, &[repo.join("a.txt"), repo.join("c.txt")]).map(drop));
        ok("tree", tree(&at, repo).map(drop));
        // The missing blob: git fails to read it rather than fetch it.
        let of = Diffed::Range { from: &main, to: &lazy };
        let _ = commit(&at, repo, &lazy);
        let _ = diff(&at, repo, &main, &lazy);
        let _ = patch_ids(&at, repo, std::slice::from_ref(&lazy));
        let _ = changed(&at, repo, &main, &lazy).map(|l| (patches(&at, repo, of, &l, 0, 10, 1 << 20), whole(&at, repo, of, &l, 0)));
    }
    assert_eq!(marks_in(&marks), Vec::<String>::new(), "programs run; reads that failed: {failed:?}");
    assert_eq!(failed, Vec::<String>::new());
}

/// The same reading through an ssh stand-in that runs the command line in a local shell:
/// a repository in a folder with a space and a quote, a file with a space.
#[test]
fn reads_a_repository_over_ssh() {
    let tmp = tempfile::tempdir().unwrap();
    // Drops the options and the target, as ssh would, and runs the rest in a shell.
    let fake = fake_ssh(tmp.path(), "while [ \"$1\" != \"--\" ]; do shift; done\nshift; shift\nexec sh -c \"$1\"\n");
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
    write(repo, "a.txt", "one\ntwo\n");
    std::os::unix::fs::symlink("a.txt", repo.join("to a")).unwrap();
    std::fs::write(repo.join("d.bin"), [0u8, 7]).unwrap();

    let at = Runner::Ssh { program: "/bin/sh".into(), options: vec![fake, "-o".into(), "BatchMode=yes".into()], target: "box".into() };
    assert_eq!(std::fs::canonicalize(toplevel(&at, repo).unwrap()).unwrap(), std::fs::canonicalize(repo).unwrap());
    let list: Vec<String> = names(&at, repo, "main", "f").unwrap().into_iter().map(|c| c.hash).collect();
    assert_eq!(list.len(), 1);
    let c = commit(&at, repo, &list[0]).unwrap();
    assert_eq!((c.task.as_deref(), c.subject.as_str(), c.files[0].path.as_str(), c.files[0].after.as_deref()), (Some("u1#2"), "add \"b c\"", "b c.txt", Some("new\n")));
    let mut now: Vec<_> = live(&at, repo, "f").unwrap().into_iter().map(|f| (f.path, f.after, f.after_mode, f.after_binary)).collect();
    now.sort();
    let s = |x: &str| x.to_string();
    let want = vec![(s("a.txt"), Some(s("one\ntwo\n")), s("100644"), false), (s("d.bin"), None, s("100644"), true), (s("to a"), Some(s("a.txt")), s("120000"), false)];
    assert_eq!(now, want, "the uncommitted files are read over ssh too: a symlink as its target, a binary file without text");
    assert_eq!(tree(&at, repo).unwrap().files, 2);
}

/// What `branch` makes of a unit's branch after each way of merging it.
#[test]
fn a_units_commits_survive_merges() {
    let new = |name: &str| {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().to_path_buf();
        sh(&repo, &["init", "-q", "-b", "main"]);
        sh(&repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
        sh(&repo, &["switch", "-q", "-c", name]);
        for (k, task) in [(1, "Task: u1#1"), (2, ""), (3, "Task: u1#2")] {
            write(&repo, &format!("f{k}.rs"), &format!("{k}\n"));
            sh(&repo, &["add", "."]);
            sh(&repo, &["commit", "-q", "-m", &format!("Step {k}\n\n{task}")]);
        }
        // The mainline moves on meanwhile.
        sh(&repo, &["switch", "-q", "main"]);
        write(&repo, "other.rs", "x\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "Someone else's work"]);
        (tmp, repo)
    };
    let at = Runner::Local;
    let ours = |c: &Named| c.task.as_deref().is_some_and(|t| t.starts_with("u1#"));
    let subjects = |f: &Found| match f {
        Found::Ahead { commits, .. } | Found::Merged(commits) => commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>().join(","),
        Found::Fresh => "fresh".into(),
        Found::Gone => "gone".into(),
    };
    let fork_of = |f: &Found| match f {
        Found::Ahead { fork, .. } => fork.clone(),
        _ => panic!("{f:?}"),
    };

    // Before any merge: ahead; the fork is kept.
    let (_t, repo) = new("f");
    let before = branch(&at, &repo, "main", "f", None, &ours).unwrap();
    assert!(matches!(before, Found::Ahead { .. }) && subjects(&before) == "Step 1,Step 2,Step 3");
    let fork = fork_of(&before);

    // Merge commit: the branch is all in main; with the fork, and without it (walked back).
    sh(&repo, &["merge", "-q", "--no-ff", "-m", "Merge f", "f"]);
    for fork in [Some(fork.as_str()), None] {
        let f = branch(&at, &repo, "main", "f", fork, &ours).unwrap();
        assert!(matches!(f, Found::Merged(_)) && subjects(&f) == "Step 1,Step 2,Step 3", "{fork:?}: {f:?}");
    }

    // Fast-forward (main had not moved): the same.
    let (_t, repo) = new("f");
    sh(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
    let fork = fork_of(&branch(&at, &repo, "main", "f", None, &ours).unwrap());
    sh(&repo, &["merge", "-q", "--ff-only", "f"]);
    for fork in [Some(fork.as_str()), None] {
        let f = branch(&at, &repo, "main", "f", fork, &ours).unwrap();
        assert!(matches!(f, Found::Merged(_)) && subjects(&f) == "Step 1,Step 2,Step 3", "{fork:?}: {f:?}");
    }

    // Squash merge, branch kept: still ahead, still listed. Branch deleted: gone.
    let (_t, repo) = new("f");
    sh(&repo, &["merge", "-q", "--squash", "f"]);
    sh(&repo, &["commit", "-q", "-m", "Squashed f"]);
    assert_eq!(subjects(&branch(&at, &repo, "main", "f", None, &ours).unwrap()), "Step 1,Step 2,Step 3");
    sh(&repo, &["branch", "-q", "-D", "f"]);
    assert_eq!(branch(&at, &repo, "main", "f", None, &ours).unwrap(), Found::Gone);

    // Rebased onto a new branch, which is then merged: found on the new branch.
    let (_t, repo) = new("f");
    sh(&repo, &["switch", "-q", "-c", "f2", "main"]);
    sh(&repo, &["cherry-pick", "f~2", "f~1", "f"]);
    let fork = fork_of(&branch(&at, &repo, "main", "f2", None, &ours).unwrap());
    sh(&repo, &["switch", "-q", "main"]);
    sh(&repo, &["merge", "-q", "--ff-only", "f2"]);
    for fork in [Some(fork.as_str()), None] {
        let f = branch(&at, &repo, "main", "f2", fork, &ours).unwrap();
        assert!(matches!(f, Found::Merged(_)) && subjects(&f) == "Step 1,Step 2,Step 3", "{fork:?}: {f:?}");
    }

    // A branch just made from its base: nothing yet, not merged.
    let (_t, repo) = new("f");
    sh(&repo, &["branch", "fresh", "main"]);
    assert_eq!(branch(&at, &repo, "main", "fresh", None, &ours).unwrap(), Found::Fresh);
    let fork = branch(&at, &repo, "main", "main", Some("main"), &ours).unwrap();
    assert_eq!(fork, Found::Fresh, "its tip is its fork");
}

/// A local base behind its upstream: a branch made from the newer `origin/main` holds only
/// its own commits, not the teammates' ones in between; merged upstream, it is merged.
#[test]
fn a_stale_local_base_counts_its_upstream() {
    let tmp = tempfile::tempdir().unwrap();
    let (origin, work, other) = (tmp.path().join("origin.git"), tmp.path().join("work"), tmp.path().join("other"));
    for d in [&origin, &work, &other] {
        std::fs::create_dir(d).unwrap();
    }
    sh(&origin, &["init", "-q", "--bare", "-b", "main"]);
    sh(&work, &["init", "-q", "-b", "main"]);
    sh(&work, &["commit", "-q", "--allow-empty", "-m", "base"]);
    sh(&work, &["remote", "add", "origin", &origin.to_string_lossy()]);
    sh(&work, &["push", "-q", "-u", "origin", "main"]);
    // A teammate pushes to main; here only origin/main learns of it.
    sh(&other, &["clone", "-q", &origin.to_string_lossy(), "."]);
    for s in ["fix(deps): anyio", "chore(security): pin"] {
        sh(&other, &["commit", "-q", "--allow-empty", "-m", s]);
    }
    sh(&other, &["push", "-q", "origin", "main"]);
    sh(&work, &["fetch", "-q", "origin"]);
    sh(&work, &["switch", "-q", "-c", "feat/x", "origin/main"]);
    sh(&work, &["commit", "-q", "--allow-empty", "-m", "Mine\n\nTask: u1#1"]);

    let at = Runner::Local;
    let ours = |c: &Named| c.task.as_deref() == Some("u1#1");
    let subjects = |l: &[Named]| l.iter().map(|c| c.subject.clone()).collect::<Vec<_>>();
    assert_eq!(subjects(&names(&at, &work, "main", "feat/x").unwrap()), ["Mine"]);
    let Found::Ahead { commits, fork } = branch(&at, &work, "main", "feat/x", None, &ours).unwrap() else { panic!("ahead") };
    assert_eq!(subjects(&commits), ["Mine"]);
    // A base without an upstream (a remote branch itself) reads as before.
    assert_eq!(subjects(&names(&at, &work, "origin/main", "feat/x").unwrap()), ["Mine"]);

    // Merged upstream, the local main still stale: merged, not ahead.
    sh(&work, &["push", "-q", "origin", "feat/x:main"]);
    sh(&work, &["fetch", "-q", "origin"]);
    for fork in [Some(fork.as_str()), None] {
        let f = branch(&at, &work, "main", "feat/x", fork, &ours).unwrap();
        assert!(matches!(&f, Found::Merged(c) if subjects(c) == ["Mine"]), "{fork:?}: {f:?}");
    }
}

/// A squash merge git cannot show: every file the branch changed is the same in the base (or
/// its upstream), named by the commit that brought it; a part of it there is not enough; the
/// base moving on elsewhere still shows it, changing one of the same files again hides it.
#[test]
fn a_squash_merge_looks_merged() {
    let new = || {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().to_path_buf();
        sh(&repo, &["init", "-q", "-b", "main"]);
        write(&repo, "shared.rs", "a\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "base"]);
        sh(&repo, &["switch", "-q", "-c", "f"]);
        write(&repo, "f1.rs", "1\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "One\n\nTask: u1#1"]);
        write(&repo, "shared.rs", "a\nb\n");
        sh(&repo, &["commit", "-q", "-am", "Two\n\nTask: u1#1"]);
        sh(&repo, &["switch", "-q", "main"]);
        write(&repo, "other.rs", "x\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", "Someone else's work"]);
        (tmp, repo)
    };
    let at = Runner::Local;
    let fork = |repo: &Path| match branch(&at, repo, "main", "f", None, &|_| false).unwrap() {
        Found::Ahead { fork, .. } => fork,
        f => panic!("{f:?}"),
    };
    let head = |repo: &Path, rev: &str| resolve(&at, repo, rev).unwrap();

    let (_t, repo) = new();
    let k = fork(&repo);
    assert_eq!(squashed(&at, &repo, "main", "f", &k).unwrap(), None, "not merged");
    // Part of it: not merged.
    sh(&repo, &["checkout", "f", "--", "f1.rs"]);
    sh(&repo, &["commit", "-q", "-m", "Only f1"]);
    assert_eq!(squashed(&at, &repo, "main", "f", &k).unwrap(), None, "partly merged");
    // The rest by squash: merged, by that commit; the branch is still ahead by git's account.
    sh(&repo, &["merge", "-q", "--squash", "f"]);
    sh(&repo, &["commit", "-q", "-m", "Squashed f"]);
    let squash = head(&repo, "main");
    assert!(matches!(branch(&at, &repo, "main", "f", None, &|_| false).unwrap(), Found::Ahead { .. }));
    assert_eq!(squashed(&at, &repo, "main", "f", &k).unwrap(), Some(("main".into(), squash.clone())));
    // The base moves on in other files: still.
    write(&repo, "later.rs", "y\n");
    sh(&repo, &["add", "."]);
    sh(&repo, &["commit", "-q", "-m", "Later"]);
    assert_eq!(squashed(&at, &repo, "main", "f", &k).unwrap(), Some(("main".into(), squash)));
    // The base changes one of its files again: no longer told by content.
    write(&repo, "shared.rs", "a\nb\nc\n");
    sh(&repo, &["commit", "-q", "-am", "More"]);
    assert_eq!(squashed(&at, &repo, "main", "f", &k).unwrap(), None);

    // Squashed into the base's upstream only (merged on the remote, local main behind).
    let (_t, repo) = new();
    let k = fork(&repo);
    sh(&repo, &["switch", "-q", "-c", "up"]);
    sh(&repo, &["merge", "-q", "--squash", "f"]);
    sh(&repo, &["commit", "-q", "-m", "Squashed f upstream"]);
    sh(&repo, &["branch", "-q", "--set-upstream-to=up", "main"]);
    assert_eq!(squashed(&at, &repo, "main", "f", &k).unwrap(), Some(("up".into(), head(&repo, "up"))));
}

/// Many commits read at once are what reading them one by one gives: additions, deletions,
/// a merge (against its first parent), the root commit, a binary file.
#[test]
fn commits_read_at_once_as_one_by_one() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    write(repo, "b.txt", "bee\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "root"]);
    sh(repo, &["switch", "-q", "-c", "f"]);
    write(repo, "a.txt", "one\ntwo\n");
    std::fs::remove_file(repo.join("b.txt")).unwrap();
    std::fs::write(repo.join("bin.dat"), [0u8, 1, 2, 0]).unwrap();
    write(repo, "dir/c.txt", "new\n");
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "Change things\n\nTask: u1#2"]);
    sh(repo, &["switch", "-q", "main"]);
    write(repo, "m.txt", "main\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "On main"]);
    sh(repo, &["switch", "-q", "f"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Merge main", "main"]);
    let at = Runner::Local;
    let all: Vec<String> = String::from_utf8(Command::new("git").arg("-C").arg(repo).args(["rev-list", "--reverse", "f"]).output().unwrap().stdout).unwrap().lines().map(str::to_string).collect();
    assert_eq!(all.len(), 4);
    let one_by_one: Vec<Commit> = all.iter().map(|h| commit(&at, repo, h).unwrap()).collect();
    let at_once = commits(&at, repo, &all).unwrap();
    for (a, b) in one_by_one.iter().zip(&at_once) {
        assert_eq!((&a.hash, &a.subject, &a.author, &a.date, &a.task, a.merge), (&b.hash, &b.subject, &b.author, &b.date, &b.task, b.merge));
        assert_eq!(b.merge, b.subject == "Merge main", "{}", b.subject);
        assert!(b.id.len() >= 9 && a.hash.starts_with(&b.id));
        let paths = |c: &Commit| c.files.iter().map(|f| (f.path.clone(), f.status.clone(), f.before.clone(), f.after.clone())).collect::<Vec<_>>();
        assert_eq!(paths(a), paths(b), "{}", a.subject);
    }
    let mut sizes: Vec<usize> = at_once.iter().map(|c| c.files.len()).collect();
    sizes.sort();
    assert_eq!(sizes, [1, 1, 2, 4], "root: two; change: a, b, c and the binary; main: m; merge: m against its first parent");
    // Patch ids at once are the ones one by one.
    let ids = patch_ids(&at, repo, &all).unwrap();
    for h in &all {
        assert_eq!(ids.get(h).cloned().unwrap_or_default(), patch_id(&at, repo, h).unwrap(), "{h}");
    }
    let r = refs(&at, repo).unwrap();
    assert_eq!(tip(&r, "f"), Some(all[3].as_str()));
    assert_eq!(tip(&r, &all[0]), Some(all[0].as_str()));
    assert_eq!(tip(&r, "nope"), None);
}

/// Lines added and removed as the web UI's diff counts them (a change, an add, a last line
/// that gains its newline).
#[test]
fn line_counts() {
    assert_eq!(counts("a\nb\nc\n", "a\nB\nc\nd\n"), (2, 1));
    assert_eq!(counts("", "x\ny\n"), (2, 0));
    assert_eq!(counts("a", "a\n"), (1, 1));
    assert_eq!(counts("same\n", "same\n"), (0, 0));
}

/// Each file change carries both sides' git entry, as `--raw` names it (mode and object id;
/// "000000" and zeros for a side that does not exist), read at once or one by one alike: a
/// mode change, a file made a symlink, a submodule pointer (its commit not in the repository),
/// an add and a delete; uncommitted work has the work tree's mode and an id git has not
/// worked out (zeros).
#[test]
fn file_changes_carry_their_git_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let id = |rev: &str| String::from_utf8(Command::new("git").arg("-C").arg(repo).args(["rev-parse", rev]).output().unwrap().stdout).unwrap().trim().to_string();
    let (gone, zero) = ("000000", "0".repeat(40));
    let (pointer_a, pointer_b) = ("1111111111111111111111111111111111111111", "2222222222222222222222222222222222222222");
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "run.sh", "echo hi\n");
    write(repo, "link", "text\n");
    write(repo, "old.txt", "old\n");
    sh(repo, &["add", "."]);
    sh(repo, &["update-index", "--add", "--cacheinfo", &format!("160000,{pointer_a},sub")]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    let (run, link, old) = (id("HEAD:run.sh"), id("HEAD:link"), id("HEAD:old.txt"));
    sh(repo, &["update-index", "--chmod=+x", "run.sh"]);
    std::fs::remove_file(repo.join("link")).unwrap();
    std::os::unix::fs::symlink("run.sh", repo.join("link")).unwrap();
    sh(repo, &["rm", "-q", "old.txt"]);
    write(repo, "new.txt", "new\n");
    sh(repo, &["add", "link", "new.txt"]);
    sh(repo, &["update-index", "--cacheinfo", &format!("160000,{pointer_b},sub")]);
    sh(repo, &["commit", "-q", "-m", "change"]);
    let (to, new) = (id("HEAD:link"), id("HEAD:new.txt"));
    let head = id("HEAD");
    let entries = |c: &Commit| {
        let mut e: Vec<_> = c.files.iter().map(|f| (f.path.clone(), f.before_mode.clone(), f.before_id.clone(), f.after_mode.clone(), f.after_id.clone())).collect();
        e.sort();
        e
    };
    let s = |x: &str| x.to_string();
    let want = vec![
        (s("link"), s("100644"), link, s("120000"), to),
        (s("new.txt"), s(gone), zero.clone(), s("100644"), new),
        (s("old.txt"), s("100644"), old, s(gone), zero.clone()),
        (s("run.sh"), s("100644"), run.clone(), s("100755"), run.clone()),
        (s("sub"), s("160000"), s(pointer_a), s("160000"), s(pointer_b)),
    ];
    assert_eq!(entries(&commits(&Runner::Local, repo, std::slice::from_ref(&head)).unwrap()[0]), want, "at once");
    assert_eq!(entries(&commit(&Runner::Local, repo, &head).unwrap()), want, "one by one");

    // The work tree as committed (executable, the submodule unpopulated), then changed.
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(repo.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir(repo.join("sub")).unwrap();
    write(repo, "run.sh", "echo bye\n");
    write(repo, "draft.txt", "draft\n");
    let mut now: Vec<_> = live_in(&Runner::Local, repo).unwrap().into_iter().map(|f| (f.path, f.before_mode, f.before_id, f.after_mode, f.after_id)).collect();
    now.sort();
    assert_eq!(now, vec![(s("draft.txt"), s(gone), zero.clone(), s("100644"), zero.clone()), (s("run.sh"), s("100755"), run, s("100755"), zero)]);
}

/// An uncommitted symlink's text is where it points, not what the file there holds: a link
/// moved from old-target to new-target, whose file holds the text "old-target", still changed.
#[test]
fn an_uncommitted_symlink_is_its_target() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "old-target", "original payload\n");
    write(repo, "new-target", "old-target");
    std::os::unix::fs::symlink("old-target", repo.join("link.txt")).unwrap();
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::fs::remove_file(repo.join("link.txt")).unwrap();
    std::os::unix::fs::symlink("new-target", repo.join("link.txt")).unwrap();
    let now: Vec<_> = live_in(&Runner::Local, repo).unwrap().into_iter().map(|f| (f.path, f.before, f.after, f.after_mode)).collect();
    let s = |x: &str| x.to_string();
    assert_eq!(now, vec![(s("link.txt"), Some(s("old-target")), Some(s("new-target")), s("120000"))]);
}

/// An untracked symlink is what `git add` would make of it: mode 120000, its text where it
/// points (not the file there, which holds other text).
#[test]
fn an_untracked_symlink_is_its_target() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "target.txt", "payload\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::os::unix::fs::symlink("target.txt", repo.join("link")).unwrap();
    let now: Vec<_> = live_in(&Runner::Local, repo).unwrap().into_iter().map(|f| (f.path, f.status, f.after, f.after_mode, f.add)).collect();
    let s = |x: &str| x.to_string();
    assert_eq!(now, vec![(s("link"), s("A"), Some(s("target.txt")), s("120000"), 1)]);
}

/// A binary file's change is there, as git says "Binary files differ": added, modified and
/// deleted, with no texts and no line counts, in commits read at once, one by one, a diff
/// and uncommitted work (whose side git has not hashed gets the id `git add` would give it).
/// Binary as git takes it: a NUL in the first 8000 bytes; one further on is text.
#[test]
fn a_binary_change_is_there_without_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    let late = format!("{}\0\n", "x\n".repeat(4000));
    sh(repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("changed.bin"), [0u8, 1]).unwrap();
    std::fs::write(repo.join("gone.bin"), [0u8, 2]).unwrap();
    write(repo, "late.txt", "a\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    let base = rev(repo, "HEAD");
    std::fs::write(repo.join("changed.bin"), [0u8, 3]).unwrap();
    std::fs::remove_file(repo.join("gone.bin")).unwrap();
    std::fs::write(repo.join("new.bin"), [0u8, 4]).unwrap();
    write(repo, "late.txt", &late);
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-q", "-m", "binary"]);
    let head = rev(repo, "HEAD");
    let shape = |files: Vec<FileChange>| {
        let mut f: Vec<_> = files.into_iter().map(|f| (f.path, f.status, (f.before_binary, f.after_binary), f.add, f.del, f.before.is_some(), f.after.is_some())).collect();
        f.sort();
        f
    };
    let s = |x: &str| x.to_string();
    let want = vec![
        (s("changed.bin"), s("M"), (true, true), 0, 0, false, false),
        (s("gone.bin"), s("D"), (true, false), 0, 0, false, false),
        (s("late.txt"), s("M"), (false, false), 4001, 1, true, true),
        (s("new.bin"), s("A"), (false, true), 0, 0, false, false),
    ];
    assert_eq!(shape(commits(&at, repo, std::slice::from_ref(&head)).unwrap().remove(0).files), want, "at once");
    assert_eq!(shape(commit(&at, repo, &head).unwrap().files), want, "one by one");
    assert_eq!(shape(diff(&at, repo, &base, &head).unwrap()), want, "a diff");
    // Uncommitted: changed, and a new one; their ids are the ones git would give them.
    std::fs::write(repo.join("changed.bin"), [0u8, 5]).unwrap();
    std::fs::write(repo.join("draft.bin"), [0u8, 6]).unwrap();
    let hashed = |p: &str| String::from_utf8(Command::new("git").arg("-C").arg(repo).args(["hash-object", p]).output().unwrap().stdout).unwrap().trim().to_string();
    let mut now: Vec<_> = live_in(&at, repo).unwrap().into_iter().map(|f| (f.path, f.status, f.after_binary, f.add, f.del, f.after.is_some(), f.after_id)).collect();
    now.sort();
    assert_eq!(now, vec![(s("changed.bin"), s("M"), true, 0, 0, false, hashed("changed.bin")), (s("draft.bin"), s("A"), true, 0, 0, false, hashed("draft.bin"))]);
}

/// A submodule pointer's change is the pointer (its two commits as the entry's ids), never
/// text: not the text of the commit object when the repository has it, no line counts.
/// Uncommitted, the pointer is where the submodule's checkout is (git's `--raw` names no id).
#[test]
fn a_submodule_pointer_is_no_text() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "r.txt", "r\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    // A pointer to a commit the repository has: its object is there to read.
    let (one, two) = (rev(repo, "HEAD"), {
        write(repo, "r.txt", "r2\n");
        sh(repo, &["commit", "-q", "-am", "two"]);
        rev(repo, "HEAD")
    });
    sh(repo, &["update-index", "--add", "--cacheinfo", &format!("160000,{one},pinned")]);
    sh(repo, &["commit", "-q", "-m", "pin"]);
    let from = rev(repo, "HEAD");
    sh(repo, &["update-index", "--cacheinfo", &format!("160000,{two},pinned")]);
    sh(repo, &["commit", "-q", "-m", "move"]);
    let to = rev(repo, "HEAD");
    let shape = |files: Vec<FileChange>| files.into_iter().map(|f| (f.path, f.status, f.add, f.del, f.before, f.after, f.before_id, f.after_id)).collect::<Vec<_>>();
    let s = |x: &str| x.to_string();
    let want = vec![(s("pinned"), s("M"), 0, 0, None, None, one.clone(), two.clone())];
    assert_eq!(shape(commits(&at, repo, std::slice::from_ref(&to)).unwrap().remove(0).files), want, "at once");
    assert_eq!(shape(commit(&at, repo, &to).unwrap().files), want, "one by one");
    assert_eq!(shape(diff(&at, repo, &from, &to).unwrap()), want, "a diff");
    // A real checkout moved back, not committed; the pinned one is not checked out.
    std::fs::create_dir(repo.join("pinned")).unwrap();
    let inner = repo.join("inner");
    std::fs::create_dir(&inner).unwrap();
    sh(&inner, &["init", "-q", "-b", "main"]);
    write(&inner, "a", "1\n");
    sh(&inner, &["add", "."]);
    sh(&inner, &["commit", "-q", "-m", "i1"]);
    let i1 = rev(&inner, "HEAD");
    write(&inner, "a", "2\n");
    sh(&inner, &["commit", "-q", "-am", "i2"]);
    let i2 = rev(&inner, "HEAD");
    sh(repo, &["add", "inner"]);
    sh(repo, &["commit", "-q", "-m", "inner"]);
    sh(&inner, &["checkout", "-q", &i1]);
    assert_eq!(shape(live_in(&at, repo).unwrap()), vec![(s("inner"), s("M"), 0, 0, None, None, i2.clone(), i1)]);
    // Back where it was committed, with work of its own: the pointer is the same, no change.
    sh(&inner, &["checkout", "-q", &i2]);
    write(&inner, "a", "dirty\n");
    assert_eq!(shape(live_in(&at, repo).unwrap()), vec![]);
}

/// What `git diff --numstat` gives for a path (`-` for a binary file), as git counts it.
fn git_numstat(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(repo).args(["diff", "--no-renames", "--numstat"]).args(args).output().unwrap().stdout;
    String::from_utf8(out).unwrap().trim().to_string()
}

/// A binary version between two texts: each change keeps the text of its side that is text
/// (never the binary one's bytes) and says which side is binary, so a change over both
/// commits, or one ending in uncommitted work, is the text change git shows (+1 -1).
#[test]
fn a_binary_version_between_texts_keeps_each_text() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "f", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    let base = rev(repo, "HEAD");
    std::fs::write(repo.join("f"), [0u8, 1]).unwrap();
    sh(repo, &["commit", "-q", "-am", "binary"]);
    let mid = rev(repo, "HEAD");
    write(repo, "f", "two\n");
    sh(repo, &["commit", "-q", "-am", "text again"]);
    let end = rev(repo, "HEAD");
    assert_eq!(git_numstat(repo, &[&base, &end]), "1\t1\tf", "git: a text change over both");
    let shape = |f: &FileChange| (f.before.clone(), f.after.clone(), f.before_binary, f.after_binary, f.add, f.del);
    let s = |x: &str| Some(x.to_string());
    let (to_binary, to_text) = ((s("one\n"), None, false, true, 0, 0), (None, s("two\n"), true, false, 0, 0));
    let read = commits(&at, repo, &[mid.clone(), end.clone()]).unwrap();
    assert_eq!([shape(&read[0].files[0]), shape(&read[1].files[0])], [to_binary.clone(), to_text.clone()], "at once");
    assert_eq!([shape(&commit(&at, repo, &mid).unwrap().files[0]), shape(&commit(&at, repo, &end).unwrap().files[0])], [to_binary.clone(), to_text.clone()], "one by one");
    assert_eq!(shape(&diff(&at, repo, &base, &mid).unwrap()[0]), to_binary, "a diff");
    assert_eq!(shape(&diff(&at, repo, &base, &end).unwrap()[0]), (s("one\n"), s("two\n"), false, false, 1, 1), "a diff over both: text");
    // The last text edit not committed: its text is there, its id is git's to give.
    sh(repo, &["reset", "-q", &mid]);
    let now = live_in(&at, repo).unwrap();
    assert_eq!(now.iter().map(shape).collect::<Vec<_>>(), [to_text]);
    assert!(is_null(&now[0].after_id), "text: its text stands for its id");
}

/// One file git cannot read (not allowed, gone) leaves the others: git lists it as changed,
/// so it is there, unhashed; every other change keeps what was read of it.
#[test]
fn one_unreadable_file_leaves_the_others() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    sh(repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("b.bin"), [0u8, 1]).unwrap();
    std::fs::write(repo.join("c.bin"), [0u8, 1]).unwrap();
    write(repo, "t", "b\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::fs::write(repo.join("b.bin"), [0u8, 2]).unwrap();
    std::fs::write(repo.join("c.bin"), [0u8, 3]).unwrap();
    write(repo, "t", "c\n");
    let hashed = String::from_utf8(Command::new("git").arg("-C").arg(repo).args(["hash-object", "c.bin"]).output().unwrap().stdout).unwrap().trim().to_string();
    std::fs::set_permissions(repo.join("b.bin"), std::fs::Permissions::from_mode(0o000)).unwrap();
    let unreadable = std::fs::read(repo.join("b.bin")).is_err();
    let now = live_in(&at, repo);
    std::fs::set_permissions(repo.join("b.bin"), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(unreadable, "the test needs a file it cannot read (not run as root)");
    let mut now: Vec<_> = now.unwrap().into_iter().map(|f| (f.path, f.status, f.after, if is_null(&f.after_id) { String::new() } else { f.after_id })).collect();
    now.sort();
    let s = |x: &str| x.to_string();
    assert_eq!(now, vec![(s("b.bin"), s("M"), None, s("")), (s("c.bin"), s("M"), None, hashed), (s("t"), s("M"), Some(s("c\n")), s(""))]);
}

/// A file or a binary file made a submodule (git: a type change) is the pointer: no line
/// counts, as every pointer's change, never a binary one; the regular side keeps its text,
/// so it chains with the commits around it.
#[test]
fn a_file_made_a_submodule_is_the_pointer() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "f", "one\n");
    std::fs::write(repo.join("b.bin"), [0u8, 1]).unwrap();
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    let base = rev(repo, "HEAD");
    sh(repo, &["rm", "-q", "--cached", "f", "b.bin"]);
    sh(repo, &["update-index", "--add", "--cacheinfo", &format!("160000,{base},f"), "--cacheinfo", &format!("160000,{base},b.bin")]);
    sh(repo, &["commit", "-q", "-m", "submodules"]);
    let head = rev(repo, "HEAD");
    let shape = |files: Vec<FileChange>| {
        let mut f: Vec<_> = files.into_iter().map(|f| (f.path, f.status, f.add, f.del, f.before, f.after, f.before_binary, f.after_mode, f.after_id)).collect();
        f.sort();
        f
    };
    let s = |x: &str| x.to_string();
    // A type change: git's "T", kept (a file made a submodule is not a modified file).
    let want = vec![(s("b.bin"), s("T"), 0, 0, None, None, true, s("160000"), base.clone()), (s("f"), s("T"), 0, 0, Some(s("one\n")), None, false, s("160000"), base.clone())];
    assert_eq!(shape(commits(&at, repo, std::slice::from_ref(&head)).unwrap().remove(0).files), want, "at once");
    assert_eq!(shape(commit(&at, repo, &head).unwrap().files), want, "one by one");
    assert_eq!(shape(diff(&at, repo, &base, &head).unwrap()), want, "a diff");
}

/// In a SHA-256 repository git's placeholder for what it has not hashed is 64 zeros: the
/// uncommitted binary file still gets the id git would give it, the moved submodule the
/// commit its checkout is at.
#[test]
fn sha256_placeholders_are_resolved_too() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    sh(repo, &["init", "-q", "-b", "main", "--object-format=sha256"]);
    let inner = repo.join("inner");
    std::fs::create_dir(&inner).unwrap();
    sh(&inner, &["init", "-q", "-b", "main", "--object-format=sha256"]);
    write(&inner, "a", "1\n");
    sh(&inner, &["add", "."]);
    sh(&inner, &["commit", "-q", "-m", "i1"]);
    let i1 = rev(&inner, "HEAD");
    write(&inner, "a", "2\n");
    sh(&inner, &["commit", "-q", "-am", "i2"]);
    std::fs::write(repo.join("b.bin"), [0u8, 1]).unwrap();
    sh(repo, &["add", "b.bin", "inner"]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::fs::write(repo.join("b.bin"), [0u8, 2]).unwrap();
    sh(&inner, &["checkout", "-q", &i1]);
    let hashed = String::from_utf8(Command::new("git").arg("-C").arg(repo).args(["hash-object", "b.bin"]).output().unwrap().stdout).unwrap().trim().to_string();
    assert_eq!(hashed.len(), 64);
    let mut now: Vec<_> = live_in(&at, repo).unwrap().into_iter().map(|f| (f.path, f.after_id)).collect();
    now.sort();
    assert_eq!(now, vec![("b.bin".to_string(), hashed), ("inner".to_string(), i1)]);
}

/// A repository with a submodule checkout at `module` moved off its committed pointer, and
/// an unrelated text edit in `other.txt`; the commit the checkout is at.
fn moved_submodule(repo: &Path, module: &str) -> String {
    sh(repo, &["init", "-q", "-b", "main"]);
    let inner = repo.join(module);
    std::fs::create_dir(&inner).unwrap();
    sh(&inner, &["init", "-q", "-b", "main"]);
    write(&inner, "a", "1\n");
    sh(&inner, &["add", "."]);
    sh(&inner, &["commit", "-q", "-m", "i1"]);
    let i1 = rev(&inner, "HEAD");
    write(&inner, "a", "2\n");
    sh(&inner, &["commit", "-q", "-am", "i2"]);
    write(repo, "other.txt", "o\n");
    sh(repo, &["-c", "advice.addEmbeddedRepo=false", "add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    sh(&inner, &["checkout", "-q", &i1]);
    write(repo, "other.txt", "o2\n");
    i1
}

/// What `git diff HEAD --no-renames --name-only -z` gives, sorted: names as git has them.
fn git_changed(repo: &Path) -> Vec<String> {
    let out = Command::new("git").arg("-C").arg(repo).args(["diff", "HEAD", "--no-renames", "--name-only", "-z"]).output().unwrap().stdout;
    let mut names: Vec<String> = out.split(|b| *b == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8(s.to_vec()).unwrap()).collect();
    names.sort();
    names
}

/// A name may carry a line break (here a submodule's checkout and a text file whose names
/// start with one): it is the name git has, read NUL-separated, never trimmed or split, so
/// the pointer is where that checkout is, the file's committed text is its own, and its
/// lines count in the tree.
#[test]
fn a_name_with_a_line_break_is_the_name_git_has() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    write(repo, "\nnote.txt", "n\n");
    let i1 = moved_submodule(repo, "\nmodule");
    write(repo, "\nnote.txt", "n2\n");
    assert_eq!(git_changed(repo), ["\nmodule", "\nnote.txt", "other.txt"]);
    let mut now: Vec<_> = live_in(&at, repo).unwrap().into_iter().map(|f| (f.path, f.before, f.after, f.after_id)).collect();
    now.sort();
    let s = |x: &str| x.to_string();
    let unhashed = s(NULL);
    assert_eq!(now, vec![(s("\nmodule"), None, None, i1), (s("\nnote.txt"), Some(s("n\n")), Some(s("n2\n")), unhashed.clone()), (s("other.txt"), Some(s("o\n")), Some(s("o2\n")), unhashed)]);
    let t = tree(&at, repo).unwrap();
    assert_eq!((t.files, t.loc), (3, 2), "the checkout (no lines), \\nnote.txt and other.txt (a line each)");
}

/// A submodule checkout gone between git listing the changes and reading where it is (moved
/// away during the scan) leaves that pointer unknown, as git has not named it; the other
/// changes keep what was read of them.
#[test]
fn a_checkout_gone_during_the_scan_leaves_the_others() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    moved_submodule(&repo, "module");
    let (pointer, other) = (rev(&repo, "HEAD:module"), rev(&repo, "HEAD:other.txt"));
    assert_eq!(git_changed(&repo), ["module", "other.txt"]);
    // An ssh stand-in that runs each command line in a shell and, right after git lists the
    // changes, moves the checkout away.
    let away = tmp.path().join("away");
    let script = format!(
        "while [ \"$1\" != \"--\" ]; do shift; done\nshift; shift\nsh -c \"$1\"; code=$?\ncase \"$1\" in *\"'diff' 'HEAD'\"*) mv '{}' '{}';; esac\nexit $code\n",
        repo.join("module").display(),
        away.display()
    );
    let fake = fake_ssh(tmp.path(), &script);
    let at = Runner::Ssh { program: "/bin/sh".into(), options: vec![fake], target: "box".into() };
    let now = live_in(&at, &repo);
    assert!(away.exists(), "the checkout was moved during the scan: {:?}", now.as_ref().err());
    let mut now: Vec<_> = now.unwrap().into_iter().map(|f| (f.path, f.after, f.before_id, is_null(&f.after_id))).collect();
    now.sort();
    let s = |x: &str| x.to_string();
    assert_eq!(now, vec![(s("module"), None, pointer, true), (s("other.txt"), Some(s("o2\n")), other, true)]);
}

/// An ssh stand-in, `script`, written in `dir`; its path, to be run by `/bin/sh` (the
/// runner's program) and never executed itself. Linux refuses to execute a file that some
/// process holds open for writing (ETXTBSY): a child forked by another test of this process
/// between the write's open and its close keeps the descriptor until that child's own exec,
/// and the stand-in's start then fails now and then.
fn fake_ssh(dir: &Path, script: &str) -> String {
    let fake = dir.join("fake-ssh");
    std::fs::write(&fake, script).unwrap();
    fake.to_string_lossy().into_owned()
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
    let at = Runner::Local;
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
    let side_merge = rev(repo, "HEAD");
    let base_at = merge_base(&at, repo, "main", "feature").unwrap().unwrap();
    assert_eq!(base_at, rev(repo, "main"), "they meet where side left main");
    let names = |from: &str| {
        let mut n: Vec<String> = diff(&at, repo, from, "feature").unwrap().into_iter().map(|f| f.path).collect();
        n.sort();
        n
    };
    assert_eq!(names(&base_at), git_names(repo, &["main...feature"]));
    assert_eq!(names(&base_at), ["feature.txt", "side.txt"]);
    let read = commits(&at, repo, std::slice::from_ref(&side_merge)).unwrap();
    assert!(read[0].merge);
    assert!(!brings_base(&at, repo, &read[0], &base_at).unwrap(), "side is not the base");
    // The base itself merged in.
    sh(repo, &["switch", "-q", "main"]);
    write(repo, "base-two.txt", "two\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Base two"]);
    sh(repo, &["switch", "-q", "feature"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Sync\n\nTask: u1#3", "main"]);
    let sync = commits(&at, repo, &[rev(repo, "HEAD")]).unwrap().remove(0);
    let base_at = merge_base(&at, repo, "main", "feature").unwrap().unwrap();
    assert!(brings_base(&at, repo, &sync, &base_at).unwrap());
    assert!(!brings_base(&at, repo, &read[0], &base_at).unwrap());
    assert_eq!(names(&base_at), git_names(repo, &["main...feature"]));
    // The base's upstream ahead of it and merged into the branch: they meet there.
    sh(repo, &["switch", "-q", "-c", "up", "main"]);
    write(repo, "up.txt", "up\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Upstream"]);
    sh(repo, &["branch", "-q", "--set-upstream-to=up", "main"]);
    sh(repo, &["switch", "-q", "feature"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Upstream in", "up"]);
    assert_eq!(merge_base(&at, repo, "main", "feature").unwrap().unwrap(), rev(repo, "up"));
}

/// A branch merged into its base meets it, as before that merge, where it did then: a merge
/// of another branch it holds stays that branch's work once the base has it too. Merged by a
/// fast-forward, where the base stood before is not known.
#[test]
fn a_merged_branch_meets_its_base_as_before() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    let at = Runner::Local;
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "root.txt", "root\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "root"]);
    sh(repo, &["switch", "-q", "-c", "feature"]);
    write(repo, "feature.txt", "own\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Own\n\nTask: u1#1"]);
    sh(repo, &["switch", "-q", "-c", "side", "main"]);
    write(repo, "side.txt", "side work\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "Side"]);
    sh(repo, &["switch", "-q", "feature"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Bring side in\n\nTask: u1#2", "side"]);
    let tip = rev(repo, "feature");
    let side_merge = commits(&at, repo, std::slice::from_ref(&tip)).unwrap().remove(0);
    let before = merge_base(&at, repo, "main", "feature").unwrap().unwrap();
    assert!(!brings_base(&at, repo, &side_merge, &before).unwrap());
    assert_eq!(base_before(&at, repo, "main", &tip).unwrap(), None, "not merged yet");
    sh(repo, &["switch", "-q", "main"]);
    sh(repo, &["merge", "-q", "--no-ff", "-m", "Merge the unit", "feature"]);
    // Now the base has side too; as it stood before, it did not.
    assert!(brings_base(&at, repo, &side_merge, &merge_base(&at, repo, "main", &tip).unwrap().unwrap()).unwrap());
    let then = base_before(&at, repo, "main", &tip).unwrap().unwrap();
    assert_eq!(then, before);
    assert!(!brings_base(&at, repo, &side_merge, &then).unwrap());
    // A fast-forward leaves no trace of where the base stood.
    sh(repo, &["switch", "-q", "-c", "ff", "main"]);
    write(repo, "more.txt", "more\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "More"]);
    sh(repo, &["switch", "-q", "main"]);
    sh(repo, &["merge", "-q", "--ff-only", "ff"]);
    assert_eq!(base_before(&at, repo, "main", &rev(repo, "ff")).unwrap(), None);
}

/// A work tree read again with what was read before: only files whose git entry, size or
/// modification time changed are read; names only, no file is read, and counts stay where
/// they were known; texts, the same as a read from nothing.
#[test]
fn a_work_tree_read_again_reads_only_what_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    write(repo, "b.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    write(repo, "a.txt", "one\ntwo\n");
    write(repo, "b.txt", "one\ntwo\n");
    write(repo, "new.txt", "new\n");
    let at = Runner::Local;
    let mut known = Known::default();
    let first = live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 3);
    assert_eq!(first, live_in(&at, repo).unwrap(), "a read with nothing known is the plain read");
    let again = live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 3, "nothing changed: nothing read");
    assert_eq!(again, first);
    // One file changed (its size too, so no clock decides): that one is read again.
    write(repo, "b.txt", "one\ntwo\nthree\n");
    let after = live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 4);
    assert_eq!(after, live_in(&at, repo).unwrap());
    // Names only: nothing read; the files known keep their counts, and give no texts.
    write(repo, "a.txt", "changed\n");
    let names = live_with(&at, repo, &mut known, &Want::Names(Default::default())).unwrap();
    assert_eq!(known.reads, 4);
    let shape: Vec<_> = names.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.add, f.del, f.uncounted, f.before.is_some() || f.after.is_some())).collect();
    assert_eq!(shape, [("a.txt", "M", 0, 0, true, false), ("b.txt", "M", 2, 0, false, false), ("new.txt", "A", 1, 0, false, false)]);
    // Names, and an id where it is wanted: hashed by git, nothing read here.
    let ids = live_with(&at, repo, &mut known, &Want::Names(["a.txt".to_string()].into())).unwrap();
    let out = Command::new("git").arg("-C").arg(repo).args(["hash-object", "a.txt"]).output().unwrap();
    assert_eq!(ids[0].after_id, String::from_utf8_lossy(&out.stdout).trim());
    assert!(is_null(&ids[1].after_id) && is_null(&ids[2].after_id));
    assert_eq!(known.reads, 4);
    // Read with texts again: only the file not held with its texts is read; all as from nothing.
    assert!(known.with_texts(&names).is_none());
    let full = live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 5);
    assert_eq!(full, live_in(&at, repo).unwrap());
    assert_eq!(known.with_texts(&names), Some(full.clone()), "every file held with its texts");
    // Texts let go of: read again with texts, each.
    known.drop_texts();
    assert!(!known.has_texts());
    live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 8);
    // A path a change was seen at is read again, whatever its stat.
    known.forget(["b.txt"]);
    live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 9);
    // A file committed is no longer changed: forgotten.
    sh(repo, &["add", "a.txt"]);
    sh(repo, &["commit", "-q", "-m", "a"]);
    let paths: Vec<_> = live_with(&at, repo, &mut known, &Want::Texts).unwrap().into_iter().map(|f| f.path).collect();
    assert_eq!(paths, ["b.txt", "new.txt"]);
    assert_eq!(known.reads, 9);
}

/// A file written again with its size and modification time kept (a copy or sync that keeps
/// times) is a new file to the cache: its change time moved, which no one sets back; one
/// replaced by another (a new inode) likewise.
#[test]
fn a_rewrite_that_keeps_size_and_time_is_read_again() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "a.txt", "one\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    write(repo, "a.txt", "two\n");
    let at = Runner::Local;
    let mut known = Known::default();
    live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    let file = repo.join("a.txt");
    let kept = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&file, "six\n").unwrap();
    std::fs::File::options().write(true).open(&file).unwrap().set_modified(kept).unwrap();
    let now = live_with(&at, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(now[0].after.as_deref(), Some("six\n"));
    // Replaced by another file of the same size, its time set back.
    let next = repo.join("next");
    std::fs::write(&next, "ten\n").unwrap();
    std::fs::File::options().write(true).open(&next).unwrap().set_modified(kept).unwrap();
    std::fs::rename(&next, &file).unwrap();
    assert_eq!(live_with(&at, repo, &mut known, &Want::Texts).unwrap()[0].after.as_deref(), Some("ten\n"));
}

/// A symlink's id is that of where it points (its own text, as git stores a link), read for
/// its names or with texts alike: never the file it points to, which may be large or elsewhere.
#[test]
fn a_symlinks_id_is_its_own_text() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "first", "file bytes\n");
    std::os::unix::fs::symlink("first", repo.join("link")).unwrap();
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    std::fs::remove_file(repo.join("link")).unwrap();
    std::os::unix::fs::symlink("second", repo.join("link")).unwrap();
    let names = live_with(&Runner::Local, repo, &mut Known::default(), &Want::Names(["link".to_string()].into())).unwrap();
    let out = Command::new("git").arg("-C").arg(repo).args(["hash-object", "--stdin"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    use std::io::Write;
    out.stdin.as_ref().unwrap().write_all(b"second").unwrap();
    let want = String::from_utf8(out.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(names[0].after_id, want.trim());
    let full = live_in(&Runner::Local, repo).unwrap();
    assert_eq!(full[0].after.as_deref(), Some("second"), "the text is where it points, as with names");
}

/// A change whose committed side is over the size limit (the file shrunk or deleted) is named
/// and uncounted, as one whose work-tree side is: the committed side is never cat-filed, and
/// a read with texts lists the same files as one with names.
#[test]
fn a_large_committed_side_is_not_read() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    for name in ["deleted.txt", "shrunk.txt"] {
        std::fs::write(repo.join(name), vec![b'a'; 512 * 1024 + 1]).unwrap();
    }
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "large"]);
    std::fs::remove_file(repo.join("deleted.txt")).unwrap();
    write(repo, "shrunk.txt", "small\n");
    let mut known = Known::default();
    let full = live_with(&Runner::Local, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 0);
    let shape: Vec<_> = full.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.uncounted, f.before.is_some(), f.after.is_some())).collect();
    assert_eq!(shape, [("deleted.txt", "D", true, false, false), ("shrunk.txt", "M", true, false, false)]);
    let names = live_with(&Runner::Local, repo, &mut Known::default(), &Want::Names(Default::default())).unwrap();
    assert_eq!(names, full);
}

/// A work-tree file over the size limit is never read, cat-filed or hashed: listed by its
/// name, without counts, tracked or not, text or binary.
#[test]
fn a_large_work_tree_file_is_not_read() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    sh(repo, &["init", "-q", "-b", "main"]);
    write(repo, "big.txt", "small\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "base"]);
    let big = "line\n".repeat(120_000);
    write(repo, "big.txt", &big);
    let mut bin = vec![0u8; 600 * 1024];
    bin[0] = 1;
    std::fs::write(repo.join("new.bin"), &bin).unwrap();
    let mut known = Known::default();
    let now = live_with(&Runner::Local, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 0);
    let shape: Vec<_> = now.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.uncounted, f.before.is_some(), f.after.is_some(), is_null(&f.after_id))).collect();
    assert_eq!(shape, [("big.txt", "M", true, false, false, true), ("new.bin", "A", true, false, false, true)]);
    live_with(&Runner::Local, repo, &mut known, &Want::Texts).unwrap();
    assert_eq!(known.reads, 0, "nor read later");
}

/// Which changed paths git ignores: those `.gitignore` names, not a tracked file in an ignored
/// folder.
#[test]
fn ignored_paths_are_what_gitignore_says() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().canonicalize().unwrap();
    sh(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, ".gitignore", "build/\n*.log\n");
    write(&repo, "build/kept.txt", "tracked\n");
    sh(&repo, &["add", "-f", "."]);
    sh(&repo, &["commit", "-q", "-m", "base"]);
    let paths: Vec<_> = ["build/out.o", "build/kept.txt", "run.log", "src/a.rs"].iter().map(|p| repo.join(p)).collect();
    let mut got: Vec<_> = ignored(&Runner::Local, &repo, &paths).unwrap().into_iter().map(|p| p.strip_prefix(&repo).unwrap().to_string_lossy().into_owned()).collect();
    got.sort();
    assert_eq!(got, ["build/out.o", "run.log"]);
    assert!(ignored(&Runner::Local, &repo, &[repo.join("src/a.rs")]).unwrap().is_empty());
}

/// A read happens in its place and nowhere above it: a place that is no repository (its .git
/// gone) inside another repository reads nothing of that one. Only `toplevel`, which finds
/// the place a path is in, looks above.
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
    let at = Runner::Local;
    let hash = resolve(&at, &outer, "feat/x").unwrap();
    assert!(resolve(&at, &inner, "feat/x").is_err());
    assert!(!has_rev(&at, &inner, "feat/x"));
    assert!(tree(&at, &inner).is_err());
    // A failed read is never an answer: the patch-id pipeline fails with either of its gits.
    assert!(patch_ids(&at, &inner, std::slice::from_ref(&hash)).is_err());
    assert!(patch_id(&at, &inner, &hash).is_err());
    let gone = "0123456789012345678901234567890123456789".to_string();
    assert!(patch_ids(&at, &outer, &[hash.clone(), gone.clone()]).is_err(), "a commit that cannot be read");
    assert!(patch_id(&at, &outer, &gone).is_err(), "a commit that cannot be read");
    assert_eq!(patch_ids(&at, &outer, std::slice::from_ref(&hash)).unwrap().len(), 1, "a commit that can");
    assert_eq!(std::fs::canonicalize(toplevel(&at, &inner).unwrap()).unwrap(), std::fs::canonicalize(&outer).unwrap());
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
    let at = Runner::Local;
    assert!(merge_base(&at, repo, "--octopus", "f").is_err());
    assert!(merge_base(&at, repo, "main", "--octopus").is_err());
    assert!(resolve(&at, repo, "--all").is_err());
    assert!(!has_rev(&at, repo, "--all"));
    assert!(is_ancestor(&at, repo, "main", "--octopus").is_err());
    assert!(names(&at, repo, "--octopus", "f").is_err());
    assert_eq!(merge_base(&at, repo, "main", "f").unwrap(), Some(resolve(&at, repo, "main").unwrap()));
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
    let at = Runner::Local;
    let root = resolve(&at, repo, "HEAD").unwrap();
    let mut made = vec![];
    for n in 0..5 {
        write(repo, "a.txt", &format!("{n}\n"));
        sh(repo, &["commit", "-q", "-am", &format!("c{n}")]);
        made.push(resolve(&at, repo, "HEAD").unwrap());
    }
    assert_eq!(changed_in(&at, repo, &made[0]).unwrap(), changed(&at, repo, &root, &made[0]).unwrap());
    assert_eq!(changed_in(&at, repo, &root).unwrap().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    let got: Vec<String> = newest(&at, repo, &root, &made[4], 3).unwrap().into_iter().map(|n| n.hash).collect();
    assert_eq!(got, [made[4].clone(), made[3].clone(), made[2].clone()]);
    assert_eq!(newest(&at, repo, &root, &made[4], 10).unwrap().len(), 5);
}

/// A stand-in for ssh that runs each command here and watches it: every command, one line
/// each, in `ran`; what each `cat-file --batch` was asked to read, in `read`.
fn watching(dir: &Path) -> (Runner, std::path::PathBuf, std::path::PathBuf) {
    let (ran, read) = (dir.join("ran.log"), dir.join("read.log"));
    let script = format!(
        "while [ \"$1\" != \"--\" ]; do shift; done\nshift; shift\nprintf '%s\\n' \"$1\" >> '{}'\ncase \"$1\" in *\"'--batch'\"*) tee -a '{}' | sh -c \"$1\";; *) exec sh -c \"$1\";; esac\n",
        ran.display(),
        read.display()
    );
    let fake = fake_ssh(dir, &script);
    (Runner::Ssh { program: "/bin/sh".into(), options: vec![fake, "-o".into(), "BatchMode=yes".into()], target: "box".into() }, ran, read)
}

fn lines(p: &Path) -> Vec<String> {
    std::fs::read_to_string(p).unwrap_or_default().lines().map(str::to_string).collect()
}

/// The read is bound to the place itself, whatever its path holds: a place inside a folder
/// whose name has a colon, with no repository of its own, reads nothing of the repository
/// around it; a place with an empty .git is none either. A linked work tree and a bare
/// repository are places, here and over ssh.
#[test]
fn a_place_is_read_as_itself_whatever_its_path() {
    let tmp = tempfile::tempdir().unwrap();
    let outer = tmp.path().join("with:colon");
    std::fs::create_dir(&outer).unwrap();
    sh(&outer, &["init", "-q", "-b", "main"]);
    write(&outer, "a.txt", "one\n");
    sh(&outer, &["add", "."]);
    sh(&outer, &["commit", "-q", "-m", "base"]);
    let head = resolve(&Runner::Local, &outer, "main").unwrap();
    let inner = outer.join("inner");
    std::fs::create_dir(&inner).unwrap();
    let empty = outer.join("empty");
    std::fs::create_dir_all(empty.join(".git")).unwrap();
    sh(&outer, &["worktree", "add", "-q", "-b", "w", tmp.path().join("linked:tree").to_str().unwrap()]);
    let bare = tmp.path().join("bare:repo.git");
    assert!(Command::new("git").args(["clone", "-q", "--bare"]).arg(&outer).arg(&bare).status().unwrap().success());
    let (ssh, _, _) = watching(tmp.path());
    for at in [Runner::Local, ssh] {
        assert!(resolve(&at, &inner, "main").is_err(), "{at:?}");
        assert!(resolve(&at, &empty, "main").is_err(), "{at:?}");
        assert!(tree(&at, &inner).is_err(), "{at:?}");
        assert!(patch_ids(&at, &inner, std::slice::from_ref(&head)).is_err(), "{at:?}");
        assert!(patch_id(&at, &inner, &head).is_err(), "{at:?}");
        assert_eq!(resolve(&at, &tmp.path().join("linked:tree"), "w").unwrap(), head);
        assert_eq!(resolve(&at, &bare, "main").unwrap(), head);
        assert_eq!(std::fs::canonicalize(toplevel(&at, &inner).unwrap()).unwrap(), std::fs::canonicalize(&outer).unwrap());
    }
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    let before = changed(&at, repo, &from, &to).unwrap();
    sh(repo, &["switch", "-q", "--orphan", "other"]);
    write(repo, "0.txt", "zero\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "other"]);
    sh(repo, &["replace", &to, "HEAD"]);
    assert_eq!(changed(&at, repo, &from, &to).unwrap(), before);
    assert_eq!(resolve(&at, repo, &to).unwrap(), to);
}

/// An upstream that does not resolve is no upstream: a tracking branch pruned since, and the
/// squash is still found on the local base.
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
    let at = Runner::Local;
    let fork = resolve(&at, repo, "main").unwrap();
    sh(repo, &["switch", "-q", "-c", "f"]);
    write(repo, "f1.rs", "1\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "One"]);
    sh(repo, &["switch", "-q", "main"]);
    sh(repo, &["merge", "-q", "--squash", "f"]);
    sh(repo, &["commit", "-q", "-m", "squashed"]);
    let squash = resolve(&at, repo, "main").unwrap();
    sh(repo, &["update-ref", "-d", "refs/remotes/origin/main"]);
    assert_eq!(squashed(&at, repo, "main", "f", &fork).unwrap(), Some(("main".into(), squash)));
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    let list = changed(&at, repo, &from, &to).unwrap();
    let id = &list[0].ids[1];
    std::fs::remove_file(repo.join(".git/objects").join(&id[..2]).join(&id[2..])).unwrap();
    assert!(patches(&at, repo, Diffed::Range { from: &from, to: &to }, &list, 0, 50, 4 << 20).is_err());
    assert!(whole(&at, repo, Diffed::Range { from: &from, to: &to }, &list, 0).is_err());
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
    let at = Runner::Local;
    let from = resolve(&at, repo, "HEAD").unwrap();
    sh(repo, &["switch", "-q", "-c", "side"]);
    write(repo, "s.txt", "s\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "side"]);
    let side = resolve(&at, repo, "HEAD").unwrap();
    sh(repo, &["switch", "-q", "main"]);
    let mut made = vec![];
    for n in 1..=30 {
        write(repo, "a.txt", &format!("{n}\n"));
        sh(repo, &["commit", "-q", "-am", &format!("c{n}")]);
        made.push(resolve(&at, repo, "HEAD").unwrap());
    }
    sh(repo, &["merge", "-q", "--no-edit", "side"]);
    let to = resolve(&at, repo, "HEAD").unwrap();
    assert!(in_range(&at, repo, &from, &to, &made[0]).unwrap());
    assert!(in_range(&at, repo, &from, &to, &to).unwrap());
    assert!(!in_range(&at, repo, &from, &to, &from).unwrap());
    assert!(!in_range(&at, repo, &from, &to, &side).unwrap(), "not on the first-parent line");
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
    let at = Runner::Local;
    let root = resolve(&at, repo, "HEAD").unwrap();
    assert_eq!(root.len(), 64);
    assert_eq!(changed_in(&at, repo, &root).unwrap().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    sh(repo, &["switch", "-q", "-c", "side"]);
    write(repo, "s.txt", "s\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "side"]);
    sh(repo, &["switch", "-q", "main"]);
    write(repo, "m.txt", "m\n");
    sh(repo, &["add", "."]);
    sh(repo, &["commit", "-q", "-m", "main"]);
    sh(repo, &["merge", "-q", "--no-edit", "side"]);
    let merge = resolve(&at, repo, "HEAD").unwrap();
    assert_eq!(changed_in(&at, repo, &merge).unwrap().iter().map(|r| r.path.as_str()).collect::<Vec<_>>(), ["s.txt"]);
}

/// A stored name is turned into an id once, and only the id is used after: every git call
/// that names the base is a `rev-parse`, and all of them come before any other call.
#[test]
fn a_stored_name_is_used_only_to_find_its_id() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("r");
    std::fs::create_dir(&repo).unwrap();
    sh(&repo, &["init", "-q", "-b", "trunk"]);
    write(&repo, "shared.rs", "a\n");
    sh(&repo, &["add", "."]);
    sh(&repo, &["commit", "-q", "-m", "base"]);
    let fork = resolve(&Runner::Local, &repo, "trunk").unwrap();
    sh(&repo, &["switch", "-q", "-c", "f"]);
    write(&repo, "f1.rs", "1\n");
    sh(&repo, &["add", "."]);
    sh(&repo, &["commit", "-q", "-m", "One"]);
    let tip = resolve(&Runner::Local, &repo, "f").unwrap();
    sh(&repo, &["switch", "-q", "trunk"]);
    sh(&repo, &["merge", "-q", "--no-ff", "--no-edit", "f"]);
    let (at, ran, _) = watching(tmp.path());
    let only_to_find = |what: &str| {
        let calls = lines(&ran);
        let first_other = calls.iter().position(|c| !c.contains("'rev-parse'")).unwrap_or(calls.len());
        for (k, c) in calls.iter().enumerate().filter(|(_, c)| c.contains("trunk")) {
            assert!(c.contains("'rev-parse'") && k < first_other, "{what}: {c}");
        }
        std::fs::remove_file(&ran).unwrap();
    };
    base_before(&at, &repo, "trunk", &tip).unwrap();
    only_to_find("base_before");
    squashed(&at, &repo, "trunk", "f", &fork).unwrap();
    only_to_find("squashed");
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    let range = patches(&at, repo, Diffed::Range { from: &from, to: &to }, &changed(&at, repo, &from, &to).unwrap(), 0, 50, 4 << 20).unwrap();
    let own = patches(&at, repo, Diffed::Commit(&to), &changed_in(&at, repo, &to).unwrap(), 0, 50, 4 << 20).unwrap();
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
    let at = Runner::Local;
    let own = |rev: &str| {
        let c = resolve(&at, repo, rev).unwrap();
        patches(&at, repo, Diffed::Commit(&c), &changed_in(&at, repo, &c).unwrap(), 0, 50, 4 << 20).unwrap()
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
    let at = Runner::Local;
    let to = resolve(&at, repo, "HEAD").unwrap();
    let list = changed_in(&at, repo, &to).unwrap();
    let paths = |most: usize, bytes: u64| patches(&at, repo, Diffed::Commit(&to), &list, 0, most, bytes).unwrap().into_iter().map(|f| f.path).collect::<Vec<_>>();
    assert_eq!(paths(2, 1 << 20), ["a.txt", "b.txt"]);
    assert_eq!(paths(50, 22), ["a.txt", "b.txt"], "11 bytes a text");
    assert_eq!(paths(50, 0), ["a.txt"], "at least one");
    assert_eq!(patches(&at, repo, Diffed::Commit(&to), &list, 2, 50, 1 << 20).unwrap()[0].path, "c.txt");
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    let read = |of: Diffed<'_>, list: Vec<Raw>| whole(&at, repo, of, &list, list.iter().position(|e| e.path == path).unwrap()).unwrap();
    let range = read(Diffed::Range { from: &from, to: &to }, changed(&at, repo, &from, &to).unwrap());
    let own = read(Diffed::Commit(&to), changed_in(&at, repo, &to).unwrap());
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    for (of, list) in [(Diffed::Range { from: &from, to: &to }, changed(&at, repo, &from, &to).unwrap()), (Diffed::Commit(&to), changed_in(&at, repo, &to).unwrap())] {
        assert_eq!(list.iter().map(|e| (e.path.as_str(), e.exact)).collect::<Vec<_>>(), vec![("ok.txt", true), ("same\u{fffd}.txt", false)]);
        let files = patches(&at, repo, of, &list, 0, 50, 4 << 20).unwrap();
        assert_eq!(files.iter().map(|f| (f.path.as_str(), f.omitted, f.patch.is_some())).collect::<Vec<_>>(), vec![("ok.txt", false, true), ("same\u{fffd}.txt", true, false)]);
        let whole = whole(&at, repo, of, &list, 1).unwrap();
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    for (of, list) in [(Diffed::Range { from: &from, to: &to }, changed(&at, repo, &from, &to).unwrap()), (Diffed::Commit(&to), changed_in(&at, repo, &to).unwrap())] {
        let names: Vec<(&str, &str)> = list.iter().map(|e| (e.path.as_str(), e.status.as_str())).collect();
        assert_eq!(names, vec![("a", "D"), ("a.txt", "M"), ("a/big", "A"), ("a/small", "A"), ("b", "A"), ("b/x", "D")]);
        let files = patches(&at, repo, of, &list, 0, 50, 4 << 20).unwrap();
        let read: Vec<(&str, bool)> = files.iter().map(|f| (f.path.as_str(), f.omitted)).collect();
        assert_eq!(read, vec![("a", false), ("a.txt", false), ("a/big", true), ("a/small", false), ("b", false), ("b/x", false)]);
        // What git wrote: each file's own patch, the 700,000 bytes nowhere.
        let wrote: usize = files.iter().filter_map(|f| f.patch.as_ref()).map(String::len).sum();
        assert!(wrote < 2_000, "{wrote} bytes of patch");
        assert!(files[0].patch.as_ref().unwrap().contains("-file a") && !files[0].patch.as_ref().unwrap().contains("small"));
        // A window that ends between a file and its folder, and one that begins inside it.
        assert_eq!(patches(&at, repo, of, &list, 0, 1, 4 << 20).unwrap().iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["a"]);
        assert_eq!(patches(&at, repo, of, &list, 3, 2, 4 << 20).unwrap().iter().map(|f| (f.path.as_str(), f.omitted)).collect::<Vec<_>>(), vec![("a/small", false), ("b", false)]);
        for k in [0, 4] {
            let w = whole(&at, repo, of, &list, k).unwrap();
            assert!(!w.omitted && w.patch.as_ref().unwrap().matches("diff --git").count() == 1, "{w:?}");
        }
    }
    // A name under `a` git cannot be asked by: `a` itself is then not read.
    let blob = Command::new("git").current_dir(repo).args(["hash-object", "-w", "a.txt"]).output().unwrap();
    let info = [format!("100644,{},", String::from_utf8(blob.stdout).unwrap().trim()).as_bytes(), b"a/\xff"].concat();
    assert!(Command::new("git").current_dir(repo).args(["update-index", "--add", "--cacheinfo"]).arg(std::ffi::OsStr::from_bytes(&info)).status().unwrap().success());
    sh(repo, &["commit", "-q", "-m", "a name not UTF-8"]);
    let (from, to) = (resolve(&at, repo, "HEAD~2").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    let list = changed(&at, repo, &from, &to).unwrap();
    let files = patches(&at, repo, Diffed::Range { from: &from, to: &to }, &list, 0, 50, 4 << 20).unwrap();
    assert_eq!(files.iter().map(|f| (f.path.as_str(), f.omitted)).collect::<Vec<_>>(), vec![("a", true), ("a.txt", false), ("a/big", true), ("a/small", false), ("a/\u{fffd}", true), ("b", false), ("b/x", false)]);
    assert!(whole(&at, repo, Diffed::Range { from: &from, to: &to }, &list, 0).unwrap().omitted);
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    let list = changed(&at, repo, &from, &to).unwrap();
    assert_eq!((list.len(), list[0].path.as_str(), list[0].status.as_str()), (4_001, "dir", "D"));
    let of = Diffed::Range { from: &from, to: &to };
    let w = whole(&at, repo, of, &list, 0).unwrap();
    let patch = w.patch.unwrap();
    assert!(patch.contains("-file dir") && patch.matches("diff --git").count() == 1, "{patch}");
    let files = patches(&at, repo, Diffed::Range { from: &from, to: &to }, &list, 0, 2, 4 << 20).unwrap();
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    for (of, list) in [(Diffed::Range { from: &from, to: &to }, changed(&at, repo, &from, &to).unwrap()), (Diffed::Commit(&to), changed_in(&at, repo, &to).unwrap())] {
        assert_eq!(list.iter().map(|e| (e.path.as_str(), e.status.as_str())).collect::<Vec<_>>(), vec![("f", "T"), ("l", "T"), ("s", "T"), ("z", "M")]);
        let files = patches(&at, repo, of, &list, 0, 50, 4 << 20).unwrap();
        let got: Vec<(&str, u32, u32, usize)> = files.iter().map(|f| (f.path.as_str(), f.add, f.del, f.patch.as_deref().unwrap().matches("diff --git ").count())).collect();
        assert_eq!(got, vec![("f", 1, 2, 2), ("l", 1, 1, 2), ("s", 1, 1, 2), ("z", 1, 1, 1)]);
        assert!(files[0].patch.as_deref().unwrap().contains("deleted file mode 100644\n") && files[0].patch.as_deref().unwrap().contains("new file mode 120000\n"));
        assert!(files[2].patch.as_deref().unwrap().contains(&format!("+Subproject commit {}", "1".repeat(40))));
        for k in 0..3 {
            let w = whole(&at, repo, of, &list, k).unwrap();
            assert_eq!((w.omitted, w.add, w.del, w.patch.as_deref().unwrap().matches("diff --git ").count()), (false, files[k].add, files[k].del, 2), "{w:?}");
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
    let at = Runner::Local;
    let (from, to) = (resolve(&at, repo, "HEAD~1").unwrap(), resolve(&at, repo, "HEAD").unwrap());
    let list = changed(&at, repo, &from, &to).unwrap();
    for f in [patches(&at, repo, Diffed::Range { from: &from, to: &to }, &list, 0, 50, 4 << 20).unwrap().remove(0), whole(&at, repo, Diffed::Commit(&to), &list, 0).unwrap()] {
        assert!(f.patch.as_deref().unwrap().contains("\n one\n \n-three\n+three now\n"), "{:?}", f.patch);
    }
}
