// The list of a machine's lines to copy, and what the machine answers (machines.md 5.2), over
// the data service's real socket. The mirrors are stood in for: what git does in them is
// workriver-scan's, and is proven there.
use super::*;
use super::registration::Peer;
use node::{A, B, mid};
use node::world::Team;
use std::collections::HashMap;
use std::time::{Duration, SystemTime};
use tokio_tungstenite::tungstenite::Message;
use workriver_scan::mirror::{Definition, Format, Held, Holds, Pair, Reason};
use crate::code::{AGAIN_AFTER, KEPT_FOR, List, Mirrors};
use crate::ids::{LineId, RepositoryId};
use crate::work::{LineEdit, NewLine};

const HOUR: Duration = Duration::from_secs(3600);

#[derive(Default)]
struct Disk {
    away: bool,
    unreadable: Option<Reason>,
    mirrors: HashMap<String, (Format, Vec<(String, Holds)>)>,
    made: Vec<(String, Format)>,
    reads: usize,
}

#[derive(Default)]
struct Fake(Mutex<Disk>);

impl Mirrors for Fake {
    fn path(&self, repository: &RepositoryId) -> std::path::PathBuf {
        format!("/copies/{repository}.git").into()
    }

    fn format(&self, repository: &RepositoryId) -> Result<Format, Reason> {
        let disk = self.0.lock().unwrap();
        if disk.away { return Err(Reason::NoRoot) }
        if disk.unreadable == Some(Reason::NotOurs) { return Err(Reason::NotOurs) }
        disk.mirrors.get(repository.as_str()).map(|m| m.0).ok_or(Reason::NoMirror)
    }

    fn make(&self, repository: &RepositoryId, format: Format) -> Result<(), Reason> {
        let mut disk = self.0.lock().unwrap();
        if disk.away { return Err(Reason::NoRoot) }
        disk.made.push((repository.to_string(), format));
        assert!(disk.mirrors.insert(repository.to_string(), (format, vec![])).is_none(), "a mirror was made over another");
        Ok(())
    }

    fn pairs(&self, repository: &RepositoryId) -> Result<Vec<(String, Holds)>, Reason> {
        let mut disk = self.0.lock().unwrap();
        disk.reads += 1;
        if let Some(why) = &disk.unreadable { return Err(why.clone()) }
        Ok(disk.mirrors[repository.as_str()].1.clone())
    }
}

impl Fake {
    fn with(repository: &RepositoryId) -> Self {
        let fake = Self::default();
        fake.0.lock().unwrap().mirrors.insert(repository.to_string(), (Format::Sha1, vec![]));
        fake
    }

    fn holds(&self, repository: &RepositoryId, line: &LineId, held: &Held) {
        let mut disk = self.0.lock().unwrap();
        let pairs = &mut disk.mirrors.get_mut(repository.as_str()).unwrap().1;
        pairs.retain(|(l, _)| l != line.as_str());
        pairs.push((line.to_string(), Holds::Pair(held.clone())));
    }

    fn made(&self) -> Vec<(String, Format)> { self.0.lock().unwrap().made.clone() }
}

fn pair(head: char) -> Held {
    let id = |c: char| c.to_string().repeat(40);
    Held { id: id('f'), pair: Pair { head: id(head), base: Some(id('b')), of: Definition { branch: "feat/x".into(), base: None } } }
}

/// The next list on `peer`, which must be the next frame. Pings go on without one, so the wait
/// has an end of its own, which only guards against a hang.
fn list(peer: &mut Peer) -> List {
    let by = std::time::Instant::now() + crate::link::SILENCE;
    let text = loop {
        match peer.read().unwrap() {
            Message::Ping(_) => { assert!(std::time::Instant::now() < by, "no list came"); peer.flush().unwrap() }
            frame => break frame.into_text().unwrap(),
        }
    };
    let mut frame: Value = serde_json::from_str(&text).unwrap();
    serde_json::from_value(frame["Lines"].take()).unwrap()
}

