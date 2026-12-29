// Real git over local paths, each test with its own repositories in a temporary directory. The
// git is the first on PATH: `PATH=/usr/bin:$PATH cargo test -p workriver-scan mirror::` runs them
// all on another one. A test that must change what a git sees (its HOME, its PATH) runs its body
// in a child of this binary ([`alone`]), since those are the whole process's.
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use super::*;

/// A push with the time a first one has.
fn push(own: &Path, place: &Path, mirror: &Path, line: &str, pair: &Pair, expected: Option<&str>) -> Pushed {
    super::push(own, place, mirror, line, pair, expected, FIRST_PUSH_LIMIT)
}

const L1: &str = "0190a6f0-0000-7000-8000-000000000001";
const L2: &str = "0190a6f0-0000-7000-8000-000000000002";
const REPO: &str = "0190a6f0-0000-7000-8000-0000000000aa";

/// A plain git of the test's own, reading no account's configuration.
fn plain(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_string_lossy().starts_with("GIT_")) {
        c.env_remove(name);
    }
    c.arg("-C").arg(dir).args(args).envs([("GIT_CONFIG_GLOBAL", "/dev/null"), ("GIT_CONFIG_NOSYSTEM", "1"), ("LC_ALL", "C")]);
    for who in ["AUTHOR", "COMMITTER"] {
        c.env(format!("GIT_{who}_NAME"), "agent-a").env(format!("GIT_{who}_EMAIL"), "a@example.invalid");
    }
    c
}

fn sh(dir: &Path, args: &[&str]) -> String {
    said(args, plain(dir, args).output().unwrap())
}

fn said(args: &[&str], out: Output) -> String {
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// `git args` with `input` on its stdin.
fn fed(dir: &Path, args: &[&str], input: &[u8]) -> String {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = plain(dir, args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    said(args, child.wait_with_output().unwrap())
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn script(path: &Path, text: &str) {
    write(path, text);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A new commit on the checked-out branch, `file` holding `text`, whose first line is its message
/// (Linux takes no argument over 128 KiB); its id.
fn commit(repo: &Path, file: &str, text: &str) -> String {
    write(&repo.join(file), text);
    sh(repo, &["add", "-A"]);
    sh(repo, &["commit", "-qm", text.lines().next().unwrap()]);
    sh(repo, &["rev-parse", "HEAD"])
}

fn repository(dir: &Path, format: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    sh(dir, &["init", "-q", "-b", "main", &format!("--object-format={format}")]);
    commit(dir, "a.txt", "one");
    dir.to_path_buf()
}

fn def(branch: &str, base: &str) -> Definition {
    Definition { branch: branch.into(), base: Some(base.into()) }
}

/// The pair a look sees of `of`.
fn seen(place: &Path, of: &Definition) -> Pair {
    match look(place, std::slice::from_ref(of)).unwrap().lines.remove(0) {
        Seen::Pair(p) => p,
        other => panic!("{other:?}"),
    }
}

fn held(mirror: &Path, line: &str) -> Held {
    match pair(mirror, line).unwrap() {
        Holds::Pair(h) => h,
        other => panic!("{other:?}"),
    }
}

/// Waits for `done`, half a minute at most.
fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// One repository `p` with a branch `work` a commit ahead of `main`, and its empty mirror.
struct Rig {
    tmp: tempfile::TempDir,
    place: PathBuf,
    mirror: PathBuf,
}

impl Rig {
    fn new() -> Rig {
        Rig::of("sha1")
    }

    fn of(format: &str) -> Rig {
        let tmp = tempfile::tempdir().unwrap();
        // The scheme of a path with a colon, a quote and a space is still a path.
        let place = repository(&tmp.path().join("q:\"x y/p"), format);
        sh(&place, &["checkout", "-qb", "work"]);
        commit(&place, "a.txt", "two");
        let root = tmp.path().join("mirrors");
        std::fs::create_dir(&root).unwrap();
        make(&root, REPO, if format == "sha1" { Format::Sha1 } else { Format::Sha256 }).unwrap();
        let mirror = root.join(format!("{REPO}.git"));
        Rig { tmp, place, mirror }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    fn push(&self, line: &str, pair: &Pair, expected: Option<&str>) -> Pushed {
        push(&self.path("own"), &self.place, &self.mirror, line, pair, expected)
    }

    /// Looks and pushes `work` against `main` over what the mirror holds; the pair's id.
    fn sent(&self, line: &str) -> String {
        let before = match pair(&self.mirror, line).unwrap() {
            Holds::Pair(h) => Some(h.id),
            _ => None,
        };
        done(self.push(line, &seen(&self.place, &def("work", "main")), before.as_deref()))
    }
}

fn done(pushed: Pushed) -> String {
    match pushed {
        Pushed::Done { id } => id,
        other => panic!("{other:?}"),
    }
}

/// Runs the test `name` once more, alone, in a child of this binary, and there `body` with a
/// directory of its own, which is the child's HOME and whose `bin` is first on its PATH.
fn alone(name: &str, env: &[(&str, &str)], prepare: impl FnOnce(&Path), body: impl FnOnce(&Path)) {
    const DIR: &str = "MIRROR_TEST_DIR";
    if let Ok(dir) = std::env::var(DIR) {
        return body(Path::new(&dir));
    }
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(tmp.path().join("bin")).unwrap();
    prepare(tmp.path());
    let path = format!("{}:{}", tmp.path().join("bin").display(), std::env::var("PATH").unwrap());
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("mirror::tests::{name}"), "--test-threads=1", "--nocapture"])
        .env("PATH", path)
        .env("HOME", tmp.path())
        .envs(env.iter().copied())
        .env(DIR, tmp.path())
        .output()
        .unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("test result: ok. 1 passed"), "{said}");
}

/// Puts a git first on the child's PATH which runs the real one with programs of its own that
/// can be stopped on the way, each once, by a file in `<dir>`: `hold-receive` (the receiving side
/// before it says anything) and `hold-pack` (the sender, its commands sent, after as many bytes of
/// the pack as the file says: a whole one is taken without waiting for its end) wait until `go` is there; both say they wait by renaming the file to
/// `held`. The receiver's process id is in `receiver`. Each call of git is a line of `calls`.
fn stoppable(dir: &Path) {
    let real = String::from_utf8(Command::new("sh").args(["-c", "command -v git"]).output().unwrap().stdout).unwrap();
    let programs = String::from_utf8(Command::new("git").arg("--exec-path").output().unwrap().stdout).unwrap();
    let (real, d, exec) = (real.trim(), dir.display(), dir.join("exec"));
    std::fs::create_dir(&exec).unwrap();
    for f in std::fs::read_dir(programs.trim()).unwrap() {
        let f = f.unwrap();
        if !["git", "git-receive-pack"].contains(&f.file_name().to_str().unwrap()) {
            symlink(f.path(), exec.join(f.file_name())).unwrap();
        }
    }
    let e = exec.display();
    let wait = format!("while [ ! -e '{d}/go' ]; do sleep 0.02; done");
    script(&dir.join("bin/git"), &format!("#!/bin/sh\necho \"$*\" >> '{d}/calls'\nexec '{real}' --exec-path='{e}' \"$@\"\n"));
    script(
        &exec.join("git"),
        &format!("#!/bin/sh\ncase \" $* \" in *\" pack-objects \"*) if mv '{d}/hold-pack' '{d}/taken' 2>/dev/null; then\n  '{real}' --exec-path='{e}' \"$@\" | (head -c $(cat '{d}/taken'); mv '{d}/taken' '{d}/held'; {wait}; cat); exit; fi;; esac\nexec '{real}' --exec-path='{e}' \"$@\"\n"),
    );
    script(
        &exec.join("git-receive-pack"),
        &format!("#!/bin/sh\necho $$ > '{d}/receiver'\nif mv '{d}/hold-receive' '{d}/held' 2>/dev/null; then {wait}; fi\nexec '{real}' --exec-path='{e}' receive-pack \"$@\"\n"),
    );
}

/// Lets what is held go on when a test fails before it does.
struct Go<'a>(&'a Path);

impl Drop for Go<'_> {
    fn drop(&mut self) {
        let _ = std::fs::write(self.0.join("go"), "");
    }
}

// ---- The mirror itself

#[test]
fn a_mirror_is_made_whole_with_its_settings() {
    let tmp = tempfile::tempdir().unwrap();
    make(tmp.path(), REPO, Format::Sha1).unwrap();
    let mirror = tmp.path().join(format!("{REPO}.git"));
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1, "nothing else is left");
    assert!(!mirror.join("hooks").exists());
    assert_eq!(std::fs::metadata(&mirror).unwrap().permissions().mode() & 0o777, 0o700);
    for (name, value) in [("core.logAllRefUpdates", "always"), ("gc.reflogExpire", "never"), ("gc.reflogExpireUnreachable", "never"), ("core.hooksPath", "/dev/null"), ("receive.shallowUpdate", "true"), ("core.bare", "true")] {
        assert_eq!(sh(&mirror, &["config", "--local", name]), value, "{name}");
    }
    assert_eq!(format_of(&mirror), Ok(Format::Sha1));
    assert_eq!(pair(&mirror, L1), Ok(Holds::Nothing));
    assert_eq!(pairs(&mirror), Ok(vec![]));
}

#[test]
fn a_mirror_that_is_there_is_never_replaced() {
    let rig = Rig::new();
    let id = rig.sent(L1);
    let root = rig.mirror.parent().unwrap();
    assert_eq!(make(root, REPO, Format::Sha1), Ok(()));
    assert_eq!(make(root, REPO, Format::Sha256), Err(Reason::OtherFormat));
    assert_eq!(held(&rig.mirror, L1).id, id);
}

