//! On real git, with a clock of the test's own and the data service's answers made by hand.
use super::*;
use std::cell::Cell;
use std::process::Command;
use std::sync::Arc;
use crate::code::ListedLine;
use crate::ids::LineId;

const SECOND: Duration = Duration::from_secs(1);

const L1: &str = "01939f5a-0000-7000-8000-000000000001";
const L2: &str = "01939f5a-0000-7000-8000-000000000002";
/// Of a frame, where its length does not matter.
const SHORT: usize = 100;

type Pushes = Arc<Mutex<Vec<(String, String)>>>;
/// What is to happen inside the next push.
type During = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

impl Code {
    /// Whether it has a list to look by.
    pub(crate) fn listed(&self) -> bool { self.state.lock().unwrap().list != 0 }

    /// Whether the list it has names the line. None: it has no list.
    pub(crate) fn has(&self, line: &LineId) -> Option<bool> {
        let state = self.state.lock().unwrap();
        (state.list != 0).then(|| state.repositories.values().any(|r| r.lines.contains_key(line.as_str())))
    }

    /// Puts `push` in the place of git's, before the service runs.
    pub(crate) fn pushes_by(&mut self, push: impl Fn(&Path, &Path, &Path, &str, &Pair, Option<&str>, Duration) -> Pushed + Send + Sync + 'static) {
        self.push = Box::new(push);
    }
}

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

fn of(branch: &str) -> Definition { Definition { branch: branch.into(), base: "main".into() } }

fn arrived(line: &str) -> Outcome { Outcome::Arrived { line: line.into(), ended: None, merged: None } }
fn merged(line: &str, head: &str) -> Outcome { Outcome::Arrived { line: line.into(), ended: None, merged: Some(head.into()) } }
fn over_and_arrived(line: &str) -> Outcome { arrived_by(line, "end") }
fn arrived_by(line: &str, end: &str) -> Outcome { Outcome::Arrived { line: line.into(), ended: Some(end.into()), merged: None } }
fn stale(line: &str) -> Outcome { Outcome::Stale { line: line.into() } }
fn failed(line: &str, reason: Reason) -> Outcome { Outcome::Failed { line: line.into(), reason } }

fn over(repository: Listed) -> Listed { over_by(repository, "end") }

fn over_by(mut repository: Listed, end: &str) -> Listed {
    for l in &mut repository.lines { l.ended = Some(end.into()) }
    repository
}

/// Git's push, and `during` once inside it, when the mirror has it.
fn and_then(during: &During) -> impl Fn(&Path, &Path, &Path, &str, &Pair, Option<&str>, Duration) -> Pushed + Send + Sync + 'static {
    let during = during.clone();
    move |own, place, mirror, line, pair, expected, limit| {
        let end = mirror::push(own, place, mirror, line, pair, expected, limit);
        let now = during.lock().unwrap().take();
        if let Some(now) = now { now() }
        end
    }
}

impl Rig {
    fn new() -> Self { Self::pushing(mirror::push) }

    /// With `push` in the place of git's.
    fn pushing(push: impl Fn(&Path, &Path, &Path, &str, &Pair, Option<&str>, Duration) -> Pushed + Send + Sync + 'static) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pushes = Pushes::default();
        crate::settings::init(&dir.path().join("data"), "host", 0).unwrap();
        let mut code = Code::new(dir.path().join("data"), None);
        let seen = pushes.clone();
        code.push = Box::new(move |own, place, mirror, line, pair, expected, limit| {
            seen.lock().unwrap().push((line.into(), pair.head.clone()));
            push(own, place, mirror, line, pair, expected, limit)
        });
        let (link, up) = mpsc::channel(64);
        code.linked(link.downgrade());
        let r = Self { dir, code: Arc::new(code), up, _link: link, now: Cell::new(Instant::now()), lists: Cell::new(0), id: RepositoryId::new(), project: ProjectId::parse(&workriver_unit::new_id()).unwrap(), pushes };
        std::fs::create_dir(r.root()).unwrap();
        repository(&r.place());
        r
    }

    fn root(&self) -> PathBuf { self.dir.path().join("data/mirror") }
    fn place(&self) -> PathBuf { self.dir.path().join("place") }
    fn mirror(&self) -> PathBuf { self.root().join(format!("{}.git", self.id)) }
    fn make(&self) { mirror::make(&self.root(), self.id.as_str(), Format::Sha1).unwrap() }

    fn listed(&self, lines: &[(&str, Definition)]) -> Listed { self.listed_at(&self.id, &self.place(), lines) }

    fn listed_at(&self, id: &RepositoryId, place: &Path, lines: &[(&str, Definition)]) -> Listed {
        let mirror = self.root().join(format!("{id}.git"));
        let format = mirror::format_of(&mirror).ok();
        let held: HashMap<_, _> = format.map(|_| mirror::pairs(&mirror).unwrap()).unwrap_or_default().into_iter().collect();
        Listed {
            id: id.to_string(), project: self.project.to_string(), name: "app".into(),
            path: Some(place.to_str().unwrap().into()), mirror, format,
            lines: lines.iter().map(|(line, of)| ListedLine { line: line.to_string(), of: of.clone(), ended: None, held: held.get(*line).cloned().unwrap_or(Holds::Nothing) }).collect(),
        }
    }

    /// Repositories with a mirror and two lines each, a commit ahead.
    fn several(&self, n: usize) -> Vec<Listed> {
        (0..n).map(|k| {
            let (id, place) = (RepositoryId::new(), self.dir.path().join(format!("place {k}")));
            repository(&place);
            commit(&place, "one");
            mirror::make(&self.root(), id.as_str(), Format::Sha1).unwrap();
            let lines = [LineId::new(), LineId::new()];
            self.listed_at(&id, &place, &[(lines[0].as_str(), of("feat/x")), (lines[1].as_str(), of("feat/x"))])
        }).collect()
    }

    fn give(&self, repositories: Vec<Listed>) {
        self.lists.set(self.lists.get() + 1);
        self.code.list(List { number: self.lists.get(), repositories }, SHORT);
    }

    /// The next list, its lines ended.
    fn ended(&self, lines: &[(&str, Definition)]) { self.give(vec![over(self.listed(lines))]) }

    /// The whole pair the mirror holds for `line`.
    fn pair(&self, line: &str) -> Option<Pair> {
        match mirror::pair(&self.mirror(), line).unwrap() { Holds::Pair(held) => Some(held.pair), _ => None }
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

    fn decides(&self, job: &Job, l: &Asked, pair: &Pair) {
        self.code.step(job, l, pair, None, Format::Sha1, &mut false, self.now.get(), &mut None);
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
    r.list(&[(L1, of("feat/x"))]);
    assert_eq!(r.looks(), 1);
    assert_eq!((r.holds(L1), r.said()), (Some(first), vec![(1, arrived(L1))]));

    let second = commit(&r.place(), "two");
    assert_eq!(r.looks(), 0);
    r.code.turn_ended();
    assert_eq!(r.looks(), 1);
    assert_eq!(r.holds(L1), Some(second));
    assert_eq!(r.said(), [(1, arrived(L1))], "each push that arrives is told of");

    let third = commit(&r.place(), "three");
    r.after(AGAIN_AFTER - SECOND);
    assert_eq!(r.looks(), 0);
    r.after(SECOND);
    assert_eq!(r.looks(), 1);
    assert_eq!((r.holds(L1), r.said()), (Some(third), vec![(1, arrived(L1))]));
    r.after(AGAIN_AFTER);
    assert_eq!((r.looks(), r.pushed()), (1, 3), "what the copy has is not pushed");
    assert_eq!(r.said(), [], "nor told of again");
}

#[test]
fn ten_turns_that_end_during_a_look_ask_for_one_more() {
    let r = Rig::new();
    r.make();
    r.list(&[(L1, of("feat/x"))]);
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
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    let b = commit(&r.place(), "b");
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.holds(L1), Some(b));
    sh(&r.place(), &["reset", "-q", "--hard", &a]);
    r.code.turn_ended();
    r.looks();
    assert_eq!((r.holds(L1), r.pushed()), (Some(a), 3));
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.pushed(), 3);
}

