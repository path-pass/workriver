// The code of a machine's lines, from its repository to the mirror: both services as they run,
// the real link between them, real git (machines.md 5.2).
use super::*;
use node::world::Team;
use std::path::PathBuf;
use std::time::Instant;
use workriver_scan::mirror::{self, Holds};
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
        if copies { std::fs::create_dir(&root).unwrap() }
        r.rt.spawn(r.server.clone().keep_lists(Arc::new(Disk { root: root.clone() })));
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

    fn line(&self) -> LineId { self.r.w.line(&self.t, Some(&self.r.w.remote)) }

    fn mirror(&self) -> PathBuf { self.copies.join(format!("{}.git", self.r.w.remote)) }

    fn holds(&self, line: &LineId) -> Option<String> {
        match mirror::pair(&self.mirror(), line.as_str()) {
            Ok(Holds::Pair(held)) => Some(held.pair.head),
            _ => None,
        }
    }

    /// What the machine told the data service of the line.
    fn said(&self, line: &LineId) -> Option<Result<(), mirror::Reason>> { self.r.server.copied(&self.r.w.n.me, line) }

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
