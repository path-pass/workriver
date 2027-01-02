// The list of a machine's lines to copy, and what the machine answers (machines.md 5.2), over
// the data service's real socket. The mirrors are stood in for: what git does in them is
// workriver-scan's, and is proven there.
use super::*;
use super::registration::{Peer, reply, uninterrupted};
use node::{A, B, mid};
use node::world::{Team, new_line};
use std::collections::HashMap;
use std::time::{Duration, SystemTime};
use tokio_tungstenite::tungstenite::Message;
use workriver_scan::mirror::{Definition, Format, Held, Holds, Pair, Reason};
use crate::code::{AGAIN_AFTER, KEPT_FOR, List, Mirrors, PACE};
use crate::agents::{MachineOrder, reads::Machines};
use crate::ids::{LineId, RepositoryId};
use crate::work::LineEdit;

const HOUR: Duration = Duration::from_secs(3600);

/// The time of a test's next pass: each is far enough after the one before not to be put off.
fn later() -> SystemTime {
    thread_local!(static PASSES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
    PASSES.set(PASSES.get() + 1);
    SystemTime::now() + PACE * PASSES.get()
}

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
    Held { id: id('f'), pair: Pair { head: id(head), base: Some(id('b')), of: Definition { branch: "feat/x".into(), base: "main".into() } } }
}

/// Another link of the machine that `opening` names.
fn open_at(socket: &std::path::Path, opening: &Value) -> Peer {
    use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
    let mut req = "ws://localhost/api/v1/machine".into_client_request().unwrap();
    req.headers_mut().insert("x-workriver-machine", opening["machine"].as_str().unwrap().parse().unwrap());
    let (mut peer, _) = tungstenite::client(req, UnixStream::connect(socket).unwrap()).unwrap();
    peer.send(Message::text(opening.to_string())).unwrap();
    assert_eq!(reply(&mut peer), Message::text(r#""opened""#));
    peer
}

/// The next list on `peer`, which must be the next frame. Pings go on without one, so the wait
/// has an end of its own, which only guards against a hang.
fn list(peer: &mut Peer) -> List {
    let by = std::time::Instant::now() + crate::link::SILENCE;
    let text = loop {
        match uninterrupted(peer).unwrap() {
            Message::Ping(_) => { assert!(std::time::Instant::now() < by, "no list came"); peer.flush().unwrap() }
            frame => break frame.into_text().unwrap(),
        }
    };
    list_in(&text)
}

fn list_in(text: &str) -> List {
    let mut frame: Value = serde_json::from_str(text).unwrap();
    serde_json::from_value(frame["Lines"].take()).unwrap()
}

/// The next list on a link that is read apart: a machine answers pings while it works on a list,
/// and the service ends a link on which it hears nothing for [`SILENCE`](crate::link::SILENCE).
fn lists_apart(mut peer: Peer) -> impl Fn() -> List {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(frame) = uninterrupted(&mut peer) {
            let gone = if frame.is_ping() { peer.flush().is_err() } else { tx.send(frame).is_err() };
            if gone { break }
        }
    });
    // Its end only guards against a hang.
    move || list_in(rx.recv_timeout(10 * crate::link::SILENCE).unwrap().to_text().unwrap())
}

/// The next frame on `peer` that is an order, and nothing before it but pings.
fn order(peer: &mut Peer) {
    let frame: Value = serde_json::from_str(reply(peer).to_text().unwrap()).unwrap();
    assert!(frame["Selected"].is_object(), "{frame}");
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

fn arrived(line: &LineId, ended: Option<&str>) -> Value { json!({"arrived": {"line": line, "ended": ended}}) }
fn merged(line: &LineId, commit: &str) -> Value { json!({"arrived": {"line": line, "ended": null, "merged": commit}}) }
fn stale(line: &LineId) -> Value { json!({"stale": {"line": line}}) }
fn failed(line: &LineId, reason: Reason) -> Value { json!({"failed": {"line": line, "reason": reason}}) }
fn no_mirror(repository: &RepositoryId, format: Format) -> Value { json!({"no_mirror": {"repository": repository, "format": format}}) }

impl Rig {
    /// A link of a machine that takes the list. A machine that is not here has a table of its own.
    fn takes(&self, id: &str) -> Peer { self.opened(&self.taking(id)) }

    pub(super) fn taking(&self, id: &str) -> Value {
        let mut opening = self.opening();
        opening["lines"] = json!(true);
        if id != A {
            opening["machine"] = json!(id);
            opening["command_table"] = json!(new_id());
        }
        opening
    }

    /// One pass, once the lists before it are written: it is put off for one that is not.
    fn lists(&self, mirrors: &dyn Mirrors, now: SystemTime) -> Option<Duration> {
        self.until("the lists before are written", || !self.server.waits());
        self.server.lists(mirrors, now)
    }

    /// What the link of machine `id` last said of `line`.
    fn said(&self, id: &str, line: &LineId) -> Option<Result<(), Reason>> { Some(self.server.copied(&mid(id), line)?.map_err(|why| why.reason)) }

    /// Whether what failed for `line` failed at the data service, and not at machine `id`.
    fn here(&self, id: &str, line: &LineId) -> bool { self.server.copied(&mid(id), line).unwrap().unwrap_err().here }

    /// Waits until `peer` is heard to the end of what it sent: a failure of `line`, which its
    /// present list `n` holds, with a mark of its own, sent last, is recorded.
    fn hears(&self, peer: &mut Peer, id: &str, line: &LineId, n: u64) {
        let mark = Reason::Other { detail: new_id() };
        say(peer, n, failed(line, mark.clone()));
        self.until("the machine's last word", || self.said(id, line) == Some(Err(mark.clone())));
    }

    /// What a machine says whose list has the line as it is recorded now.
    fn arrived(&self, line: &LineId) -> Value { arrived(line, self.end(line).as_deref()) }

    fn end(&self, line: &LineId) -> Option<String> {
        self.w.n.raw().query_row("SELECT CASE state WHEN 'open' THEN NULL WHEN 'closed' THEN handoff_message_id ELSE state END FROM line WHERE id = ?1", [line.as_str()], |r| r.get(0)).unwrap()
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

    fn ended(&self, line: &LineId, ago: Duration) { self.ends_at(line, SystemTime::now() - ago) }

    fn ends_at(&self, line: &LineId, at: SystemTime) {
        self.sql("UPDATE line SET ended_at = ?2 WHERE id = ?1", &[line.as_str(), &humantime::format_rfc3339_millis(at).to_string()]);
    }

    fn moves_to(&self, repository: &RepositoryId, path: &str) {
        let (b, w) = (self.w.n.b, &self.w);
        projects::edit_repository(b, &w.user, repository, &projects::Source::Local { path: path.into(), machine: w.n.me.clone() }, |v, id| crate::work::open_line_in(b, v, id),
            |unit, id| crate::work::leave_lines(b, unit, id)).unwrap();
    }

    /// Gives `line` a base of `len` bytes.
    fn based(&self, line: &LineId, len: usize) { self.sql("UPDATE line SET base = ?2 WHERE id = ?1", &[line.as_str(), &"b".repeat(len)]) }

    fn orders(&self, id: &str) {
        self.server.order_on(&mid(id), MachineOrder::Sweep(crate::agents::ActionId(new_id()), crate::agents::SweepTarget::Processes(vec![]), id.into()));
    }

    fn close(&self, t: &Team, line: &LineId) { self.w.work().close_line(&t.tl, line, "the handoff").unwrap(); }

    /// A team of machine B with a line in the shared repository.
    fn on_b(&self) -> LineId {
        let t = self.w.team("b's");
        let line = self.w.line(&t, &self.w.remote);
        self.sql("UPDATE intent SET machine_id = ?2 WHERE id = ?1", &[t.intent.as_str(), B]);
        line
    }
}

#[test]
fn an_opening_gives_the_machine_its_lines_with_their_mirrors_and_what_those_hold() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let shared = w.line(&t, &w.remote);
    let new = new_line(&w.local_here, "feat/y");
    let local = w.work().add_line(&t.tl, &t.intent, &new).unwrap();
    let mirrors = Fake::with(&w.remote);
    mirrors.holds(&w.remote, &shared, &pair('a'));
    let mut peer = r.takes(A);
    assert_eq!(r.lists(&mirrors, later()), None, "nothing falls due");
    let mut got = serde_json::to_value(list(&mut peer)).unwrap();
    got["repositories"].as_array_mut().unwrap().sort_by_key(|r| r["name"].as_str().unwrap().to_owned());
    assert_eq!(got, json!({"number": 1, "repositories": [
        {"id": w.remote, "project": w.project, "name": "app", "path": null, "mirror": format!("/copies/{}.git", w.remote), "format": "sha1",
         "lines": [{"line": shared, "of": {"branch": "feat/x", "base": "main"}, "ended": null, "held": {"pair": pair('a')}}]},
        {"id": w.local_here, "project": w.project, "name": "tools", "path": "/srv/tools", "mirror": format!("/copies/{}.git", w.local_here), "format": null,
         "lines": [{"line": local, "of": {"branch": "feat/y", "base": "main"}, "ended": null, "held": "nothing"}]},
    ]}));
    assert!(mirrors.made().is_empty(), "a mirror is made on a machine's answer alone");
}

#[test]
fn a_machine_that_does_not_take_the_list_stays_connected_without_one() {
    let r = Rig::new();
    let t = r.w.team("t");
    r.w.line(&t, &r.w.remote);
    let mut peer = r.opened(&r.opening());
    let mirrors = Fake::with(&r.w.remote);
    r.lists(&mirrors, later());
    peer.send(Message::Ping("here".into())).unwrap();
    assert_eq!(uninterrupted(&mut peer).unwrap(), Message::Pong("here".into()), "nothing was sent before it");
    assert!(r.server.bound(&mid(A)).is_some());
    assert_eq!(mirrors.0.lock().unwrap().reads, 0);
}

#[test]
fn twenty_changes_of_the_list_with_no_new_commit_ask_for_no_push() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::with(&w.remote);
    let held = pair('a');
    mirrors.holds(&w.remote, &line, &held);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    assert_eq!(list(&mut peer).number, 1);
    for n in 2..=21 {
        w.line(&t, &w.remote);
        r.lists(&mirrors, later());
        let list = list(&mut peer);
        assert_eq!(list.number, n);
        let entry = list.repositories[0].lines.iter().find(|l| l.line == line.as_str()).unwrap();
        let Holds::Pair(holds) = &entry.held else { panic!("{entry:?}") };
        assert!(!held.pair.replaces(Some(&holds.pair), None));
    }
}

