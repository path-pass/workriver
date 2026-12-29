//! A line's code is read from the data service's copy of its repository and from nowhere else
//! (machines.md 5), wherever the line's team is; and what is known of that copy (`/code`).
use super::*;

/// [`served`] with one more line in the shared repository: open, of the first team, or of an
/// intent on machine B, which never connected.
fn with_a_line(on_b: bool, setting: impl FnOnce(&Fx)) -> (Fx, Serve, String, LineId) {
    let made = std::cell::RefCell::new(None);
    let fx = Fx::with(|w, team, _| *made.borrow_mut() = Some(if on_b { a_line_on_b(w) } else { w.line(team, Some(&w.remote)) }));
    setting(&fx);
    let (fx, s, user) = serve_fx(fx);
    (fx, s, user, made.into_inner().unwrap())
}

pub(super) fn a_line_on_b(w: &World) -> LineId {
    let away = w.team("away");
    let line = w.line(&away, Some(&w.remote));
    w.n.raw().execute("UPDATE intent SET machine_id = ?1 WHERE id = ?2", workriver::store::rusqlite::params![node::B, away.intent.as_str()]).unwrap();
    line
}

fn read(s: &Serve, token: &str, line: &LineId, what: &str) -> Answer {
    get(s.port, &format!("/api/lines/{}/{what}", line.as_str()), token)
}

fn code(s: &Serve, token: &str, line: &LineId) -> Value {
    ok(read(s, token, line, "code"))
}

fn refusal(a: &Answer) -> (u16, String) {
    (a.status, a.code())
}

/// Reads until `is`: what the machine does takes its time.
pub(super) fn code_until(s: &Serve, user: &str, line: &LineId, is: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let c = code(s, user, line);
        if is(&c) { return c }
        assert!(Instant::now() < until, "{c}\n{}", s.log());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ends the machine service, so that nothing but the test writes to a copy.
fn cut(s: &mut Serve, user: &str, line: &LineId) {
    let child = s.pair.machine.as_mut().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    code_until(s, user, line, |c| c["machine"]["link"]["state"] == "cut_off");
}

fn the_copy(fx: &Fx) -> PathBuf {
    copies(fx).join(format!("{}.git", fx.w.remote.as_str()))
}

/// The page has one sentence for most reasons and sends the user to the log: one line of it has
/// all of `what`.
fn logged(s: &Serve, what: &[&str]) {
    let log = s.log();
    assert!(log.lines().any(|line| what.iter().all(|what| line.contains(what))), "no line has {what:?}:\n{log}");
}

/// What a page does that has no code to show: it reads again at each notice, and only then.
fn diff_once_told(s: &Serve, user: &str, line: &LineId, told: &mut Stream) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        told.change_by("code", until);
        let a = read(s, user, line, "diff");
        if a.status == 200 { return a.json() }
        assert_eq!(a.code(), "diff.not_arrived", "{}", a.body);
    }
}

#[test]
fn a_page_that_waits_for_code_is_told_when_it_arrives() {
    let (fx, s, user, line) = with_a_line(false, |_| ());
    let mut told = Stream::open(s.port, &user).ok().unwrap();
    assert_eq!(told.next().0, "stream");
    assert_eq!(read(&s, &user, &line, "diff").code(), "diff.not_arrived");
    let r = repo_not_copied(&fx);
    ok(post(s.port, &format!("/api/lines/{}/edit", line.as_str()), &fx.teamlead, &json!({"base": "main"})));
    assert_eq!(diff_once_told(&s, &user, &line, &mut told)["to"], json!(r.c2));
}

