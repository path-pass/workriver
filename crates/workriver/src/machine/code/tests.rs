//! On real git, with a clock of the test's own and the data service's answers made by hand.
use super::*;
use std::cell::Cell;
use std::process::Command;
use std::sync::Arc;
use crate::code::ListedLine;

const SECOND: Duration = Duration::from_secs(1);

type Pushes = Arc<Mutex<Vec<(String, String)>>>;

struct Rig {
    dir: tempfile::TempDir,
    code: Arc<Code>,
    up: mpsc::Receiver<Up>,
    _link: mpsc::Sender<Up>,
    now: Cell<Instant>,
    lists: Cell<u64>,
    id: RepositoryId,
    project: ProjectId,
    /// Each push: the line, and the head it was of.
    pushes: Pushes,
}

pub(crate) fn sh(place: &Path, args: &[&str]) -> String {
    let mut c = Command::new("git");
    for (name, _) in std::env::vars_os().filter(|(n, _)| n.to_string_lossy().starts_with("GIT_")) {
        c.env_remove(name);
    }
    let out = c.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").arg("-C").arg(place)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

pub(crate) fn commit(place: &Path, text: &str) -> String {
    std::fs::write(place.join("file"), text).unwrap();
    sh(place, &["add", "-A"]);
    sh(place, &["commit", "-qm", text]);
    sh(place, &["rev-parse", "HEAD"])
}

/// A repository with one commit on `main`, and `feat/x` checked out from it.
pub(crate) fn repository(place: &Path) {
    std::fs::create_dir_all(place).unwrap();
    sh(place, &["init", "-q", "-b", "main"]);
    commit(place, "first");
    sh(place, &["checkout", "-qb", "feat/x"]);
}

fn of(branch: &str) -> Definition { Definition { branch: branch.into(), base: Some("main".into()) } }

fn arrived(line: &str) -> Outcome { Outcome::Arrived { line: line.into() } }
fn stale(line: &str) -> Outcome { Outcome::Stale { line: line.into() } }
fn failed(line: &str, reason: Reason) -> Outcome { Outcome::Failed { line: line.into(), reason } }

impl Rig {
    fn new() -> Self { Self::pushing(mirror::push) }

    /// With `push` in the place of git's.
    fn pushing(push: impl Fn(&Path, &Path, &Path, &str, &Pair, Option<&str>) -> Pushed + Send + Sync + 'static) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pushes = Pushes::default();
        let mut code = Code::new(dir.path().join("data"));
        let seen = pushes.clone();
        code.push = Box::new(move |own, place, mirror, line, pair, expected| {
            seen.lock().unwrap().push((line.into(), pair.head.clone()));
            push(own, place, mirror, line, pair, expected)
        });
        let (link, up) = mpsc::channel(64);
        code.linked(link.downgrade());
        let r = Self { dir, code: Arc::new(code), up, _link: link, now: Cell::new(Instant::now()), lists: Cell::new(0), id: RepositoryId::new(), project: ProjectId::parse(&workriver_unit::new_id()).unwrap(), pushes };
        std::fs::create_dir(r.root()).unwrap();
        repository(&r.place());
        r
    }

    fn root(&self) -> PathBuf { self.dir.path().join("copies") }
    fn place(&self) -> PathBuf { self.dir.path().join("place") }
    fn mirror(&self) -> PathBuf { self.root().join(format!("{}.git", self.id)) }
    fn make(&self) { mirror::make(&self.root(), self.id.as_str(), Format::Sha1).unwrap() }

    fn listed(&self, lines: &[(&str, Definition)]) -> Listed {
        let format = mirror::format_of(&self.mirror()).ok();
        let held: HashMap<_, _> = format.map(|_| mirror::pairs(&self.mirror()).unwrap()).unwrap_or_default().into_iter().collect();
        Listed {
            id: self.id.to_string(), project: self.project.to_string(), name: "app".into(),
            path: Some(self.place().to_str().unwrap().into()), mirror: self.mirror(), format,
            lines: lines.iter().map(|(line, of)| ListedLine { line: line.to_string(), of: of.clone(), ended: false, held: held.get(*line).cloned().unwrap_or(Holds::Nothing) }).collect(),
        }
    }

    fn give(&self, repositories: Vec<Listed>) {
        self.lists.set(self.lists.get() + 1);
        self.code.list(List { number: self.lists.get(), repositories });
    }

    /// The next list: these lines, with what the mirror holds now.
    fn list(&self, lines: &[(&str, Definition)]) { self.give(vec![self.listed(lines)]) }

    fn relinked(&mut self) {
        let (link, up) = mpsc::channel(64);
        self.code.linked(link.downgrade());
        (self._link, self.up) = (link, up);
        self.lists.set(0);
    }

    /// Makes every look that is due now; how many.
    fn looks(&self) -> usize {
        for n in 0.. {
            assert!(n < 20, "it looks for ever");
            let Some(job) = self.take() else { return n };
            self.look(job);
        }
        unreachable!()
    }

    fn take(&self) -> Option<Job> { self.code.next(&mut self.code.state.lock().unwrap(), self.now.get()).ok() }

    fn look(&self, job: Job) {
        let wake = self.code.work(&job, &|| self.now.get());
        self.code.finish(job, wake, self.now.get());
    }

    fn after(&self, time: Duration) { self.now.set(self.now.get() + time) }

    fn said(&mut self) -> Vec<(u64, Outcome)> {
        std::iter::from_fn(|| self.up.try_recv().ok()).map(|up| {
            let Up::Code(Answer { list, result }) = up else { panic!("not of the code") };
            (list, result)
        }).collect()
    }

    /// The head the mirror holds for `line`.
    fn holds(&self, line: &str) -> Option<String> {
        match mirror::pair(&self.mirror(), line).unwrap() {
            Holds::Pair(held) => Some(held.pair.head),
            Holds::Nothing => None,
            other => panic!("{other:?}"),
        }
    }

    fn pushed(&self) -> usize { self.pushes.lock().unwrap().len() }
}

#[test]
fn a_list_a_turns_end_and_five_minutes_each_ask_for_one_look() {
    let mut r = Rig::new();
    r.make();
    assert_eq!(r.looks(), 0, "there is no list");
    r.code.turn_ended();
    assert_eq!(r.looks(), 0, "there is no list");
    let first = commit(&r.place(), "one");
    r.list(&[("l1", of("feat/x"))]);
    assert_eq!(r.looks(), 1);
    assert_eq!((r.holds("l1"), r.said()), (Some(first), vec![(1, arrived("l1"))]));

    let second = commit(&r.place(), "two");
    assert_eq!(r.looks(), 0);
    r.code.turn_ended();
    assert_eq!(r.looks(), 1);
    assert_eq!(r.holds("l1"), Some(second));
    assert_eq!(r.said(), [], "said once for each list");

    let third = commit(&r.place(), "three");
    r.after(AGAIN_AFTER - SECOND);
    assert_eq!(r.looks(), 0);
    r.after(SECOND);
    assert_eq!(r.looks(), 1);
    assert_eq!(r.holds("l1"), Some(third));
    r.after(AGAIN_AFTER);
    assert_eq!((r.looks(), r.pushed()), (1, 3), "what the copy has is not pushed");
}

#[test]
fn ten_turns_that_end_during_a_look_ask_for_one_more() {
    let r = Rig::new();
    r.make();
    r.list(&[("l1", of("feat/x"))]);
    let job = r.take().unwrap();
    for _ in 0..10 { r.code.turn_ended() }
    assert!(r.take().is_none(), "one look at a time for a repository");
    r.look(job);
    assert_eq!(r.looks(), 1);
}

#[test]
fn a_repository_that_is_busy_does_not_hold_up_another() {
    let r = Rig::new();
    let second = Listed { id: RepositoryId::new().to_string(), ..r.listed(&[]) };
    let second = Listed { mirror: r.root().join(format!("{}.git", second.id)), ..second };
    r.give(vec![r.listed(&[]), second.clone()]);
    let first = r.take().unwrap();
    let other = r.take().unwrap();
    assert_eq!([first.repository.as_str(), &other.repository], [r.id.as_str(), &second.id]);
    assert!(r.take().is_none());
    // One that left the list and came back is still being looked at.
    r.give(vec![]);
    r.give(vec![r.listed(&[])]);
    assert!(r.take().is_none());
    r.code.finish(first, None, r.now.get());
    assert_eq!(r.looks(), 1);
}

#[test]
fn back_to_an_earlier_commit_is_pushed_with_no_list_between() {
    let r = Rig::new();
    r.make();
    let a = commit(&r.place(), "a");
    r.list(&[("l1", of("feat/x"))]);
    r.looks();
    let b = commit(&r.place(), "b");
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.holds("l1"), Some(b));
    sh(&r.place(), &["reset", "-q", "--hard", &a]);
    r.code.turn_ended();
    r.looks();
    assert_eq!((r.holds("l1"), r.pushed()), (Some(a), 3));
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.pushed(), 3);
}