/// A turn that commits more, takes the base into the branch or not, and has the branch merged,
/// all between two looks: what the copy had to show stays, until there is more to show.
#[test]
fn a_branch_merged_with_commits_that_no_look_saw_keeps_what_the_copy_had() {
    for base_first in [false, true] {
        let mut r = Rig::new();
        r.make();
        let p = r.place();
        commit(&p, "one");
        r.list(&[(L1, of("feat/x"))]);
        r.looks();
        let had = r.pair(L1).unwrap();
        if base_first {
            sh(&p, &["checkout", "-q", "main"]);
            sh(&p, &["commit", "-q", "--allow-empty", "-m", "the base moves on"]);
            sh(&p, &["checkout", "-q", "feat/x"]);
            sh(&p, &["merge", "-q", "--no-edit", "main"]);
        } else {
            commit(&p, "two");
        }
        sh(&p, &["branch", "-qf", "main", "feat/x"]);
        for _ in 0..2 {
            r.code.turn_ended();
            r.looks();
            assert_eq!((r.pair(L1).as_ref(), r.pushed()), (Some(&had), 1), "the base first: {base_first}");
        }
        assert_eq!(r.said(), [(1, arrived(L1)), (1, merged(L1, &had.head))]);
        // The branch goes on.
        let three = commit(&p, "three");
        r.code.turn_ended();
        r.looks();
        assert_eq!(r.holds(L1), Some(three));
    }
}

/// The change is in the base, or in the base's upstream as last fetched, however it came there:
/// its head is told of once, and again to each list, for what one link said goes with it.
#[test]
fn a_change_found_in_its_base_is_told_of_with_its_head() {
    for way in ["a merge commit", "a fast-forward", "in the upstream alone"] {
        let mut r = Rig::new();
        r.make();
        let p = r.place();
        let far = r.dir.path().join("far.git");
        sh(r.dir.path(), &["init", "-q", "--bare", "-b", "main", far.to_str().unwrap()]);
        sh(&p, &["remote", "add", "origin", far.to_str().unwrap()]);
        sh(&p, &["push", "-q", "-u", "origin", "main"]);
        let head = commit(&p, "one");
        r.list(&[(L1, of("feat/x"))]);
        r.looks();
        assert_eq!(r.said(), [(1, arrived(L1))], "{way}");
        match way {
            "a merge commit" => {
                sh(&p, &["checkout", "-q", "main"]);
                sh(&p, &["merge", "-q", "--no-ff", "--no-edit", "feat/x"]);
            }
            "a fast-forward" => { sh(&p, &["branch", "-qf", "main", "feat/x"]); }
            _ => {
                let other = r.dir.path().join("other");
                sh(&p, &["push", "-q", "origin", "feat/x"]);
                sh(r.dir.path(), &["clone", "-q", far.to_str().unwrap(), other.to_str().unwrap()]);
                sh(&other, &["merge", "-q", "--no-ff", "--no-edit", "origin/feat/x"]);
                sh(&other, &["push", "-q", "origin", "main"]);
                // Not before it is fetched, and nothing here fetches.
                r.code.turn_ended();
                r.looks();
                assert_eq!(r.said(), []);
                sh(&p, &["fetch", "-q"]);
            }
        }
        for _ in 0..2 {
            r.code.turn_ended();
            r.looks();
        }
        assert_eq!(r.said(), [(1, merged(L1, &head))], "{way}");
        r.list(&[(L1, of("feat/x"))]);
        r.looks();
        assert_eq!(r.said(), [(2, merged(L1, &head))], "{way}");
        r.relinked();
        r.list(&[(L1, of("feat/x"))]);
        r.looks();
        assert_eq!((r.said(), r.pushed()), (vec![(1, merged(L1, &head))], 1), "{way}");
    }
}

/// What is not in the base by the commits the copy has is not said to be.
#[test]
fn what_is_not_in_its_base_by_its_own_commits_is_not_told_of_as_merged() {
    for way in ["a squash", "a rebase", "moved back", "gone", "no commit of its own", "no commit of its own, and the base went on", "the base alone went on"] {
        let mut r = Rig::new();
        r.make();
        let p = r.place();
        if !way.starts_with("no commit") { commit(&p, "one"); }
        r.list(&[(L1, of("feat/x"))]);
        r.looks();
        sh(&p, &["checkout", "-q", "main"]);
        let on_the_base = || { sh(&p, &["commit", "-q", "--allow-empty", "-m", "the base goes on"]); };
        match way {
            "a squash" => {
                sh(&p, &["merge", "-q", "--squash", "feat/x"]);
                sh(&p, &["commit", "-q", "-m", "squashed"]);
            }
            "a rebase" => {
                on_the_base();
                sh(&p, &["cherry-pick", "feat/x"]);
            }
            "moved back" => { sh(&p, &["branch", "-qf", "feat/x", "main"]); }
            "gone" => {
                sh(&p, &["merge", "-q", "feat/x"]);
                sh(&p, &["branch", "-qd", "feat/x"]);
            }
            "no commit of its own" => {}
            _ => on_the_base(),
        }
        for _ in 0..2 {
            r.code.turn_ended();
            r.looks();
        }
        r.list(&[(L1, of("feat/x"))]);
        r.looks();
        let said = r.said();
        assert!(!said.is_empty() && said.iter().all(|(_, said)| *said == arrived(L1)), "{way}: {said:?}");
    }
}

/// Moved back to its base, with what was on it nowhere in its history: it has nothing to show.
#[test]
fn a_branch_moved_back_to_its_base_shows_nothing_of_before() {
    let mut r = Rig::new();
    r.make();
    let p = r.place();
    commit(&p, "one");
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    sh(&p, &["reset", "-q", "--hard", "main"]);
    r.code.turn_ended();
    r.looks();
    let base = sh(&p, &["rev-parse", "main"]);
    let now = r.pair(L1).unwrap();
    assert_eq!((now.base, now.head), (Some(base.clone()), base));
    assert_eq!(r.said(), [(1, arrived(L1)), (1, arrived(L1))]);
}

/// Made anew at its place, with nothing of what was copied before.
#[test]
fn a_repository_made_anew_is_copied_again() {
    let mut r = Rig::new();
    r.make();
    let p = r.place();
    commit(&p, "one");
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    std::fs::remove_dir_all(&p).unwrap();
    repository(&p);
    let anew = commit(&p, "anew");
    r.code.turn_ended();
    r.looks();
    assert_eq!((r.holds(L1), r.said()), (Some(anew), vec![(1, arrived(L1)), (1, arrived(L1))]));
}

#[test]
fn a_push_whose_end_is_not_known_waits_for_the_next_list() {
    // The mirror takes it, and git's word of it is lost.
    let lost = Arc::new(Mutex::new(true));
    let once = lost.clone();
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected, limit| {
        let end = mirror::push(own, place, mirror, line, pair, expected, limit);
        if std::mem::take(&mut *once.lock().unwrap()) { Pushed::Unknown(Reason::TimedOut) } else { end }
    });
    r.make();
    let head = commit(&r.place(), "one");
    let lines = [(L1, of("feat/x"))];
    r.list(&lines);
    r.looks();
    assert_eq!(r.said(), [(1, failed(L1, Reason::TimedOut)), (1, stale(L1))]);
    r.after(AGAIN_AFTER);
    r.looks();
    assert_eq!(r.pushed(), 1, "nothing is pushed before the list");
    r.list(&lines);
    r.looks();
    assert_eq!((r.holds(L1), r.pushed(), r.said()), (Some(head), 1, vec![(2, arrived(L1))]));
}