/// Nothing fails when a copy goes away, for nothing is pushed with no new commit: a read finds
/// it, once, and the machine brings the same code again. The line is the only one there is: with
/// another that has just ended, the list is sent again for that one, and the read is not needed.
#[test]
fn a_copy_that_went_away_is_brought_again_after_one_read() {
    let made = std::cell::RefCell::new(None);
    let fx = Fx::with(|w, team, _| {
        assert_eq!(w.n.raw().execute("UPDATE line SET ended_at = '2020-01-01T00:00:00.000Z' WHERE state = 'closed'", []).unwrap(), 2);
        *made.borrow_mut() = Some(w.line(team, Some(&w.remote)));
    });
    let line = made.into_inner().unwrap();
    let r = repo_not_copied(&fx);
    let (fx, s, user) = serve_fx(fx);
    let there = || workriver_scan::mirror::pair(&the_copy(&fx), line.as_str());
    let held = code_until(&s, &user, &line, |c| c["copy"]["state"] == "held");
    let was = there().unwrap();
    for what in ["diff", "code"] {
        // The machine's last answer is heard, and a list that was still due is given.
        std::thread::sleep(3 * workriver::code::PACE);
        std::fs::remove_dir_all(the_copy(&fx)).unwrap();
        let mut told = Stream::open(s.port, &user).ok().unwrap();
        assert_eq!(told.next().0, "stream");
        let a = read(&s, &user, &line, what);
        match what {
            "diff" => assert_eq!(a.code(), "diff.not_arrived"),
            _ => assert_eq!(ok(a)["copy"], json!({"state": "none"})),
        }
        // Looked for on the disk: another read would be a second one.
        let until = Instant::now() + Duration::from_secs(60);
        while there().ok().as_ref() != Some(&was) {
            assert!(Instant::now() < until, "{:?}\n{}", there(), s.log());
            std::thread::sleep(Duration::from_millis(50));
        }
        let d = diff_once_told(&s, &user, &line, &mut told);
        assert_eq!((&d["to"], &d["pair"]), (&json!(r.c2), &held["copy"]["pair"]));
    }
}

/// Neither machine has the repository any more, and one of them never connected: both lines'
/// code is read, by all three routes, as it was copied.
#[test]
fn a_line_is_read_from_its_copy_whatever_machine_it_is_on() {
    let (fx, s, user, there) = with_a_line(true, |_| ());
    let r = repo(&fx);
    let pairs = [&fx.line, &there].map(|line| copied_of(&fx, &copies(&fx), &r.dir, line));
    std::fs::remove_dir_all(&r.dir).unwrap();
    for (line, pair) in [&fx.line, &there].into_iter().zip(pairs) {
        let d = ok(read(&s, &user, line, "diff"));
        assert_eq!((&d["from"], &d["to"], &d["pair"]), (&json!(r.fork), &json!(r.c2), &json!(pair)));
        assert_eq!((paths(&d["files"]), hashes(&d)), (vec!["a.txt".into(), "b.txt".into()], vec![r.c2.clone(), r.c1.clone()]));
        // As the panel of a task on it reads them.
        assert_eq!(hashes(&ok(read(&s, &user, line, "diff?patches=no"))), hashes(&d));
        let w = ok(read(&s, &user, line, &format!("whole?reading={}&path=a.txt", d["reading"].as_str().unwrap())));
        assert!(patch(&w["file"]).ends_with("@@ -1 +1,2 @@\n 1\n+2\n"), "{w}");
        assert_eq!(code(&s, &user, line)["copy"], json!({"state": "held", "pair": pair, "current": true}));
    }
    assert_eq!(code(&s, &user, &there)["machine"], json!({"id": node::B, "name": "b", "link": {"state": "never_connected"}}));
    ok(post(s.port, &format!("/api/machines/{}/remove", node::B), &user, &json!({})));
    assert_eq!(code(&s, &user, &there)["machine"]["link"], json!({"state": "removed"}));
    assert_eq!(read(&s, &user, &there, "diff").status, 200, "what was copied stays");
}

fn card(s: &Serve, token: &str) -> Value {
    let a = get(s.port, &format!("/api/machines/{}/processes", node::A), token);
    let log = s.log();
    let why: Vec<&str> = log.lines().filter(|line| line.contains("WARN")).collect();
    assert_eq!(a.status, 200, "{}\n{why:#?}", a.body);
    a.json()
}

#[test]
fn the_users_card_says_which_git_there_is_and_what_the_copies_take() {
    let (fx, s, user) = served();
    copied(&fx, &repo(&fx).dir);
    let c = card(&s, &user);
    let version = String::from_utf8(Command::new("git").arg("--version").output().unwrap().stdout).unwrap();
    assert_eq!(c["git"], json!({"state": "found", "version": version.split_whitespace().nth(2).unwrap()}));
    assert_eq!(c["copies"]["state"], "measured", "{c}");
    assert!(c["copies"]["bytes"].as_u64().unwrap() > 0, "{c}");
    let theirs = card(&s, &fx.teamlead);
    assert!(theirs.get("git").is_none() && theirs.get("copies").is_none(), "{theirs}");
}

