// The code of a machine's lines, from its repository to the mirror: both services as they run,
// the real link between them, real git (machines.md 5.2).
use super::*;
use node::world::Team;
use std::path::PathBuf;
use std::time::Instant;
use workriver_scan::mirror::{self, Definition, Holds, Pair, Pushed};
use workriver_sidecar::protocol::{ToDaemon, TurnHow};
use crate::agents::{Conn, Event};
use crate::code::Disk;
use crate::ids::LineId;
use crate::machine::{Machine, code::tests::{commit, repository, sh}};
use crate::work::LineEdit;

struct Both {
    r: Rig,
    t: Team,
    m: Arc<Machine>,
    copies: PathBuf,
}

impl Both {
    /// The data service gives its lists; the machine service is not started yet.
    fn new(copies: bool) -> Self {
        let r = Rig::unbound();
        let m = Machine::open_with(&r.data, 0, vec!["/bin/false".into()]).unwrap();
        let root = r.data.path().join("copies");
        let file = r.data.path().join(crate::settings::FILE);
        let mut settings: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        settings["mirrors"] = json!(root);
        std::fs::write(&file, settings.to_string()).unwrap();
        if copies { std::fs::create_dir(&root).unwrap() }
        r.rt.spawn(r.server.clone().keep_lists(Arc::new(Disk::named(root.clone()))));
        let t = r.w.team("t");
        let both = Self { r, t, m, copies: root };
        repository(&both.place());
        both
    }

    fn start(&self) {
        let m = self.m.clone();
        std::thread::spawn(move || m.run());
        self.until("the machine opens its link", || self.m.link.borrow().is_some());
    }

    fn place(&self) -> PathBuf {
        crate::projects::project_dir(self.r.data.path(), &self.r.w.project).join("app")
    }

    fn line(&self) -> LineId { self.r.w.line(&self.t, &self.r.w.remote) }

    fn mirror(&self) -> PathBuf { self.copies.join(format!("{}.git", self.r.w.remote)) }

    fn holds(&self, line: &LineId) -> Option<String> {
        match mirror::pair(&self.mirror(), line.as_str()) {
            Ok(Holds::Pair(held)) => Some(held.pair.head),
            _ => None,
        }
    }

    /// The whole pair the mirror holds: both ends, and the branch and base they were found by.
    fn pair(&self, line: &LineId) -> Option<Pair> {
        match mirror::pair(&self.mirror(), line.as_str()) { Ok(Holds::Pair(held)) => Some(held.pair), _ => None }
    }

    /// What the machine told the data service of the line.
    fn said(&self, line: &LineId) -> Option<Result<(), mirror::Reason>> { Some(self.r.server.copied(&self.r.w.n.me, line)?.map_err(|why| why.reason)) }

    /// An agent's turn on the machine ends, as its sidecar says it.
    fn turn_ends(&self) {
        self.m.queue.put(Event::Frame { conn: Conn(1), frame: ToDaemon::TurnEnded { seq: 1, turn: 1, how: TurnHow::Finished, why: None } });
    }

    fn arrives(&self, line: &LineId, head: &str) {
        self.until("the code arrives", || self.holds(line).as_deref() == Some(head));
    }