/// The ids of the lines in `list`, sorted.
fn lines(list: &List) -> Vec<String> {
    let mut ids: Vec<_> = list.repositories.iter().flat_map(|r| r.lines.iter().map(|l| l.line.clone())).collect();
    ids.sort();
    ids
}

fn sorted(ids: &[&LineId]) -> Vec<String> {
    let mut ids: Vec<_> = ids.iter().map(|id| id.to_string()).collect();
    ids.sort();
    ids
}

fn say(peer: &mut Peer, list: u64, result: Value) {
    peer.send(Message::text(json!({"Code": {"list": list, "result": result}}).to_string())).unwrap();
}

fn arrived(line: &LineId) -> Value { json!({"arrived": {"line": line}}) }
fn stale(line: &LineId) -> Value { json!({"stale": {"line": line}}) }
fn failed(line: &LineId, reason: Reason) -> Value { json!({"failed": {"line": line, "reason": reason}}) }
fn no_mirror(repository: &RepositoryId, format: Format) -> Value { json!({"no_mirror": {"repository": repository, "format": format}}) }

impl Rig {
    /// A link of a machine that takes the list. A machine that is not here has a table of its own.
    fn takes(&self, id: &str) -> Peer { self.opened(&self.taking(id)) }

    fn taking(&self, id: &str) -> Value {
        let mut opening = self.opening();
        opening["lines"] = json!(true);
        if id != A {
            opening["machine"] = json!(id);
            opening["command_table"] = json!(new_id());
        }
        opening
    }

    fn lists(&self, mirrors: &Fake, now: SystemTime) -> Option<Duration> { self.server.lists(mirrors, now) }

    /// What the link of machine `id` last said of `line`.
    fn said(&self, id: &str, line: &LineId) -> Option<Result<(), Reason>> { self.server.copied(&mid(id), line) }

    /// Waits until `peer` is heard to the end of what it sent: a failure of `line` with a mark
    /// of its own, sent last, is recorded.
    fn hears(&self, peer: &mut Peer, id: &str, line: &LineId) {
        let mark = Reason::Other { detail: new_id() };
        say(peer, 0, failed(line, mark.clone()));
        self.until("the machine's last word", || self.said(id, line) == Some(Err(mark.clone())));
    }

    // The limit only guards against a hang.
    fn until(&self, what: &str, fact: impl Fn() -> bool) {
        let by = std::time::Instant::now() + crate::link::SILENCE;
        while !fact() {
            assert!(std::time::Instant::now() < by, "{what}");
            std::thread::yield_now();
        }
    }

    fn sql(&self, sql: &str, args: &[&str]) {
        self.w.n.b.write(|u| Ok::<_, Fault>(assert_eq!(u.conn().execute(sql, crate::store::rusqlite::params_from_iter(args)).unwrap(), 1))).unwrap();
    }

    fn ended(&self, line: &LineId, ago: Duration) {
        self.sql("UPDATE line SET ended_at = ?2 WHERE id = ?1", &[line.as_str(), &humantime::format_rfc3339_millis(SystemTime::now() - ago).to_string()]);
    }

    fn close(&self, t: &Team, line: &LineId) { self.w.work().close_line(&t.tl, line, "the handoff").unwrap(); }

    /// A team of machine B with a line in the shared repository.
    fn on_b(&self) -> LineId {
        let t = self.w.team("b's");
        let line = self.w.line(&t, Some(&self.w.remote));
        self.sql("UPDATE intent SET machine_id = ?2 WHERE id = ?1", &[t.intent.as_str(), B]);
        line
    }
}