#[test]
fn a_push_whose_end_is_not_known_waits_for_the_next_list() {
    // The mirror takes it, and git's word of it is lost.
    let lost = Arc::new(Mutex::new(true));
    let once = lost.clone();
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected| {
        let end = mirror::push(own, place, mirror, line, pair, expected);
        if std::mem::take(&mut *once.lock().unwrap()) { Pushed::Unknown(Reason::TimedOut) } else { end }
    });
    r.make();
    let head = commit(&r.place(), "one");
    let lines = [("l1", of("feat/x"))];
    r.list(&lines);
    r.looks();
    assert_eq!(r.said(), [(1, failed("l1", Reason::TimedOut)), (1, stale("l1"))]);
    r.after(AGAIN_AFTER);
    r.looks();
    assert_eq!(r.pushed(), 1, "nothing is pushed before the list");
    r.list(&lines);
    r.looks();
    assert_eq!((r.holds("l1"), r.pushed(), r.said()), (Some(head), 1, vec![(2, arrived("l1"))]));
}

#[test]
fn what_the_machine_thought_the_copy_held_is_told_by_the_next_list() {
    let mut r = Rig::new();
    r.make();
    let lines = [("l1", of("feat/x"))];
    r.list(&lines);
    r.looks();
    // The mirror goes and another comes, with the link up.
    std::fs::remove_dir_all(r.mirror()).unwrap();
    let head = commit(&r.place(), "one");
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.said(), [(1, arrived("l1")), (1, stale("l1"))]);
    r.list(&lines);
    r.looks();
    assert_eq!(r.said(), [(2, Outcome::NoMirror { repository: r.id.to_string(), format: Format::Sha1 })]);
    r.make();
    r.after(PAUSE);
    r.list(&lines);
    r.looks();
    assert_eq!((r.holds("l1"), r.said()), (Some(head), vec![(3, arrived("l1"))]));
}