/// Each service says it once, as it starts. A git that does not answer costs the card nothing
/// but its version.
#[test]
fn a_missing_git_is_said_at_the_start_and_a_silent_one_leaves_the_card_whole() {
    let fx = Fx::new();
    let bin = TempDir::new().unwrap();
    let is = |says: &str| {
        let new = bin.path().join("new");
        std::fs::write(&new, format!("#!/bin/sh\n{says}\n")).unwrap();
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(new, bin.path().join("git")).unwrap();
    };
    is("exit 1");
    let path = format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap());
    let s = Serve::with(&fx.data, &[("PATH", &path)]).unwrap();
    // A card read while agents start may be told to try again.
    let (_fx, s, user) = settled_fx(fx, s);
    let said = || s.log().lines().filter(|line| line.contains("git was not found")).count();
    let until = Instant::now() + Duration::from_secs(60);
    while said() < 2 {
        assert!(Instant::now() < until, "{}", s.log());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(card(&s, &user)["git"], json!({"state": "missing"}));
    is("[ \"$1\" = --version ] && echo 'git version 2.39.3' && exit; echo 'unknown option: --no-lazy-fetch' >&2; exit 129");
    assert_eq!(card(&s, &user)["git"], json!({"state": "too_old", "version": "2.39.3", "required": "2.45"}));
    is("exec sleep 40");
    for _ in 0..2 {
        let c = card(&s, &user);
        assert!(c.get("git").is_none() && c["items"].is_array() && c["files"].is_array(), "{c}");
        assert_eq!(c["copies"]["state"], "measured", "{c}");
    }
    assert_eq!(said(), 2, "{}", s.log());
}

/// Before anything arrived, with no copy of the repository and with one that has nothing of
/// the line.
#[test]
fn a_line_with_no_code_yet_says_so() {
    let (fx, mut s, user) = served();
    cut(&mut s, &user, &fx.line);
    let none = |what: &str| {
        for a in [read(&s, &user, &fx.line, "diff"), read(&s, &user, &fx.line, "diff?patches=no")] {
            assert_eq!(refusal(&a), (422, "diff.not_arrived".into()), "{what}: {}", a.body);
        }
        let c = code(&s, &user, &fx.line);
        assert_eq!((&c["line"], &c["copy"], c.get("failed")), (&json!(fx.line.as_str()), &json!({"state": "none"}), None), "{what}");
        assert!(c["machine"]["link"]["since_ms"].as_u64().unwrap() > 0, "{c}");
    };
    none("no copy");
    let _ = std::fs::create_dir(copies(&fx));
    std::fs::set_permissions(copies(&fx), std::fs::Permissions::from_mode(0o700)).unwrap();
    workriver_scan::mirror::make(&copies(&fx), fx.w.remote.as_str(), workriver_scan::mirror::Format::Sha1).unwrap();
    none("nothing of the line");
}

/// A commit made in this turn has not arrived when it is linked: by its full id it is, and the
/// answer says that nothing was checked, before any code of the line arrived and after; once it
/// has, the task has it. The beginning of an id is looked for in what has arrived, and nowhere
/// else. Who may link, and to which task, is asked as ever.
#[test]
fn a_commit_that_has_not_arrived_is_linked_by_its_full_id_alone() {
    let (fx, mut s, user) = served();
    cut(&mut s, &user, &fx.line);
    let r = repo_not_copied(&fx);
    let link_to = |task: &TaskId, token: &str, commit: &str| post(s.port, &format!("/api/tasks/{task}/commits"), token, &json!({"commit": commit}));
    let link = |commit: &str| link_to(&fx.implement, &user, commit);
    let short = |id: &str| {
        let a = link(&id[..9]);
        assert_eq!(refusal(&a), (404, "diff.not_in_line".into()), "{}", a.body);
        assert!(a.body.contains("give its full id"), "{}", a.body);
    };
    assert_eq!(ok(link(&r.c2)), json!({"commit": r.c2, "checked": false}));
    short(&r.c2);
    copied(&fx, &r.dir);
    assert_eq!(ok(link(&r.c2[..9])), json!({"commit": r.c2, "checked": true}));

    git(&r.dir, &["switch", "-q", "feat/x"]);
    let c3 = commit(&r.dir, "d.txt", "d\n", "c3: made in this turn");
    git(&r.dir, &["switch", "-q", "main"]);
    assert_eq!(ok(link(&c3)), json!({"commit": c3, "checked": false}));
    short(&c3);
    // What is in the copy is checked as ever: where the line began is no commit of its.
    assert_eq!(refusal(&link(&r.fork)), (404, "diff.not_in_line".into()));
    let unknown = "0".repeat(40);
    for token in [&fx.manager, &fx.blind, &fx.other_teamlead] {
        assert_eq!(link_to(&fx.implement, token, &unknown).status, 403);
    }
    assert_eq!(refusal(&link_to(&fx.gate, &user, &unknown)), (422, "commit.no_line".into()));

    copied(&fx, &r.dir);
    assert_eq!(hashes(&ok(read(&s, &user, &fx.line, "diff?patches=no"))), [c3.as_str(), &r.c2, &r.c1]);
    let rows = ok(get(s.port, &format!("/api/intents/{}/tasks", fx.team.intent), &user));
    let mut both = [r.c2.as_str(), &c3];
    both.sort();
    assert_eq!(rows["items"].as_array().unwrap().iter().find(|t| t["id"] == fx.implement.as_str()).unwrap()["linked"], json!(both));
    assert_eq!(ok(link(&c3)), json!({"commit": c3, "checked": true}));
}