#[test]
fn a_change_that_is_not_the_lists_sends_none_and_reads_no_mirror() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    w.work().edit_line(&t.tl, &line, &LineEdit { title: Some("another title".into()), ..LineEdit::default() }).unwrap();
    w.task(&t, crate::work::Kind::Implement, Some(&line));
    r.lists(&mirrors, later());
    assert_eq!(mirrors.0.lock().unwrap().reads, 1);
    // The next one is the second: none was sent between.
    w.work().edit_line(&t.tl, &line, &LineEdit { base: Some("develop".into()), ..LineEdit::default() }).unwrap();
    r.lists(&mirrors, later());
    let list = list(&mut peer);
    assert_eq!((list.number, list.repositories[0].lines[0].of.base.as_str()), (2, "develop"));
}

#[test]
fn only_the_bound_link_of_the_lines_own_machine_is_heard() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (mine, theirs) = (w.line(&t, &w.remote), r.on_b());
    let mirrors = Fake::default();
    // One start of the machine service opens both of A's links.
    let opening = r.taking(A);
    let (mut a, mut b) = (r.opened(&opening), r.takes(B));
    r.lists(&mirrors, later());
    assert_eq!((lines(&list(&mut a)), lines(&list(&mut b))), (sorted(&[&mine]), sorted(&[&theirs])));

    // Another machine's line, and a repository that is in no list of its own.
    say(&mut b, 1, r.arrived(&mine));
    say(&mut b, 1, stale(&mine));
    say(&mut b, 1, no_mirror(&w.local_here, Format::Sha1));
    r.hears(&mut b, B, &theirs, 1);
    assert_eq!((r.said(A, &mine), r.said(B, &mine)), (None, None));

    // A link that was replaced: what it said goes with it, and it is not heard again.
    say(&mut a, 1, r.arrived(&mine));
    r.until("the first link is heard", || r.said(A, &mine) == Some(Ok(())));
    let mut again = r.opened(&opening);
    assert_eq!(r.said(A, &mine), None);
    drop(a.send(Message::text(json!({"Code": {"list": 1, "result": no_mirror(&w.remote, Format::Sha1)}}).to_string())));
    r.lists(&mirrors, later());
    assert_eq!(list(&mut again).number, 1, "a list of its own");
    r.hears(&mut again, A, &mine, 1);
    r.lists(&mirrors, later());

    // A removed machine.
    crate::agents::remove_machine(w.n.b, &w.user, &mid(A), &mid(B)).unwrap();
    drop(b.send(Message::text(json!({"Code": {"list": 1, "result": no_mirror(&w.remote, Format::Sha1)}}).to_string())));
    r.server.removed(&mid(B));
    r.lists(&mirrors, later());
    assert_eq!(r.said(B, &theirs), None);
    assert!(mirrors.made().is_empty());
}

#[test]
fn a_removed_machine_makes_nothing_before_its_link_is_ended() {
    let r = Rig::new();
    let theirs = r.on_b();
    let mirrors = Fake::default();
    let mut b = r.takes(B);
    r.lists(&mirrors, later());
    list(&mut b);
    // Heard while it was here, and one said after the removal was recorded.
    say(&mut b, 1, no_mirror(&r.w.remote, Format::Sha1));
    r.hears(&mut b, B, &theirs, 1);
    let before = r.said(B, &theirs);
    crate::agents::remove_machine(r.w.n.b, &r.w.user, &mid(A), &mid(B)).unwrap();
    say(&mut b, 1, r.arrived(&theirs));
    r.lists(&mirrors, later());
    assert!(mirrors.made().is_empty());
    // The answer after it is handled on the same link, in order.
    b.close(None).unwrap();
    r.until("the link ends", || { let said = r.said(B, &theirs); assert!(said.is_none() || said == before, "{said:?}"); said.is_none() });
}

#[test]
fn a_mirror_is_made_once_in_the_format_of_the_first_that_asks_and_the_other_is_told() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (mine, theirs) = (w.line(&t, &w.remote), r.on_b());
    let mirrors = Fake::default();
    let (mut a, mut b) = (r.takes(A), r.takes(B));
    r.lists(&mirrors, later());
    assert_eq!((list(&mut a).repositories[0].format, list(&mut b).repositories[0].format), (None, None));
    say(&mut a, 1, no_mirror(&w.remote, Format::Sha1));
    say(&mut a, 1, no_mirror(&w.remote, Format::Sha1));
    say(&mut b, 1, no_mirror(&w.remote, Format::Sha256));
    r.hears(&mut a, A, &mine, 1);
    r.hears(&mut b, B, &theirs, 1);
    r.lists(&mirrors, later());
    let made = mirrors.made();
    let [(repository, format)] = made.as_slice() else { panic!("{made:?}") };
    assert_eq!(repository, w.remote.as_str());
    // Both are given the list again with the one that is there.
    assert_eq!((list(&mut a).repositories[0].format, list(&mut b).repositories[0].format), (Some(*format), Some(*format)));
    let told = |id, line| r.said(id, line) == Some(Err(Reason::OtherFormat));
    assert_eq!((told(A, &mine), told(B, &theirs)), (*format != Format::Sha1, *format != Format::Sha256));
    assert!(!if told(A, &mine) { r.here(A, &mine) } else { r.here(B, &theirs) }, "the repository of the other format is the machine's");
    // A mirror that is there is never replaced.
    say(&mut b, 2, no_mirror(&w.remote, Format::Sha256));
    r.hears(&mut b, B, &theirs, 2);
    r.lists(&mirrors, later());
    assert_eq!(mirrors.made().len(), 1);
}

#[test]
fn a_repository_that_left_the_list_since_gets_no_mirror() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line, 1);
    r.close(&t, &line);
    r.lists(&mirrors, later() + KEPT_FOR + HOUR);
    assert!(mirrors.made().is_empty());
    assert!(list(&mut peer).repositories.is_empty());
}

#[test]
fn an_ended_line_is_listed_until_a_look_after_its_end_succeeded_and_again_when_it_is_reopened() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    r.close(&t, &line);
    r.lists(&mirrors, later());
    let ended = list(&mut peer);
    assert!(ended.repositories[0].lines.iter().find(|l| l.line == line.as_str()).unwrap().ended.is_some());

    // A look that began before the end was listed says nothing of the last commit. A failed one neither.
    say(&mut peer, 1, r.arrived(&line));
    say(&mut peer, 2, failed(&line, Reason::TimedOut));
    r.hears(&mut peer, A, &other, 2);
    let third = w.line(&t, &w.remote);
    r.lists(&mirrors, later());
    let still = list(&mut peer);
    assert_eq!((still.number, lines(&still)), (3, sorted(&[&line, &other, &third])));
    say(&mut peer, 3, r.arrived(&line));
    r.hears(&mut peer, A, &other, 3);
    r.lists(&mirrors, later());
    let done = list(&mut peer);
    assert_eq!((done.number, lines(&done)), (4, sorted(&[&other, &third])));

    // Another link: what was done is the service's own memory, not the link's.
    peer.close(None).unwrap();
    r.until("the link ends", || r.server.bound(&mid(A)).is_none());
    let mut peer = r.takes(A);
    w.work().edit_line(&t.tl, &line, &LineEdit { title: Some("after its end".into()), ..LineEdit::default() }).unwrap();
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&other, &third]));
    w.work().reopen_line(&t.tl, &line).unwrap();
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&line, &other, &third]));
    // A second end is another one.
    r.close(&t, &line);
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&line, &other, &third]));
}

#[test]
fn an_ended_line_leaves_a_quiet_link_when_its_day_is_over() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (open, first, second) = (w.line(&t, &w.remote), w.line(&t, &w.remote), w.line(&t, &w.remote));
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
    let (open, hour, day) = (w.line(&t, &w.remote), w.line(&t, &w.remote), w.line(&t, &w.remote));
    for l in [&hour, &day] { r.close(&t, l) }
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    for l in [&hour, &day] { say(&mut peer, 1, r.arrived(l)) }
    r.hears(&mut peer, A, &open, 1);
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&open]));

    mirrors.0.lock().unwrap().mirrors.clear();
    say(&mut peer, 2, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &open, 2);
    // An hour and a day and an hour after their ends.
    r.ended(&day, 25 * HOUR);
    r.lists(&mirrors, later() + HOUR);
    let again = list(&mut peer);
    assert_eq!(lines(&again), sorted(&[&open, &hour]));
    assert!(again.repositories[0].lines.iter().all(|l| l.held == Holds::Nothing));
}