#[test]
fn an_opening_gives_the_machine_its_lines_with_their_mirrors_and_what_those_hold() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let shared = w.line(&t, Some(&w.remote));
    let new = NewLine { title: "x".into(), repository: Some(w.local_here.clone()), branch: Some("feat/y".into()), base: Some("main".into()), ..NewLine::default() };
    let local = w.work().add_line(&t.tl, &t.intent, &new).unwrap();
    let mirrors = Fake::with(&w.remote);
    mirrors.holds(&w.remote, &shared, &pair('a'));
    let mut peer = r.takes(A);
    assert_eq!(r.lists(&mirrors, SystemTime::now()), None, "nothing falls due");
    let mut got = serde_json::to_value(list(&mut peer)).unwrap();
    got["repositories"].as_array_mut().unwrap().sort_by_key(|r| r["name"].as_str().unwrap().to_owned());
    assert_eq!(got, json!({"number": 1, "repositories": [
        {"id": w.remote, "project": w.project, "name": "app", "path": null, "mirror": format!("/copies/{}.git", w.remote), "format": "sha1",
         "lines": [{"line": shared, "of": {"branch": "feat/x", "base": null}, "ended": false, "held": {"pair": pair('a')}}]},
        {"id": w.local_here, "project": w.project, "name": "tools", "path": "/srv/tools", "mirror": format!("/copies/{}.git", w.local_here), "format": null,
         "lines": [{"line": local, "of": {"branch": "feat/y", "base": "main"}, "ended": false, "held": "nothing"}]},
    ]}));
    assert!(mirrors.made().is_empty(), "a mirror is made on a machine's answer alone");
}

#[test]
fn a_machine_that_does_not_take_the_list_stays_connected_without_one() {
    let r = Rig::new();
    let t = r.w.team("t");
    r.w.line(&t, Some(&r.w.remote));
    let mut peer = r.opened(&r.opening());
    let mirrors = Fake::with(&r.w.remote);
    r.lists(&mirrors, SystemTime::now());
    peer.send(Message::Ping("here".into())).unwrap();
    assert_eq!(peer.read().unwrap(), Message::Pong("here".into()), "nothing was sent before it");
    assert!(r.server.bound(&mid(A)).is_some());
    assert_eq!(mirrors.0.lock().unwrap().reads, 0);
}

#[test]
fn twenty_changes_of_the_list_with_no_new_commit_ask_for_no_push() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let mirrors = Fake::with(&w.remote);
    let held = pair('a');
    mirrors.holds(&w.remote, &line, &held);
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(list(&mut peer).number, 1);
    for n in 2..=21 {
        w.line(&t, Some(&w.remote));
        r.lists(&mirrors, SystemTime::now());
        let list = list(&mut peer);
        assert_eq!(list.number, n);
        let entry = list.repositories[0].lines.iter().find(|l| l.line == line.as_str()).unwrap();
        let Holds::Pair(holds) = &entry.held else { panic!("{entry:?}") };
        assert!(!held.pair.replaces(Some(&holds.pair)));
    }
}

#[test]
fn a_change_that_is_not_the_lists_sends_none_and_reads_no_mirror() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    list(&mut peer);
    w.work().edit_line(&t.tl, &line, &LineEdit { title: Some("another title".into()), ..LineEdit::default() }).unwrap();
    w.task(&t, crate::work::Kind::Implement, Some(&line));
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(mirrors.0.lock().unwrap().reads, 1);
    // The next one is the second: none was sent between.
    w.work().edit_line(&t.tl, &line, &LineEdit { base: Some("main".into()), ..LineEdit::default() }).unwrap();
    r.lists(&mirrors, SystemTime::now());
    let list = list(&mut peer);
    assert_eq!((list.number, list.repositories[0].lines[0].of.base.as_deref()), (2, Some("main")));
}