/// The repository's copy has the commit, by another line, and nothing yet of the task's own: it
/// is checked as any that arrived, and the link it has stays.
#[test]
fn a_commit_of_another_line_is_not_linked_to_a_task_whose_line_has_no_code_yet() {
    let made = std::cell::RefCell::new(None);
    let fx = Fx::with(|w, team, _| {
        let line = w.line(team, Some(&w.remote));
        *made.borrow_mut() = Some(w.task(team, Kind::Implement, Some(&line)));
    });
    let (fx, mut s, user) = serve_fx(fx);
    let other = made.into_inner().unwrap();
    cut(&mut s, &user, &fx.line);
    let r = repo(&fx);
    let link = |task: &TaskId, commit: &str| post(s.port, &format!("/api/tasks/{task}/commits"), &user, &json!({"commit": commit}));
    assert_eq!(ok(link(&fx.implement, &r.c2)), json!({"commit": r.c2, "checked": true}));
    assert_eq!(refusal(&link(&other, &r.c2)), (404, "diff.not_in_line".into()));
    let rows = ok(get(s.port, &format!("/api/intents/{}/tasks", fx.team.intent), &user));
    let linked = |task: &TaskId| rows["items"].as_array().unwrap().iter().find(|t| t["id"] == task.as_str()).unwrap()["linked"].clone();
    assert_eq!((linked(&fx.implement), linked(&other)), (json!([r.c2]), Value::Null));
    // One the copy does not have at all is taken unchecked, as on any line.
    let unknown = "0".repeat(40);
    assert_eq!(ok(link(&other, &unknown)), json!({"commit": unknown, "checked": false}));
}

/// Three ways a copy is there and gives no pair of commits: its line's ref is another commit,
/// its place is of another make, and the directory the user named is away. None is read as
/// code, and none is "not arrived".
#[test]
fn a_copy_that_does_not_read_as_one_is_never_code() {
    let (fx, mut s, user) = served();
    let r = repo(&fx);
    cut(&mut s, &user, &fx.line);
    let unreadable = |s: &Serve, user: &str, line: &LineId, copy: Value| {
        let a = read(s, user, line, "diff");
        assert_eq!(refusal(&a), (422, "diff.unreadable".into()), "{}", a.body);
        for said in [fx.data.to_str().unwrap(), "mirror", "fatal", "git "] {
            assert!(!a.body.contains(said), "{said:?} in {}", a.body);
        }
        assert_eq!(code(s, user, line)["copy"], copy);
    };
    git(&the_copy(&fx), &["update-ref", &format!("refs/workriver/lines/{}", fx.line.as_str()), &r.c2]);
    unreadable(&s, &user, &fx.line, json!({"state": "unreadable"}));
    git(&the_copy(&fx), &["config", "core.bare", "false"]);
    unreadable(&s, &user, &fx.line, json!({"state": "unreadable", "reason": {"kind": "not_ours", "machine": "here"}}));
    logged(&s, &["NotOurs", fx.w.remote.as_str(), fx.line.as_str()]);
    drop(s);

    let named = fx._dir.path().join("named");
    let (away, s, user, line) = with_a_line(false, |fx| {
        configure(&fx.data, &json!({"machine_id": A, "machine_name": "here", "socket": fx.data.join("api.sock"), "page_port": 0, "mirrors": named}));
    });
    unreadable(&s, &user, &line, json!({"state": "unreadable", "reason": {"kind": "no_root", "machine": "here"}}));
    assert!(!named.exists(), "a place the user named is never made");
    let dir = away._dir.path().join("app");
    std::fs::create_dir(&dir).unwrap();
    std::process::Command::new("cp").arg("-R").arg(r.dir.join(".")).arg(&dir).status().unwrap();
    std::fs::create_dir(&named).unwrap();
    copied_of(&away, &named, &dir, &line);
    assert_eq!(ok(read(&s, &user, &line, "diff"))["to"], json!(r.c2), "back by itself");
}