#[test]
fn a_push_that_outlasts_its_list_is_told_of_by_the_newest() {
    let ends = Mutex::new(vec![Pushed::Unknown(Reason::TimedOut), Pushed::Done { id: "d".repeat(40) }]);
    let during: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>> = Arc::default();
    let meanwhile = during.clone();
    let mut r = Rig::pushing(move |_, _, _, _, _, _| {
        (meanwhile.lock().unwrap().take().unwrap())();
        ends.lock().unwrap().pop().unwrap()
    });
    r.make();
    commit(&r.place(), "one");
    let lines = [("l1", of("feat/x"))];
    // Each of these lists was made before the end of the push that it comes in.
    let comes = |r: &Rig, number| {
        let (code, list) = (r.code.clone(), List { number, repositories: vec![r.listed(&lines)] });
        *during.lock().unwrap() = Some(Box::new(move || code.list(list)));
        let job = r.take().unwrap();
        r.look(job);
    };
    r.list(&lines);
    comes(&r, 2);
    assert_eq!(r.said(), [], "an answer by an old list is not listened to");
    r.looks();
    assert_eq!((r.pushed(), r.said()), (1, vec![(2, arrived("l1"))]), "the push is later than the list");
    commit(&r.place(), "two");
    r.code.turn_ended();
    comes(&r, 3);
    assert_eq!(r.said(), [(3, stale("l1"))], "or no list would ever come");
    r.after(AGAIN_AFTER);
    r.looks();
    assert_eq!(r.pushed(), 2, "that list was made before the push ended: it does not say what is there");
}

#[test]
fn a_push_that_goes_on_failing_is_tried_at_longer_and_longer_pauses() {
    let r = Rig::pushing(|_, _, _, _, _, _| Pushed::Stale);
    r.make();
    let lines = [("l1", of("feat/x"))];
    // The data service answers each stale one with a list, and the agent goes on committing.
    let asked = |text: &str| {
        commit(&r.place(), text);
        r.list(&lines);
        r.looks();
        r.code.turn_ended();
        r.looks();
        r.pushed()
    };
    assert_eq!(asked("first of all"), 1);
    for (n, wait) in [5, 10, 20, 40, 80, 160, 300, 300, 300].into_iter().enumerate() {
        r.after(SECOND * (wait - 1));
        assert_eq!(asked(&format!("before {n}")), n + 1, "sooner than {wait} s");
        r.after(SECOND);
        assert_eq!(asked(&format!("after {n}")), n + 2, "not after {wait} s");
    }
}