#[test]
fn what_the_machine_thought_the_copy_held_is_told_by_the_next_list() {
    let mut r = Rig::new();
    r.make();
    let lines = [(L1, of("feat/x"))];
    r.list(&lines);
    r.looks();
    // The mirror goes and another comes, with the link up.
    std::fs::remove_dir_all(r.mirror()).unwrap();
    let head = commit(&r.place(), "one");
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.said(), [(1, arrived(L1)), (1, stale(L1))]);
    r.list(&lines);
    r.looks();
    assert_eq!(r.said(), [(2, Outcome::NoMirror { repository: r.id.to_string(), format: Format::Sha1 })]);
    r.make();
    r.after(PAUSE);
    r.list(&lines);
    r.looks();
    assert_eq!((r.holds(L1), r.said()), (Some(head), vec![(3, arrived(L1))]));
}

#[test]
fn a_push_that_outlasts_its_list_is_settled_by_the_next() {
    let during = During::default();
    let mut r = Rig::pushing(and_then(&during));
    r.make();
    let head = commit(&r.place(), "one");
    let lines = [(L1, of("feat/x"))];
    // What it says the mirror holds was read before the push, or after it: no one can tell.
    let comes = |r: &Rig, repository: Listed, number| {
        let code = r.code.clone();
        *during.lock().unwrap() = Some(Box::new(move || code.list(List { number, repositories: vec![repository] }, SHORT)));
        let job = r.take().unwrap();
        r.look(job);
        r.lists.set(number);
    };
    r.list(&lines);
    comes(&r, r.listed(&lines), 2);
    assert_eq!(r.said(), [(2, stale(L1))], "told of by the newest, or no list would ever come");
    r.after(AGAIN_AFTER);
    r.looks();
    assert_eq!(r.pushed(), 1, "that list does not say what is there");
    r.list(&lines);
    r.looks();
    assert_eq!((r.pushed(), r.said()), (1, vec![(3, arrived(L1))]));
    assert_eq!(r.holds(L1), Some(head));
}

#[test]
fn a_push_that_goes_on_failing_is_tried_at_longer_and_longer_pauses() {
    let r = Rig::pushing(|_, _, _, _, _, _, _| Pushed::Stale);
    r.make();
    let lines = [(L1, of("feat/x"))];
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
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected, limit| {
        let mut left = left.lock().unwrap();
        if *left > 0 { *left -= 1; return Pushed::Failed(Reason::Locked) }
        mirror::push(own, place, mirror, line, pair, expected, limit)
    });
    r.make();
    let head = commit(&r.place(), "one");
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    assert_eq!(r.said(), [(1, failed(L1, Reason::Locked))]);
    r.after(PAUSE - SECOND);
    assert_eq!(r.looks(), 0);
    r.after(SECOND);
    assert_eq!((r.looks(), r.said()), (1, vec![]), "the same is not said twice");
    r.after(PAUSE * 2);
    assert_eq!(r.looks(), 1);
    assert_eq!((r.holds(L1), r.said()), (Some(head), vec![(1, arrived(L1))]));
    *fails.lock().unwrap() = 1;
    let next = commit(&r.place(), "two");
    r.code.turn_ended();
    r.looks();
    r.after(PAUSE);
    assert_eq!((r.looks(), r.holds(L1)), (1, Some(next)));
}

#[test]
fn an_ended_lines_push_that_failed_arrives_after_a_cut_and_not_before_its_pause() {
    let fail = Arc::new(Mutex::new(true));
    let once = fail.clone();
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected, limit| {
        if std::mem::take(&mut *once.lock().unwrap()) { return Pushed::Failed(Reason::Locked) }
        mirror::push(own, place, mirror, line, pair, expected, limit)
    });
    r.make();
    let base = sh(&r.place(), &["rev-parse", "main"]);
    let head = commit(&r.place(), "last");
    let lines = [(L1, of("feat/x"))];
    r.ended(&lines);
    r.looks();
    assert_eq!(r.said(), [(1, failed(L1, Reason::Locked))]);
    r.after(SECOND);
    r.code.cut();
    assert_eq!(r.looks(), 0, "a machine that is cut off looks at nothing");
    r.after(SECOND);
    r.relinked();
    r.ended(&lines);
    r.looks();
    assert_eq!((r.pushed(), r.said()), (1, vec![(1, failed(L1, Reason::Locked))]), "a new link does not end the pause");
    r.after(PAUSE - SECOND * 2);
    r.looks();
    assert_eq!((r.pair(L1), r.said()), (Some(Pair { head, base: Some(base), of: of("feat/x") }), vec![(1, over_and_arrived(L1))]));
}

#[test]
fn what_a_look_found_for_one_link_is_not_said_on_the_next() {
    let mut r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    let lines = [(L1, of("feat/x"))];
    r.list(&lines);
    let old = r.take().unwrap();
    r.relinked();
    r.list(&lines);
    r.look(old);
    assert_eq!(r.said(), [], "its list has the same number");
    r.looks();
    assert_eq!(r.said(), [(1, arrived(L1))]);
}

#[test]
fn a_push_left_by_the_service_before_does_not_undo_the_newer() {
    let old = Rig::new();
    old.make();
    let lines = [(L1, of("feat/x"))];
    // It looked, and was slow to push; meanwhile a new service has looked and pushed.
    commit(&old.place(), "one");
    let newer = Arc::new(Mutex::new(None));
    let (seen, during) = (newer.clone(), Code::new(old.dir.path().join("data"), None));
    let (link, up) = mpsc::channel(64);
    during.linked(link.downgrade());
    during.list(List { number: 1, repositories: vec![old.listed(&lines)] }, SHORT);
    let (place, own) = (old.place(), old.dir.path().join("data/pushes").join(format!("{}.git", old.id)));
    let mut code = Code::new(old.dir.path().join("data"), None);
    code.push = Box::new(move |given, at, mirror, line, pair, expected, limit| {
        assert_eq!(given, own);
        *seen.lock().unwrap() = Some(commit(&place, "two"));
        let job = during.next(&mut during.state.lock().unwrap(), Instant::now()).ok().unwrap();
        assert_eq!(during.work(&job, &Instant::now), None);
        mirror::push(given, at, mirror, line, pair, expected, limit)
    });
    code.linked(old._link.downgrade());
    let r = Rig { code: Arc::new(code), ..old };
    r.list(&lines);
    r.looks();
    assert_eq!(r.holds(L1), newer.lock().unwrap().clone());
    let mut up = up;
    assert!(matches!(up.try_recv(), Ok(Up::Code(Answer { result: Outcome::Arrived { .. }, .. }))));
}

#[test]
fn an_end_of_the_link_is_not_held_up_by_the_looks() {
    let mut r = Rig::new();
    r.list(&[(L1, of("feat/x"))]);
    (r._link, _) = mpsc::channel(1);
    assert!(matches!(r.up.try_recv(), Err(mpsc::error::TryRecvError::Disconnected)), "the link's queue ends with the link");
    assert_eq!(r.looks(), 0);
}

#[test]
fn a_branch_that_is_not_there_is_no_failure_and_needs_no_mirror() {
    let mut r = Rig::new();
    r.list(&[(L1, of("gone"))]);
    r.looks();
    assert_eq!((r.said(), r.pushed()), (vec![(1, arrived(L1))], 0));
}

/// The usual order: a line is recorded, and its agent makes the branch afterwards. The look that
/// found no branch succeeded too, and said the same words.
#[test]
fn code_that_arrives_after_a_look_found_no_branch_is_told_of_and_so_is_each_newer_commit() {
    let mut r = Rig::new();
    r.make();
    r.list(&[(L1, of("later"))]);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(1, arrived(L1))], None));
    for n in ["one", "two"] {
        let head = commit(&r.place(), n);
        sh(&r.place(), &["branch", "-f", "later", "feat/x"]);
        r.code.turn_ended();
        r.looks();
        assert_eq!((r.said(), r.holds(L1)), (vec![(1, arrived(L1))], Some(head)), "{n}");
        r.code.turn_ended();
        r.looks();
        assert_eq!(r.said(), [], "{n}");
    }
}