/// A branch that shares nothing with its base is copied and has no change to show.
#[test]
fn a_line_that_never_meets_its_base_says_so() {
    let (fx, s, user) = served();
    let dir = fx._dir.path().join("app");
    std::fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    commit(&dir, "a.txt", "1\n", "the base");
    git(&dir, &["switch", "-q", "--orphan", "feat/x"]);
    commit(&dir, "b.txt", "1\n", "another beginning");
    git(&dir, &["switch", "-q", "main"]);
    copied(&fx, &dir);
    let a = read(&s, &user, &fx.line, "diff");
    assert_eq!(refusal(&a), (422, "diff.no_base".into()), "{}", a.body);
    assert_eq!(code(&s, &user, &fx.line)["copy"]["state"], "held");
}

/// What the machine last said is told while its link stands, git's own words to the user alone;
/// code of the line as it was defined before is said to be that.
#[test]
fn what_the_machine_said_and_an_older_definition_are_told() {
    let (fx, mut s, user, line) = with_a_line(false, |_| ());
    let edit = |to: Value| ok(post(s.port, &format!("/api/lines/{}/edit", line.as_str()), &fx.teamlead, &to));
    // Its place is a folder that is no repository.
    let place = projects::project_dir(&fx.data, &fx.w.project).join("app");
    std::fs::create_dir_all(&place).unwrap();
    edit(json!({"base": "main"}));
    let c = code_until(&s, &user, &line, |c| c["failed"]["kind"] == "other");
    assert!(!c["failed"]["detail"].as_str().unwrap().is_empty(), "{c}");
    let theirs = code(&s, &fx.teamlead, &line);
    assert_eq!((&theirs["failed"], &theirs["machine"]), (&json!({"kind": "other", "machine": "here"}), &c["machine"]));

    std::fs::remove_dir(&place).unwrap();
    repo(&fx);
    edit(json!({"base": "nope"}));
    let c = code_until(&s, &user, &line, |c| c["failed"]["kind"] == "no_base");
    assert_eq!((&c["failed"], &c["machine"]["link"]), (&json!({"kind": "no_base", "machine": "here"}), &json!({"state": "connected"})));
    logged(&s, &["NoBase", node::A, fx.w.remote.as_str(), line.as_str()]);
    edit(json!({"base": "main"}));
    // The copy has it a moment before the machine says that it arrived.
    let c = code_until(&s, &user, &line, |c| c["copy"]["state"] == "held" && c.get("failed").is_none());
    assert_eq!(c["copy"]["current"], true, "{c}");

    edit(json!({"branch": "feat/later"}));
    let old = code(&s, &user, &line);
    assert_eq!((&old["copy"]["pair"], &old["copy"]["current"]), (&c["copy"]["pair"], &json!(false)));
    assert_eq!(ok(read(&s, &user, &line, "diff"))["pair"], c["copy"]["pair"], "it is still shown");

    edit(json!({"base": "nope", "branch": "feat/x"}));
    code_until(&s, &user, &line, |c| c["failed"]["kind"] == "no_base");
    cut(&mut s, &user, &line);
    assert_eq!(code(&s, &user, &line).get("failed"), None, "it was of the link that is gone");
}