#[test]
fn a_place_of_the_copies_that_is_away_is_made_use_of_at_the_first_answer_after_it_is_back() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake(Mutex::new(Disk { away: true, ..Disk::default() }));
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    assert_eq!(list(&mut peer).repositories[0].format, None);
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line, 1);
    r.lists(&mirrors, later());
    assert_eq!(r.said(A, &line), Some(Err(Reason::NoRoot)));
    // No list went out for it: a list asks for a look, which would answer the same at once.
    mirrors.0.lock().unwrap().away = false;
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line, 1);
    r.lists(&mirrors, later());
    let again = list(&mut peer);
    assert_eq!((again.number, again.repositories[0].format), (2, Some(Format::Sha1)));
}

#[test]
fn a_stale_answer_brings_the_list_again_with_what_the_mirror_holds_now() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::with(&w.remote);
    mirrors.holds(&w.remote, &line, &pair('a'));
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    mirrors.holds(&w.remote, &line, &pair('c'));
    // The reason of an end git did not report stays beside it.
    say(&mut peer, 1, failed(&line, Reason::TimedOut));
    say(&mut peer, 1, stale(&line));
    // A pass that the answer came into is thrown away, and says that it comes again.
    let seen = || r.lists(&mirrors, later()).is_none() && mirrors.0.lock().unwrap().reads > 1;
    r.until("the mirror is read again", seen);
    let again = list(&mut peer);
    assert_eq!((again.number, &again.repositories[0].lines[0].held), (2, &Holds::Pair(pair('c'))));
    assert_eq!(r.said(A, &line), Some(Err(Reason::TimedOut)));
}

#[test]
fn a_mirror_that_cannot_be_read_leaves_its_repository_out_until_it_is_tried_again() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.local_here));
    let mirrors = Fake::with(&w.remote);
    mirrors.0.lock().unwrap().unreadable = Some(Reason::TimedOut);
    let mut peer = r.takes(A);
    let now = SystemTime::now();
    assert_eq!(r.lists(&mirrors, now), Some(AGAIN_AFTER));
    // Without the value to compare with, every push would be refused.
    assert_eq!(lines(&list(&mut peer)), sorted(&[&other]));
    assert_eq!(r.said(A, &line), Some(Err(Reason::TimedOut)));
    say(&mut peer, 1, r.arrived(&line));
    r.hears(&mut peer, A, &other, 1);
    assert_eq!((r.here(A, &line), r.here(A, &other)), (true, false));
    assert_eq!(r.said(A, &line), Some(Err(Reason::TimedOut)), "it is not in the list it was given");
    mirrors.0.lock().unwrap().unreadable = None;
    assert_eq!(r.lists(&mirrors, now + AGAIN_AFTER), None);
    let again = list(&mut peer);
    assert_eq!((again.number, lines(&again)), (2, sorted(&[&line, &other])));
}

#[test]
fn another_machines_reason_is_cleaned_here() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mut peer = r.takes(A);
    r.lists(&Fake::with(&w.remote), later());
    list(&mut peer);
    let mut gets = |sent: Reason, kept: Reason| {
        r.hears(&mut peer, A, &line, 1);
        say(&mut peer, 1, failed(&line, sent));
        r.until("the reason as it is kept", || matches!(r.said(A, &line), Some(Err(got)) if got == kept));
    };
    let refused = |detail: &str| Reason::Refused { detail: detail.into() };
    let other = |detail: &str| Reason::Other { detail: detail.into() };
    gets(refused("a\u{1b}[31m\nb"), refused("a[31m b"));
    gets(refused("the \u{202e}hook\u{2066} \u{61c}says\u{200b} no"), refused("the hook says no"));
    gets(other("cannot open /Users/someone/secret file"), other("cannot open …"));
    gets(other(&"é".repeat(500)), other(&"é".repeat(200)));
    // Its own version is one or none, and the one required is this service's to say.
    let old = |found: &str, required: &str| Reason::GitTooOld { found: found.into(), required: required.into() };
    gets(old("2.39.5", "/etc/passwd"), old("2.39.5", "2.45"));
    for found in ["call /bin/sh", "", "2.39\u{202e}", "9.".repeat(40).as_str()] {
        gets(old(found, "2.45"), other("its git is too old"));
    }
}

#[test]
fn a_change_of_the_lines_reaches_an_open_link_by_itself() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let first = w.line(&t, &w.remote);
    r.rt.spawn(r.server.clone().keep_lists(Arc::new(Fake::with(&w.remote))));
    let mut peer = r.takes(A);
    assert_eq!(lines(&list(&mut peer)), sorted(&[&first]));
    let second = w.line(&t, &w.remote);
    assert_eq!(lines(&list(&mut peer)), sorted(&[&first, &second]));
    say(&mut peer, 2, stale(&first));
    assert_eq!(list(&mut peer).number, 3);
}

#[test]
fn a_named_place_that_is_away_stops_no_start_and_is_not_made() {
    let dir = tempfile::tempdir().unwrap();
    let (data, away) = (dir.path().join("d"), dir.path().join("away").join("copies"));
    node::here(&data, &data, 0);
    let file = data.join(crate::settings::FILE);
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    settings["mirrors"] = json!(away);
    std::fs::write(&file, settings.to_string()).unwrap();
    let real = daemon::data_dir(&data).unwrap();
    drop(daemon::Node::data(&real, &data, daemon::serve_lock(&real).unwrap(), None).unwrap().start().unwrap());
    assert!(!away.parent().unwrap().exists() && !data.join("mirror").exists());
}

#[test]
fn the_services_own_place_is_used_only_while_it_is_private_and_no_link() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let dir = tempfile::tempdir().unwrap();
    let (own, open) = (dir.path().join("mirror"), dir.path().join("open"));
    std::fs::create_dir(&open).unwrap();
    symlink(&open, &own).unwrap();
    let mirrors = crate::code::Disk::own(own.clone());
    let mut peer = r.takes(A);
    let refused = |peer: &mut Peer| {
        assert!(list(peer).repositories.is_empty());
        assert_eq!(r.said(A, &line), Some(Err(Reason::NotOurs)));
        assert_eq!(mirrors.make(&w.remote, Format::Sha1), Err(Reason::NotOurs));
        assert_eq!(std::fs::read_dir(&open).unwrap().count(), 0);
    };
    let now = SystemTime::now();
    r.lists(&mirrors, now);
    refused(&mut peer);
    // Looked at again each time it is to be used. The list is the same, and is not sent again.
    std::fs::remove_file(&own).unwrap();
    std::fs::create_dir(&own).unwrap();
    std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o777)).unwrap();
    r.lists(&mirrors, now + AGAIN_AFTER);
    assert_eq!(mirrors.make(&w.remote, Format::Sha1), Err(Reason::NotOurs));
    assert_eq!(std::fs::read_dir(&own).unwrap().count(), 0);
    std::fs::remove_dir(&own).unwrap();
    r.lists(&mirrors, now + 2 * AGAIN_AFTER);
    let good = list(&mut peer);
    assert_eq!((good.number, lines(&good)), (2, sorted(&[&line])));
    assert_eq!(own.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(r.said(A, &line), None);
    // One the user names may be a link: it is theirs.
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
    let named = dir.path().join("named");
    symlink(&open, &named).unwrap();
    assert_eq!(crate::code::Disk::named(named).make(&w.remote, Format::Sha1), Ok(()));
}

#[test]
fn what_is_in_a_mirrors_place_and_is_not_one_is_never_made_over() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    // Put there after the list said that there was none.
    mirrors.0.lock().unwrap().unreadable = Some(Reason::NotOurs);
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    r.hears(&mut peer, A, &line, 1);
    r.lists(&mirrors, later());
    assert!(mirrors.made().is_empty());
    assert_eq!(r.said(A, &line), Some(Err(Reason::NotOurs)));
}

#[test]
fn a_mirror_is_made_on_the_disk_once_its_place_is_there() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("copies");
    let mirrors = crate::code::Disk::named(root.clone());
    let mut peer = r.takes(A);
    let pass = || { r.lists(&mirrors, later()); };
    pass();
    assert_eq!(list(&mut peer).repositories[0].format, None);
    let ask = |peer: &mut Peer| {
        say(peer, 1, no_mirror(&w.remote, Format::Sha256));
        r.hears(peer, A, &line, 1);
        pass();
    };
    ask(&mut peer);
    assert_eq!(r.said(A, &line), Some(Err(Reason::NoRoot)));
    assert!(!root.exists());
    std::fs::create_dir(&root).unwrap();
    ask(&mut peer);
    let again = list(&mut peer);
    let mirror = &again.repositories[0];
    assert_eq!((again.number, mirror.format, &mirror.lines[0].held), (2, Some(Format::Sha256), &Holds::Nothing));
    assert_eq!(workriver_scan::mirror::format_of(&mirror.mirror), Ok(Format::Sha256));
}