#[test]
fn a_repository_with_no_mirror_is_asked_for_once_at_each_look() {
    let mut r = Rig::new();
    commit(&r.place(), "one");
    r.list(&[(L1, of("feat/x")), (L2, of("feat/x"))]);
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
    r.list(&[(L1, of("feat/x")), (L2, of("feat/x"))]);
    r.looks();
    let said = r.said();
    assert!(matches!(&said[..], [(1, Outcome::Failed { line: a, .. }), (1, Outcome::Failed { line: b, .. })] if [a, b] == [L1, L2]), "{said:?}");
}

#[test]
fn a_repository_with_a_remote_is_where_this_machine_has_its_clone() {
    let r = Rig::new();
    r.make();
    let clone = r.dir.path().join("data/repos").join(r.project.as_str()).join("app");
    repository(&clone);
    let head = commit(&clone, "one");
    r.give(vec![Listed { path: None, ..r.listed(&[(L1, of("feat/x"))]) }]);
    r.looks();
    assert_eq!(r.holds(L1), Some(head));
}

/// The usual order: a line is recorded, and its agent clones the repository afterwards. There can
/// be a mirror already, with what another machine pushed.
#[test]
fn a_clone_that_is_not_made_yet_is_as_a_branch_that_is_not_and_its_code_arrives_after() {
    let mut r = Rig::new();
    let clone = r.dir.path().join("data/repos").join(r.project.as_str()).join("app");
    for mirror in [false, true] {
        if mirror { r.make() }
        r.give(vec![Listed { path: None, ..r.listed(&[(L1, of("feat/x")), (L2, of("feat/x"))]) }]);
        r.looks();
        assert_eq!(r.said(), [arrived(L1), arrived(L2)].map(|said| (r.lists.get(), said)), "a mirror: {mirror}");
    }
    repository(&clone);
    let head = commit(&clone, "one");
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.said(), [(2, arrived(L1)), (2, arrived(L2))]);
    assert_eq!([L1, L2].map(|line| r.holds(line)), [Some(head.clone()), Some(head)]);
}

#[test]
fn a_repository_that_is_not_where_it_was_is_a_failure() {
    let mut r = Rig::new();
    r.make();
    let clone = r.dir.path().join("data/repos").join(r.project.as_str()).join("app");
    repository(&clone);
    let cloned = |r: &Rig| Listed { path: None, ..r.listed(&[(L1, of("feat/x"))]) };
    r.give(vec![cloned(&r)]);
    r.looks();
    assert_eq!(r.said(), [(1, arrived(L1))]);
    std::fs::rename(&clone, r.dir.path().join("away")).unwrap();
    r.code.turn_ended();
    r.looks();
    assert!(matches!(&r.said()[..], [(1, Outcome::Failed { .. })]), "its code was copied from there");
    r.give(vec![cloned(&r)]);
    r.looks();
    assert!(matches!(&r.said()[..], [(2, Outcome::Failed { .. })]), "also by the next list");
    // One the user registered, of which nothing was copied yet.
    r.give(vec![r.listed_at(&RepositoryId::new(), &r.dir.path().join("nowhere"), &[(L2, of("feat/x"))])]);
    r.looks();
    assert!(matches!(&r.said()[..], [(3, Outcome::Failed { .. })]), "a path the user registered");
}

#[test]
fn a_repository_whose_words_would_lead_elsewhere_is_left_out() {
    let r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    let whole = r.listed(&[(L1, of("feat/x"))]);
    let remote = Listed { path: None, ..whole.clone() };
    for (what, bad) in [
        ("a relative mirror", Listed { mirror: format!("{}.git", r.id).into(), ..whole.clone() }),
        ("a mirror of another name", Listed { mirror: r.root().join("other.git"), ..whole.clone() }),
        ("a relative place", Listed { path: Some("place".into()), ..whole.clone() }),
        ("a project with a path in it", Listed { project: "../..".into(), ..remote.clone() }),
        ("a name with a path in it", Listed { name: "../app".into(), ..remote.clone() }),
    ] {
        r.give(vec![bad]);
        assert_eq!(r.looks(), 0, "{what}");
    }
    r.give(vec![whole]);
    assert_eq!(r.looks(), 1);
}

#[test]
fn a_look_that_panics_leaves_the_worker_for_the_next() {
    let first = Arc::new(Mutex::new(true));
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected, limit| {
        assert!(!std::mem::take(&mut *first.lock().unwrap_or_else(|e| e.into_inner())), "a push that panics");
        mirror::push(own, place, mirror, line, pair, expected, limit)
    });
    r.make();
    commit(&r.place(), "one");
    r.list(&[(L1, of("feat/x"))]);
    let code = r.code.clone();
    std::thread::spawn(move || code.run());
    let by = Instant::now() + crate::link::SILENCE;
    while r.pushed() == 0 { assert!(Instant::now() < by); std::thread::yield_now() }
    r.code.turn_ended();
    let mut said = r.said();
    while said.is_empty() { assert!(Instant::now() < by, "nobody looks any more"); std::thread::yield_now(); said = r.said() }
    assert_eq!(said, [(1, arrived(L1))]);
}

// ---- What a line that ended, a list that comes and a link that goes change of a look

#[test]
fn an_ended_line_is_looked_at_no_more_once_its_code_arrived() {
    let mut r = Rig::new();
    r.make();
    let last = commit(&r.place(), "last");
    // Pushed, held already, and with no branch.
    for (n, branch) in [(1, "feat/x"), (2, "feat/x"), (3, "feat/z")] {
        r.ended(&[(L1, of(branch))]);
        r.looks();
        assert_eq!(r.said(), [(n, over_and_arrived(L1))]);
        // The name is used again before the data service took the line from its list.
        sh(&r.place(), &["checkout", "-qB", branch, "main"]);
        commit(&r.place(), &format!("other work {n}"));
        r.code.turn_ended();
        r.after(AGAIN_AFTER);
        r.looks();
        assert_eq!((r.holds(L1), r.pushed()), (Some(last.clone()), 1), "{branch} at {n}");
        sh(&r.place(), &["checkout", "-qB", "feat/x", &last]);
    }
    // What comes of its repository afterwards is no failure of it.
    let git = r.place().join(".git");
    std::fs::rename(&git, r.place().join("away")).unwrap();
    r.code.turn_ended();
    r.looks();
    assert_eq!(r.said(), []);
    std::fs::rename(r.place().join("away"), &git).unwrap();
    // A line that is open again is a line like another.
    let next = commit(&r.place(), "open again");
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    assert_eq!(r.holds(L1), Some(next));
}

#[test]
fn what_a_line_ended_with_is_what_a_later_list_gets_too() {
    let during = During::default();
    let mut r = Rig::pushing(and_then(&during));
    r.make();
    let last = commit(&r.place(), "last");
    let lines = [(L1, of("feat/x"))];
    // Its push lands under a list that was made before: it is settled by the next.
    r.ended(&lines);
    let (code, old) = (r.code.clone(), over(r.listed(&lines)));
    *during.lock().unwrap() = Some(Box::new(move || code.list(List { number: 2, repositories: vec![old] }, SHORT)));
    let job = r.take().unwrap();
    r.look(job);
    r.lists.set(2);
    assert_eq!(r.said(), [(2, stale(L1))]);
    let reused = commit(&r.place(), "other work");
    r.ended(&lines);
    r.looks();
    assert_eq!((r.said(), r.pushed(), r.holds(L1)), (vec![(3, over_and_arrived(L1))], 1, Some(last.clone())));
    // A list that finds the mirror without it is given the same.
    std::fs::remove_dir_all(r.mirror()).unwrap();
    r.make();
    r.ended(&lines);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(4, over_and_arrived(L1))], Some(last)));
    // Not over a cut, in which the line can have been opened and ended again.
    r.relinked();
    r.ended(&lines);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(1, over_and_arrived(L1))], Some(reused)));
}