#[test]
fn only_the_bound_link_of_the_lines_own_machine_is_heard() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (mine, theirs) = (w.line(&t, Some(&w.remote)), r.on_b());
    let mirrors = Fake::default();
    // One start of the machine service opens both of A's links.
    let opening = r.taking(A);
    let (mut a, mut b) = (r.opened(&opening), r.takes(B));
    r.lists(&mirrors, SystemTime::now());
    assert_eq!((lines(&list(&mut a)), lines(&list(&mut b))), (sorted(&[&mine]), sorted(&[&theirs])));

    // Another machine's line, and a repository that is in no list of its own.
    say(&mut b, 1, arrived(&mine));
    say(&mut b, 1, stale(&mine));
    say(&mut b, 1, no_mirror(&w.local_here, Format::Sha1));
    r.hears(&mut b, B, &theirs);
    assert_eq!((r.said(A, &mine), r.said(B, &mine)), (None, None));

    // A link that was replaced: what it said goes with it, and it is not heard again.
    say(&mut a, 1, arrived(&mine));
    r.until("the first link is heard", || r.said(A, &mine) == Some(Ok(())));
    let mut again = r.opened(&opening);
    assert_eq!(r.said(A, &mine), None);
    drop(a.send(Message::text(json!({"Code": {"list": 1, "result": no_mirror(&w.remote, Format::Sha1)}}).to_string())));
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(list(&mut again).number, 1, "a list of its own");
    r.hears(&mut again, A, &mine);
    r.lists(&mirrors, SystemTime::now());

    // A removed machine.
    crate::agents::remove_machine(w.n.b, &w.user, &mid(A), &mid(B)).unwrap();
    drop(b.send(Message::text(json!({"Code": {"list": 1, "result": no_mirror(&w.remote, Format::Sha1)}}).to_string())));
    r.server.removed(&mid(B));
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(r.said(B, &theirs), None);
    assert!(mirrors.made().is_empty());
}

#[test]
fn a_removed_machine_makes_nothing_before_its_link_is_ended() {
    let r = Rig::new();
    let theirs = r.on_b();
    let mirrors = Fake::default();
    let mut b = r.takes(B);
    r.lists(&mirrors, SystemTime::now());
    list(&mut b);
    // Heard while it was here, and one said after the removal was recorded.
    say(&mut b, 1, no_mirror(&r.w.remote, Format::Sha1));
    r.hears(&mut b, B, &theirs);
    let before = r.said(B, &theirs);
    crate::agents::remove_machine(r.w.n.b, &r.w.user, &mid(A), &mid(B)).unwrap();
    say(&mut b, 1, arrived(&theirs));
    r.lists(&mirrors, SystemTime::now());
    assert!(mirrors.made().is_empty());
    // The answer after it is handled on the same link, in order.
    b.close(None).unwrap();
    r.until("the link ends", || { let said = r.said(B, &theirs); assert!(said.is_none() || said == before, "{said:?}"); said.is_none() });
}

#[test]
fn a_mirror_is_made_once_in_the_format_of_the_first_that_asks_and_the_other_is_told() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (mine, theirs) = (w.line(&t, Some(&w.remote)), r.on_b());
    let mirrors = Fake::default();
    let (mut a, mut b) = (r.takes(A), r.takes(B));
    r.lists(&mirrors, SystemTime::now());
    assert_eq!((list(&mut a).repositories[0].format, list(&mut b).repositories[0].format), (None, None));
    say(&mut a, 1, no_mirror(&w.remote, Format::Sha1));
    say(&mut a, 1, no_mirror(&w.remote, Format::Sha1));
    say(&mut b, 1, no_mirror(&w.remote, Format::Sha256));
    r.hears(&mut a, A, &mine);
    r.hears(&mut b, B, &theirs);
    r.lists(&mirrors, SystemTime::now());
    let made = mirrors.made();
    let [(repository, format)] = made.as_slice() else { panic!("{made:?}") };
    assert_eq!(repository, w.remote.as_str());
    // Both are given the list again with the one that is there.
    assert_eq!((list(&mut a).repositories[0].format, list(&mut b).repositories[0].format), (Some(*format), Some(*format)));
    let told = |id, line| r.said(id, line) == Some(Err(Reason::OtherFormat));
    assert_eq!((told(A, &mine), told(B, &theirs)), (*format != Format::Sha1, *format != Format::Sha256));
    // A mirror that is there is never replaced.
    say(&mut b, 2, no_mirror(&w.remote, Format::Sha256));
    r.hears(&mut b, B, &theirs);
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(mirrors.made().len(), 1);
}