#[test]
fn an_answer_to_another_list_than_the_present_one_changes_nothing() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, last) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    // What an old `Stale` does is a test of its own.
    for (n, wrong) in [(1, [0, 2]), (2, [1, 3])] {
        r.lists(&mirrors, later());
        assert_eq!(list(&mut peer).number, n);
        for list in wrong {
            for result in [arrived(&line, None), failed(&line, Reason::TimedOut), stale(&line), no_mirror(&w.remote, Format::Sha1)] {
                if list == 1 && result == stale(&line) { continue }
                say(&mut peer, list, result);
            }
        }
        r.hears(&mut peer, A, &last, n);
        assert_eq!(r.said(A, &line), None);
        r.lists(&mirrors, later());
        assert!(mirrors.made().is_empty());
        // The next list is this change's.
        w.work().edit_line(&t.tl, &line, &LineEdit { base: Some(format!("base-{n}")), ..LineEdit::default() }).unwrap();
    }
}

/// X26 as it comes over the link: what the machine says is taken at its word for nothing but which
/// line to look at. The commit is the one the copy here holds, or nothing is told.
#[test]
fn a_merge_is_told_of_by_the_line_s_machine_and_by_the_commit_the_copy_holds() {
    if crate::alone::in_parent() { return }
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let [line, empty, unread, before, none, last] = [0; 6].map(|_| w.line(&t, &w.remote));
    let theirs = r.on_b();
    let (held, other) = (pair('a'), pair('c').pair.head);
    let c = held.pair.head.as_str();
    let mirrors = Fake::with(&w.remote);
    mirrors.holds(&w.remote, &line, &held);
    mirrors.holds(&w.remote, &theirs, &held);
    mirrors.holds(&w.remote, &empty, &Held { pair: Pair { base: Some(c.into()), ..held.pair.clone() }, ..held.clone() });
    mirrors.holds(&w.remote, &before, &Held { pair: Pair { of: Definition { branch: "feat/x".into(), base: "release".into() }, ..held.pair.clone() }, ..held.clone() });
    mirrors.0.lock().unwrap().mirrors.get_mut(w.remote.as_str()).unwrap().1.push((unread.to_string(), Holds::Unreadable { id: c.into() }));
    let (mut a, mut b) = (r.takes(A), r.takes(B));
    r.lists(&mirrors, later());
    assert_eq!((list(&mut a).number, list(&mut b).number), (1, 1));
    let told = || w.n.posted("found_merged").iter().map(|m| m.record.clone().unwrap()).collect::<Vec<_>>();
    let reads = || mirrors.0.lock().unwrap().reads;

    for (n, what) in [
        (0, merged(&line, c)), (2, merged(&line, c)), (1, merged(&line, &other)), (1, merged(&line, "")), (1, merged(&theirs, c)),
        (1, json!({"arrived": {"line": line, "ended": "an end", "merged": c}})), (1, arrived(&line, None)),
        (1, merged(&empty, c)), (1, merged(&unread, c)), (1, merged(&before, c)), (1, merged(&none, c)),
    ] {
        say(&mut a, n, what.clone());
        r.hears(&mut a, A, &last, 1);
        r.lists(&mirrors, later());
        assert_eq!(told(), Vec::<String>::new(), "by list {n}: {what}");
    }
    // What a stale answer put in doubt waits for the next list.
    say(&mut a, 1, stale(&line));
    say(&mut a, 1, merged(&line, c));
    r.hears(&mut a, A, &last, 1);
    r.lists(&mirrors, later());
    assert_eq!((list(&mut a).number, told()), (2, vec![]));

    let before = reads();
    for l in [&line, &empty] { say(&mut a, 2, merged(l, c)); }
    r.hears(&mut a, A, &last, 2);
    r.lists(&mirrors, later());
    assert_eq!((told(), reads()), (vec![line.to_string()], before + 1), "the copy is read once for all its lines");
    say(&mut b, 1, merged(&theirs, c));
    r.hears(&mut b, B, &theirs, 1);
    r.lists(&mirrors, later());
    assert_eq!(told(), [line.to_string(), theirs.to_string()]);
    // Said again, on this link and on the next, it is no news.
    say(&mut a, 2, merged(&line, c));
    r.hears(&mut a, A, &last, 2);
    r.lists(&mirrors, later());
    a.close(None).unwrap();
    r.until("the link ends", || r.server.bound(&mid(A)).is_none());
    let mut again = r.takes(A);
    r.lists(&mirrors, later());
    assert_eq!(list(&mut again).number, 1);
    say(&mut again, 1, merged(&line, c));
    r.hears(&mut again, A, &last, 1);
    r.lists(&mirrors, later());
    assert_eq!(told().len(), 2);

    // Nor after the data service started again.
    let Rig { data, server, rt, _open, entry, w, .. } = r;
    drop((server, rt, entry, _open));
    let open = daemon::Node::data(&data, data.path(), daemon::serve_lock(&data).unwrap(), None).unwrap();
    assert_eq!(open.parts().merges.found_merged(&mid(A), &line, ("feat/x", "main"), c).unwrap(), None);
    assert_eq!(w.n.posted("found_merged").len(), 2);
}

/// What changes between a report and the pass that looks at it: the row as it is then decides, and
/// the same report counts when it comes again.
#[test]
fn a_merge_whose_line_changed_before_it_is_looked_at_is_not_told_of() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let mirrors = Fake::with(&w.remote);
    let c = pair('a').pair.head;
    let base = |l: &LineId, b: &str| w.work().edit_line(&t.tl, l, &LineEdit { base: Some(b.into()), ..LineEdit::default() }).unwrap();
    let needs = |yes| w.merges_need(yes);
    type Step<'a> = &'a dyn Fn(&LineId);
    let cases: [(&str, Step, Step); 3] = [
        ("closed", &|l| r.close(&t, l), &|l| w.work().reopen_line(&t.tl, l).unwrap()),
        ("another base", &|l| base(l, "release"), &|l| base(l, "main")),
        ("switched off", &|_| needs(projects::MergeYes::None), &|_| needs(projects::MergeYes::User)),
    ];
    let mut told = 0;
    // The same start of the machine service: a new link of it replaces the one before.
    let opening = r.taking(A);
    for (name, before, after) in cases {
        let line = w.line(&t, &w.remote);
        mirrors.holds(&w.remote, &line, &pair('a'));
        let mut peer = r.opened(&opening);
        r.lists(&mirrors, later());
        let n = list(&mut peer).number;
        say(&mut peer, n, merged(&line, &c));
        r.until("it is heard", || r.said(A, &line) == Some(Ok(())));
        before(&line);
        r.lists(&mirrors, later());
        assert_eq!(w.n.posted("found_merged").len(), told, "{name}");
        after(&line);
        // A link that was replaced takes what it said with it.
        let mut peer = r.opened(&opening);
        r.lists(&mirrors, later());
        let n = list(&mut peer).number;
        say(&mut peer, n, merged(&line, &c));
        r.until("it is heard", || r.said(A, &line) == Some(Ok(())));
        let mut peer = r.opened(&opening);
        r.lists(&mirrors, later());
        assert_eq!(w.n.posted("found_merged").len(), told, "{name}, of a link that is gone");
        let n = list(&mut peer).number;
        say(&mut peer, n, merged(&line, &c));
        r.until("it is heard", || r.said(A, &line) == Some(Ok(())));
        r.lists(&mirrors, later());
        told += 1;
        assert_eq!(w.n.posted("found_merged").len(), told, "no more: {name}");
    }
}

/// The machine says it, as a rule, once for each list. What could not be looked at waits for a pass that can;
/// what was looked at is done until the machine says it again, also where nobody was told.
#[test]
fn a_merge_that_could_not_be_looked_at_is_told_of_once_when_it_can_be() {
    type Step<'a> = &'a dyn Fn(&Rig, &Fake);
    let unreadable = |f: &Fake, why| f.0.lock().unwrap().unreadable = why;
    let sql = |r: &Rig, sql| r.w.n.raw().execute_batch(sql).unwrap();
    let cases: [(&str, Duration, Step, Step); 2] = [
        ("the copy", AGAIN_AFTER, &|_, f| unreadable(f, Some(Reason::Locked)), &|_, f| unreadable(f, None)),
        ("the record", Duration::from_secs(5), &|r, _| sql(r, "CREATE TRIGGER no_word BEFORE INSERT ON message BEGIN SELECT RAISE(ABORT, 'no message, by this test'); END;"),
            &|r, _| sql(r, "DROP TRIGGER no_word")),
    ];
    for (name, wait, fails, works) in cases {
        let r = Rig::new();
        let (t, w) = (r.w.team("t"), &r.w);
        let line = w.line(&t, &w.remote);
        let mirrors = Fake::with(&w.remote);
        mirrors.holds(&w.remote, &line, &pair('a'));
        let mut peer = r.takes(A);
        let mut says = |n| {
            say(&mut peer, n, merged(&line, &pair('a').pair.head));
            r.hears(&mut peer, A, &line, n);
        };
        let told = || w.n.posted("found_merged").len();
        let reads = || mirrors.0.lock().unwrap().reads;
        r.lists(&mirrors, later());
        says(1);
        fails(&r, &mirrors);
        for _ in 0..2 { assert_eq!((r.lists(&mirrors, later()), told()), (Some(wait), 0), "{name}") }
        works(&r, &mirrors);
        assert_eq!((r.lists(&mirrors, later()), told()), (None, 1), "{name}");
        let before = reads();
        assert_eq!((r.lists(&mirrors, later()), told(), reads()), (None, 1, before), "{name}");
    }
}