#[test]
fn a_look_from_before_the_end_is_not_the_one_after_it() {
    let mut r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    let lines = [(L1, of("feat/x"))];
    r.list(&lines);
    let before = r.take().unwrap();
    r.ended(&lines);
    r.look(before);
    assert_eq!((r.said(), r.pushed()), (vec![], 0));
    let last = commit(&r.place(), "last");
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(2, over_and_arrived(L1))], Some(last)));
}

#[test]
fn a_push_to_one_mirror_says_nothing_of_another() {
    let during = During::default();
    let mut r = Rig::pushing(and_then(&during));
    r.make();
    let head = commit(&r.place(), "one");
    let lines = [(L1, of("feat/x"))];
    r.list(&lines);
    // While it runs the data service starts again with its copies on another disk.
    let (new, old) = (r.dir.path().join("other disk"), r.mirror());
    std::fs::create_dir(&new).unwrap();
    mirror::make(&new, r.id.as_str(), Format::Sha1).unwrap();
    let moved = Listed { mirror: new.join(format!("{}.git", r.id)), ..r.listed(&lines) };
    let (file, code, given) = (r.dir.path().join("data").join(crate::settings::FILE), r.code.clone(), moved.clone());
    let (link, up) = mpsc::channel(64);
    let weak = link.downgrade();
    *during.lock().unwrap() = Some(Box::new(move || {
        let mut settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        settings["mirrors"] = new.to_str().unwrap().into();
        std::fs::write(&file, settings.to_string()).unwrap();
        code.linked(weak);
        code.list(List { number: 1, repositories: vec![over(given)] }, SHORT);
    }));
    let job = r.take().unwrap();
    r.look(job);
    (r._link, r.up) = (link, up);
    assert_eq!(r.said(), []);
    r.looks();
    assert_eq!(r.said(), [(1, over_and_arrived(L1))]);
    for mirror in [&old, &moved.mirror] {
        assert!(matches!(mirror::pair(mirror, L1), Ok(Holds::Pair(held)) if held.pair.head == head), "{mirror:?}");
    }
}

#[test]
fn a_mirror_made_again_under_a_push_is_filled() {
    let during = During::default();
    let mut r = Rig::pushing(and_then(&during));
    r.make();
    let head = commit(&r.place(), "one");
    let lines = [(L1, of("feat/x"))];
    r.list(&lines);
    let (root, mirror, id, code) = (r.root(), r.mirror(), r.id.clone(), r.code.clone());
    let empty = r.listed(&lines);
    *during.lock().unwrap() = Some(Box::new(move || {
        std::fs::remove_dir_all(mirror).unwrap();
        mirror::make(&root, id.as_str(), Format::Sha1).unwrap();
        code.list(List { number: 2, repositories: vec![empty] }, SHORT);
    }));
    r.looks();
    assert_eq!(r.said(), [(2, stale(L1))]);
    r.lists.set(2);
    r.list(&lines);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(3, arrived(L1))], Some(head)));
}

#[test]
fn lists_that_come_faster_than_looks_end_keep_no_repository_waiting() {
    let r = Rig::new();
    let all = r.several(4);
    let mut order = vec![];
    r.give(all.clone());
    for round in 0..4 {
        let jobs = [r.take().unwrap(), r.take().unwrap()];
        r.give(all.clone());
        for job in jobs { order.push(all.iter().position(|l| l.id == job.repository).unwrap()); r.look(job) }
        if round == 1 { assert_eq!(r.pushed(), 8, "a look goes on when the new list says the same of its repository") }
    }
    assert_eq!(order, [0, 1, 2, 3, 0, 1, 2, 3]);
}

#[test]
fn a_look_over_which_a_list_came_answers_by_that_list_what_it_says_the_same_of() {
    let mut r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    r.list(&[(L1, of("feat/x")), (L2, of("feat/x"))]);
    let job = r.take().unwrap();
    // The second line was given another base.
    let edited = Definition { branch: "feat/x".into(), base: "refs/heads/main".into() };
    r.list(&[(L1, of("feat/x")), (L2, edited.clone())]);
    r.look(job);
    assert_eq!((r.said(), r.pushed()), (vec![(2, arrived(L1))], 1));
    r.looks();
    assert_eq!(r.said(), [(2, arrived(L2))], "each line once for a list");
    assert_eq!(r.pair(L2).unwrap().of, edited);
    // One that said all it had by the list before says it again for the new.
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    assert_eq!(r.said(), [(3, arrived(L1))]);
}

#[test]
fn no_push_begins_after_the_link_was_cut() {
    let during = During::default();
    let mut r = Rig::pushing(and_then(&during));
    r.make();
    let head = commit(&r.place(), "one");
    let lines = [(L1, of("feat/x")), (L2, of("feat/x"))];
    r.list(&lines);
    let code = r.code.clone();
    *during.lock().unwrap() = Some(Box::new(move || code.cut()));
    r.looks();
    assert_eq!((r.pushed(), r.said(), r.looks()), (1, vec![], 0), "the one that ran may end");
    r.relinked();
    r.list(&lines);
    r.looks();
    assert_eq!((r.pushed(), r.said()), (2, vec![(1, arrived(L2)), (1, arrived(L1))]), "the one that waited is first");
    assert_eq!([r.holds(L1), r.holds(L2)], [Some(head.clone()), Some(head)]);
}

// ---- Which failure stops what

#[test]
fn a_mirror_that_does_not_answer_gives_its_place_to_another_repository() {
    let stalled: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let hang = stalled.clone();
    let mut r = Rig::pushing(move |own, place, mirror, line, pair, expected, limit| {
        if hang.lock().unwrap().iter().any(|m| m == mirror) { return Pushed::Unknown(Reason::TimedOut) }
        mirror::push(own, place, mirror, line, pair, expected, limit)
    });
    let all = r.several(3);
    stalled.lock().unwrap().extend(all[..2].iter().map(|l| l.mirror.clone()));
    let line = |k: usize, n: usize| all[k].lines[n].line.as_str();
    r.give(all.clone());
    let jobs = [r.take().unwrap(), r.take().unwrap()];
    for job in jobs { r.look(job) }
    assert_eq!(r.pushed(), 2, "one line's time each, not one after the other");
    r.looks();
    assert_eq!(r.pushed(), 4);
    let said = r.said();
    for (k, expected) in [(0, failed(line(0, 1), Reason::TimedOut)), (2, arrived(line(2, 0))), (2, arrived(line(2, 1)))] {
        assert!(said.contains(&(1, expected.clone())), "{k}: {expected:?} in {said:?}");
    }
    // The one that has not been tried is next, and its success ends the pause of the mirror.
    stalled.lock().unwrap().clear();
    r.after(PAUSE - SECOND);
    assert_eq!((r.looks(), r.pushed()), (0, 4));
    r.after(SECOND);
    r.looks();
    let pushes = r.pushes.lock().unwrap()[4..].iter().map(|(l, _)| l.clone()).collect::<Vec<_>>();
    assert_eq!(pushes, [line(0, 1), line(1, 1)], "the first of each is lost until a list");
}