#[test]
fn a_repository_that_left_the_list_since_gets_no_mirror() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    list(&mut peer);
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line);
    r.close(&t, &line);
    r.lists(&mirrors, SystemTime::now() + KEPT_FOR + HOUR);
    assert!(mirrors.made().is_empty());
    assert!(list(&mut peer).repositories.is_empty());
}

#[test]
fn an_ended_line_is_listed_until_a_look_after_its_end_succeeded_and_again_when_it_is_reopened() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, Some(&w.remote)), w.line(&t, Some(&w.remote)));
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    list(&mut peer);
    r.close(&t, &line);
    r.lists(&mirrors, SystemTime::now());
    let ended = list(&mut peer);
    assert!(ended.repositories[0].lines.iter().find(|l| l.line == line.as_str()).unwrap().ended);

    // A look that began before the end was listed says nothing of the last commit. A failed one neither.
    say(&mut peer, 1, arrived(&line));
    say(&mut peer, 2, failed(&line, Reason::TimedOut));
    r.hears(&mut peer, A, &other);
    r.lists(&mirrors, SystemTime::now());
    say(&mut peer, 2, arrived(&line));
    r.hears(&mut peer, A, &other);
    r.lists(&mirrors, SystemTime::now());
    let done = list(&mut peer);
    assert_eq!((done.number, lines(&done)), (3, sorted(&[&other])));

    // Another link: what was done is the service's own memory, not the link's.
    peer.close(None).unwrap();
    r.until("the link ends", || r.server.bound(&mid(A)).is_none());
    let mut peer = r.takes(A);
    w.work().edit_line(&t.tl, &line, &LineEdit { title: Some("after its end".into()), ..LineEdit::default() }).unwrap();
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&other]));
    w.work().reopen_line(&t.tl, &line).unwrap();
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&line, &other]));
    // A second end is another one.
    r.close(&t, &line);
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&line, &other]));
}

#[test]
fn an_ended_line_leaves_a_quiet_link_when_its_day_is_over() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (open, first, second) = (w.line(&t, Some(&w.remote)), w.line(&t, Some(&w.remote)), w.line(&t, Some(&w.remote)));
    for l in [&first, &second] { r.close(&t, l) }
    r.ended(&first, 5 * HOUR);
    r.ended(&second, HOUR);
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    let now = SystemTime::now();
    let wait = r.lists(&mirrors, now).unwrap();
    assert_eq!(lines(&list(&mut peer)), sorted(&[&open, &first, &second]));
    let due = 19 * HOUR;
    assert!(wait <= due && wait > due - HOUR, "{wait:?}");
    // Nothing but the time asks for these.
    let wait = r.lists(&mirrors, now + wait).unwrap();
    assert_eq!(lines(&list(&mut peer)), sorted(&[&open, &second]));
    // The two ends were set one after the other.
    assert!(wait > 3 * HOUR && wait < 5 * HOUR, "{wait:?}");
    assert_eq!(r.lists(&mirrors, now + due + wait), None);
    assert_eq!(lines(&list(&mut peer)), sorted(&[&open]));
}