/// A stale answer takes back what the machine said of the line before, a merge too: also one that waits because
/// a look at it failed.
#[test]
fn a_merge_of_a_line_that_is_in_doubt_waits_for_the_next_list() {
    for failed in [true, false] {
        let r = Rig::new();
        let (t, w) = (r.w.team("t"), &r.w);
        let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
        let mirrors = Fake::with(&w.remote);
        mirrors.holds(&w.remote, &line, &pair('a'));
        let mut peer = r.takes(A);
        let mut says = |n, what| {
            say(&mut peer, n, what);
            r.hears(&mut peer, A, &other, n);
        };
        let in_base = || merged(&line, &pair('a').pair.head);
        let told = || w.n.posted("found_merged").len();
        r.lists(&mirrors, later());
        says(1, in_base());
        if failed {
            mirrors.0.lock().unwrap().unreadable = Some(Reason::Locked);
            r.lists(&mirrors, later());
            mirrors.0.lock().unwrap().unreadable = None;
        }
        says(1, stale(&line));
        // This pass makes the next list.
        r.lists(&mirrors, later());
        assert_eq!(told(), 0, "a look failed before: {failed}");
        says(2, in_base());
        for _ in 0..2 { r.lists(&mirrors, later()); }
        assert_eq!(told(), 1, "a look failed before: {failed}");
    }
}

#[test]
fn a_merge_that_was_looked_at_with_the_switch_off_is_told_of_by_the_next_list() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::with(&w.remote);
    mirrors.holds(&w.remote, &line, &pair('a'));
    let mut peer = r.takes(A);
    let mut says = |n| {
        say(&mut peer, n, merged(&line, &pair('a').pair.head));
        r.hears(&mut peer, A, &line, n);
    };
    let told = || w.n.posted("found_merged").len();
    w.merges_need(projects::MergeYes::None);
    r.lists(&mirrors, later());
    says(1);
    assert_eq!((r.lists(&mirrors, later()), told()), (None, 0));
    w.merges_need(projects::MergeYes::User);
    assert_eq!((r.lists(&mirrors, later()), told()), (None, 0));
    // Another list, for another line: the machine looks at all of its lines again.
    w.line(&t, &w.remote);
    r.lists(&mirrors, later());
    says(2);
    r.lists(&mirrors, later());
    assert_eq!(told(), 1);
}

type Meanwhile<'a> = Mutex<Option<Box<dyn FnOnce() + Send + 'a>>>;

/// Mirrors with something that happens once while they are looked at: `then` before the format is
/// read, `read` after the pairs were and before they are used.
#[derive(Default)]
struct Paused<'a> {
    fake: Fake,
    then: Meanwhile<'a>,
    read: Meanwhile<'a>,
}

impl Mirrors for Paused<'_> {
    fn path(&self, repository: &RepositoryId) -> std::path::PathBuf { self.fake.path(repository) }
    fn format(&self, repository: &RepositoryId) -> Result<Format, Reason> {
        let then = self.then.lock().unwrap().take();
        if let Some(then) = then { then() }
        self.fake.format(repository)
    }
    fn make(&self, repository: &RepositoryId, format: Format) -> Result<(), Reason> { self.fake.make(repository, format) }
    fn pairs(&self, repository: &RepositoryId) -> Result<Vec<(String, Holds)>, Reason> {
        let pairs = self.fake.pairs(repository);
        let read = self.read.lock().unwrap().take();
        if let Some(read) = read { read() }
        pairs
    }
}

#[test]
fn a_request_whose_link_or_machine_went_while_the_mirror_was_looked_for_makes_none() {
    for removed in [false, true] {
        let r = Rig::new();
        let theirs = r.on_b();
        let (again, server, data, user) = (Mutex::new(None), r.server.clone(), r.w.n.b, &r.w.user);
        let (opening, socket) = (r.taking(B), r.w.n.data.join("api.sock"));
        let mut mirrors = Paused::default();
        let mut b = r.opened(&opening);
        r.lists(&mirrors.fake, later());
        list(&mut b);
        say(&mut b, 1, no_mirror(&r.w.remote, Format::Sha1));
        r.hears(&mut b, B, &theirs, 1);
        mirrors.then = Mutex::new(Some(Box::new(|| if removed {
            // Recorded, and its link not ended yet.
            crate::agents::remove_machine(data, user, &mid(A), &mid(B)).unwrap();
            assert!(server.bound(&mid(B)).is_some());
        } else {
            *again.lock().unwrap() = Some(open_at(&socket, &opening));
        })));
        r.server.lists(&mirrors, later());
        assert!(mirrors.fake.made().is_empty(), "removed: {removed}");
        assert!(mirrors.then.lock().unwrap().is_none(), "the mirror was looked for");
    }
}

#[test]
fn a_request_for_a_line_that_was_done_meanwhile_makes_none() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.local_here));
    r.close(&t, &line);
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
    say(&mut peer, 1, r.arrived(&line));
    r.hears(&mut peer, A, &other, 1);
    r.lists(&mirrors, later());
    assert!(mirrors.made().is_empty());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&other]));
    // There never was a mirror (the line's branch was not made): none is looked for as lost.
    assert_eq!(r.lists(&mirrors, later() + AGAIN_AFTER), None);
}

/// An arrival names no commit, so each is news; a failure is when it is another.
#[test]
fn the_page_is_told_of_each_arrival_and_of_each_new_failure() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
    let (tx, notices) = std::sync::mpsc::channel();
    r._open.handle().on_notice(Box::new(move |kind| { let _ = tx.send(kind); }));
    let mut peer = r.takes(A);
    r.lists(&Fake::with(&w.remote), later());
    list(&mut peer);
    let mut tells = |words: &[Value], times: usize| {
        for word in words { say(&mut peer, 1, word.clone()) }
        // One more: a new failure, of the other line.
        r.hears(&mut peer, A, &other, 1);
        for _ in 0..times + 1 {
            while notices.recv_timeout(crate::link::SILENCE).expect("a notice") != "code" {}
        }
        assert!(!notices.try_iter().any(|kind| kind == "code"), "{words:?}");
    };
    tells(&[r.arrived(&line)], 1);
    tells(&[r.arrived(&line), r.arrived(&line)], 2);
    tells(&[failed(&line, Reason::NoBase), failed(&line, Reason::NoBase)], 1);
    tells(&[failed(&line, Reason::Locked)], 1);
    tells(&[stale(&line)], 0);
    // What came too many could still have been on its way.
    tells(&[], 0);
}

#[test]
fn the_page_is_told_of_a_mirror_that_cannot_be_made() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let (tx, notices) = std::sync::mpsc::channel();
    r._open.handle().on_notice(Box::new(move |kind| { let _ = tx.send(kind); }));
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    r.server.woken();
    assert!(!notices.try_iter().any(|kind| kind == "code"));
    // It asks at each look, and is told no each time: only another reason is news.
    for (away, unreadable, reason, news) in [(true, None, Reason::NoRoot, 1), (true, None, Reason::NoRoot, 0), (false, Some(Reason::NotOurs), Reason::NotOurs, 1)] {
        say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
        r.until("the mirror is asked for", || r.server.woken());
        {
            let mut disk = mirrors.0.lock().unwrap();
            (disk.away, disk.unreadable) = (away, unreadable);
        }
        r.lists(&mirrors, later());
        assert_eq!((r.said(A, &line), notices.try_iter().filter(|kind| *kind == "code").count()), (Some(Err(reason)), news));
    }
}

/// A repository whose copy cannot be read is in no list, so its machine says nothing of it: the
/// list itself is what tells, also an empty one, and each time it is tried again.
#[test]
fn the_page_is_told_of_a_mirror_that_cannot_be_read_for_a_list() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, second) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
    let (tx, notices) = std::sync::mpsc::channel();
    r._open.handle().on_notice(Box::new(move |kind| { let _ = tx.send(kind); }));
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    let mut now = later();
    for (reason, news) in [(Reason::TimedOut, 1), (Reason::TimedOut, 0), (Reason::BadConfig, 1)] {
        mirrors.0.lock().unwrap().unreadable = Some(reason.clone());
        assert_eq!(r.lists(&mirrors, now), Some(AGAIN_AFTER));
        let said = [&line, &second].map(|line| r.said(A, line));
        assert_eq!((said, notices.try_iter().filter(|kind| *kind == "code").count()), ([Some(Err(reason.clone())), Some(Err(reason))], news));
        now += AGAIN_AFTER;
    }
    assert!(list(&mut peer).repositories.is_empty());
}