#[test]
fn a_mirror_that_is_gone_is_tried_at_longer_pauses_by_one_line_at_a_time() {
    let r = Rig::pushing(|_, _, _, _, _, _, _| Pushed::Failed(Reason::NoRoot));
    r.make();
    commit(&r.place(), "one");
    r.list(&[(L1, of("feat/x")), (L2, of("feat/x"))]);
    r.looks();
    let mut waits = vec![];
    for n in 1..6 {
        assert_eq!(r.pushed(), n);
        let mut wait = Duration::ZERO;
        while r.pushed() == n { r.after(SECOND); wait += SECOND; r.looks(); }
        waits.push(wait.as_secs());
    }
    assert_eq!(waits, [5, 10, 20, 40, 80]);
    let lines: Vec<_> = r.pushes.lock().unwrap().iter().map(|(l, _)| l.clone()).collect();
    assert_eq!(lines, [L1, L2, L1, L2, L1, L2]);
}

#[test]
fn a_lines_own_failure_holds_up_no_other_line() {
    for why in [Pushed::Failed(Reason::Locked), Pushed::Failed(Reason::Refused { detail: "no".into() }), Pushed::Stale] {
        let r = Rig::pushing(move |own, place, mirror, line, pair, expected, limit| {
            if line == L1 { why.clone() } else { mirror::push(own, place, mirror, line, pair, expected, limit) }
        });
        r.make();
        let head = commit(&r.place(), "one");
        r.list(&[(L1, of("feat/x")), (L2, of("feat/x"))]);
        assert_eq!((r.looks(), r.pushed(), r.holds(L2)), (1, 2, Some(head)));
    }
    // One whose failure looks like the mirror's: another line's commit waits no longer for it.
    let r = Rig::pushing(|own, place, mirror, line, pair, expected, limit| {
        if line == L1 { Pushed::Failed(Reason::Other { detail: "bad object".into() }) } else { mirror::push(own, place, mirror, line, pair, expected, limit) }
    });
    r.make();
    r.list(&[(L1, of("feat/x")), (L2, of("feat/x"))]);
    r.looks();
    // Its sixth failure in a row was just now.
    for _ in 0..156 { r.after(SECOND); r.looks(); }
    let head = commit(&r.place(), "two");
    r.code.turn_ended();
    r.looks();
    r.after(PAUSE);
    r.looks();
    assert_eq!(r.holds(L2), Some(head));
}

#[test]
fn a_first_push_has_an_hour_and_the_next_five_minutes() {
    let limits: Arc<Mutex<Vec<Duration>>> = Arc::default();
    let seen = limits.clone();
    let r = Rig::pushing(move |own, place, mirror, line, pair, expected, limit| {
        seen.lock().unwrap().push(limit);
        mirror::push(own, place, mirror, line, pair, expected, limit)
    });
    r.make();
    commit(&r.place(), "one");
    r.list(&[(L1, of("feat/x")), (L2, of("feat/x"))]);
    r.looks();
    assert_eq!(*limits.lock().unwrap(), [SECOND * 3600, SECOND * 300]);
}

// ---- What a list may make this machine do

/// Every file under `dir` with what is in it.
fn contents(dir: &Path) -> String {
    let out = Command::new("find").arg(dir).args(["-type", "f", "-exec", "shasum", "{}", "+"]).output().unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_mirror_where_the_pushes_are_made_from_keeps_all_it_has() {
    let mut r = Rig::new();
    let data = r.dir.path().join("data");
    let (file, pushes) = (data.join(crate::settings::FILE), data.join("pushes"));
    let mut settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    settings["mirrors"] = pushes.to_str().unwrap().into();
    std::fs::write(&file, settings.to_string()).unwrap();
    std::fs::create_dir(&pushes).unwrap();
    mirror::make(&pushes, r.id.as_str(), Format::Sha1).unwrap();
    let mirror = pushes.join(format!("{}.git", r.id));
    commit(&r.place(), "one");
    let pair = match mirror::look(&r.place(), &[of("feat/x")]).unwrap().lines.remove(0) { Seen::Pair(p) => p, other => panic!("{other:?}") };
    let own = r.dir.path().join("own");
    let Pushed::Done { id } = mirror::push(&own, &r.place(), &mirror, L1, &pair, None, SECOND * 60) else { panic!() };
    let first = pair.head.clone();
    let before = contents(&pushes);
    commit(&r.place(), "two");
    r.relinked();
    let held = Holds::Pair(Held { id, pair });
    let mut listed = Listed { mirror, format: Some(Format::Sha1), ..r.listed(&[(L1, of("feat/x"))]) };
    listed.lines[0].held = held;
    r.give(vec![listed]);
    r.looks();
    assert_eq!(r.said(), [(1, arrived(L1))]);
    let after = contents(&pushes);
    assert!(before.lines().filter(|had| !had.contains("/logs/") && !had.contains("/refs/")).all(|had| after.contains(had)));
    sh(&pushes.join(format!("{}.git", r.id)), &["ls-tree", &first]);
}

#[test]
fn a_linked_directory_for_the_pushes_is_not_used() {
    let mut r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    let outside = r.dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, r.dir.path().join("data/pushes")).unwrap();
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    assert!(matches!(&r.said()[..], [(1, Outcome::Failed { .. })]));
    assert_eq!((r.holds(L1), std::fs::read_dir(&outside).unwrap().count()), (None, 0));
}

#[test]
fn only_the_mirrors_this_machine_is_set_up_with_are_pushed_to() {
    let mut r = Rig::new();
    r.make();
    let head = commit(&r.place(), "one");
    let other = r.dir.path().join("other");
    std::fs::create_dir(&other).unwrap();
    mirror::make(&other, r.id.as_str(), Format::Sha1).unwrap();
    let whole = r.listed(&[(L1, of("feat/x"))]);
    let mirror = other.join(format!("{}.git", r.id));
    r.give(vec![Listed { mirror: mirror.clone(), ..whole.clone() }]);
    r.looks();
    assert!(matches!(&r.said()[..], [(1, Outcome::Failed { .. })]));
    assert_eq!(mirror::pairs(&mirror), Ok(vec![]));
    // The same directory by another path is the one meant.
    let link = r.dir.path().join("link");
    std::os::unix::fs::symlink(r.root(), &link).unwrap();
    r.give(vec![Listed { mirror: link.join(format!("{}.git", r.id)), ..whole }]);
    r.looks();
    assert_eq!((r.holds(L1), r.said()), (Some(head), vec![(2, arrived(L1))]));
}

#[test]
fn a_clone_of_this_service_that_leads_elsewhere_is_not_read() {
    let mut r = Rig::new();
    r.make();
    commit(&r.place(), "of another checkout");
    let (repos, link) = (r.dir.path().join("data/repos"), |to: PathBuf, at: PathBuf| std::os::unix::fs::symlink(to, at).unwrap());
    let project = repos.join(r.project.as_str());
    let elsewhere = r.dir.path().join("elsewhere");
    let there: [(&str, Box<dyn Fn()>); 4] = [
        ("the clone", Box::new(|| { std::fs::create_dir_all(&project).unwrap(); link(r.place(), project.join("app")) })),
        ("its project", Box::new(|| { std::fs::create_dir_all(&repos).unwrap(); link(elsewhere.clone(), project.clone()) })),
        ("its git directory", Box::new(|| { std::fs::create_dir_all(project.join("app")).unwrap(); link(r.place().join(".git"), project.join("app/.git")) })),
        ("a file for its git directory", Box::new(|| {
            std::fs::create_dir_all(project.join("app")).unwrap();
            std::fs::write(project.join("app/.git"), format!("gitdir: {}\n", r.place().join(".git").display())).unwrap();
        })),
    ];
    std::fs::create_dir(&elsewhere).unwrap();
    sh(r.dir.path(), &["clone", "-q", "-b", "feat/x", r.place().to_str().unwrap(), "elsewhere/app"]);
    let mut said = vec![];
    for (what, make) in &there {
        make();
        r.give(vec![Listed { path: None, ..r.listed(&[(L1, of("feat/x"))]) }]);
        r.looks();
        said.push((*what, r.holds(L1), r.pushed()));
        std::fs::remove_dir_all(&repos).unwrap();
    }
    drop(there);
    for (what, holds, pushed) in said { assert_eq!((holds, pushed), (None, 0), "{what}") }
    assert!(r.said().iter().all(|(_, o)| matches!(o, Outcome::Failed { .. })));
}