#[test]
fn a_failed_push_is_tried_again_by_itself_and_a_success_ends_the_pauses() {
    let fails = Arc::new(Mutex::new(2));
    let left = fails.clone();
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected| {
        let mut left = left.lock().unwrap();
        if *left > 0 { *left -= 1; return Pushed::Failed(Reason::Locked) }
        mirror::push(own, place, mirror, line, pair, expected)
    });
    r.make();
    let head = commit(&r.place(), "one");
    r.list(&[("l1", of("feat/x"))]);
    r.looks();
    assert_eq!(r.said(), [(1, failed("l1", Reason::Locked))]);
    r.after(PAUSE - SECOND);
    assert_eq!(r.looks(), 0);
    r.after(SECOND);
    assert_eq!((r.looks(), r.said()), (1, vec![]), "the same is not said twice");
    r.after(PAUSE * 2);
    assert_eq!(r.looks(), 1);
    assert_eq!((r.holds("l1"), r.said()), (Some(head), vec![(1, arrived("l1"))]));
    *fails.lock().unwrap() = 1;
    let next = commit(&r.place(), "two");
    r.code.turn_ended();
    r.looks();
    r.after(PAUSE);
    assert_eq!((r.looks(), r.holds("l1")), (1, Some(next)));
}

#[test]
fn a_last_push_that_failed_arrives_after_a_cut() {
    let fail = Arc::new(Mutex::new(true));
    let once = fail.clone();
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected| {
        if std::mem::take(&mut *once.lock().unwrap()) { return Pushed::Failed(Reason::Locked) }
        mirror::push(own, place, mirror, line, pair, expected)
    });
    r.make();
    let head = commit(&r.place(), "last");
    let lines = [("l1", of("feat/x"))];
    r.list(&lines);
    r.looks();
    r.said();
    r.relinked();
    r.after(AGAIN_AFTER);
    assert_eq!(r.looks(), 0, "a machine that is cut off looks at nothing");
    r.list(&lines);
    r.looks();
    assert_eq!((r.holds("l1"), r.said()), (Some(head), vec![(1, arrived("l1"))]));
}

#[test]
fn what_a_look_found_for_one_link_is_not_said_on_the_next() {
    let mut r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    let lines = [("l1", of("feat/x"))];
    r.list(&lines);
    let old = r.take().unwrap();
    r.relinked();
    r.list(&lines);
    r.look(old);
    assert_eq!(r.said(), [], "its list has the same number");
    r.looks();
    assert_eq!(r.said(), [(1, arrived("l1"))]);
}

#[test]
fn a_push_left_by_the_service_before_does_not_undo_the_newer() {
    let old = Rig::new();
    old.make();
    let lines = [("l1", of("feat/x"))];
    // It looked, and was slow to push; meanwhile a new service has looked and pushed.
    commit(&old.place(), "one");
    let newer = Arc::new(Mutex::new(None));
    let (seen, during) = (newer.clone(), Code::new(old.dir.path().join("data")));
    let (link, up) = mpsc::channel(64);
    during.linked(link.downgrade());
    during.list(List { number: 1, repositories: vec![old.listed(&lines)] });
    let (place, own) = (old.place(), old.dir.path().join("data/pushes").join(format!("{}.git", old.id)));
    let mut code = Code::new(old.dir.path().join("data"));
    code.push = Box::new(move |given, at, mirror, line, pair, expected| {
        assert_eq!(given, own);
        *seen.lock().unwrap() = Some(commit(&place, "two"));
        let job = during.next(&mut during.state.lock().unwrap(), Instant::now()).ok().unwrap();
        assert_eq!(during.work(&job, &Instant::now), None);
        mirror::push(given, at, mirror, line, pair, expected)
    });
    code.linked(old._link.downgrade());
    let r = Rig { code: Arc::new(code), ..old };
    r.list(&lines);
    r.looks();
    assert_eq!(r.holds("l1"), newer.lock().unwrap().clone());
    let mut up = up;
    assert!(matches!(up.try_recv(), Ok(Up::Code(Answer { result: Outcome::Arrived { .. }, .. }))));
}