#[test]
fn a_mirror_made_anew_brings_back_the_lines_ended_within_their_day() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (open, hour, day) = (w.line(&t, Some(&w.remote)), w.line(&t, Some(&w.remote)), w.line(&t, Some(&w.remote)));
    for l in [&hour, &day] { r.close(&t, l) }
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    list(&mut peer);
    for l in [&hour, &day] { say(&mut peer, 1, arrived(l)) }
    r.hears(&mut peer, A, &open);
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&open]));

    mirrors.0.lock().unwrap().mirrors.clear();
    say(&mut peer, 2, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &open);
    // An hour and a day and an hour after their ends.
    r.ended(&day, 25 * HOUR);
    r.lists(&mirrors, SystemTime::now() + HOUR);
    let again = list(&mut peer);
    assert_eq!(lines(&again), sorted(&[&open, &hour]));
    assert!(again.repositories[0].lines.iter().all(|l| l.held == Holds::Nothing));
}

#[test]
fn a_place_of_the_copies_that_is_away_is_made_use_of_at_the_first_answer_after_it_is_back() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let mirrors = Fake(Mutex::new(Disk { away: true, ..Disk::default() }));
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(list(&mut peer).repositories[0].format, None);
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line);
    r.lists(&mirrors, SystemTime::now());
    assert_eq!(r.said(A, &line), Some(Err(Reason::NoRoot)));
    // No list went out for it: a list asks for a look, which would answer the same at once.
    mirrors.0.lock().unwrap().away = false;
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line);
    r.lists(&mirrors, SystemTime::now());
    let again = list(&mut peer);
    assert_eq!((again.number, again.repositories[0].format), (2, Some(Format::Sha1)));
}

#[test]
fn a_stale_answer_brings_the_list_again_with_what_the_mirror_holds_now() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let mirrors = Fake::with(&w.remote);
    mirrors.holds(&w.remote, &line, &pair('a'));
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    list(&mut peer);
    mirrors.holds(&w.remote, &line, &pair('c'));
    // The reason of an end git did not report stays beside it.
    say(&mut peer, 1, failed(&line, Reason::TimedOut));
    say(&mut peer, 1, stale(&line));
    let seen = || { r.lists(&mirrors, SystemTime::now()); mirrors.0.lock().unwrap().reads == 2 };
    r.until("the mirror is read again", seen);
    let again = list(&mut peer);
    assert_eq!((again.number, &again.repositories[0].lines[0].held), (2, &Holds::Pair(pair('c'))));
    assert_eq!(r.said(A, &line), Some(Err(Reason::TimedOut)));
}

#[test]
fn a_mirror_that_cannot_be_read_leaves_its_repository_out_until_it_is_tried_again() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, Some(&w.remote)), w.line(&t, Some(&w.local_here)));
    let mirrors = Fake::with(&w.remote);
    mirrors.0.lock().unwrap().unreadable = Some(Reason::TimedOut);
    let mut peer = r.takes(A);
    let now = SystemTime::now();
    assert_eq!(r.lists(&mirrors, now), Some(AGAIN_AFTER));
    // Without the value to compare with, every push would be refused.
    assert_eq!(lines(&list(&mut peer)), sorted(&[&other]));
    assert_eq!(r.said(A, &line), Some(Err(Reason::TimedOut)));
    say(&mut peer, 1, arrived(&line));
    r.hears(&mut peer, A, &other);
    assert_eq!(r.said(A, &line), Some(Err(Reason::TimedOut)), "it is not in the list it was given");
    mirrors.0.lock().unwrap().unreadable = None;
    assert_eq!(r.lists(&mirrors, now + AGAIN_AFTER), None);
    let again = list(&mut peer);
    assert_eq!((again.number, lines(&again)), (2, sorted(&[&line, &other])));
}