/// A read finds a mirror missing. One that the list said was there is lost, and the list is
/// given again, once however often it is read; one that never was is no loss, or a page that
/// reads at each notice would have the machine answer for ever.
#[test]
fn a_mirror_a_read_finds_lost_has_the_list_sent_again_once() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    assert!(list(&mut peer).repositories[0].format.is_some());
    r.server.mirror_lost(&w.local_here);
    r.lists(&mirrors, later());
    mirrors.0.lock().unwrap().mirrors.clear();
    r.server.woken();
    for _ in 0..3 { r.server.mirror_lost(&w.remote) }
    assert!(r.server.woken());
    r.lists(&mirrors, later());
    let again = list(&mut peer);
    assert_eq!((again.number, lines(&again), again.repositories[0].format), (2, sorted(&[&line]), None));
    r.server.mirror_lost(&w.remote);
    assert!(!r.server.woken());
    r.lists(&mirrors, later());
    w.line(&t, &w.remote);
    r.lists(&mirrors, later());
    assert_eq!(list(&mut peer).number, 3, "none was sent between");
}

/// The lines that ended and are done are in no list: they are copied again too.
#[test]
fn a_mirror_a_read_finds_lost_is_so_for_the_lines_that_ended() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    r.close(&t, &line);
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    let now = later();
    r.lists(&mirrors, now);
    list(&mut peer);
    say(&mut peer, 1, r.arrived(&line));
    r.until("it is done", || r.said(A, &line) == Some(Ok(())));
    r.lists(&mirrors, now + PACE);
    assert!(list(&mut peer).repositories.is_empty());
    mirrors.0.lock().unwrap().mirrors.clear();
    r.server.mirror_lost(&w.remote);
    r.lists(&mirrors, now + 2 * PACE);
    assert_eq!(lines(&list(&mut peer)), sorted(&[&line]));
}

#[test]
fn a_mirror_lost_right_after_the_last_look_has_the_list_sent_again() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.local_here));
    r.close(&t, &line);
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    say(&mut peer, 1, r.arrived(&line));
    r.hears(&mut peer, A, &other, 1);
    mirrors.0.lock().unwrap().mirrors.clear();
    r.lists(&mirrors, later());
    // The same lines as before, and the machine is to answer for them again.
    let again = list(&mut peer);
    assert_eq!((again.number, lines(&again)), (2, sorted(&[&line, &other])));
    assert!(again.repositories.iter().all(|r| r.format.is_none()));
}

#[test]
fn a_lost_mirror_is_noticed_for_the_lines_that_ended_within_their_day_with_no_open_line() {
    for reconnects in [false, true] {
        let r = Rig::new();
        let (t, w) = (r.w.team("t"), &r.w);
        let (hour, day) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
        for l in [&hour, &day] { r.close(&t, l) }
        let mirrors = Fake::with(&w.remote);
        let mut peer = r.takes(A);
        let now = later();
        r.lists(&mirrors, now);
        list(&mut peer);
        say(&mut peer, 1, r.arrived(&hour));
        r.until("the first is heard", || r.said(A, &hour) == Some(Ok(())));
        say(&mut peer, 1, r.arrived(&day));
        r.until("both are heard", || r.said(A, &day) == Some(Ok(())));
        // While the mirror is there, it is looked at now and then and nothing is sent.
        assert_eq!(r.lists(&mirrors, now + PACE), Some(AGAIN_AFTER));
        assert!(list(&mut peer).repositories.is_empty());
        // Its place away is no loss.
        mirrors.0.lock().unwrap().away = true;
        r.lists(&mirrors, now + PACE + AGAIN_AFTER);
        r.ended(&day, 25 * HOUR);
        mirrors.0.lock().unwrap().away = false;
        mirrors.0.lock().unwrap().mirrors.clear();
        let mut n = 3;
        if reconnects {
            peer.close(None).unwrap();
            r.until("the link ends", || r.server.bound(&mid(A)).is_none());
            peer = r.takes(A);
            n = 1;
        }
        let then = if reconnects { now + 2 * PACE + AGAIN_AFTER } else { now + PACE + 2 * AGAIN_AFTER };
        r.lists(&mirrors, then);
        let lost = list(&mut peer);
        assert_eq!((lost.number, lines(&lost), lost.repositories[0].format), (n, sorted(&[&hour]), None));
        say(&mut peer, n, no_mirror(&w.remote, Format::Sha1));
        r.hears(&mut peer, A, &hour, n);
        r.lists(&mirrors, then + PACE);
        let made = list(&mut peer);
        assert_eq!((lines(&made), made.repositories[0].format), (sorted(&[&hour]), Some(Format::Sha1)));
    }
}

#[test]
fn a_repository_whose_lines_do_not_fit_is_left_out_and_the_link_goes_on() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (large, small) = (w.line(&t, &w.remote), w.line(&t, &w.local_here));
    r.sql("UPDATE line SET base = ?2 WHERE id = ?1", &[large.as_str(), &"b".repeat(crate::code::LIST_MOST)]);
    let mut peer = r.takes(A);
    r.lists(&Fake::default(), later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&small]));
    assert!(matches!(r.said(A, &large), Some(Err(Reason::Other { .. }))));
    peer.send(Message::Ping("here".into())).unwrap();
    assert_eq!(uninterrupted(&mut peer).unwrap(), Message::Pong("here".into()));
    r.orders(A);
    order(&mut peer);
}

#[test]
fn one_list_at_most_waits_to_be_read_and_the_next_is_the_newest() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    // More than the socket takes while nobody reads.
    let base = |c: &str| c.repeat(crate::code::LIST_MOST / 2);
    let set = |c: &str| r.sql("UPDATE line SET base = ?2 WHERE id = ?1", &[line.as_str(), &base(c)]);
    set("a");
    let mirrors = Fake::default();
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    for c in ["b", "c", "d"] {
        set(c);
        assert_eq!(r.server.lists(&mirrors, later()), Some(PACE), "put off while one waits");
    }
    r.orders(A);
    let got = |list: &List| (list.number, list.repositories[0].lines[0].of.base.clone());
    assert_eq!(got(&list(&mut peer)), (1, base("a")));
    order(&mut peer);
    r.lists(&mirrors, later());
    assert_eq!(got(&list(&mut peer)), (2, base("d")));
}

#[test]
fn an_ended_line_is_not_looked_for_after_its_repository_was_removed_or_moved() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = |repository: &RepositoryId, branch: &str| w.work().add_line(&t.tl, &t.intent, &new_line(repository, branch)).unwrap();
    let (removed, moved) = (line(&w.remote, "feat/a"), line(&w.local_here, "feat/b"));
    let mirrors = Fake::with(&w.local_here);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    for l in [&removed, &moved] { r.close(&t, l) }
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&removed, &moved]));
    let open = |v: &crate::store::View<'_>, id: &RepositoryId| crate::work::open_line_in(w.n.b, v, id);
    // The same source again is no change of it.
    r.moves_to(&w.local_here, "/srv/tools");
    assert_eq!(r.lists(&mirrors, later()).map(|wait| wait > HOUR), Some(true));
    projects::remove_repository(w.n.b, &w.user, &w.remote, open).unwrap();
    // The clock was set back since the line ended.
    r.ends_at(&moved, SystemTime::now() + HOUR);
    r.moves_to(&w.local_here, "/srv/other");
    r.lists(&mirrors, later());
    assert!(list(&mut peer).repositories.is_empty());
    // A line opened since is of the new place, also once it ends, whatever the clock says.
    let new = line(&w.local_here, "feat/b");
    r.close(&t, &new);
    r.ended(&new, HOUR);
    r.lists(&mirrors, later());
    let again = list(&mut peer);
    assert_eq!((lines(&again), again.repositories[0].path.as_deref()), (sorted(&[&new]), Some("/srv/other")));
    // So is an old one that is opened again.
    w.work().reopen_line(&t.tl, &moved).unwrap();
    r.close(&t, &moved);
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&new, &moved]));
}

#[test]
fn answers_that_change_no_list_ask_for_no_pass_and_the_others_for_one_in_a_while() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    let now = later();
    r.lists(&mirrors, now);
    list(&mut peer);
    r.server.woken();
    say(&mut peer, 1, r.arrived(&line));
    r.hears(&mut peer, A, &line, 1);
    assert!(!r.server.woken());
    let reads = || mirrors.0.lock().unwrap().reads;
    for n in 0..50 {
        say(&mut peer, 1, stale(&line));
        say(&mut peer, 1, no_mirror(&w.remote, Format::Sha1));
        r.hears(&mut peer, A, &line, 1);
        // Once until the pass is made, however often it is said.
        assert_eq!(r.server.woken(), n == 0);
        assert_eq!((r.lists(&mirrors, now + PACE / 2), reads()), (Some(PACE / 2), 1));
    }
    assert_eq!((r.lists(&mirrors, now + PACE), reads()), (None, 2));
    assert_eq!(list(&mut peer).number, 2);
    // A clock set back puts nothing off for longer than that.
    say(&mut peer, 2, stale(&line));
    r.hears(&mut peer, A, &line, 2);
    r.lists(&mirrors, now - HOUR);
    assert_eq!(list(&mut peer).number, 3);
}

#[test]
fn a_burst_on_one_link_leaves_another_its_orders() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let held: Vec<_> = (0..100).map(|_| w.line(&t, &w.remote)).collect();
    r.on_b();
    r.rt.spawn(r.server.clone().keep_lists(Arc::new(Fake::with(&w.remote))));
    let (mut a, mut b) = (r.takes(A), r.takes(B));
    let n = list(&mut a).number;
    list(&mut b);
    std::thread::scope(|s| {
        s.spawn(|| for l in held.iter().cycle().take(2000) { say(&mut a, n, arrived(l, None)); });
        for _ in 0..20 {
            r.orders(B);
            order(&mut b);
        }
    });
    r.until("every line is heard", || held.iter().all(|l| r.said(A, l) == Some(Ok(()))));
}