/// R17 is asked before the copy, the machine or anything of the line's code is looked at:
/// whatever they are, the answer is the same to the byte, and says nothing of them.
#[test]
fn who_may_not_read_code_is_told_the_same_whatever_there_is() {
    let (fx, mut s, user) = served();
    let r = repo(&fx);
    cut(&mut s, &user, &fx.line);
    let first = ok(read(&s, &user, &fx.line, "diff"));
    let reads = ["diff".to_string(), format!("diff?commit={}", r.c1), format!("whole?reading={}&path=a.txt", first["reading"].as_str().unwrap()), "code".into()];
    for token in [&user, &fx.teamlead, &fx.worker] {
        for what in &reads { assert_eq!(read(&s, token, &fx.line, what).status, 200, "{what}") }
    }
    let refused = |what: &str| {
        [&fx.manager, &fx.blind, &fx.other_worker, &fx.other_teamlead].map(|token| reads.each_ref().map(|path| {
            let a = read(&s, token, &fx.line, path);
            assert_eq!((a.status, &a.json()["refused"]["params"]["row"]), (403, &json!("R17")), "{what}, {path}: {}", a.body);
            for said in ["feat/x", "a.txt", "mirror", "cut_off", &r.c1, &r.c2, first["pair"].as_str().unwrap(), fx.data.to_str().unwrap()] {
                assert!(!a.body.contains(said), "{what}, {path}: {said:?} in {}", a.body);
            }
            a.body
        }))
    };
    let held = refused("a copy");
    git(&the_copy(&fx), &["update-ref", &format!("refs/workriver/lines/{}", fx.line.as_str()), &r.c2]);
    assert_eq!(refused("no pair"), held);
    std::fs::remove_dir_all(the_copy(&fx)).unwrap();
    assert_eq!(refused("no copy"), held);
    std::fs::remove_dir(copies(&fx)).unwrap();
    std::fs::write(copies(&fx), "").unwrap();
    assert_eq!(read(&s, &user, &fx.line, "diff").code(), "diff.unreadable");
    assert_eq!(refused("no directory"), held);
}

/// A commit whose parents a shallow clone left behind reads to git as one with none: its own
/// change would be every file there is. It is not listed, and asked for by itself it is
/// refused; the line's whole change is what a full clone's is.
#[test]
fn a_commit_at_the_cut_of_a_shallow_clone_is_not_shown_by_itself() {
    let (fx, mut s, user) = served();
    cut(&mut s, &user, &fx.line);
    let dir = fx._dir.path().join("full");
    std::fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    commit(&dir, "a.txt", "1\n", "the beginning");
    git(&dir, &["switch", "-q", "-c", "feat/x"]);
    let [left, edge, after] = ["s0", "s1", "s2"].map(|n| commit(&dir, &format!("{n}.txt"), n, n));
    git(&dir, &["switch", "-q", "main"]);
    commit(&dir, "m.txt", "m\n", "the base moves on");
    git(&dir, &["switch", "-q", "feat/x"]);
    git(&dir, &["merge", "-q", "--no-ff", "-m", "the base comes in", "main"]);
    let merge = git(&dir, &["rev-parse", "HEAD"]);
    let head = commit(&dir, "x.txt", "x\n", "the last");
    git(&dir, &["switch", "-q", "main"]);
    copied(&fx, &dir);
    let full = ok(read(&s, &user, &fx.line, "diff"));
    assert_eq!((hashes(&full), &full["more_commits"]), ([&head, &merge, &after, &edge, &left].map(String::clone).to_vec(), &json!(false)));
    let of_edge = ok(read(&s, &user, &fx.line, &format!("diff?commit={edge}")));
    assert_eq!(paths(&of_edge["files"]), ["s1.txt"]);

    std::fs::remove_dir_all(the_copy(&fx)).unwrap();
    let url = format!("file://{}", dir.display());
    git(fx._dir.path(), &["clone", "-q", "--depth=4", "--no-single-branch", &url, "cut"]);
    let shallow = fx._dir.path().join("cut");
    git(&shallow, &["branch", "-q", "feat/x", "origin/feat/x"]);
    assert_eq!(git(&shallow, &["rev-parse", "--is-shallow-repository"]), "true");
    copied(&fx, &shallow);
    let d = ok(read(&s, &user, &fx.line, "diff"));
    assert_eq!((&d["from"], &d["to"], &d["paths"], &d["files"]), (&full["from"], &full["to"], &full["paths"], &full["files"]));
    assert_eq!((hashes(&d), &d["more_commits"]), (vec![head, merge, after.clone()], &json!(true)));
    assert_eq!(paths(&ok(read(&s, &user, &fx.line, &format!("diff?commit={after}")))["files"]), ["s2.txt"]);
    for what in [format!("diff?commit={edge}"), format!("whole?commit={edge}&reading={}&path=s1.txt", of_edge["reading"].as_str().unwrap())] {
        assert_eq!(refusal(&read(&s, &user, &fx.line, &what)), (422, "diff.at_the_cut".into()), "{what}");
    }
    assert_eq!(refusal(&read(&s, &user, &fx.line, &format!("diff?commit={left}"))), (404, "diff.not_in_line".into()));
}