#[test]
fn another_machines_text_is_kept_short_and_on_one_line() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let mut peer = r.takes(A);
    r.lists(&Fake::with(&w.remote), SystemTime::now());
    list(&mut peer);
    let long = format!("a\u{1b}[31m\nb{}", "é".repeat(500));
    for reason in [Reason::Refused { detail: long.clone() }, Reason::Other { detail: long.clone() }, Reason::GitTooOld { found: long.clone(), required: long.clone() }] {
        let kind = std::mem::discriminant(&reason);
        say(&mut peer, 1, failed(&line, reason));
        r.until("this reason", || matches!(r.said(A, &line), Some(Err(got)) if std::mem::discriminant(&got) == kind));
        let texts = match r.said(A, &line) {
            Some(Err(Reason::Refused { detail } | Reason::Other { detail })) => vec![detail],
            Some(Err(Reason::GitTooOld { found, required })) => vec![found, required],
            other => panic!("{other:?}"),
        };
        for text in texts {
            assert!(text.starts_with("a[31mbé") && text.chars().count() == 200, "{text}");
        }
    }
}

#[test]
fn a_change_of_the_lines_reaches_an_open_link_by_itself() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let first = w.line(&t, Some(&w.remote));
    r.rt.spawn(r.server.clone().keep_lists(Arc::new(Fake::with(&w.remote))));
    let mut peer = r.takes(A);
    assert_eq!(lines(&list(&mut peer)), sorted(&[&first]));
    let second = w.line(&t, Some(&w.remote));
    assert_eq!(lines(&list(&mut peer)), sorted(&[&first, &second]));
    say(&mut peer, 2, stale(&first));
    assert_eq!(list(&mut peer).number, 3);
}

#[test]
fn the_place_of_the_copies_is_made_only_when_it_is_the_services_own() {
    use std::os::unix::fs::PermissionsExt;
    for named in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (data, away) = (dir.path().join("d"), dir.path().join("away").join("copies"));
        node::here(&data, &data, 0);
        if named {
            let file = data.join(crate::settings::FILE);
            let mut settings: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            settings["mirrors"] = json!(away);
            std::fs::write(&file, settings.to_string()).unwrap();
        }
        let real = daemon::data_dir(&data).unwrap();
        // A named place that is away stops nothing: the service starts.
        let node = daemon::Node::data(&real, &data, daemon::serve_lock(&real).unwrap(), None).unwrap().start().unwrap();
        let own = data.join("mirror");
        assert_eq!(own.exists(), !named);
        assert!(!away.parent().unwrap().exists());
        if !named { assert_eq!(own.metadata().unwrap().permissions().mode() & 0o777, 0o700); }
        drop(node);
    }
}

#[test]
fn what_is_in_a_mirrors_place_and_is_not_one_is_never_made_over() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    r.lists(&mirrors, SystemTime::now());
    list(&mut peer);
    // Put there after the list said that there was none.
    mirrors.0.lock().unwrap().unreadable = Some(Reason::NotOurs);
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line);
    r.lists(&mirrors, SystemTime::now());
    assert!(mirrors.made().is_empty());
    assert_eq!(r.said(A, &line), Some(Err(Reason::NotOurs)));
}

#[test]
fn a_mirror_is_made_on_the_disk_once_its_place_is_there() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, Some(&w.remote));
    let dir = tempfile::tempdir().unwrap();
    let mirrors = crate::code::Disk { root: dir.path().join("copies") };
    let mut peer = r.takes(A);
    let pass = || { r.server.lists(&mirrors, SystemTime::now()); };
    pass();
    assert_eq!(list(&mut peer).repositories[0].format, None);
    let ask = |peer: &mut Peer| {
        say(peer, 1, no_mirror(&w.remote, Format::Sha256));
        r.hears(peer, A, &line);
        pass();
    };
    ask(&mut peer);
    assert_eq!(r.said(A, &line), Some(Err(Reason::NoRoot)));
    assert!(!mirrors.root.exists());
    std::fs::create_dir(&mirrors.root).unwrap();
    ask(&mut peer);
    let again = list(&mut peer);
    let mirror = &again.repositories[0];
    assert_eq!((again.number, mirror.format, &mirror.lines[0].held), (2, Some(Format::Sha256), &Holds::Nothing));
    assert_eq!(workriver_scan::mirror::format_of(&mirror.mirror), Ok(Format::Sha256));
}