    // The limit only guards against a hang.
    fn until(&self, what: &str, fact: impl Fn() -> bool) {
        let by = Instant::now() + crate::link::SILENCE;
        while !fact() {
            assert!(Instant::now() < by, "{what}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

#[test]
fn the_code_arrives_and_a_turns_end_brings_the_next_with_the_same_link() {
    let b = Both::new(true);
    let line = b.line();
    let first = commit(&b.place(), "one");
    b.start();
    b.arrives(&line, &first);
    let link = b.m.link.borrow().clone().unwrap();
    let second = commit(&b.place(), "two");
    b.turn_ends();
    b.arrives(&line, &second);
    // A line that is new gets its code by the list alone.
    let other = b.line();
    b.arrives(&other, &second);
    assert!(b.m.link.borrow().as_ref().unwrap().same_channel(&link), "it opened another link");
}

#[test]
fn a_place_of_the_copies_that_comes_later_gets_the_code_with_no_read_and_no_new_link() {
    let mut b = Both::new(false);
    let line = b.line();
    let head = commit(&b.place(), "one");
    b.start();
    b.until("the reason is told", || b.said(&line) == Some(Err(mirror::Reason::NoRoot)));
    let link = b.m.link.borrow().clone().unwrap();
    // The rest goes on without it.
    b.r.table = b.m.sidecars.record().unwrap().identity().unwrap();
    b.r.send(&b.r.head(1), &b.r.post(), 200);
    assert_eq!(b.r.state().1, 1);
    b.r.w.task(&b.t, crate::work::Kind::Implement, Some(&line));
    assert!(!b.copies.exists());
    std::fs::create_dir(&b.copies).unwrap();
    b.turn_ends();
    b.arrives(&line, &head);
    b.until("it is told", || b.said(&line) == Some(Ok(())));
    assert!(b.m.link.borrow().as_ref().unwrap().same_channel(&link), "it opened another link");
}

#[test]
fn a_commit_and_a_close_in_one_turn_leave_the_last_commit() {
    let b = Both::new(true);
    let line = b.line();
    let first = commit(&b.place(), "one");
    b.start();
    b.arrives(&line, &first);
    let last = commit(&b.place(), "last");
    b.r.w.work().close_line(&b.t.tl, &line, "the handoff").unwrap();
    b.turn_ends();
    b.arrives(&line, &last);
}

#[test]
fn a_line_added_edited_and_closed_while_the_machine_was_away_is_copied_as_its_row_says_last() {
    let b = Both::new(true);
    let line = b.line();
    commit(&b.place(), "of the branch it was made with");
    sh(&b.place(), &["checkout", "-qb", "feat/y", "main"]);
    let last = commit(&b.place(), "of the branch it was given");
    b.r.w.work().edit_line(&b.t.tl, &line, &LineEdit { branch: Some("feat/y".into()), base: Some("main".into()), ..LineEdit::default() }).unwrap();
    b.r.w.work().close_line(&b.t.tl, &line, "the handoff").unwrap();
    b.start();
    b.arrives(&line, &last);
    let base = sh(&b.place(), &["rev-parse", "main"]);
    assert_eq!(b.pair(&line), Some(Pair { head: last, base: Some(base), of: Definition { branch: "feat/y".into(), base: "main".into() } }));
}

#[test]
fn a_last_commit_whose_push_fails_arrives_after_the_close_and_a_cut() {
    let b = Both::new(true);
    let line = b.line();
    let first = commit(&b.place(), "one");
    b.start();
    b.arrives(&line, &first);
    b.until("it is told", || b.said(&line) == Some(Ok(())));
    // Another git has the line's ref.
    let lock = b.mirror().join(format!("refs/workriver/lines/{line}.lock"));
    std::fs::write(&lock, "").unwrap();
    let last = commit(&b.place(), "last");
    b.r.w.work().close_line(&b.t.tl, &line, "the handoff").unwrap();
    b.turn_ends();
    b.until("the reason is told", || b.said(&line) == Some(Err(mirror::Reason::Locked)));
    b.m.disconnected();
    assert_eq!(b.holds(&line).as_ref(), Some(&first));
    std::fs::remove_file(&lock).unwrap();
    b.arrives(&line, &last);
    // Its branch's name goes on to other work, and the line is over.
    commit(&b.place(), "other work");
    let other = b.line();
    b.turn_ends();
    b.until("the other line's code arrives", || b.holds(&other).is_some());
    assert_eq!(b.holds(&line), Some(last));
}

#[test]
fn a_line_opened_and_closed_again_between_two_lists_leaves_its_second_end() {
    let b = Both::new(true);
    let line = b.line();
    let (work, tl) = (b.r.w.work(), &b.t.tl);
    commit(&b.place(), "first end");
    work.close_line(tl, &line, "the first").unwrap();
    b.start();
    // Once on a link that stays, once over a cut.
    for (n, cut) in [(2, false), (3, true)] {
        // The data service lists it no more once it was told.
        b.until("the end before is told", || b.m.code.has(&line) == Some(false));
        let last = commit(&b.place(), &format!("end {n}"));
        if cut { b.m.disconnected() }
        work.reopen_line(tl, &line).unwrap();
        work.close_line(tl, &line, "the next").unwrap();
        b.arrives(&line, &last);
        // Its branch's name goes on to other work.
        commit(&b.place(), "other work");
        b.turn_ends();
        b.until("it is told", || b.m.code.has(&line) == Some(false));
        assert_eq!(b.holds(&line), Some(last));
        sh(&b.place(), &["reset", "-q", "--hard", "HEAD~1"]);
    }
}

#[test]
fn a_push_whose_answer_is_lost_is_settled_by_the_list_the_data_service_gives() {
    let mut b = Both::new(true);
    let line = b.line();
    commit(&b.place(), "one");
    // Nobody says what became of it: once the mirror has it, once it has not.
    let ends = Arc::new(Mutex::new(vec![false, true]));
    let left = ends.clone();
    Arc::get_mut(&mut Arc::get_mut(&mut b.m).unwrap().code).unwrap().pushes_by(move |own, place, mirror, line, pair, expected, limit| {
        let end = left.lock().unwrap().pop();
        if end == Some(false) { return Pushed::Unknown(mirror::Reason::TimedOut) }
        let done = mirror::push(own, place, mirror, line, pair, expected, limit);
        if end.is_some() { Pushed::Unknown(mirror::Reason::TimedOut) } else { done }
    });
    b.start();
    b.until("it is told", || b.said(&line) == Some(Ok(())));
    assert_eq!(ends.lock().unwrap().len(), 1, "the list says the mirror has it: no second push");
    let second = commit(&b.place(), "two");
    b.turn_ends();
    b.arrives(&line, &second);
    b.until("it is told", || b.said(&line) == Some(Ok(())));
}

#[test]
fn a_machine_that_was_removed_begins_no_look() {
    let b = Both::new(true);
    let line = b.line();
    let first = commit(&b.place(), "one");
    b.start();
    b.arrives(&line, &first);
    assert!(b.m.code.listed());
    b.m.was_removed();
    assert!(!b.m.code.listed());
}

#[test]
fn a_mirror_that_goes_under_a_link_that_stays_is_made_again_and_filled() {
    let b = Both::new(true);
    let lines = [b.line(), b.line()];
    let first = commit(&b.place(), "one");
    b.start();
    // The ref is there a little before git's receiver is done in the directory.
    for line in &lines { b.arrives(line, &first); b.until("it is told", || b.said(line) == Some(Ok(()))) }
    std::fs::remove_dir_all(b.mirror()).unwrap();
    let second = commit(&b.place(), "two");
    b.turn_ends();
    for line in &lines { b.arrives(line, &second) }
}

/// What was copied of a line before its intent went to another machine is still read, with
/// nothing said of the machine the intent is on now.
#[test]
fn a_line_left_behind_keeps_the_code_that_arrived_and_names_no_machine() {
    let b = Both::new(true);
    let w = &b.r.w;
    let line = b.line();
    let head = commit(&b.place(), "one");
    b.start();
    b.arrives(&line, &head);
    w.work().close_line(&b.t.tl, &line, "the handoff").unwrap();
    let _ = w.work().finish_team(&b.t.tl, &b.t.intent, "the first round").unwrap();
    w.n.set_life(&b.t.lead.id, "closed", false);
    let _there = b.r.opened(&b.r.taking(node::B));
    let h = crate::agents::Detected { harness: "codex".into(), path: "/bin/echo".into(), version: None, models: None };
    crate::agents::record_harnesses(w.n.b, &node::mid(node::B), &[h]).unwrap();
    w.work().reopen(&w.user, &b.t.intent, Some(&node::mid(node::B))).unwrap();
    let disk = Disk::named(b.copies.clone());
    let read = crate::views::diff::copied(w.n.b, &w.user, &crate::views::diff::Copies { disk: &disk, missing: &|_| {} }, &line).unwrap();
    assert!(matches!(&read.holds, Ok(Holds::Pair(held)) if held.pair.head == head));
    assert!(read.machine.is_none());
}

/// A merge as git has it, from the agent's turn to the user's message, by what each service does
/// by itself. Of three lines with one commit, the two into the base the user said yes for need no message.
#[test]
fn a_merge_without_the_users_yes_is_found_in_git_and_told_once() {
    let b = Both::new(true);
    let w = &b.r.w;
    let (asked, stacked) = (b.line(), b.line());
    let line = w.work().add_line(&b.t.tl, &b.t.intent, &crate::work::NewLine { base: "release".into(), ..node::world::new_line(&w.remote, "feat/x") }).unwrap();
    sh(&b.place(), &["branch", "-q", "release", "main"]);
    let head = commit(&b.place(), "one");
    b.start();
    for l in [&asked, &stacked, &line] { b.arrives(l, &head) }
    let gate = w.ask_to_merge(&b.t, &asked, &head).unwrap();
    w.answer(&gate, crate::work::Verdict::Done(None));
    assert!(w.n.posted("found_merged").is_empty());
    sh(&b.place(), &["checkout", "-q", "main"]);
    sh(&b.place(), &["merge", "-q", "--no-ff", "--no-edit", "feat/x"]);
    sh(&b.place(), &["branch", "-qf", "release", "main"]);
    b.turn_ends();
    b.until("the user is told", || !w.n.posted("found_merged").is_empty());
    // The line goes on; what it then brings has its own answer.
    sh(&b.place(), &["checkout", "-q", "feat/x"]);
    let next = commit(&b.place(), "two");
    b.turn_ends();
    b.arrives(&line, &next);
    for base in ["main", "release"] { sh(&b.place(), &["branch", "-qf", base, "feat/x"]); }
    b.turn_ends();
    b.until("each line's new commit is told of", || w.n.posted("found_merged").len() == 4);
    let told: Vec<_> = w.n.posted("found_merged").into_iter().map(|m| (m.record.unwrap(), m.text.contains(&head), m.text.contains(&next))).collect();
    assert_eq!(told[0], (line.to_string(), true, false));
    assert!(told[1..].iter().all(|(_, first, second)| !first && *second), "{told:?}");
}