#[test]
fn a_list_that_is_not_as_the_data_service_writes_one_changes_nothing() {
    let mut r = Rig::new();
    r.make();
    commit(&r.place(), "one");
    let good = r.listed(&[(L1, of("feat/x"))]);
    r.give(vec![good.clone()]);
    r.looks();
    r.give(vec![good.clone()]);
    assert_eq!(r.said(), [(1, arrived(L1))]);
    let line = |id: &str| { let mut l = good.clone(); l.lines[0].line = id.into(); l };
    let twice = { let mut l = good.clone(); l.lines.push(l.lines[0].clone()); l };
    let other = Listed { id: RepositoryId::new().to_string(), ..good.clone() };
    let bare = List { number: 1, repositories: vec![] };
    let around = serde_json::to_vec(&crate::link::wire::Down::Lines(bare.clone())).unwrap().len() - serde_json::to_vec(&bare).unwrap().len();
    for (what, number, repositories, size) in [
        ("no number", 0, vec![], SHORT),
        ("the number there is", 2, vec![], SHORT),
        ("an earlier number", 1, vec![], SHORT),
        ("a repository twice", 3, vec![good.clone(), good.clone()], SHORT),
        ("a line twice", 3, vec![twice], SHORT),
        ("a line in two repositories", 3, vec![good.clone(), other], SHORT),
        ("an id with a path in it", 3, vec![Listed { id: format!("../{}", r.id), ..good.clone() }], SHORT),
        ("an id in capitals", 3, vec![Listed { id: r.id.to_string().to_uppercase(), ..good.clone() }], SHORT),
        ("a project's id that is not one", 3, vec![Listed { project: "../..".into(), ..good.clone() }], SHORT),
        ("a line's id with a path in it", 3, vec![line("../heads/main")], SHORT),
        ("a line's id in capitals", 3, vec![line(&L1.replace('f', "F"))], SHORT),
        ("a list too long", 3, vec![], LIST_MOST + around + 1),
    ] {
        r.code.list(List { number, repositories }, size);
        assert_eq!(r.code.state.lock().unwrap().list, 2, "{what}");
    }
    r.looks();
    assert_eq!(r.said(), [(2, arrived(L1))], "the one before is still the list");
    r.code.list(List { number: 3, repositories: vec![good.clone()] }, LIST_MOST + around);
    r.looks();
    assert_eq!(r.said(), [(3, arrived(L1))], "as long as one may be");
    // A new link counts from 1 again.
    r.relinked();
    r.give(vec![good]);
    r.looks();
    assert_eq!(r.said(), [(1, arrived(L1))]);
}

#[test]
fn what_is_left_out_is_logged_once_with_no_more_than_a_few_ids() {
    let r = Rig::new();
    let secret = "/home/someone/".repeat(1000);
    let bad: Vec<_> = (0..50).map(|_| Listed { id: RepositoryId::new().to_string(), path: Some(format!("relative{secret}")), ..r.listed(&[]) }).collect();
    let first = bad[0].id.clone();
    let warned = || r.code.state.lock().unwrap().warned.clone();
    r.give(bad.clone());
    let text = warned();
    assert!(text.contains("50") && text.contains(&first) && !text.contains("someone") && text.len() < 300, "{text}");
    r.code.list(List { number: 2, repositories: vec![Listed { id: secret.clone(), ..r.listed(&[]) }] }, SHORT);
    let refused = warned();
    assert!(!refused.is_empty() && !refused.contains("someone") && refused.len() < 300, "{refused}");
    r.give(vec![]);
    assert_eq!(warned(), "", "so the next that is wrong is logged again");
}

#[test]
fn twenty_thousand_lines_and_a_burst_of_turns_hold_up_no_report() {
    const LINES: usize = 20_000;
    let mut r = Rig::new();
    std::fs::remove_dir_all(r.place().join(".git")).unwrap();
    let ids: Vec<_> = (0..LINES).map(|_| LineId::new().to_string()).collect();
    let lines: Vec<_> = ids.iter().map(|id| (id.as_str(), of("feat/x"))).collect();
    let nowhere = Listed { path: Some("/nowhere".into()), ..r.listed(&[]) };
    let many: Vec<_> = (0..LINES).map(|_| Listed { id: RepositoryId::new().to_string(), ..nowhere.clone() }).map(|l| Listed { mirror: r.root().join(format!("{}.git", l.id)), ..l }).collect();
    r.give([vec![r.listed(&lines)], many].concat());
    let job = r.take().unwrap();
    let (code, now) = (r.code.clone(), r.now.get());
    let began = Instant::now();
    let looked = std::thread::spawn(move || code.work(&job, &|| now));
    // The thread of the reports: what it waits for is one turn of the lock and one pass.
    let (mut told, mut longest) = (0, Duration::ZERO);
    while told < LINES {
        let turn = Instant::now();
        r.code.turn_ended();
        longest = longest.max(turn.elapsed());
        told += r.said().len();
        assert!(began.elapsed() < SECOND * 20, "{told} lines told of: the turns keep the look from the lock");
    }
    looked.join().unwrap();
    eprintln!("{LINES} lines in {:?}, a turn's end at most {longest:?}", began.elapsed());
    assert!(longest < SECOND, "a turn's end took {longest:?}");
}

// ---- Which end, which list and which mirror an answer is of

#[test]
fn a_second_end_is_not_answered_with_the_firsts_code() {
    let during = During::default();
    let mut r = Rig::pushing(and_then(&during));
    r.make();
    let first = commit(&r.place(), "first end");
    let lines = [(L1, of("feat/x"))];
    r.give(vec![over_by(r.listed(&lines), "a")]);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(1, arrived_by(L1, "a"))], Some(first)));
    // Opened, committed to and ended again, with no list between.
    let second = commit(&r.place(), "second end");
    r.give(vec![over_by(r.listed(&lines), "b")]);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(2, arrived_by(L1, "b"))], Some(second)));
    // The same while the look or the push for the one before it runs.
    let of_b = r.listed(&lines);
    r.give(vec![over_by(of_b.clone(), "c")]);
    let old = r.take().unwrap();
    let third = commit(&r.place(), "third end");
    r.give(vec![over_by(of_b.clone(), "d")]);
    r.look(old);
    assert_eq!(r.said(), []);
    let code = r.code.clone();
    *during.lock().unwrap() = Some(Box::new(move || code.list(List { number: 5, repositories: vec![over_by(of_b, "e")] }, SHORT)));
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(5, stale(L1))], Some(third)));
    let last = commit(&r.place(), "the last end");
    r.lists.set(5);
    r.give(vec![over_by(r.listed(&lines), "e")]);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(6, arrived_by(L1, "e"))], Some(last)));
}

#[test]
fn a_push_that_ends_after_a_cut_is_not_the_final_copy_of_the_next_link() {
    let during = During::default();
    let mut r = Rig::pushing(and_then(&during));
    r.make();
    commit(&r.place(), "as it was before the cut");
    let lines = [(L1, of("feat/x"))];
    r.ended(&lines);
    let (code, given) = (r.code.clone(), over(r.listed(&lines)));
    let (link, up) = mpsc::channel(64);
    let weak = link.downgrade();
    *during.lock().unwrap() = Some(Box::new(move || {
        code.linked(weak);
        code.list(List { number: 1, repositories: vec![given] }, SHORT);
    }));
    let job = r.take().unwrap();
    r.look(job);
    (r._link, r.up) = (link, up);
    assert_eq!(r.said(), [(1, stale(L1))]);
    let last = commit(&r.place(), "last");
    r.ended(&lines);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(2, over_and_arrived(L1))], Some(last)));
}