#[test]
fn an_end_of_the_link_is_not_held_up_by_the_looks() {
    let mut r = Rig::new();
    r.list(&[("l1", of("feat/x"))]);
    (r._link, _) = mpsc::channel(1);
    assert!(matches!(r.up.try_recv(), Err(mpsc::error::TryRecvError::Disconnected)), "the link's queue ends with the link");
    assert_eq!(r.looks(), 0);
}

#[test]
fn a_branch_that_is_not_there_is_no_failure_and_needs_no_mirror() {
    let mut r = Rig::new();
    r.list(&[("l1", of("gone"))]);
    r.looks();
    assert_eq!((r.said(), r.pushed()), (vec![(1, arrived("l1"))], 0));
}

#[test]
fn a_repository_with_no_mirror_is_asked_for_once_at_each_look() {
    let mut r = Rig::new();
    commit(&r.place(), "one");
    r.list(&[("l1", of("feat/x")), ("l2", of("feat/x"))]);
    r.looks();
    let asked = [(1, Outcome::NoMirror { repository: r.id.to_string(), format: Format::Sha1 })];
    assert_eq!(r.said(), asked);
    r.after(AGAIN_AFTER);
    r.looks();
    assert_eq!((r.said(), r.pushed()), (asked.to_vec(), 0));
}

#[test]
fn a_place_that_cannot_be_read_fails_each_of_its_lines() {
    let mut r = Rig::new();
    std::fs::remove_dir_all(r.place().join(".git")).unwrap();
    r.list(&[("l1", of("feat/x")), ("l2", of("feat/x"))]);
    r.looks();
    let said = r.said();
    assert!(matches!(&said[..], [(1, Outcome::Failed { line: a, .. }), (1, Outcome::Failed { line: b, .. })] if [a, b] == ["l1", "l2"]), "{said:?}");
}

#[test]
fn a_repository_with_a_remote_is_where_this_machine_has_its_clone() {
    let r = Rig::new();
    r.make();
    let clone = r.dir.path().join("data/repos").join(r.project.as_str()).join("app");
    repository(&clone);
    let head = commit(&clone, "one");
    r.give(vec![Listed { path: None, ..r.listed(&[("l1", of("feat/x"))]) }]);
    r.looks();
    assert_eq!(r.holds("l1"), Some(head));
}

#[test]
fn a_repository_whose_words_would_lead_elsewhere_is_left_out() {
    let r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    let whole = r.listed(&[("l1", of("feat/x"))]);
    let remote = Listed { path: None, ..whole.clone() };
    for (what, bad) in [
        ("an id with a path in it", Listed { id: format!("../{}", r.id), ..whole.clone() }),
        ("a relative mirror", Listed { mirror: format!("{}.git", r.id).into(), ..whole.clone() }),
        ("a mirror of another name", Listed { mirror: r.root().join("other.git"), ..whole.clone() }),
        ("a relative place", Listed { path: Some("place".into()), ..whole.clone() }),
        ("a project with a path in it", Listed { project: "../..".into(), ..remote.clone() }),
        ("a name with a path in it", Listed { name: "../app".into(), ..remote.clone() }),
    ] {
        r.give(vec![bad]);
        assert_eq!(r.looks(), 0, "{what}");
    }
    // And a line's: that is part 1's own check, before anything is written.
    let mut bad = whole.clone();
    bad.lines[0].line = "../heads/main".into();
    r.give(vec![bad]);
    r.looks();
    assert_eq!(mirror::pairs(&r.mirror()), Ok(vec![]));
    r.give(vec![whole]);
    assert_eq!(r.looks(), 1);
}

#[test]
fn a_look_that_panics_leaves_the_worker_for_the_next() {
    let first = Arc::new(Mutex::new(true));
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected| {
        assert!(!std::mem::take(&mut *first.lock().unwrap_or_else(|e| e.into_inner())), "a push that panics");
        mirror::push(own, place, mirror, line, pair, expected)
    });
    r.make();
    commit(&r.place(), "one");
    r.list(&[("l1", of("feat/x"))]);
    let code = r.code.clone();
    std::thread::spawn(move || code.run());
    let by = Instant::now() + crate::link::SILENCE;
    while r.pushed() == 0 { assert!(Instant::now() < by); std::thread::yield_now() }
    r.code.turn_ended();
    let mut said = r.said();
    while said.is_empty() { assert!(Instant::now() < by, "nobody looks any more"); std::thread::yield_now(); said = r.said() }
    assert_eq!(said, [(1, arrived("l1"))]);
}