/// A list whose machine has one ended line, whose mirror holds A, and an open one.
struct Aba { r: Rig, t: Team, line: LineId, other: LineId, peer: Mutex<Peer> }

impl Aba {
    fn new(fake: &Fake) -> Self {
        let r = Rig::new();
        let t = r.w.team("t");
        let (line, other) = (r.w.line(&t, &r.w.remote), r.w.line(&t, &r.w.remote));
        r.close(&t, &line);
        fake.0.lock().unwrap().mirrors.insert(r.w.remote.to_string(), (Format::Sha1, vec![]));
        fake.holds(&r.w.remote, &line, &pair('a'));
        let mut peer = r.takes(A);
        r.lists(fake, later());
        assert_eq!(held(&list(&mut peer), &line), pair('a'));
        Aba { r, t, line, other, peer: Mutex::new(peer) }
    }

    /// The ended line is opened again and closed.
    fn ends_again(&self) {
        self.r.w.work().reopen_line(&self.t.tl, &self.line).unwrap();
        self.r.close(&self.t, &self.line);
    }

    /// Something that has the next list made.
    fn changes(&self) {
        self.r.w.work().edit_line(&self.t.tl, &self.other, &LineEdit { base: Some(new_id()), ..LineEdit::default() }).unwrap();
    }
}

fn held(list: &List, line: &LineId) -> Held {
    let line = list.repositories.iter().flat_map(|r| &r.lines).find(|l| l.line == line.as_str()).expect("the line is listed");
    let Holds::Pair(held) = &line.held else { panic!("{line:?}") };
    held.clone()
}

#[test]
fn a_stale_answer_during_a_lists_making_is_kept_and_the_line_is_not_done_before_the_next() {
    let fake = Fake::default();
    let s = Aba::new(&fake);
    let mut mirrors = Paused { fake, ..Paused::default() };
    s.changes();
    let r = &s.r;
    // The list being made has read A. A push of unknown end lands B, and the branch is at A again.
    mirrors.read = Mutex::new(Some(Box::new(|| {
        let mut peer = s.peer.lock().unwrap();
        say(&mut peer, 1, stale(&s.line));
        r.hears(&mut peer, A, &s.other, 1);
    })));
    assert_eq!(r.lists(&mirrors, later()), Some(PACE), "what was read is thrown away");
    mirrors.fake.holds(&r.w.remote, &s.line, &pair('c'));
    let mut peer = s.peer.lock().unwrap();
    // The machine sees A in the list it has and A in the branch.
    say(&mut peer, 1, r.arrived(&s.line));
    r.hears(&mut peer, A, &s.other, 1);
    r.lists(&mirrors, later());
    let next = list(&mut peer);
    assert_eq!((next.number, held(&next, &s.line)), (2, pair('c')));
    say(&mut peer, 2, r.arrived(&s.line));
    r.hears(&mut peer, A, &s.other, 2);
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&s.other]));
}

/// What a machine found by one list says nothing of a line that the next defines anew, though the
/// commit is the same: here main has it, and the line is to go into release now.
#[test]
fn a_merge_found_by_the_list_before_is_not_looked_at_by_the_next() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.remote);
    let (c, peer) = (pair('a').pair.head, Mutex::new(r.takes(A)));
    let mut mirrors = Paused { fake: Fake::with(&w.remote), ..Paused::default() };
    mirrors.fake.holds(&w.remote, &line, &pair('a'));
    r.lists(&mirrors, later());
    list(&mut peer.lock().unwrap());
    w.work().edit_line(&t.tl, &line, &LineEdit { base: Some("release".into()), ..LineEdit::default() }).unwrap();
    // The list with the new base is being made when the machine answers the one it has.
    mirrors.read = Mutex::new(Some(Box::new(|| {
        say(&mut peer.lock().unwrap(), 1, merged(&line, &c));
        r.until("it is heard", || r.said(A, &line) == Some(Ok(())));
    })));
    r.lists(&mirrors, later());
    assert!(mirrors.read.lock().unwrap().is_none(), "the list was being made");
    let peer = &mut peer.lock().unwrap();
    assert_eq!(list(peer).number, 2);
    // By the new list the same commit is pushed, and it is not in release.
    let mut now = pair('a');
    now.pair.of.base = "release".into();
    mirrors.fake.holds(&w.remote, &line, &now);
    say(peer, 2, r.arrived(&line));
    r.hears(peer, A, &line, 2);
    r.lists(&mirrors, later());
    assert_eq!(w.n.posted("found_merged").len(), 0, "it is not in release");
    say(peer, 2, merged(&line, &c));
    r.hears(peer, A, &line, 2);
    r.lists(&mirrors, later());
    assert_eq!(w.n.posted("found_merged").len(), 1, "it is in release now");
}

#[test]
fn a_stale_answer_to_the_list_before_has_another_made_and_the_line_is_not_done_before_it() {
    let mirrors = Fake::default();
    let s = Aba::new(&mirrors);
    let r = &s.r;
    s.changes();
    r.lists(&mirrors, later());
    // It is on its way with A when the push lands B; the machine still has the first.
    mirrors.holds(&r.w.remote, &s.line, &pair('c'));
    let mut peer = s.peer.lock().unwrap();
    say(&mut peer, 1, stale(&s.line));
    assert_eq!(held(&list(&mut peer), &s.line), pair('a'));
    say(&mut peer, 2, r.arrived(&s.line));
    r.hears(&mut peer, A, &s.other, 2);
    r.lists(&mirrors, later());
    let next = list(&mut peer);
    assert_eq!((next.number, held(&next, &s.line)), (3, pair('c')));
}

#[test]
fn a_stale_answer_after_a_line_was_done_has_it_copied_again() {
    let mirrors = Fake::default();
    let s = Aba::new(&mirrors);
    let (r, mut peer) = (&s.r, s.peer.lock().unwrap());
    say(&mut peer, 1, r.arrived(&s.line));
    say(&mut peer, 1, stale(&s.line));
    r.hears(&mut peer, A, &s.other, 1);
    // What it said before is in doubt: it is not shown as copied until it is compared again.
    assert_eq!(r.said(A, &s.line), None);
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut peer)), sorted(&[&s.line, &s.other]));
    assert_eq!(r.said(A, &s.line), None);
}

#[test]
fn a_stale_answer_after_the_done_lines_were_taken_out_makes_that_list_obsolete() {
    let fake = Fake::default();
    let s = Aba::new(&fake);
    let r = &s.r;
    let mut mirrors = Paused { fake, ..Paused::default() };
    {
        let mut peer = s.peer.lock().unwrap();
        say(&mut peer, 1, r.arrived(&s.line));
        // This one asks for the pass, so the next asks for none.
        say(&mut peer, 1, stale(&s.other));
        r.hears(&mut peer, A, &s.other, 1);
    }
    // The mirror of the line that is done is looked for: the line is out of the list by then.
    mirrors.then = Mutex::new(Some(Box::new(|| {
        let mut peer = s.peer.lock().unwrap();
        say(&mut peer, 1, stale(&s.line));
        r.hears(&mut peer, A, &s.other, 1);
    })));
    assert_eq!(r.lists(&mirrors, later()), Some(PACE));
    r.lists(&mirrors, later());
    let next = list(&mut s.peer.lock().unwrap());
    assert_eq!((next.number, lines(&next)), (2, sorted(&[&s.line, &s.other])));
}

#[test]
fn a_line_that_ends_again_at_the_same_time_is_another_end() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let line = w.line(&t, &w.local_here);
    let at = SystemTime::now() - HOUR;
    r.close(&t, &line);
    r.ends_at(&line, at);
    let mirrors = Fake::with(&w.local_here);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    say(&mut peer, 1, r.arrived(&line));
    r.until("it is heard", || r.said(A, &line) == Some(Ok(())));
    r.lists(&mirrors, later());
    assert!(list(&mut peer).repositories.is_empty());
    r.moves_to(&w.local_here, "/srv/other");
    w.work().reopen_line(&t.tl, &line).unwrap();
    r.close(&t, &line);
    // The clock was set back meanwhile.
    r.ends_at(&line, at);
    r.lists(&mirrors, later());
    let again = list(&mut peer);
    assert_eq!((lines(&again), again.repositories[0].path.as_deref()), (sorted(&[&line]), Some("/srv/other")));
}

/// The ends of the lines of `list`, by the line.
fn ends(list: &List) -> HashMap<&str, Option<&str>> {
    list.repositories.iter().flat_map(|r| &r.lines).map(|l| (l.line.as_str(), l.ended.as_deref())).collect()
}

#[test]
fn a_list_names_each_end_and_the_same_one_alike() {
    let mirrors = Fake::default();
    let s = Aba::new(&mirrors);
    let (r, mut peer) = (&s.r, s.peer.lock().unwrap());
    let first = r.end(&s.line).unwrap();
    s.changes();
    r.lists(&mirrors, later());
    assert_eq!(ends(&list(&mut peer)), HashMap::from([(s.line.as_str(), Some(first.as_str())), (s.other.as_str(), None)]));
    s.ends_again();
    let second = r.end(&s.line).unwrap();
    assert_ne!(first, second);
    r.w.work().drop_line(&s.t.tl, &s.other, "not needed").unwrap();
    r.lists(&mirrors, later());
    assert_eq!(ends(&list(&mut peer)), HashMap::from([(s.line.as_str(), Some(second.as_str())), (s.other.as_str(), Some("dropped"))]));
}