/// Two lists in turn: by one the mirror holds the pair, by the next, a mirror made anew, nothing.
#[test]
fn an_answer_has_the_number_of_the_list_it_was_compared_with() {
    const LINES: usize = 500;
    let r = Rig::pushing(|_, _, _, _, _, _, _| Pushed::Stale);
    r.make();
    let pair = Pair { head: commit(&r.place(), "one"), base: None, of: of("feat/x") };
    let ids: Vec<_> = (0..LINES).map(|_| LineId::new().to_string()).collect();
    let holds = |held: Holds| {
        let mut all = r.listed(&ids.iter().map(|id| (id.as_str(), of("feat/x"))).collect::<Vec<_>>());
        for l in &mut all.lines { l.held = held.clone() }
        all
    };
    let (has, empty) = (holds(Holds::Pair(Held { id: pair.head.clone(), pair: pair.clone() })), holds(Holds::Nothing));
    let (link, mut up) = mpsc::channel(LINES * 4);
    r.code.linked(link.downgrade());
    let (code, stop) = (r.code.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let ended = stop.clone();
    code.list(List { number: 1, repositories: vec![has.clone()] }, SHORT);
    let lists = std::thread::spawn(move || {
        for number in 2.. {
            if ended.load(std::sync::atomic::Ordering::Relaxed) { return number }
            code.list(List { number, repositories: vec![if number % 2 == 1 { has.clone() } else { empty.clone() }] }, SHORT);
        }
        0
    });
    let (mut told, by) = (0, Instant::now() + SECOND * 20);
    while told < 20_000 {
        assert!(Instant::now() < by, "{told} answers");
        let Some(job) = r.take() else { continue };
        let look = mirror::Look { format: Format::Sha1, lines: vec![Seen::Pair(pair.clone()); LINES] };
        let wake = r.code.answer(&job, Path::new("/"), Path::new("/"), look, &|| r.now.get());
        r.code.finish(job, wake, r.now.get());
        r.after(AGAIN_AFTER);
        while let Ok(Up::Code(Answer { list, result })) = up.try_recv() {
            if matches!(result, Outcome::Arrived { .. }) { told += 1; assert_eq!(list % 2, 1, "list {list} says that the mirror holds nothing") }
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(lists.join().unwrap() > 2);
}

#[test]
fn twenty_thousand_lines_of_an_empty_mirror_are_decided_on_in_one_pass() {
    const LINES: usize = 20_000;
    let r = Rig::new();
    r.make();
    let pair = Pair { head: commit(&r.place(), "one"), base: None, of: of("feat/x") };
    let ids: Vec<_> = (0..LINES).map(|_| LineId::new().to_string()).collect();
    let all = r.listed(&ids.iter().map(|id| (id.as_str(), of("feat/x"))).collect::<Vec<_>>());
    // To push to, and one that there is none of.
    for format in [Some(Format::Sha1), None] {
        r.give(vec![Listed { format, ..all.clone() }]);
        let job = r.take().unwrap();
        let began = Instant::now();
        for l in &job.lines { r.decides(&job, l, &pair); assert!(began.elapsed() < SECOND * 5, "a pass for each line") }
        r.code.finish(job, None, r.now.get());
    }
}

fn set_mirrors(data: &Path, to: &Path) {
    let file = data.join(crate::settings::FILE);
    let mut settings: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    settings["mirrors"] = to.to_str().unwrap().into();
    std::fs::write(&file, settings.to_string()).unwrap();
}

#[test]
fn settings_that_cannot_be_read_stop_the_copies_of_that_link() {
    let mut r = Rig::new();
    r.make();
    let head = commit(&r.place(), "one");
    let file = r.dir.path().join("data").join(crate::settings::FILE);
    let good = std::fs::read(&file).unwrap();
    std::fs::write(&file, "{").unwrap();
    r.relinked();
    // The directory there is when nothing is set.
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    assert!(matches!(&r.said()[..], [(1, Outcome::Failed { .. })]));
    assert_eq!((r.pushed(), r.holds(L1)), (0, None));
    std::fs::write(&file, good).unwrap();
    r.relinked();
    r.list(&[(L1, of("feat/x"))]);
    r.looks();
    assert_eq!((r.said(), r.holds(L1)), (vec![(1, arrived(L1))], Some(head)));
}

#[test]
fn a_mirrors_name_that_is_a_link_leads_nowhere() {
    let mut r = Rig::new();
    let (set, outside) = (r.dir.path().join("set"), r.dir.path().join("outside"));
    for dir in [&set, &outside] { std::fs::create_dir(dir).unwrap() }
    set_mirrors(&r.dir.path().join("data"), &set);
    commit(&r.place(), "one");
    mirror::make(&outside, r.id.as_str(), Format::Sha1).unwrap();
    let name = format!("{}.git", r.id);
    std::os::unix::fs::symlink(outside.join(&name), set.join(&name)).unwrap();
    r.relinked();
    for path in [format!("{name}/"), name.clone(), format!("{name}/.")] {
        r.give(vec![Listed { mirror: format!("{}/{path}", set.display()).into(), format: Some(Format::Sha1), ..r.listed(&[(L1, of("feat/x"))]) }]);
        r.looks();
        assert!(matches!(&r.said()[..], [(_, Outcome::Failed { .. })]), "{path}");
        assert_eq!(mirror::pairs(&outside.join(&name)), Ok(vec![]), "{path}");
    }
}

/// The data service is on another computer now, and what stands for ssh leaves this file and fails.
fn elsewhere(r: &mut Rig) -> PathBuf {
    let (ssh, called) = (r.dir.path().join("ssh"), r.dir.path().join("called"));
    std::fs::write(&ssh, format!("#!/bin/sh\necho >> '{}'\nexit 255\n", called.display())).unwrap();
    std::fs::set_permissions(&ssh, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    Arc::get_mut(&mut r.code).unwrap().far = Some(Far::new("workriver-test.invalid".into(), format!("'{}'", ssh.display())).unwrap());
    called
}

#[test]
fn over_ssh_a_repository_of_another_format_than_the_lists_is_not_pushed() {
    let mut r = Rig::new();
    let called = elsewhere(&mut r);
    r.make();
    let mut listed = r.listed(&[(L1, of("feat/x"))]);
    listed.format = Some(Format::Sha256);
    r.give(vec![listed.clone()]);
    r.looks();
    assert_eq!(r.said(), [(1, failed(L1, Reason::OtherFormat))]);
    assert!(!called.exists());
    // The control: with its own format ssh is started, and what became of it is asked.
    listed.format = Some(Format::Sha1);
    r.give(vec![listed]);
    r.looks();
    assert!(matches!(&r.said()[..], [(2, Outcome::Failed { .. }), (2, Outcome::Stale { .. })]));
    assert!(called.exists());
}

/// The list's own path is where it goes; what a shell over there could read otherwise goes nowhere.
#[test]
fn a_path_over_ssh_is_the_lists_and_never_a_word_of_a_shell() {
    let mut r = Rig::new();
    let called = elsewhere(&mut r);
    r.make();
    let mut listed = r.listed(&[(L1, of("feat/x"))]);
    listed.mirror = Path::new("/elsewhere/of its own").join(listed.mirror.file_name().unwrap());
    r.give(vec![listed.clone()]);
    let job = r.take().unwrap();
    assert_eq!(r.code.checked(&job).unwrap().1, listed.mirror);
    r.code.finish(job, None, r.now.get());
    for root in ["/~me", "/a'; true '", "/a\\", "/a!", "/a\nb"] {
        let mut bad = listed.clone();
        bad.mirror = Path::new(root).join(listed.mirror.file_name().unwrap());
        r.give(vec![bad]);
        r.looks();
        let said = r.said();
        assert!(matches!(&said[..], [(_, Outcome::Failed { reason: Reason::Other { detail }, .. })] if detail.contains("cannot go over ssh")), "{root}: {said:?}");
    }
    assert!(!called.exists());
}