#[test]
fn a_mirror_is_made_only_in_a_directory_that_is_there() {
    let tmp = tempfile::tempdir().unwrap();
    let gone = tmp.path().join("disk/mirrors");
    assert_eq!(make(&gone, REPO, Format::Sha1), Err(Reason::NoRoot));
    assert_eq!(make(Path::new("mirrors"), REPO, Format::Sha1), Err(Reason::NoRoot));
    let mirror = gone.join(format!("{REPO}.git"));
    assert_eq!(format_of(&mirror), Err(Reason::NoRoot));
    assert_eq!(pair(&mirror, L1), Err(Reason::NoRoot));
    assert!(!tmp.path().join("disk").exists(), "nothing is made above");
    // A name that is not an id's would leave the directory.
    for id in ["", "..", "../x", "a/b", ".git"] {
        assert!(matches!(make(tmp.path(), id, Format::Sha1), Err(Reason::Other { .. })), "{id:?}");
    }
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn a_link_in_a_mirrors_place_is_refused() {
    let rig = Rig::new();
    let root = rig.path("other");
    std::fs::create_dir(&root).unwrap();
    let link = root.join(format!("{REPO}.git"));
    symlink(&rig.mirror, &link).unwrap();
    assert_eq!(make(&root, REPO, Format::Sha1), Err(Reason::NotOurs));
    assert_eq!(format_of(&link), Err(Reason::NotOurs));
    assert_eq!(pair(&link, L1), Err(Reason::NotOurs));
    let to = push(&rig.path("own"), &rig.place, &link, L1, &seen(&rig.place, &def("work", "main")), None);
    assert_eq!(to, Pushed::Failed(Reason::NotOurs));
    assert_eq!(pair(&rig.mirror, L1), Ok(Holds::Nothing));
}

/// What a directory put in a mirror's place, or changed there, can have that sends git elsewhere
/// or gives it other settings.
#[test]
fn a_directory_that_is_not_as_we_made_it_is_not_used() {
    let rig = Rig::new();
    let of = seen(&rig.place, &def("work", "main"));
    let config = std::fs::read_to_string(rig.mirror.join("config")).unwrap();
    let else_where = rig.path("elsewhere.git");
    sh(rig.tmp.path(), &["init", "-q", "--bare", "elsewhere.git"]);
    let at = |name: &str| rig.mirror.join(name);
    let nested = |name: &str| {
        sh(rig.tmp.path(), &["init", "-q", "--bare", at(name).to_str().unwrap()]);
        sh(&at(name), &["config", "receive.denyDeletes", "true"]);
    };
    let set = |more: &str| write(&at("config"), &format!("{config}{more}"));
    let point = else_where.display().to_string();
    let changes: Vec<(&str, Box<dyn Fn()>)> = vec![
        ("a repository inside", Box::new(|| nested(".git"))),
        ("a file that names another", Box::new(|| write(&at(".git"), &format!("gitdir: {point}\n")))),
        ("a link to another", Box::new(|| symlink(&else_where, at(".git")).unwrap())),
        ("another's refs", Box::new(|| write(&at("commondir"), &format!("{point}\n")))),
        ("another's objects", Box::new(|| write(&at("objects/info/alternates"), &format!("{point}/objects\n")))),
        ("settings beside its own", Box::new(|| write(&at("config.worktree"), "[core]\n\thooksPath = hooks\n"))),
        ("hooks of its own", Box::new(|| set("[core]\n\thooksPath = hooks\n"))),
        ("a program", Box::new(|| set("[core]\n\talternateRefsCommand = true\n"))),
        ("a hook by its name", Box::new(|| set("[hook \"x\"]\n\tevent = pre-receive\n\tcommand = true\n"))),
        ("an include", Box::new(|| set("[include]\n\tpath = other\n"))),
        ("pairs forgotten", Box::new(|| set("[gc]\n\treflogExpire = now\n"))),
        ("not bare", Box::new(|| set("[core]\n\tbare = false\n"))),
        ("its format said twice", Box::new(|| set("[core]\n\trepositoryformatversion = 1\n[extensions]\n\tobjectFormat = sha1\n\tobjectFormat = sha1\n"))),
        ("a format its version does not have", Box::new(|| set("[extensions]\n\tobjectFormat = sha1\n"))),
        ("refs kept in another way", Box::new(|| write(&at("config"), &(config.replace("repositoryformatversion = 0", "repositoryformatversion = 1") + "[extensions]\n\trefStorage = reftable\n")))),
        ("a setting gone", Box::new(|| write(&at("config"), &config.replace("shallowUpdate = true", "")))),
        ("its settings a link", Box::new(|| { std::fs::rename(at("config"), rig.path("cfg")).unwrap(); symlink(rig.path("cfg"), at("config")).unwrap() })),
    ];
    let files = || {
        let out = Command::new("find").arg(&rig.mirror).args(["-exec", "ls", "-ld", "{}", "+"]).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    for (what, change) in changes {
        println!("{what}");
        change();
        let before = files();
        assert_eq!(rig.push(L1, &of, None), Pushed::Failed(Reason::NotOurs), "{what}");
        assert_eq!(format_of(&rig.mirror), Err(Reason::NotOurs), "{what}");
        assert_eq!(make(rig.mirror.parent().unwrap(), REPO, Format::Sha1), Err(Reason::NotOurs), "{what}");
        assert_eq!((pair(&rig.mirror, L1), pairs(&rig.mirror)), (Err(Reason::NotOurs), Err(Reason::NotOurs)), "{what}");
        assert_eq!(files(), before, "{what}: nothing is written there");
        for name in [".git", "commondir", "config.worktree", "objects/info/alternates"] {
            let _ = std::fs::remove_dir_all(at(name)).or_else(|_| std::fs::remove_file(at(name)));
        }
        let _ = std::fs::remove_file(at("config"));
        write(&at("config"), &config);
    }
    assert_eq!(sh(&else_where, &["for-each-ref"]), "");
    done(rig.push(L1, &of, None));
    assert_eq!(held(&rig.mirror, L1).pair, of);
}

/// The format said is the one git works in, as it was made and as a file may have been changed.
#[test]
fn a_mirrors_format_is_the_one_git_has_in_effect() {
    let tmp = tempfile::tempdir().unwrap();
    for (id, format) in [("one", Format::Sha1), ("two", Format::Sha256)] {
        make(tmp.path(), id, format).unwrap();
        let mirror = tmp.path().join(format!("{id}.git"));
        let file = std::fs::read_to_string(mirror.join("config")).unwrap();
        let plain = file.replace("\tobjectformat = sha256\n", "").replace("\tobjectFormat = sha256\n", "").replace("formatversion = 0", "formatversion = 1");
        let both = |a: &str, b: &str| format!("{plain}[extensions]\n\tobjectFormat = {a}\n\tobjectFormat = {b}\n");
        for text in [file.clone(), format!("{plain}[extensions]\n\tobjectFormat = {}\n", if format == Format::Sha1 { "sha1" } else { "sha256" })] {
            write(&mirror.join("config"), &text);
            let git = sh(&mirror, &["rev-parse", "--show-object-format"]);
            assert_eq!(format_of(&mirror), Ok(format));
            assert_eq!(git, if format == Format::Sha1 { "sha1" } else { "sha256" });
        }
        for text in [both("sha256", "sha1"), both("sha1", "sha256"), format!("{file}[core]\n\trepositoryformatversion = 1\n")] {
            write(&mirror.join("config"), &text);
            assert_eq!(format_of(&mirror), Err(Reason::NotOurs), "{text}");
        }
        println!("{file}");
    }
}

#[test]
fn a_sending_directory_that_is_not_as_we_made_it_is_left_and_another_made() {
    let rig = Rig::new();
    rig.sent(L1);
    let own = rig.path("own");
    for (name, text) in [(".git", "gitdir: /nowhere\n"), ("config.worktree", "x"), ("config", "[core]\n\tbare = true\n\tsshCommand = true\n")] {
        write(&own.join(name), text);
        commit(&rig.place, "a.txt", name);
        rig.sent(L1);
        assert_eq!(std::fs::read_to_string(own.join(name)).unwrap(), text, "{name}");
        assert_eq!(held(&rig.mirror, L1).pair, seen(&rig.place, &def("work", "main")));
    }
}

// ---- What a look sees

#[test]
fn the_pair_follows_a_commit_an_amend_and_a_rebase() {
    let rig = Rig::new();
    let p = &rig.place;
    let mut heads = vec![];
    let mut check = || {
        rig.sent(L1);
        let got = held(&rig.mirror, L1).pair;
        assert_eq!(got.head, sh(p, &["rev-parse", "work"]));
        assert_eq!(got.base, Some(sh(p, &["merge-base", "main", "work"])));
        assert_eq!(got.of, def("work", "main"));
        heads.push(got.head);
    };
    check();
    commit(p, "b.txt", "three");
    check();
    sh(p, &["commit", "-q", "--amend", "-m", "three again"]);
    check();
    sh(p, &["checkout", "-q", "main"]);
    commit(p, "c.txt", "main moved");
    sh(p, &["rebase", "-q", "main", "work"]);
    check();
    // What no branch has any more is still read, after a gc that spares nothing.
    sh(&rig.mirror, &["gc", "-q", "--prune=now"]);
    assert_eq!(heads.len(), 4);
    for head in &heads {
        assert_eq!(crate::changed(&rig.mirror, head, head).unwrap(), vec![]);
        sh(&rig.mirror, &["ls-tree", "-r", head]);
    }
}

#[test]
fn the_ends_are_those_the_code_view_reads() {
    let rig = Rig::new();
    let p = &rig.place;
    // The local main is behind its upstream, and the branch was made from there.
    sh(p, &["checkout", "-q", "main"]);
    let ahead = commit(p, "up.txt", "upstream");
    sh(p, &["update-ref", "refs/remotes/origin/main", &ahead]);
    for (k, v) in [("remote.origin.url", "/nowhere"), ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"), ("branch.main.remote", "origin"), ("branch.main.merge", "refs/heads/main")] {
        sh(p, &["config", k, v]);
    }
    sh(p, &["checkout", "-qb", "late"]);
    commit(p, "late.txt", "late");
    sh(p, &["branch", "-qf", "main", "main~1"]);
    sh(p, &["checkout", "-q", "--orphan", "alone"]);
    commit(p, "z.txt", "no history shared");
    sh(p, &["checkout", "-q", "main"]);
    let none = Definition { branch: "late".into(), base: None };
    let lines = [def("late", "main"), def("alone", "main"), def("late", "gone"), none.clone(), def("nope", "main"), def("late", "origin/main")];
    let got = look(p, &lines).unwrap();
    assert_eq!(got.format, Format::Sha1);
    let head = sh(p, &["rev-parse", "late"]);
    assert_eq!(got.lines[0], Seen::Pair(Pair { head: head.clone(), base: Some(ahead.clone()), of: lines[0].clone() }));
    assert_eq!(got.lines[1], Seen::Pair(Pair { head: sh(p, &["rev-parse", "alone"]), base: None, of: lines[1].clone() }));
    assert_eq!(got.lines[2], Seen::Failed(Reason::NoBase));
    assert_eq!(got.lines[3], Seen::Pair(Pair { head: head.clone(), base: Some(ahead.clone()), of: none }));
    assert_eq!(got.lines[4], Seen::NoBranch);
    assert_eq!(got.lines[5], Seen::Pair(Pair { head, base: Some(ahead), of: lines[5].clone() }));
    // With no shared history, both sides still arrive and are read as such.
    let Seen::Pair(alone) = &got.lines[1] else { unreachable!() };
    done(rig.push(L1, alone, None));
    assert_eq!(&held(&rig.mirror, L1).pair, alone);
}

#[test]
fn an_upstream_that_cannot_be_read_is_a_failure() {
    const NAME: &str = "an_upstream_that_cannot_be_read_is_a_failure";
    let fails = |dir: &Path| {
        let real = String::from_utf8(Command::new("sh").args(["-c", "command -v git"]).output().unwrap().stdout).unwrap();
        script(&dir.join("bin/git"), &format!("#!/bin/sh\ncase \"$*\" in *@{{upstream}}*) echo 'fatal: cannot read /home/someone/x' >&2; exit 128;; esac\nexec '{}' \"$@\"\n", real.trim()));
    };
    alone(NAME, &[], fails, |_| {
        let rig = Rig::new();
        let got = look(&rig.place, &[def("work", "main")]).unwrap();
        assert_eq!(got.lines, vec![Seen::Failed(Reason::Other { detail: "fatal: cannot read …".into() })]);
    });
}

/// A ref that is there and cannot be read is said by git as one that is not: the same end, at
/// most a warning. Taken so, the change would be another, or a line's work would be over.
#[test]
fn a_broken_ref_is_a_failure_and_never_an_absent_one() {
    let rig = Rig::new();
    let p = &rig.place;
    let upstream = p.join(".git/refs/remotes/origin/main");
    for (k, v) in [("remote.origin.url", "/nowhere"), ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"), ("branch.main.remote", "origin"), ("branch.main.merge", "refs/heads/main")] {
        sh(p, &["config", k, v]);
    }
    let tip = sh(p, &["rev-parse", "work"]);
    let good = |base: &str| Seen::Pair(Pair { head: tip.clone(), base: Some(base.into()), of: def("work", "main") });
    let main = sh(p, &["rev-parse", "main"]);
    let lines = [def("work", "main"), def("absent", "main"), def("broken", "main"), Definition { branch: "work".into(), base: None }];
    let look = || look(p, &lines).unwrap().lines;
    // Named, and not there: a remote whose branch was deleted. Then as it should be.
    assert_eq!(look()[..3], [good(&main), Seen::NoBranch, Seen::NoBranch]);
    write(&upstream, &format!("{tip}\n"));
    assert_eq!(look()[0], good(&tip));
    let broken = Seen::Failed(Reason::BrokenRef);
    for text in ["junk\n", "", "0000000000000000000000000000000000000000\n"] {
        write(&upstream, text);
        write(&p.join(".git/refs/heads/broken"), text);
        assert_eq!(look()[..3], [broken.clone(), Seen::NoBranch, broken.clone()], "{text:?}");
        std::fs::remove_file(&upstream).unwrap();
        assert_eq!(look()[..3], [good(&main), Seen::NoBranch, broken.clone()], "{text:?}");
    }
    // Of these git says nothing at all.
    write(&upstream, &format!("{tip}\n"));
    std::fs::set_permissions(&upstream, std::fs::Permissions::from_mode(0)).unwrap();
    assert_eq!(look()[0], broken);
    // Without a base, that of the branch checked out.
    sh(p, &["checkout", "-q", "main"]);
    assert_eq!(look()[3], broken);
}

/// The upstream asked about is the one git takes: that of the branch the base names, by its own
/// name, whatever that branch points to and whatever else has the name.
#[test]
fn a_bases_own_upstream_is_the_one_that_is_asked_for() {
    let rig = Rig::new();
    let p = &rig.place;
    let (tip, main) = (sh(p, &["rev-parse", "work"]), sh(p, &["rev-parse", "main"]));
    sh(p, &["symbolic-ref", "refs/heads/alias", "refs/heads/main"]);
    sh(p, &["config", "remote.origin.url", "/nowhere"]);
    sh(p, &["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"]);
    let track = |branch: &str| {
        sh(p, &["config", &format!("branch.{branch}.remote"), "origin"]);
        sh(p, &["config", &format!("branch.{branch}.merge"), &format!("refs/heads/{branch}")]);
    };
    let upstream = |branch: &str| p.join(".git/refs/remotes/origin").join(branch);
    let base = |base: &str| look(p, &[def("work", base)]).unwrap().lines.remove(0);
    let good = |name: &str, at: &str| Seen::Pair(Pair { head: tip.clone(), base: Some(at.into()), of: def("work", name) });
    let broken = Seen::Failed(Reason::BrokenRef);
    track("alias");
    write(&upstream("alias"), &format!("{tip}\n"));
    assert_eq!((base("alias"), base("main")), (good("alias", &tip), good("main", &main)));
    write(&upstream("alias"), "junk\n");
    assert_eq!((base("alias"), base("main")), (broken.clone(), good("main", &main)));
    // The other way round: the branch pointed to is broken, and is not what the alias follows.
    track("main");
    write(&upstream("alias"), &format!("{tip}\n"));
    write(&upstream("main"), "junk\n");
    assert_eq!((base("alias"), base("main")), (good("alias", &tip), broken.clone()));
    // A tag of the same name.
    sh(p, &["tag", "main", "main"]);
    assert_eq!(base("main"), broken);
    // What is checked out, when the base is that.
    sh(p, &["checkout", "-q", "refs/heads/main", "--"]);
    assert_eq!(base("HEAD"), good("HEAD", &main), "no branch is checked out");
    sh(p, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    assert_eq!(base("HEAD"), broken);
    // Names of the same commit that git gives no upstream to.
    for name in ["heads/main", "refs/heads/main", "main~0", main.as_str()] {
        assert_eq!(base(name), good(name, &main));
    }
}

#[test]
fn names_are_names_and_never_options() {
    let rig = Rig::new();
    let p = &rig.place;
    let head = sh(p, &["rev-parse", "work"]);
    let odd = ["--upload-pack=x", "-d", "100%25", "名前", "a'b\"c", "x/heads/work"];
    for name in odd {
        sh(p, &["update-ref", &format!("refs/heads/{name}"), &head]);
    }
    let mut lines: Vec<Definition> = odd.iter().map(|n| def(n, "main")).collect();
    lines.push(def("work", "--upload-pack=x"));
    lines.push(def("work", "--all"));
    // Not a branch's own name: a pattern, a path into another place, a revision.
    lines.extend(["wor*", "../heads/work", "work~0", "work^{commit}", "", "wo\nrk"].map(|n| def(n, "main")));
    let got = look(p, &lines).unwrap();
    for (k, name) in odd.iter().enumerate() {
        let Seen::Pair(one) = &got.lines[k] else { panic!("{name}: {:?}", got.lines[k]) };
        assert_eq!((&one.head, one.of.branch.as_str()), (&head, *name));
        let before = match pair(&rig.mirror, L1).unwrap() {
            Holds::Pair(h) => Some(h.id),
            _ => None,
        };
        done(rig.push(L1, one, before.as_deref()));
        assert_eq!(&held(&rig.mirror, L1).pair, one);
    }
    // `rev-parse --verify` reads no option after the end of options, so it is that branch.
    assert!(matches!(&got.lines[odd.len()], Seen::Pair(_)));
    assert_eq!(got.lines[odd.len() + 1], Seen::Failed(Reason::NoBase));
    assert!(got.lines[odd.len() + 2..].iter().all(|l| *l == Seen::NoBranch), "{:?}", got.lines);
}

#[test]
fn a_merged_line_keeps_the_last_change_that_was_seen() {
    let pair = |head: &str, base: Option<&str>, branch: &str| Pair { head: head.into(), base: base.map(Into::into), of: def(branch, "main") };
    let (work, merged) = (pair("h", Some("b"), "work"), pair("h", Some("h"), "work"));
    let replaces = |new: &Pair, held: &Pair| new.replaces(Some(held), None);
    assert!(work.replaces(None, None) && merged.replaces(None, None));
    assert!(!replaces(&work, &work) && !replaces(&merged, &merged));
    assert!(!replaces(&merged, &work), "merged: the change of before stays");
    assert!(replaces(&merged, &pair("h", None, "work")), "there was no change to keep");
    assert!(replaces(&work, &merged));
    // Merged with more on it: the head of before is in the history of the new one. Of a branch
    // moved back to its base it is not.
    let further = pair("h2", Some("h2"), "work");
    assert!(!further.replaces(Some(&work), Some("h")));
    assert!(replaces(&further, &work) && further.replaces(Some(&work), Some("h0")));
    // More to show, or another definition, is not that case.
    assert!(pair("h2", Some("h"), "work").replaces(Some(&work), Some("h")));
    assert!(pair("h2", Some("h2"), "other").replaces(Some(&work), Some("h")));
    assert!(replaces(&pair("h", Some("h"), "other"), &work));
    assert!(replaces(&pair("h", Some("b2"), "work"), &work));
}

#[test]
fn a_commit_is_within_the_history_of_those_after_it() {
    let rig = Rig::new();
    let p = &rig.place;
    let first = sh(p, &["rev-parse", "HEAD"]);
    let next = commit(p, "next.txt", "next");
    for (old, new, is) in [(&first, &next, true), (&next, &next, true), (&next, &first, false), (&"0".repeat(40), &next, false)] {
        assert_eq!(within(p, old, new), Ok(is), "{old} in {new}");
    }
    assert!(within(&p.join("nothing here"), &first, &next).is_err());
}

#[test]
fn histories_joined_later_are_shown_as_they_are_then() {
    let rig = Rig::new();
    let p = &rig.place;
    sh(p, &["checkout", "-q", "--orphan", "alone"]);
    commit(p, "z.txt", "no history shared");
    let of = def("alone", "main");
    let first = seen(p, &of);
    assert_eq!(first.base, None);
    let id = done(rig.push(L1, &first, None));
    sh(p, &["checkout", "-qf", "main"]);
    sh(p, &["merge", "-q", "--allow-unrelated-histories", "-m", "joined", "-X", "ours", "alone"]);
    let now = seen(p, &of);
    assert_eq!((&now.head, now.base.as_ref()), (&first.head, Some(&first.head)));
    assert!(now.replaces(Some(&held(&rig.mirror, L1).pair), Some(&first.head)));
    done(rig.push(L1, &now, Some(&id)));
    assert_eq!(held(&rig.mirror, L1).pair, now);
}

// ---- The pair's own text

#[test]
fn a_pair_has_one_spelling_and_one_id() {
    for format in ["sha1", "sha256"] {
        let rig = Rig::of(format);
        let (head, base) = (sh(&rig.place, &["rev-parse", "work"]), sh(&rig.place, &["rev-parse", "main"]));
        let of = Definition { branch: "a b%\n名/x-1._".into(), base: Some("é\"".into()) };
        let one = Pair { head: head.clone(), base: Some(base.clone()), of };
        let id = done(rig.push(L1, &one, None));
        assert_eq!(done(rig.push(L2, &one, None)), id);
        assert_eq!(done(push(&rig.path("another"), &rig.place, &rig.mirror, L1, &one, Some(&id))), id);
        let tree = fed(&rig.mirror, &["hash-object", "-t", "tree", "--stdin"], b"");
        let who = "workriver <workriver> 0 +0000";
        let text = format!("tree {tree}\nparent {head}\nparent {base}\nauthor {who}\ncommitter {who}\n\nhead {head}\nbase {base}\nbranch a%20b%25%0A%E5%90%8D/x-1._\nfrom %C3%A9%22\n");
        assert_eq!(plain(&rig.mirror, &["cat-file", "commit", &id]).output().unwrap().stdout, text.as_bytes());
        assert_eq!(held(&rig.mirror, L1), Held { id: id.clone(), pair: one });
        // No base name, and no base: said so, and not taken for each other.
        for (base, of) in [(None, Definition { branch: "w".into(), base: None }), (Some(head.clone()), def("w", "main"))] {
            let p = Pair { head: head.clone(), base, of };
            let before = held(&rig.mirror, L1).id;
            done(rig.push(L1, &p, Some(&before)));
            assert_eq!(held(&rig.mirror, L1).pair, p);
        }
    }
}

#[test]
fn a_ref_that_is_not_a_pair_of_ours_is_unreadable() {
    let rig = Rig::new();
    let id = rig.sent(L2);
    let m = &rig.mirror;
    let text = String::from_utf8(plain(m, &["cat-file", "commit", &id]).output().unwrap().stdout).unwrap();
    let Pair { head, base, .. } = held(m, L2).pair;
    let base = base.unwrap();
    let long = "a".repeat(64);
    let put = |object: &str| {
        sh(m, &["update-ref", &format!("refs/workriver/lines/{L1}"), object]);
        assert_eq!(pair(m, L1), Ok(Holds::Unreadable { id: object.into() }));
    };
    put(&sh(m, &["rev-parse", &format!("{head}^{{tree}}")]));
    put(&fed(m, &["mktag"], format!("object {head}\ntype commit\ntag t\ntagger a <a@example.invalid> 0 +0000\n\nx\n").as_bytes()));
    let parents = format!("parent {head}\nparent {base}\n");
    let changes = [
        ("a commit of someone's", text.replace("head ", "heed ")),
        ("9 KiB", text.replace("branch work", &format!("branch {}", "w".repeat(9000)))),
        ("a short id", text.replace(&format!("\nhead {head}"), &format!("\nhead {}", &head[..12]))),
        ("another format's id", text.replace(&format!("\nbase {base}"), &format!("\nbase {long}"))),
        ("upper case", text.replace(&format!("\nhead {head}"), &format!("\nhead {}", head.to_uppercase()))),
        ("a parent missing", text.replace(&parents, &format!("parent {head}\n"))),
        ("a parent added", text.replace(&parents, &format!("{parents}parent {id}\n"))),
        ("the parents swapped", text.replace(&parents, &format!("parent {base}\nparent {head}\n"))),
        ("equal ends with two parents", text.replace(&base, &head)),
        ("another time", text.replace("0 +0000", "1 +0000")),
        ("another tree", text.replacen(&text[5..45], &sh(m, &["rev-parse", &format!("{head}^{{tree}}")]), 1)),
        ("a second spelling", text.replace("branch work", "branch w%6Frk")),
        ("half an escape", text.replace("branch work", "branch work%2")),
        ("a name that is not text", text.replace("branch work", "branch %FF")),
        ("a line more", format!("{text}more x\n")),
        ("no line end", text.trim_end().to_string()),
        ("a carriage return", text.replace("branch work\n", "branch work\r\n")),
        ("a header more", text.replace("+0000\n\n", "+0000\nencoding x\n\n")),
    ];
    for (what, changed) in changes {
        assert_ne!(changed, text, "{what}");
        println!("{what}");
        put(&fed(m, &["hash-object", "-t", "commit", "-w", "--stdin", "--literally"], changed.as_bytes()));
    }
    // It hides no other line, and a push that names it replaces it.
    let all = pairs(m).unwrap();
    assert_eq!(all.len(), 2);
    let Holds::Unreadable { id: bad } = &all[0].1 else { panic!("{all:?}") };
    assert_eq!((all[0].0.as_str(), all[1].0.as_str(), &all[1].1), (L1, L2, &Holds::Pair(held(m, L2))));
    let good = seen(&rig.place, &def("work", "main"));
    assert_eq!(rig.push(L1, &good, None), Pushed::Stale);
    done(rig.push(L1, &good, Some(bad)));
    assert_eq!(held(m, L1).pair, good);
}

#[test]
fn a_pairs_ids_are_whole() {
    let (head, base) = ("a1".repeat(20), "b2".repeat(20));
    let pair = Pair { head: head.clone(), base: Some(base.clone()), of: def("work", "main") };
    let text = written(&pair, Format::Sha1);
    assert_eq!(read(text.as_bytes(), Format::Sha1), Some(pair));
    // Shortened alike in the header and below, it is what the writer would make of it.
    for id in [&head, &base] {
        assert_eq!(read(text.replace(id, &id[..12]).as_bytes(), Format::Sha1), None);
    }
}

#[test]
fn a_ref_too_large_or_of_another_kind_is_never_read() {
    const NAME: &str = "a_ref_too_large_or_of_another_kind_is_never_read";
    alone(NAME, &[], stoppable, |dir| {
        let rig = Rig::new();
        rig.sent(L2);
        let m = &rig.mirror;
        let text = String::from_utf8(plain(m, &["cat-file", "commit", &held(m, L2).id]).output().unwrap().stdout).unwrap();
        let big = text.replace("branch work", &format!("branch {}", "w".repeat(9000)));
        let big = fed(m, &["hash-object", "-t", "commit", "-w", "--stdin"], big.as_bytes());
        let tree = sh(m, &["rev-parse", &format!("{big}^1^{{tree}}")]);
        let reads = |line: &str| {
            let _ = std::fs::remove_file(dir.join("calls"));
            pair(m, line).unwrap();
            std::fs::read_to_string(dir.join("calls")).unwrap().lines().filter(|l| l.ends_with("cat-file --batch")).count()
        };
        assert_eq!(reads(L2), 1, "a pair's body is read once");
        for object in [&big, &tree] {
            sh(m, &["update-ref", &format!("refs/workriver/lines/{L1}"), object]);
            assert_eq!(reads(L1), 0);
        }
    });
}

#[test]
fn a_pair_too_long_to_be_read_is_not_pushed() {
    let rig = Rig::new();
    let mut p = seen(&rig.place, &def("work", "main"));
    p.of.branch = "名".repeat(1000);
    assert!(matches!(rig.push(L1, &p, None), Pushed::Failed(Reason::Other { .. })));
    p.of.branch = "work".into();
    for bad in ["--all", "work", "", &p.head[..39].to_string(), &format!("{}\n", p.head)] {
        let one = Pair { head: bad.into(), ..p.clone() };
        assert!(matches!(rig.push(L1, &one, None), Pushed::Failed(Reason::Other { .. })), "{bad:?}");
        assert!(matches!(rig.push(L1, &p, Some(bad)), Pushed::Failed(Reason::Other { .. })), "{bad:?}");
    }
    for line in ["", "../x", "a b", "*"] {
        assert!(matches!(rig.push(line, &p, None), Pushed::Failed(Reason::Other { .. })), "{line:?}");
        assert!(matches!(pair(&rig.mirror, line), Err(Reason::Other { .. })), "{line:?}");
    }
    assert_eq!(pairs(&rig.mirror), Ok(vec![]));
}

// ---- Pushes against each other

/// `MIRROR_TEST_PUSHES` for more of them.
#[test]
fn a_read_during_pushes_is_always_a_pair_that_was_pushed() {
    let pushes: usize = std::env::var("MIRROR_TEST_PUSHES").map_or(40, |n| n.parse().unwrap());
    let rig = Rig::new();
    let first = seen(&rig.place, &def("work", "main"));
    let head = commit(&rig.place, "b.txt", "three");
    let second = Pair { head, base: Some(first.head.clone()), of: def("work", "other") };
    let start = done(rig.push(L1, &first, None));
    let there = done(push(&rig.path("another"), &rig.place, &rig.mirror, L2, &second, None));
    let known = [Held { id: start.clone(), pair: first.clone() }, Held { id: there, pair: second.clone() }];
    std::thread::scope(|s| {
        let writer = s.spawn(|| {
            let mut expected = start;
            for n in 0..pushes {
                expected = done(rig.push(L1, if n % 2 == 0 { &second } else { &first }, Some(&expected)));
            }
        });
        let mut reads = [0, 0];
        // Ended by the writer's end, whatever that is: its failure is this test's.
        while !writer.is_finished() {
            let got = held(&rig.mirror, L1);
            let which = known.iter().position(|k| *k == got);
            reads[which.unwrap_or_else(|| panic!("{got:?}"))] += 1;
        }
        writer.join().unwrap();
        println!("{pushes} pushes, reads of each: {reads:?}");
        assert!(reads[0] > 0 && reads[1] > 0);
    });
}

#[test]
fn an_older_push_that_connects_late_is_refused() {
    late("an_older_push_that_connects_late_is_refused", "hold-receive");
}

#[test]
fn of_two_pushes_that_overlap_the_first_that_succeeds_stays() {
    late("of_two_pushes_that_overlap_the_first_that_succeeds_stays", "hold-pack");
}

/// An older pair's push is stopped at `hold` while a newer one is pushed, and then goes on.
fn late(name: &str, hold: &str) {
    alone(name, &[], stoppable, |dir| {
        let rig = Rig::new();
        let start = rig.sent(L1);
        commit(&rig.place, "b.txt", "older");
        let older = seen(&rig.place, &def("work", "main"));
        commit(&rig.place, "b.txt", "newer");
        let newer = seen(&rig.place, &def("work", "main"));
        std::fs::write(dir.join(hold), "10").unwrap();
        std::thread::scope(|s| {
            let _go = Go(dir);
            let slow = s.spawn(|| rig.push(L1, &older, Some(&start)));
            until("the older push is held", || dir.join("held").exists());
            let id = done(push(&rig.path("own2"), &rig.place, &rig.mirror, L1, &newer, Some(&start)));
            std::fs::write(dir.join("go"), "").unwrap();
            assert_eq!(slow.join().unwrap(), Pushed::Stale);
            assert_eq!(held(&rig.mirror, L1), Held { id, pair: newer.clone() });
        });
    });
}

#[test]
fn two_machines_push_their_lines_at_once() {
    let rig = Rig::new();
    let there = rig.path("there");
    sh(rig.tmp.path(), &["clone", "-q", "-b", "work", rig.place.to_str().unwrap(), "there"]);
    commit(&there, "t.txt", "there");
    commit(&rig.place, "h.txt", "here");
    let (here, far) = (seen(&rig.place, &def("work", "main")), seen(&there, &def("work", "origin/main")));
    std::thread::scope(|s| {
        let a = s.spawn(|| rig.push(L1, &here, None));
        let b = s.spawn(|| push(&rig.path("own there"), &there, &rig.mirror, L2, &far, None));
        done(a.join().unwrap());
        done(b.join().unwrap());
    });
    assert_eq!((held(&rig.mirror, L1).pair, held(&rig.mirror, L2).pair), (here, far));
}

#[test]
fn the_mirror_goes_back_when_the_branch_does() {
    let rig = Rig::new();
    let a = rig.sent(L1);
    let first = held(&rig.mirror, L1);
    commit(&rig.place, "b.txt", "three");
    let b = rig.sent(L1);
    assert_ne!(a, b);
    sh(&rig.place, &["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(rig.sent(L1), a);
    assert_eq!(held(&rig.mirror, L1), first);
}

#[test]
fn a_receiver_that_dies_leaves_the_ref_and_the_next_push_works() {
    const NAME: &str = "a_receiver_that_dies_leaves_the_ref_and_the_next_push_works";
    alone(NAME, &[], stoppable, |dir| {
        let rig = Rig::new();
        let before = rig.sent(L1);
        // More than the held pack's first bytes, and nothing to compress.
        let noise: String = (0..20000u64).map(|n| format!("{:x}\n", n.wrapping_mul(0x9e37_79b9_7f4a_7c15))).collect();
        commit(&rig.place, "noise.txt", &noise);
        let next = seen(&rig.place, &def("work", "main"));
        std::fs::write(dir.join("hold-pack"), "20000").unwrap();
        let left = || std::fs::read_dir(rig.mirror.join("objects")).unwrap().map(|f| f.unwrap().path()).find(|f| f.file_name().unwrap().to_string_lossy().starts_with("tmp_objdir"));
        std::thread::scope(|s| {
            let _go = Go(dir);
            let cut = s.spawn(|| rig.push(L1, &next, Some(&before)));
            until("the push is held", || dir.join("held").exists());
            until("part of it is there", || left().is_some());
            let pid = std::fs::read_to_string(dir.join("receiver")).unwrap();
            assert!(Command::new("kill").args(["-9", pid.trim()]).status().unwrap().success());
            std::fs::write(dir.join("go"), "").unwrap();
            assert!(matches!(cut.join().unwrap(), Pushed::Unknown(Reason::Other { .. })));
        });
        assert_eq!(held(&rig.mirror, L1).id, before);
        done(rig.push(L1, &next, Some(&before)));
        assert_eq!(held(&rig.mirror, L1).pair, next);
        let left = left().expect("what the dead receiver left");
        assert!(Command::new("sh").args(["-c", "find \"$0\" -exec touch -t 202001010000 {} +"]).arg(&left).status().unwrap().success());
        sh(&rig.mirror, &["gc", "-q"]);
        assert!(!left.exists());
        assert_eq!(held(&rig.mirror, L1).pair, next);
    });
}

#[test]
fn our_git_directory_is_kept_until_the_clones_cut_moves() {
    let rig = Rig::new();
    rig.sent(L1);
    let mark = rig.path("own/mark");
    std::fs::write(&mark, "").unwrap();
    commit(&rig.place, "b.txt", "three");
    rig.sent(L1);
    assert!(mark.exists());
    assert!(!rig.path("own.1").exists());
    // One that cannot be read any more is left, and the next is kept in its place.
    std::fs::write(rig.path("own/config"), "[core").unwrap();
    rig.sent(L2);
    assert!(mark.exists() && rig.path("own.1").exists());
    commit(&rig.place, "b.txt", "four");
    rig.sent(L1);
    assert!(!rig.path("own.2").exists());
}

// ---- Repositories that are not whole

#[test]
fn a_shallow_clone_and_a_full_one_in_either_order() {
    for full_first in [false, true] {
        let rig = Rig::new();
        for n in 0..4 {
            commit(&rig.place, "a.txt", &format!("change {n}"));
        }
        let cut = rig.path("cut");
        let url = format!("file://{}", rig.path("bare").display());
        sh(rig.tmp.path(), &["clone", "-q", "--bare", rig.place.to_str().unwrap(), "bare"]);
        sh(rig.tmp.path(), &["clone", "-q", "--depth=2", "--no-single-branch", "-b", "work", &url, "cut"]);
        let edge = std::fs::read_to_string(cut.join(".git/shallow")).unwrap();
        let send_cut = || push(&rig.path("own cut"), &cut, &rig.mirror, L2, &seen(&cut, &def("work", "origin/main")), None);
        if full_first {
            rig.sent(L1);
            done(send_cut());
            assert_eq!(cuts(&rig.mirror, &held(&rig.mirror, L2).id), Ok(vec![]), "the mirror had it all");
        } else {
            done(send_cut());
            rig.sent(L1);
            let mut named = cuts(&rig.mirror, &held(&rig.mirror, L1).id).unwrap();
            named.sort();
            assert!(!named.is_empty() && named.iter().all(|c| edge.contains(c.as_str())), "{named:?} of {edge}");
        }
        let ends = held(&rig.mirror, L1).pair;
        assert_eq!(ends, seen(&rig.place, &def("work", "main")));
        let base = ends.base.unwrap();
        assert_eq!(crate::changed(&rig.mirror, &base, &ends.head).unwrap(), crate::changed(&rig.place, &base, &ends.head).unwrap());
    }
}

#[test]
fn a_clone_deepened_in_place_still_arrives() {
    let rig = Rig::new();
    for n in 0..4 {
        commit(&rig.place, "a.txt", &format!("change {n}"));
    }
    let cut = rig.path("cut");
    let url = format!("file://{}", rig.place.join(".git").display().to_string().replace('"', "%22").replace(' ', "%20"));
    sh(rig.tmp.path(), &["clone", "-q", "--depth=2", "-b", "work", &url, "cut"]);
    let own = rig.path("own cut");
    let send = |expected: Option<&str>| done(push(&own, &cut, &rig.mirror, L1, &seen(&cut, &def("work", "work~1")), expected));
    let one = send(None);
    std::fs::write(own.join("mark"), "").unwrap();
    commit(&cut, "b.txt", "more");
    let two = send(Some(&one));
    let next = rig.path("own cut.1");
    assert!(!next.exists(), "the same cut: the same directory");
    sh(&cut, &["fetch", "-q", "--unshallow"]);
    commit(&cut, "b.txt", "more again");
    send(Some(&two));
    assert!(own.join("mark").exists() && next.exists());
}

#[test]
fn the_file_that_says_where_a_clone_is_cut_is_read_with_care() {
    let rig = Rig::new();
    let of = seen(&rig.place, &def("work", "main"));
    let shallow = rig.place.join(".git/shallow");
    let send = |own: &str| push(&rig.path(own), &rig.place, &rig.mirror, L1, &of, None);
    let refused = |what: &str| {
        let started = Instant::now();
        for own in ["fresh", "own"] {
            assert_eq!(send(own), Pushed::Failed(Reason::BadCut), "{what}");
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
        assert!(!rig.path("fresh/shallow").exists() && !rig.path("own/shallow").exists(), "{what}");
        std::fs::remove_file(&shallow).unwrap();
    };
    // Each put there after the look.
    assert!(Command::new("mkfifo").arg(&shallow).status().unwrap().success());
    refused("a pipe nobody writes to");
    write(&rig.path("cut"), &format!("{}\n", of.head));
    symlink(rig.path("cut"), &shallow).unwrap();
    refused("a link");
    for text in ["junk\n".into(), of.head[..39].to_string(), "a".repeat(64), format!("{}\n\n", of.head), format!("{} x\n", of.head), format!("{}\r\n", of.head), format!("{}\n", of.head).repeat(110_000)] {
        write(&shallow, &text);
        refused(&text[..text.len().min(80)]);
    }
    std::fs::File::create(&shallow).unwrap().set_len(1 << 40).unwrap();
    refused("a terabyte");
    done(send("own"));
    // The mirror's own.
    write(&rig.mirror.join("shallow"), "junk\n");
    assert_eq!(cuts(&rig.mirror, &of.head), Err(Reason::BadCut));
}

#[test]
fn a_partial_clone_that_lacks_files_says_so() {
    let rig = Rig::new();
    sh(&rig.place, &["config", "uploadpack.allowFilter", "true"]);
    sh(rig.tmp.path(), &["clone", "-q", "--bare", rig.place.to_str().unwrap(), "bare"]);
    sh(&rig.path("bare"), &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", rig.path("bare").display());
    sh(rig.tmp.path(), &["clone", "-q", "--no-checkout", "--filter=blob:none", "-b", "work", &url, "partial"]);
    let p = rig.path("partial");
    let of = seen(&p, &def("work", "origin/main"));
    let own = rig.path("own partial");
    let missing = || String::from_utf8(plain(&p, &["rev-list", "--objects", "--missing=print", "--all"]).output().unwrap().stdout).unwrap().lines().filter(|l| l.starts_with('?')).count();
    let before = missing();
    assert!(before > 0);
    assert_eq!(push(&own, &p, &rig.mirror, L1, &of, None), Pushed::Failed(Reason::Partial));
    assert_eq!(missing(), before, "nothing was fetched");
    assert_eq!(pair(&rig.mirror, L1), Ok(Holds::Nothing));
    // With its files there it is a repository like another.
    sh(&p, &["checkout", "-q", "main"]);
    sh(&p, &["checkout", "-q", "work"]);
    done(push(&own, &p, &rig.mirror, L1, &of, None));
}

#[test]
fn a_mirror_of_the_other_format_or_gone_is_told_apart() {
    let (one, two) = (Rig::new(), Rig::of("sha256"));
    assert_eq!(two.sent(L1).len(), 64);
    let of = seen(&two.place, &def("work", "main"));
    assert_eq!(look(&two.place, &[]).unwrap(), Look { format: Format::Sha256, lines: vec![] });
    assert_eq!(push(&one.path("own"), &two.place, &one.mirror, L1, &of, None), Pushed::Failed(Reason::OtherFormat));
    std::fs::rename(&one.mirror, one.path("away")).unwrap();
    let mine = seen(&one.place, &def("work", "main"));
    assert_eq!(one.push(L1, &mine, None), Pushed::Failed(Reason::NoMirror));
    std::fs::remove_dir(one.mirror.parent().unwrap()).unwrap();
    assert_eq!(one.push(L1, &mine, None), Pushed::Failed(Reason::NoRoot));
}

#[test]
fn a_push_git_refuses_says_why_without_a_path() {
    let rig = Rig::new();
    let p = seen(&rig.place, &def("work", "main"));
    // The ref cannot be written: git's words for it are those of a ref that moved, on 2.49.
    let lines = rig.mirror.join("refs/workriver/lines");
    std::fs::create_dir_all(&lines).unwrap();
    std::fs::set_permissions(&lines, std::fs::Permissions::from_mode(0o500)).unwrap();
    let got = rig.push(L1, &p, None);
    std::fs::set_permissions(&lines, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(&got, Pushed::Failed(Reason::Refused { detail }) if !detail.contains('/')), "{got:?}");
    assert_eq!(clean("  error: \u{1b}[31mbad\u{7} thing\n\n here "), "error: [31mbad thing here");
    assert_eq!(clean(&"é".repeat(900)).chars().count(), 200);
}

/// A name's end cannot be told in git's words: it may have spaces and apostrophes, quoted or not.
#[test]
fn what_git_says_of_a_file_never_shows_its_name() {
    for (said, shown) in [
        ("fatal: bad config line 1 in file /me/it's a/sample private name", "fatal: bad config line 1 in file …"),
        ("fatal: '/me/it's a/private name.git' does not appear to be a git repository", "fatal: …"),
        ("fatal: cannot open '/me/private name': Permission denied", "fatal: cannot open …"),
        ("fatal: bad object in it's a private/name here", "…"),
        ("fatal: cannot use ~/private name", "…"),
        ("cannot lock ref", "cannot lock ref"),
    ] {
        assert_eq!(clean(said), shown);
    }
    let tmp = tempfile::tempdir().unwrap();
    let place = repository(&tmp.path().join("it's here/a private name"), "sha1");
    let config = std::fs::read_to_string(place.join(".git/config")).unwrap();
    let other = tmp.path().join("it's here/another private name");
    let include = format!("{config}[include]\n\tpath = \"{}\"\n", other.display());
    let mut said = vec![];
    for (mine, included) in [("[core\n", ""), (include.as_str(), "[core\n"), (include.as_str(), "[core]\n\tbare = perhaps\n")] {
        write(&place.join(".git/config"), mine);
        write(&other, included);
        assert_eq!(look(&place, &[]), Err(Reason::BadConfig), "{mine} {included}");
    }
    write(&place.join(".git/config"), &include);
    std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0)).unwrap();
    said.push(look(&place, &[]));
    said.push(look(&tmp.path().join("it's here/no private name"), &[]));
    said.push(look(&tmp.path().join("it's here"), &[]));
    for got in said {
        let Err(why) = got else { panic!("{got:?}") };
        println!("{why:?}");
        let text = format!("{why:?}");
        assert!(!text.contains('/') && !text.contains("private") && !text.contains("name") && !text.contains("it's"), "{text}");
    }
}

/// A receiver killed while it moved the ref leaves git's lock on it, and git never removes it.
#[test]
fn a_lock_that_is_held_or_was_left_is_said() {
    let rig = Rig::new();
    let of = seen(&rig.place, &def("work", "main"));
    let lock = rig.mirror.join(format!("refs/workriver/lines/{L1}.lock"));
    write(&lock, "");
    for _ in 0..2 {
        assert_eq!(rig.push(L1, &of, None), Pushed::Failed(Reason::Locked), "a new line");
    }
    assert!(lock.exists(), "nothing of ours removes it");
    done(rig.push(L2, &of, None));
    std::fs::remove_file(&lock).unwrap();
    let id = done(rig.push(L1, &of, None));
    commit(&rig.place, "b.txt", "three");
    let next = seen(&rig.place, &def("work", "main"));
    write(&lock, "");
    assert_eq!(rig.push(L1, &next, Some(&id)), Pushed::Failed(Reason::Locked));
    assert_eq!(held(&rig.mirror, L1).pair, of);
    std::fs::remove_file(&lock).unwrap();
    done(rig.push(L1, &next, Some(&id)));
}

// ---- What the account and the place could start

/// Every setting that could start a program, in the account's configuration and in the place's,
/// each a script that writes its name down; and the environment's own overrides.
fn armed(dir: &Path) -> String {
    let d = dir.display();
    script(&dir.join("ran"), &format!("#!/bin/sh\necho \"$0 $*\" >> '{d}/log'\nexit 0\n"));
    for hook in HOOKS {
        script(&dir.join("hooks").join(hook), &format!("#!/bin/sh\necho 'file {hook}' >> '{d}/log'\n"));
        script(&dir.join("template/hooks").join(hook), &format!("#!/bin/sh\necho 'template {hook}' >> '{d}/log'\n"));
    }
    let mut text = format!(
        "[core]\n\tfsmonitor = '{d}/ran' fsmonitor\n\tsshCommand = '{d}/ran' ssh\n\tpager = '{d}/ran' pager\n\taskPass = {d}/ran\n\teditor = {d}/ran\n\tgitProxy = {d}/ran\n\talternateRefsCommand = '{d}/ran' alternates\n\
         [credential]\n\thelper = !'{d}/ran' credential\n[diff]\n\texternal = {d}/ran\n[diff \"x\"]\n\tcommand = {d}/ran\n\ttextconv = {d}/ran\n[filter \"x\"]\n\tclean = {d}/ran clean\n\tsmudge = {d}/ran smudge\n\tprocess = {d}/ran process\n\trequired = true\n\
         [url \"ext::{d}/ran url \"]\n\tinsteadOf = /\n\tpushInsteadOf = /\n[protocol]\n\tallow = always\n[push]\n\tgpgSign = true\n\trecurseSubmodules = on-demand\n[commit]\n\tgpgSign = true\n[gpg]\n\tprogram = {d}/ran\n\
         [uploadpack]\n\tpackObjectsHook = {d}/ran\n[remote \"origin\"]\n\turl = ext::{d}/ran origin\n\treceivepack = {d}/ran\n[receive]\n\tprocReceiveRefs = refs\n"
    );
    for hook in HOOKS {
        // Newer gits refuse one that is called as an event is.
        text += &format!("[hook \"on-{hook}\"]\n\tevent = {hook}\n\tcommand = '{d}/ran' configured {hook}\n");
    }
    text
}

const HOOKS: [&str; 10] = ["pre-receive", "update", "post-receive", "post-update", "proc-receive", "reference-transaction", "pre-push", "push-to-checkout", "pre-auto-gc", "post-index-change"];

#[test]
fn nothing_the_account_or_the_place_names_is_started() {
    const NAME: &str = "nothing_the_account_or_the_place_names_is_started";
    let account = |dir: &Path| {
        let d = dir.display();
        let text = armed(dir);
        write(&dir.join("place.cfg"), &text);
        write(&dir.join("attributes"), "* filter=x diff=x\n");
        write(&dir.join(".gitconfig"), &format!("[include]\n\tpath = {d}/place.cfg\n[core]\n\thooksPath = {d}/hooks\n\tattributesFile = {d}/attributes\n[init]\n\ttemplateDir = {d}/template\n\tdefaultObjectFormat = sha256\n"));
    };
    // What a service could have been started with: another repository, more settings, a trace.
    let env = [("GIT_DIR", "/nowhere"), ("GIT_OBJECT_DIRECTORY", "/nowhere"), ("GIT_INDEX_FILE", "/nowhere"), ("GIT_NAMESPACE", "n"), ("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "core.hooksPath"), ("GIT_CONFIG_VALUE_0", "hooks"), ("GIT_CONFIG_PARAMETERS", "'core.hooksPath'='hooks'"), ("GIT_TEMPLATE_DIR", "template"), ("GIT_SSH_COMMAND", "ran")];
    alone(NAME, &env, account, |dir| {
        let log = || std::fs::read_to_string(dir.join("log")).unwrap_or_default();
        let open = |args: &[&str]| {
            let mut c = Command::new("git");
            for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_string_lossy().starts_with("GIT_")) {
                c.env_remove(name);
            }
            let out = c.args(args).output().unwrap();
            println!("{args:?}: {} {}", out.status, String::from_utf8_lossy(&out.stderr));
            out.status.success()
        };
        // The account does start programs where nothing keeps it from it.
        let proof = dir.join("proof");
        let proof = proof.to_str().unwrap();
        assert!(open(&["init", "-q", proof]));
        let empty = fed(Path::new(proof), &["hash-object", "-w", "--stdin"], b"");
        assert!(open(&["-C", proof, "update-ref", "refs/proof/x", &empty]));
        assert!(log().contains("reference-transaction"), "the hooks are armed: {:?}", log());
        std::fs::remove_file(dir.join("log")).unwrap();

        let rig = Rig::new();
        let id = rig.sent(L1);
        let text = std::fs::read_to_string(dir.join("place.cfg")).unwrap();
        let config = rig.place.join(".git/config");
        write(&config, &format!("{}{text}[core]\n\thooksPath = {}\n[include]\n\tpath = {inc}\n[includeIf \"gitdir:**\"]\n\tpath = {inc}\n[includeIf \"onbranch:**\"]\n\tpath = {inc}\n", std::fs::read_to_string(&config).unwrap(), dir.join("hooks").display(), inc = dir.join("place.cfg").display()));
        write(&rig.place.join(".git/info/attributes"), "* filter=x diff=x\n");
        // A new directory of ours, a further push, reads, and another mirror: all of it again.
        let of = seen(&rig.place, &def("work", "main"));
        assert_eq!(done(push(&rig.path("fresh"), &rig.place, &rig.mirror, L1, &of, Some(&id))), id);
        assert_eq!(done(push(&rig.path("fresh"), &rig.place, &rig.mirror, L2, &of, None)), id);
        assert_eq!(held(&rig.mirror, L2).pair, of);
        assert_eq!(pairs(&rig.mirror).unwrap().len(), 2);
        assert_eq!(cuts(&rig.mirror, &id), Ok(vec![]));
        assert_eq!(log(), "");

        // The receiving command keeps the account out by itself, as it must over ssh, where
        // nothing of the sender's environment arrives.
        let far = |receive: &str, line: &str| {
            let git_dir = format!("--git-dir={}", rig.path("fresh").display());
            let open_env = ["-c", "url.x.insteadOf=y", "-c", "protocol.allow=always", "-c", "core.hooksPath=/dev/null"];
            let to = rig.path("mirrors").join(format!("{REPO}.git"));
            let wrapped = format!("--receive-pack=env -u GIT_CONFIG_GLOBAL -u GIT_CONFIG_NOSYSTEM {receive}");
            let mut c = plain(dir, &[]);
            let out = c.args(open_env).args([&git_dir, "push", "--no-verify", &wrapped]).arg(to).arg(format!("{id}:refs/workriver/lines/{line}")).output().unwrap();
            println!("{receive}: {}", String::from_utf8_lossy(&out.stderr));
            out.status.success()
        };
        assert!(far(RECEIVE, "far"));
        assert_eq!(log(), "");
        // The plain command does start them: on every git the one that lists what an object
        // directory borrows, and the hooks a configuration names on a git that has those.
        far("git-receive-pack", "plain");
        assert!(log().contains("alternates"), "{:?}", log());
        let version = String::from_utf8(plain(dir, &["version"]).output().unwrap().stdout).unwrap();
        let minor: u32 = version.split('.').nth(1).unwrap().parse().unwrap();
        assert_eq!(log().contains("configured"), minor >= 54, "{version}: {}", log());
    });
}

// ---- What cannot be had, and what never ends

#[test]
fn a_machine_without_git_says_so() {
    const NAME: &str = "a_machine_without_git_says_so";
    // The places are made by the parent; the child has `sh` alone on its PATH.
    let setup = |dir: &Path| {
        repository(&dir.join("p"), "sha1");
        make(dir, REPO, Format::Sha1).unwrap();
        symlink("/bin/sh", dir.join("bin/sh")).unwrap();
    };
    let own_path = std::env::var("MIRROR_TEST_DIR").is_ok();
    if own_path {
        let dir = PathBuf::from(std::env::var("MIRROR_TEST_DIR").unwrap());
        let only = Command::new(std::env::current_exe().unwrap()).args(["--exact", &format!("mirror::tests::{NAME}"), "--nocapture"]).env_remove("MIRROR_TEST_DIR").env("MIRROR_TEST_BARE", &dir).env("PATH", dir.join("bin")).output().unwrap();
        assert!(only.status.success(), "{}{}", String::from_utf8_lossy(&only.stdout), String::from_utf8_lossy(&only.stderr));
        return;
    }
    if let Ok(dir) = std::env::var("MIRROR_TEST_BARE") {
        let dir = PathBuf::from(dir);
        let (place, mirror, id) = (dir.join("p"), dir.join(format!("{REPO}.git")), "a".repeat(40));
        assert_eq!(look(&place, &[def("main", "main")]), Err(Reason::NoGit));
        assert_eq!(pair(&mirror, L1), Err(Reason::NoGit));
        assert_eq!(make(&dir, "other", Format::Sha1), Err(Reason::NoGit));
        assert_eq!(push(&dir.join("own"), &place, &mirror, L1, &Pair { head: id, base: None, of: def("main", "main") }, None), Pushed::Failed(Reason::NoGit));
        assert_eq!(crate::git_version(Duration::from_secs(20)).unwrap(), None);
        return;
    }
    alone(NAME, &[], setup, |_| unreachable!());
}

/// Apple's `git` without its developer tools is there, and only fails.
#[test]
fn which_git_there_is_is_asked_of_it_and_a_name_alone_is_none() {
    const NAME: &str = "which_git_there_is_is_asked_of_it_and_a_name_alone_is_none";
    alone(NAME, &[], |_| (), |dir| {
        let long = Duration::from_secs(20);
        let is = |says: &str| script(&dir.join("bin/git"), &format!("#!/bin/sh\n{says}\n"));
        let found = |version: &str, reads| Some(crate::GitHere { version: version.into(), reads });
        // Whether it reads code is what it knows, not its number: an option can be brought back to an older one.
        is("[ \"$*\" = '--no-lazy-fetch --version' ] && echo 'git version 2.39.4 (Apple Git-157)'");
        assert_eq!(crate::git_version(long).unwrap(), found("2.39.4", true));
        is("[ \"$*\" = --version ] && echo 'git version 2.39.3' && exit; echo 'unknown option: --no-lazy-fetch' >&2; exit 129");
        assert_eq!(crate::git_version(long).unwrap(), found("2.39.3", false));
        is("echo 'xcrun: error: invalid active developer path' >&2; exit 1");
        assert_eq!(crate::git_version(long).unwrap(), None);
        is("echo 'something else'");
        assert!(crate::git_version(long).is_err());
        is("sleep 600");
        let started = Instant::now();
        assert_eq!(crate::git_version(Duration::from_millis(300)).unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(20));
    });
}

#[test]
fn a_git_too_old_says_which() {
    const NAME: &str = "a_git_too_old_says_which";
    let old = |dir: &Path| script(&dir.join("bin/git"), "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'git version 2.39.5 (Apple Git-154)'; exit; fi\necho 'unknown option: --no-lazy-fetch' >&2\nexit 129\n");
    alone(NAME, &[], old, |dir| {
        let old = Reason::GitTooOld { found: "2.39.5".into(), required: "2.45".into() };
        std::fs::create_dir_all(dir.join("p/.git")).unwrap();
        assert_eq!(look(&dir.join("p"), &[]), Err(old.clone()));
        assert_eq!(make(dir, REPO, Format::Sha1), Err(old));
        assert!(!dir.join(format!("{REPO}.git")).exists());
    });
}

/// The processes whose words hold `word`.
fn running(word: &str) -> Vec<String> {
    let out = Command::new("ps").args(["-axww", "-o", "pid=,command="]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(word)).map(str::to_string).collect()
}

#[test]
fn a_place_whose_config_never_ends_is_left_at_its_limit() {
    let rig = Rig::new();
    let fifo = rig.path("fifo");
    assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let config = rig.place.join(".git/config");
    write(&config, &format!("{}[include]\n\tpath = {}\n", std::fs::read_to_string(&config).unwrap(), fifo.display()));
    let started = Instant::now();
    let limit = Duration::from_millis(700);
    assert_eq!(look_within(&rig.place, &[def("work", "main")], limit), Err(Reason::TimedOut));
    assert!((limit..Duration::from_secs(10)).contains(&started.elapsed()), "{:?}", started.elapsed());
    let word = rig.tmp.path().file_name().unwrap().to_str().unwrap();
    until("no process is left", || running(word).is_empty());
}

#[test]
fn a_push_that_never_ends_is_ended_with_all_it_started() {
    const NAME: &str = "a_push_that_never_ends_is_ended_with_all_it_started";
    alone(NAME, &[], stoppable, |dir| {
        let rig = Rig::new();
        let of = seen(&rig.place, &def("work", "main"));
        std::fs::write(dir.join("hold-receive"), "").unwrap();
        let got = super::push(&rig.path("own"), &rig.place, &rig.mirror, L1, &of, None, Duration::from_millis(1500));
        assert_eq!(got, Pushed::Unknown(Reason::TimedOut));
        assert!(dir.join("held").exists());
        let word = rig.tmp.path().file_name().unwrap().to_str().unwrap();
        until("no process is left", || running(word).is_empty());
        assert_eq!(pair(&rig.mirror, L1), Ok(Holds::Nothing));
        done(rig.push(L1, &of, None));
    });
}

/// A command of `sh`.
fn shell(script: &str) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", script]);
    c
}

#[test]
fn an_answer_that_may_not_be_whole_is_no_answer() {
    // Its process ends at once and one it started keeps the pipe: more could still come.
    let sleep = format!("sleep 47.{}", std::process::id());
    assert!(runner::run_within(shell(&format!("{sleep} & echo part")), b"", Duration::from_millis(500)).unwrap().is_none());
    until("no process is left", || running(&sleep).is_empty());
}

#[test]
fn an_answer_longer_than_is_held_is_a_failure() {
    let long = Duration::from_secs(20);
    // Both pipes busy, `n` bytes on each; the writer ends well, whatever was read of them.
    let run = |out: u64, err: u64, most: u64| runner::run_capped(shell(&format!("head -c {out} /dev/zero & head -c {err} /dev/zero >&2; wait")), b"", long, most);
    for most in [100, 70_000] {
        for n in [most - 1, most] {
            let got = run(n, n, most).unwrap().unwrap();
            assert_eq!((got.stdout.len() as u64, got.stderr.len() as u64, got.status.success()), (n, n, true));
        }
        for (out, err) in [(most + 1, 1), (1, most + 1), (most + 1, most + 1), (most * 40, most * 40)] {
            assert!(run(out, err, most).is_err(), "{out} {err} of {most}");
        }
    }
    // One that would never end is ended, with what it started.
    let sleep = format!("sleep 48.{}", std::process::id());
    let started = Instant::now();
    assert!(runner::run_capped(shell(&format!("{sleep} & yes")), b"", long, 1000).is_err());
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(running(&sleep).is_empty());
}

#[test]
fn a_pipe_that_cannot_be_read_ends_the_run() {
    struct Bad;
    impl std::io::Read for Bad {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("no more"))
        }
    }
    let sleep = format!("sleep 49.{}", std::process::id());
    let got = runner::run_through(shell(&format!("{sleep} & {sleep}")), b"", None, Duration::from_secs(20), 1000, |_| Box::new(Bad));
    assert_eq!(got.unwrap_err().to_string(), "no more");
    assert!(running(&sleep).is_empty());
    assert!(running("(sh)").iter().all(|l| !l.contains(&sleep)));
}

#[test]
fn what_a_run_leaves_behind_has_its_time_to_end_and_no_more() {
    let tmp = tempfile::tempdir().unwrap();
    let tidy = tmp.path().join("tidy");
    let sleep = format!("sleep 50.{}", std::process::id());
    // The first ends at once. One it left takes a while to put its things away; one never ends.
    let script = format!("(trap 'sleep 0.5; echo done > {}; exit' TERM; while :; do sleep 0.05; done) & (trap '' TERM; while :; do {sleep}; done) & exit 0", tidy.display());
    let started = Instant::now();
    assert!(runner::run_within(shell(&script), b"", Duration::from_millis(400)).unwrap().is_none());
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(std::fs::read_to_string(&tidy).unwrap(), "done\n");
    assert!(running(&sleep).is_empty());
}

/// Every file and directory under `dir`, with what is in the files.
fn contents(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all = vec![];
    let mut open = vec![dir.to_path_buf()];
    while let Some(at) = open.pop() {
        for f in std::fs::read_dir(&at).unwrap() {
            let f = f.unwrap();
            let dir = f.file_type().unwrap().is_dir();
            all.push((f.path(), if dir { vec![] } else { std::fs::read(f.path()).unwrap_or_default() }));
            if dir {
                open.push(f.path());
            }
        }
    }
    all.sort();
    all
}

/// The directory a push is made from is chosen by its name: whatever else stands there loses
/// nothing, and the push goes on beside it.
#[test]
fn nothing_that_stands_where_a_push_is_made_from_is_changed() {
    let rig = Rig::new();
    let mut expected = rig.sent(L1);
    let other = Rig::new();
    other.sent(L1);
    let file = rig.path("a file");
    write(&file, "kept");
    // It has the names of ours in it, and what is somebody's.
    let folder = rig.path("a folder");
    for (name, text) in [("workriver-push", ""), ("workriver-mirror", "notes"), ("HEAD", "x"), ("kept", "kept")] {
        write(&folder.join(name), text);
    }
    symlink(&other.mirror, rig.path("a link")).unwrap();
    for own in [&other.mirror, &rig.place, &rig.place.join(".git"), &file, &folder, &rig.path("a link")] {
        commit(&rig.place, "a.txt", &own.display().to_string());
        let of = seen(&rig.place, &def("work", "main"));
        let before = (contents(rig.tmp.path()), contents(&other.mirror));
        expected = done(push(own, &rig.place, &rig.mirror, L1, &of, Some(&expected)));
        let after = contents(rig.tmp.path());
        for had in before.0.iter().filter(|(at, _)| !at.starts_with(&rig.mirror)) { assert!(after.contains(had), "{own:?}: {:?} changed", had.0) }
        assert!(contents(&other.mirror) == before.1, "{own:?}");
    }
    // The copy itself, which gets its pair as from anywhere and keeps those it had.
    let first = held(&rig.mirror, L1).pair.head;
    commit(&rig.place, "a.txt", "the last");
    done(push(&rig.mirror, &rig.place, &rig.mirror, L1, &seen(&rig.place, &def("work", "main")), Some(&expected)));
    sh(&rig.mirror, &["ls-tree", "-r", &first]);
    // It is not pushed to itself.
    let own = seen(&rig.place, &def("main", "main"));
    assert!(matches!(push(&rig.path("own"), &rig.mirror, &rig.mirror, L2, &own, None), Pushed::Failed(Reason::Other { .. })));
}

#[test]
fn nothing_that_stands_where_a_mirror_is_made_aside_is_taken_away() {
    let rig = Rig::new();
    rig.sent(L1);
    let root = rig.mirror.parent().unwrap();
    // A whole mirror somebody set aside there; somebody's folder with the names of ours in it.
    std::fs::rename(&rig.mirror, root.join(format!("{UNFINISHED}{REPO}.git.0"))).unwrap();
    for (dir, mark) in [(format!(".new-{REPO}"), "notes"), (format!("{UNFINISHED}{REPO}.git.1"), "")] {
        write(&root.join(&dir).join("workriver-mirror"), mark);
        write(&root.join(&dir).join("kept/it"), "kept");
    }
    let before = contents(root);
    make(root, REPO, Format::Sha1).unwrap();
    assert_eq!(pairs(&rig.mirror), Ok(vec![]));
    let after = contents(root);
    assert!(before.iter().all(|had| after.contains(had)));
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 4, "nothing of its own is left aside");
}

/// The repository that is copied can look like a directory to push from, and stand where one is
/// looked for: the first name, or a later one. Nothing is written in it.
#[test]
fn the_repository_itself_is_never_what_it_is_pushed_from() {
    let rig = Rig::new();
    let mut expected = None;
    for (own, at) in [("a", "a"), ("b", "b.1")] {
        write(&rig.path("b"), "taken");
        let bare = rig.path(at);
        made(&bare, Format::Sha1, OWN, None).unwrap();
        commit(&rig.place, "a.txt", at);
        // With no upkeep of git's own, which would go on in the background.
        sh(&bare, &["-c", "maintenance.auto=false", "-c", "gc.auto=0", "fetch", "-q", rig.place.to_str().unwrap(), "main:main", "work:work"]);
        let before = contents(&bare);
        let of = seen(&bare, &def("work", "main"));
        expected = Some(done(push(&rig.path(own), &bare, &rig.mirror, L1, &of, expected.as_deref())));
        assert!(contents(&bare) == before, "{at}: something was written");
        assert_eq!(held(&rig.mirror, L1).pair, of);
    }
}

/// Nothing is taken away, not even what could not be finished: its path can lead elsewhere by then.
#[test]
fn a_directory_that_cannot_be_made_is_left_as_it_is() {
    let rig = Rig::new();
    let root = rig.path("root");
    std::fs::create_dir(&root).unwrap();
    // Its place is taken between the look at it and the end of its making.
    let at = root.join("x");
    write(&at.join("kept"), "kept");
    let before = contents(&root);
    assert!(made(&at, Format::Sha1, OWN, None).is_err());
    let after = contents(&root);
    assert!(before.iter().all(|had| after.contains(had)));
    assert!(root.join(format!("{UNFINISHED}x.0/config")).exists());
}

/// A cause that stays does not fill the disk: a few are left, and then the reason says what to do.
#[test]
fn a_making_that_goes_on_failing_leaves_a_few_and_says_what_is_in_the_way() {
    let rig = Rig::new();
    let root = rig.path("root");
    let at = root.join("x.git");
    write(&at.join("kept"), "kept");
    let make = || made(&at, Format::Sha1, OWN, None);
    let left = |n: u32| root.join(format!("{UNFINISHED}x.git.{n}"));
    for n in 0..UNFINISHED_MOST {
        assert!(make().is_err() && left(n).exists(), "{n}");
    }
    // The cause is gone, and what it left is still there.
    std::fs::remove_dir_all(&at).unwrap();
    let before = contents(&root);
    let Err(Reason::Other { detail }) = make().map_err(Reason::received) else { panic!() };
    assert!(detail.contains(&format!("{UNFINISHED}x.git.")) && detail.contains("remove"), "{detail}");
    assert!(contents(&root) == before);
    // Of another name none is in the way, nor one of those once it was taken away by hand.
    made(&root.join("y.git"), Format::Sha1, OWN, None).unwrap();
    std::fs::remove_dir_all(left(1)).unwrap();
    make().unwrap();
    assert!(at.join("config").exists() && !left(1).exists());
}

// ---- Over ssh. The ssh is a script that runs here what it is asked to run there; the real one is
// in the product's own tests.

/// What stands for ssh: its arguments are a line of `asked`. It runs what is in `hold-ssh` instead,
/// twice at once, or says what is in `says` and fails. **It is never looked for on PATH**, where the
/// one of whoever runs this is too: its directory has the character that parts a PATH.
fn stands_in(dir: &Path) {
    let d = dir.display();
    std::fs::create_dir(dir.join("in: its own")).unwrap();
    script(&dir.join("in: its own/ssh"), &format!("#!/bin/sh\necho \"$*\" >> '{d}/asked'\n[ ! -e '{d}/hold-ssh' ] || {{ mv '{d}/hold-ssh' '{d}/held'; $(cat '{d}/held') & $(cat '{d}/held'); }}\n\
        [ ! -e '{d}/says' ] || {{ cat '{d}/says' >&2; exit 255; }}\nfor last; do :; done\nexec sh -c \"$last\"\n"));
}

const NAME: &str = "workriver-test.invalid";

fn far(dir: &Path) -> Far {
    Far::new(NAME.into(), format!("'{}' -o 'IgnoreUnknown=*'", dir.join("in: its own/ssh").display())).unwrap()
}

fn over(far: &Far, rig: &Rig, line: &str, pair: &Pair, expected: Option<&str>) -> Pushed {
    far.push(&rig.path("own"), &rig.place, &rig.mirror, line, pair, expected, PUSH_LIMIT)
}

#[test]
fn over_ssh_a_pair_arrives_and_what_the_ref_is_is_never_guessed() {
    alone("over_ssh_a_pair_arrives_and_what_the_ref_is_is_never_guessed", &[("GIT_SSH_COMMAND", "false"), ("GIT_SSH_VARIANT", "plink")], stands_in, |dir| {
        let (rig, far) = (Rig::new(), far(dir));
        let first = seen(&rig.place, &def("work", "main"));
        let id = done(over(&far, &rig, L1, &first, None));
        assert_eq!(held(&rig.mirror, L1), Held { id: id.clone(), pair: first.clone() });
        let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
        assert!(asked.starts_with(&format!("-o IgnoreUnknown=* {NAME} {RECEIVE} '")), "{asked}");
        // The mirror moved on: another's push.
        commit(&rig.place, "a.txt", "three");
        let next = seen(&rig.place, &def("work", "main"));
        assert_eq!(over(&far, &rig, L1, &next, None), Pushed::Stale);
        // Refused there, for a reason git names and for one it does not.
        let lock = rig.mirror.join(format!("{LINES}{L1}.lock"));
        write(&lock, "");
        assert_eq!(over(&far, &rig, L1, &next, Some(&id)), Pushed::Failed(Reason::Locked));
        std::fs::remove_file(&lock).unwrap();
        let lines = rig.mirror.join(LINES);
        std::fs::set_permissions(&lines, std::fs::Permissions::from_mode(0o500)).unwrap();
        let got = over(&far, &rig, L1, &next, Some(&id));
        std::fs::set_permissions(&lines, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(&got, Pushed::Unknown(Reason::Refused { detail }) if !detail.contains('/')), "{got:?}");
        // No copy there, a repository of another kind, and an ssh that gets nowhere.
        std::fs::rename(&rig.mirror, rig.path("away")).unwrap();
        assert_eq!(over(&far, &rig, L1, &next, Some(&id)), Pushed::Failed(Reason::NoMirror));
        std::fs::rename(rig.path("away"), &rig.mirror).unwrap();
        let other = Rig::of("sha256");
        let theirs = seen(&other.place, &def("work", "main"));
        let got = far.push(&other.path("own"), &other.place, &rig.mirror, L1, &theirs, None, PUSH_LIMIT);
        println!("another format: {got:?}");
        assert!(matches!(got, Pushed::Unknown(Reason::Other { .. })), "{got:?}");
        write(&dir.join("says"), "Welcome.\r\nNo ED25519 host key is known for it.\r\nHost key verification failed.\r\n");
        assert_eq!(over(&far, &rig, L1, &next, Some(&id)), Pushed::Unknown(other_words("Host key verification failed.")));
        std::fs::remove_file(dir.join("says")).unwrap();
        assert_eq!(held(&rig.mirror, L1).id, id);
        done(over(&far, &rig, L1, &next, Some(&id)));
    });
}

/// A repository that broke, was removed and cloned anew has the base and not the commits that no
/// remote had. Its line goes on, here and over ssh, and only over the pair that was expected.
#[test]
fn a_repository_cloned_anew_is_pushed_over_a_pair_whose_head_it_does_not_have() {
    let prepare = |dir: &Path| {
        stands_in(dir);
        stoppable(dir);
    };
    alone("a_repository_cloned_anew_is_pushed_over_a_pair_whose_head_it_does_not_have", &[], prepare, |dir| {
        let far = far(dir);
        for ssh in [false, true] {
            let rig = Rig::new();
            let send = |pair: &Pair, expected: &str| {
                let _ = std::fs::remove_file(dir.join("calls"));
                let end = if ssh { over(&far, &rig, L1, pair, Some(expected)) } else { rig.push(L1, pair, Some(expected)) };
                (end, std::fs::read_to_string(dir.join("calls")).unwrap())
            };
            // With the expected head there it is asked for as ever.
            let as_ever = |calls: &str| {
                let words = runner::GIT.strip_prefix("git ").unwrap();
                let push = calls.lines().find(|l| l.contains(" push --porcelain ")).unwrap();
                assert!(push.starts_with(&format!("{words} --git-dir=")) && !calls.contains(" replace "), "{calls}");
            };
            let now = || seen(&rig.place, &def("work", "main"));
            let first = rig.sent(L1);
            commit(&rig.place, "a.txt", "three");
            let (end, calls) = send(&now(), &first);
            let second = done(end);
            as_ever(&calls);

            // Not as git clones a path, with every object there is.
            let remote = rig.path("remote");
            sh(rig.tmp.path(), &["clone", "-q", "--no-local", "--bare", "--single-branch", "--branch", "main", rig.place.to_str().unwrap(), remote.to_str().unwrap()]);
            let gone = now().head;
            std::fs::remove_dir_all(&rig.place).unwrap();
            sh(rig.tmp.path(), &["clone", "-q", remote.to_str().unwrap(), rig.place.to_str().unwrap()]);
            assert!(!plain(&rig.place, &["cat-file", "-e", &gone]).output().unwrap().status.success());
            sh(&rig.place, &["checkout", "-qb", "work"]);
            commit(&rig.place, "a.txt", "anew");
            let anew = now();
            assert_eq!(send(&anew, &first).0, Pushed::Stale, "over ssh: {ssh}");
            let third = done(send(&anew, &second).0);
            assert_eq!(held(&rig.mirror, L1), Held { id: third.clone(), pair: anew.clone() });
            assert_eq!(sh(&rig.mirror, &["show", &format!("{}:a.txt", anew.head)]), "anew");
            // What was there before stays readable.
            sh(&rig.mirror, &["rev-list", &second]);
            commit(&rig.place, "a.txt", "and on");
            let (end, calls) = send(&now(), &third);
            done(end);
            as_ever(&calls);
        }
    });
}

/// The one that was cloned anew gives way to the one of before, kept aside until then, and so on:
/// neither has the other's head, and a pair that comes again has the id it had.
#[test]
fn a_repository_put_back_is_pushed_over_the_one_cloned_anew() {
    alone("a_repository_put_back_is_pushed_over_the_one_cloned_anew", &[], stands_in, |dir| {
        let far = far(dir);
        for ssh in [false, true] {
            let rig = Rig::new();
            let (other, aside) = (rig.path("other"), rig.path("aside"));
            sh(rig.tmp.path(), &["clone", "-q", "--no-local", "--single-branch", "--branch", "main", rig.place.to_str().unwrap(), other.to_str().unwrap()]);
            sh(&other, &["checkout", "-qb", "work"]);
            commit(&other, "a.txt", "anew");
            let swap = || {
                for (from, to) in [(&rig.place, &aside), (&other, &rig.place), (&aside, &other)] {
                    std::fs::rename(from, to).unwrap();
                }
            };
            let push = |expected: Option<&str>| {
                let pair = seen(&rig.place, &def("work", "main"));
                let id = done(if ssh { over(&far, &rig, L1, &pair, expected) } else { rig.push(L1, &pair, expected) });
                assert_eq!(held(&rig.mirror, L1), Held { id: id.clone(), pair });
                id
            };
            let before = push(None);
            swap();
            let anew = push(Some(&before));
            swap();
            assert_eq!(push(Some(&anew)), before, "over ssh: {ssh}");
            swap();
            assert_eq!(push(Some(&before)), anew);
            commit(&rig.place, "a.txt", "and on");
            let on = push(Some(&anew));
            swap();
            assert_eq!(push(Some(&on)), before);
        }
    });
}

fn other_words(words: &str) -> Reason { Reason::Other { detail: words.into() } }

#[test]
fn why_a_push_over_ssh_ended_is_the_line_before_gits_own() {
    let went = "\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n";
    for (said, why) in [
        (format!("Welcome.\nuser@box: Permission denied (publickey).{went}"), "user@box: Permission denied (publickey)."),
        (format!("env: git-receive-pack: No such file or directory\n{went}"), "env: git-receive-pack: No such file or directory"),
        ("fatal: protocol error: bad line length character: Welc\nfatal: the remote end hung up unexpectedly\n".into(), "fatal: protocol error: bad line length character: Welc"),
        // Nothing before it, and none of the two.
        (went.into(), "fatal: Could not read from remote repository."),
        ("warning: a\nerror: b\nfatal: c\n".into(), "error: b"),
        (String::new(), "git ended without a word"),
    ] {
        assert_eq!(why_it_went(said.as_bytes()), why);
    }
}

#[test]
fn over_ssh_a_push_ends_with_all_it_started_once_it_is_told() {
    alone("over_ssh_a_push_ends_with_all_it_started_once_it_is_told", &[], stands_in, |dir| {
        let (rig, far) = (Rig::new(), far(dir));
        let of = seen(&rig.place, &def("work", "main"));
        let sleep = format!("sleep 46.{}", std::process::id());
        write(&dir.join("hold-ssh"), &sleep);
        let started = Instant::now();
        std::thread::scope(|s| {
            let push = s.spawn(|| over(&far, &rig, L1, &of, None));
            until("ssh runs", || dir.join("held").exists() && running(&sleep).len() == 2);
            far.end();
            assert!(matches!(push.join().unwrap(), Pushed::Unknown(_)));
        });
        until("no process is left", || running(&sleep).is_empty() && running(rig.tmp.path().file_name().unwrap().to_str().unwrap()).is_empty());
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
        // Nor does one that begins later stay.
        write(&dir.join("hold-ssh"), &sleep);
        assert!(matches!(over(&far, &rig, L1, &of, None), Pushed::Unknown(_)));
        until("no process is left", || running(&sleep).is_empty());
        assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
        assert_eq!(pair(&rig.mirror, L1), Ok(Holds::Nothing));
    });
}