/// The machine has the list with the first end, and none between it and the second.
#[test]
fn a_second_end_is_not_answered_by_what_arrived_of_the_first_also_on_another_link() {
    for (relinked, late) in [(false, false), (false, true), (true, false)] {
        let mirrors = Fake::default();
        let s = Aba::new(&mirrors);
        let (r, mut peer) = (&s.r, s.peer.lock().unwrap());
        let first = r.end(&s.line);
        let mut n = 1;
        let was = arrived(&s.line, first.as_deref());
        // `late`: the second end is recorded already, and the machine does not know.
        if late { s.ends_again() }
        say(&mut peer, 1, was.clone());
        r.until("the first arrived", || r.said(A, &s.line) == Some(Ok(())));
        if !late { s.ends_again() }
        if relinked {
            peer.close(None).unwrap();
            r.until("the link ends", || r.server.bound(&mid(A)).is_none());
            *peer = r.takes(A);
            n = 0;
        }
        let mut next = |peer: &mut Peer| {
            n += 1;
            s.changes();
            r.lists(&mirrors, later());
            let list = list(peer);
            assert_eq!(list.number, n);
            lines(&list)
        };
        let both = sorted(&[&s.line, &s.other]);
        assert_eq!(next(&mut peer), both);
        assert_eq!(r.said(A, &s.line), None, "what is said of the first end is not shown of the second");
        let now = if relinked { 1 } else { 2 };
        for ended in [first.as_deref(), None] { say(&mut peer, now, arrived(&s.line, ended)) }
        r.hears(&mut peer, A, &s.other, now);
        assert_eq!(r.said(A, &s.line), None);
        assert_eq!(next(&mut peer), both);
        say(&mut peer, now + 1, r.arrived(&s.line));
        r.hears(&mut peer, A, &s.other, now + 1);
        assert_eq!(r.said(A, &s.line), Some(Ok(())));
        assert_eq!(next(&mut peer), sorted(&[&s.other]));
    }
}

#[test]
fn a_stale_answer_to_an_earlier_list_has_the_list_made_again_and_undoes_nothing() {
    let mirrors = Fake::default();
    let s = Aba::new(&mirrors);
    let (r, mut peer) = (&s.r, s.peer.lock().unwrap());
    s.changes();
    r.lists(&mirrors, later());
    assert_eq!(list(&mut peer).number, 2);
    say(&mut peer, 2, r.arrived(&s.line));
    say(&mut peer, 1, stale(&s.line));
    say(&mut peer, 1, stale(&s.other));
    r.hears(&mut peer, A, &s.other, 2);
    assert_eq!(r.said(A, &s.line), Some(Ok(())));
    r.lists(&mirrors, later());
    let next = list(&mut peer);
    assert_eq!((next.number, lines(&next)), (3, sorted(&[&s.other])));
}

#[test]
fn a_list_that_could_not_be_queued_was_not_given() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (first, open) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
    r.close(&t, &first);
    let mirrors = Fake::with(&w.remote);
    let mut peer = r.takes(A);
    r.lists(&mirrors, later());
    list(&mut peer);
    let second = w.line(&t, &w.remote);
    r.close(&t, &second);
    let full = r.server.crowded(&mid(A));
    assert_eq!(r.lists(&mirrors, later()), Some(PACE));
    // The list it has is still the first, and nothing was said of the other.
    say(&mut peer, 2, r.arrived(&second));
    say(&mut peer, 1, r.arrived(&second));
    say(&mut peer, 1, r.arrived(&first));
    r.hears(&mut peer, A, &open, 1);
    assert_eq!(r.said(A, &second), None);
    assert_eq!(r.lists(&mirrors, later()), Some(PACE));
    drop(full);
    r.lists(&mirrors, later());
    let next = list(&mut peer);
    assert_eq!((next.number, lines(&next)), (2, sorted(&[&second, &open])));
}

#[test]
fn a_mirror_that_changes_while_another_repository_is_tried_again_changes_nothing_that_was_given() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (large, line) = (w.line(&t, &w.remote), w.line(&t, &w.local_here));
    r.based(&large, crate::code::LIST_MOST);
    r.close(&t, &line);
    let mirrors = Fake::with(&w.local_here);
    let mut peer = r.takes(A);
    let now = later();
    r.lists(&mirrors, now);
    assert_eq!(lines(&list(&mut peer)), sorted(&[&line]));
    mirrors.0.lock().unwrap().mirrors.clear();
    r.lists(&mirrors, now + AGAIN_AFTER);
    // It answers the list that said there is a mirror, so its loss is noticed.
    say(&mut peer, 1, r.arrived(&line));
    r.until("it is heard", || r.said(A, &line) == Some(Ok(())));
    r.lists(&mirrors, now + 2 * AGAIN_AFTER);
    let next = list(&mut peer);
    assert_eq!((next.number, lines(&next), next.repositories[0].format), (2, sorted(&[&line]), None));
}

#[test]
fn a_list_has_at_most_its_bytes_with_all_that_is_around_the_lines() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.local_here));
    r.based(&line, 1);
    let mirrors = Fake::default();
    let next = lists_apart(r.takes(A));
    r.lists(&mirrors, later());
    let bytes = |list: &List| serde_json::to_vec(list).unwrap().len();
    let around = bytes(&next()) - 1;
    r.based(&line, crate::code::LIST_MOST - around);
    r.lists(&mirrors, later());
    let full = next();
    assert_eq!((bytes(&full), lines(&full)), (crate::code::LIST_MOST, sorted(&[&line, &other])));
    r.based(&line, crate::code::LIST_MOST - around + 1);
    r.lists(&mirrors, later());
    assert_eq!(next().repositories.len(), 1);
}

#[test]
fn many_repositories_left_out_leave_another_link_its_orders() {
    let r = Rig::new();
    let (t, w) = (r.w.team("t"), &r.w);
    let held: Vec<_> = (0..200).map(|n| {
        let source = projects::Source::Remote { url: format!("https://example.org/{n}.git") };
        let repository = projects::add_repository(w.n.b, &w.user, &w.project, &format!("r{n}"), &source).unwrap();
        w.line(&t, &repository)
    }).collect();
    r.on_b();
    let mirrors = Arc::new(Fake::default());
    mirrors.0.lock().unwrap().unreadable = Some(Reason::NotOurs);
    let (mut a, mut b) = (r.takes(A), r.takes(B));
    r.rt.spawn(r.server.clone().keep_lists(mirrors));
    assert!(list(&mut a).repositories.is_empty());
    list(&mut b);
    for _ in 0..20 {
        r.orders(B);
        order(&mut b);
    }
    assert!(held.iter().all(|l| r.said(A, l) == Some(Err(Reason::NotOurs))));
}

/// An intent opened again on another machine: that one never had the lines that ended, and a
/// branch of the same name it may have is other work. It is asked for none of them, and nothing
/// of it is said over them, until the line is opened again.
#[test]
fn an_intent_reopened_on_another_machine_leaves_its_ended_lines_behind() {
    let r = Rig::new();
    let w = &r.w;
    let (t, other) = (w.team("moves"), w.team("stays"));
    let (line, theirs) = (w.line(&t, &w.remote), w.line(&other, &w.remote));
    r.close(&t, &line);
    r.close(&other, &theirs);
    let disk = crate::code::Disk::named(r.data.path().join("copies"));
    let code = |id: &LineId| {
        let copies = crate::views::diff::Copies { disk: &disk, missing: &|_| {} };
        crate::views::diff::copied(w.n.b, &w.user, &copies, id).unwrap().machine.map(|m| m.id)
    };
    assert_eq!(code(&line), Some(mid(A)));
    let _ = w.work().finish_team(&t.tl, &t.intent, "the first round").unwrap();
    w.n.set_life(&t.lead.id, "closed", false);
    let h = crate::agents::Detected { harness: "codex".into(), path: "/bin/echo".into(), version: None, models: None };
    crate::agents::record_harnesses(w.n.b, &mid(B), &[h]).unwrap();
    let mirrors = Fake::with(&w.remote);
    let (mut a, mut b) = (r.takes(A), r.takes(B));
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut a)), sorted(&[&line, &theirs]));
    assert_eq!(lines(&list(&mut b)), Vec::<String>::new());

    w.work().reopen(&w.user, &t.intent, Some(&mid(B))).unwrap();
    let new = {
        w.pass_on(&projects::Here { me: mid(B) });
        w.n.set_life(&t.lead.id, "running", false);
        Team::new(t.intent.clone(), w.n.stand_agent(&t.lead.id), w.n.caller_of(&t.lead))
    };
    let next = w.line(&new, &w.remote);
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut a)), sorted(&[&theirs]));
    assert_eq!(lines(&list(&mut b)), sorted(&[&next]));
    assert_eq!((code(&line), code(&next), code(&theirs)), (None, Some(mid(B)), Some(mid(A))));

    w.work().reopen_line(&new.tl, &line).unwrap();
    r.lists(&mirrors, later());
    assert_eq!(lines(&list(&mut b)), sorted(&[&line, &next]));
    assert_eq!(code(&line), Some(mid(B)));
}
