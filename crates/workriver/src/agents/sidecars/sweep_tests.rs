//! Rule B's executions (sidecar.md 6.0) on a table the test scripts. B4: the record is what a
//! replay executes (a case cuts an execution short between its `possibly_issued` and its first
//! signal, its worker panicking there as the daemon's end would leave it, then asks the same
//! action again); and every execution on an agent takes the agent's turn.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use workriver_sidecar::host::lock::Holder;
use workriver_sidecar::launch as wl;
use workriver_sidecar::process::scripted::Scripted;

use super::record::{Record, Stage};
use super::{Bounds, Second, Settings, Sidecars, lock};
use crate::agents::daemon::Handle;
use crate::agents::runtime::{ActionId, Entry, Found, ListedAs, Runtime, SweepTarget};
use crate::ids::{AgentId, Fresh};

const BOOT: &str = "b1";
const DAEMON: u32 = 100;

/// A runtime on `data` whose sweeps read and signal `table`; the daemon `<data>/lock` names is
/// the table's process `DAEMON`.
fn rig(data: &Path, table: &Scripted) -> (Sidecars, Handle) {
    let h = Handle::new();
    let s = Settings { data: data.to_owned(), port: 0, path: String::new(), tag: "test".into(), command: Vec::new(), bounds: Bounds::default(), second: Second::none() };
    let rt = Sidecars::new(s, h.clone());
    lock(&rt.exec.gates).table = Some(Arc::new(table.clone()));
    table.add(DAEMON, 1, DAEMON, DAEMON, 10, None);
    let holder = Holder { pid: DAEMON, start: 10, boot: BOOT.into(), generation: None };
    std::fs::write(data.join("lock"), serde_json::to_vec(&holder).unwrap()).unwrap();
    (rt, h)
}

/// `agent`'s instance directory with `launch.json` naming `generation` (the fence).
fn launched(rt: &Sidecars, agent: &AgentId, generation: u32) {
    let dir = rt.dir(agent);
    std::fs::create_dir_all(&dir).unwrap();
    for d in [dir.parent().unwrap(), dir.as_path()] {
        std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let l = wl::Launch { protocol: 1, agent: agent.as_str().into(), generation, role: "worker".into(), name: "w".into(), harness: "codex".into(), harness_path: "/bin/echo".into(), model: None, dir: "/".into(), approvals: "ask".into(), resume: None, daemon: "ws://127.0.0.1:0/api/sidecar".into(), home: "/".into(), port: 0, path: String::new(), marker: String::new() };
    std::fs::write(dir.join(wl::LAUNCH_FILE), serde_json::to_vec(&l).unwrap()).unwrap();
}

/// The worker of every action panics after its record is `possibly_issued`, before its first
/// signal, while `cut` holds.
fn cut_at_issued(rt: &Sidecars) -> Arc<std::sync::atomic::AtomicBool> {
    let cut = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let c = Arc::clone(&cut);
    lock(&rt.exec.gates).sweep_at = Some(Arc::new(move |point: &str, _: &ActionId| {
        if point == "issued" && c.load(std::sync::atomic::Ordering::SeqCst) {
            panic!("cut short after possibly_issued (a test's)");
        }
    }));
    cut
}

/// Asks `action` and waits until it no longer runs.
fn run(rt: &Sidecars, action: &ActionId, target: &SweepTarget) {
    rt.sweep(action, target);
    let by = Instant::now() + Duration::from_secs(30);
    while lock(&rt.exec.running).contains(&action.0) {
        assert!(Instant::now() < by, "{action} still runs");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn outcome(data: &Path, action: &ActionId, generation: u32) -> serde_json::Value {
    let rec = Record::open(data).unwrap().read(&action.0, generation).unwrap().expect("its record");
    assert_eq!(rec.stage, Stage::Done, "{rec:?}");
    serde_json::from_str(rec.outcome.as_deref().unwrap()).unwrap()
}

fn pids(outcome: &serde_json::Value, list: &str) -> Vec<u64> {
    outcome[list].as_array().unwrap().iter().map(|p| p["pid"].as_u64().unwrap()).collect()
}

/// A marker sweep's read decided one entry unverifiable (its chain to the
/// daemon cannot be read) and found one thing missing (no launch record of the generation).
/// Cut short after `possibly_issued` and asked again: the replay sends to what was open and to
/// nothing else, and its outcome says what the read could not.
#[test]
fn a_replay_carries_out_what_was_decided_and_says_what_was_not_read() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let marker = format!("{}/1/test", agent.as_str());
    // Its parent 14 is not shown: whether it stands under the daemon is not known.
    table.add(15, 14, 15, 15, 20, Some(&[(wl::MARKER, marker.as_str())]));
    table.add(16, 1, 16, 16, 21, Some(&[(wl::MARKER, marker.as_str())]));
    let cut = cut_at_issued(&rt);
    let action = ActionId(format!("close:{}", agent.as_str()));
    let target = SweepTarget::Marker { agent: agent.clone(), generation: 1 };
    run(&rt, &action, &target);
    assert!(table.sends().is_empty(), "cut short before its first signal: {:?}", table.sends());
    // Its parent is shown now, outside the daemon: a read made again would take 15. The
    // replay executes what was decided, never a read made again.
    table.add(14, 1, 14, 14, 19, None);
    cut.store(false, std::sync::atomic::Ordering::SeqCst);
    run(&rt, &action, &target);
    assert_eq!(table.sends(), vec![(16, libc::SIGTERM)], "what was open, and nothing the read did not take");
    let o = outcome(data.path(), &action, 1);
    assert!(pids(&o, "unverifiable").contains(&15), "{o}");
    assert!(o["incomplete"].as_array().unwrap().iter().any(|i| i.as_str().unwrap().contains("no launch record")), "what was not read, said: {o}");
}

fn leftover(agent: &AgentId, pid: u32, start: u64, generation: u32, fence: u32) -> Entry {
    Entry {
        pid,
        start,
        boot: BOOT.into(),
        found: Found::Marker(format!("{}={}/{generation}/test", wl::MARKER, agent.as_str())),
        listed: ListedAs::Leftover,
        agent: agent.clone(),
        sidecar: false,
        fence: Some(fence),
        command: format!("p{pid}"),
    }
}

/// A user's sweep accepted with one entry and cut short, then asked again under the same
/// action with another: it acts on the entry it was first asked with, and says the other.
#[test]
fn a_list_sweep_asked_again_acts_on_what_it_was_first_asked_with() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 2);
    let marker = format!("{}/1/test", agent.as_str());
    table.add(21, 1, 21, 21, 30, Some(&[(wl::MARKER, marker.as_str())]));
    table.add(22, 1, 22, 22, 31, Some(&[(wl::MARKER, marker.as_str())]));
    let cut = cut_at_issued(&rt);
    let action = ActionId("order:again".into());
    run(&rt, &action, &SweepTarget::Processes(vec![leftover(&agent, 21, 30, 1, 2)]));
    assert!(table.sends().is_empty(), "{:?}", table.sends());
    cut.store(false, std::sync::atomic::Ordering::SeqCst);
    run(&rt, &action, &SweepTarget::Processes(vec![leftover(&agent, 22, 31, 1, 2)]));
    assert_eq!(table.sends(), vec![(21, libc::SIGTERM)], "the recorded entry, and no other");
    assert!(table.alive(22));
    let o = outcome(data.path(), &action, 0);
    assert!(pids(&o, "unverifiable").contains(&22), "the entry it was not asked with, said: {o}");
}

/// B4: two of the user's sweeps under different action ids name the same leftover of an
/// old generation, which needs no lock (B2). Each still takes the agent's turn: the second sends
/// nothing while the first acts, and finds the process gone after it.
#[test]
fn every_execution_on_an_agent_takes_its_turn() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 2);
    let marker = format!("{}/1/test", agent.as_str());
    table.add(21, 1, 21, 21, 30, Some(&[(wl::MARKER, marker.as_str())]));
    // It survives TERM: the first action holds the agent until its KILL.
    table.edit(21, |p| p.dies_at = Some(libc::SIGKILL));
    let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let r = Arc::clone(&release);
    lock(&rt.exec.gates).sweep_at = Some(Arc::new(move |point: &str, action: &ActionId| {
        if point == "termed" && action.0 == "order:first" {
            let by = Instant::now() + Duration::from_secs(20);
            while !r.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < by {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }));
    let (first, second) = (ActionId("order:first".into()), ActionId("order:second".into()));
    let entry = vec![leftover(&agent, 21, 30, 1, 2)];
    rt.sweep(&first, &SweepTarget::Processes(entry.clone()));
    let by = Instant::now() + Duration::from_secs(10);
    while table.sends().is_empty() {
        assert!(Instant::now() < by, "the first TERM");
        std::thread::sleep(Duration::from_millis(5));
    }
    rt.sweep(&second, &SweepTarget::Processes(entry));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(table.sends(), vec![(21, libc::SIGTERM)], "nothing from the second while the first acts");
    release.store(true, std::sync::atomic::Ordering::SeqCst);
    for a in [&first, &second] {
        let by = Instant::now() + Duration::from_secs(30);
        while lock(&rt.exec.running).contains(&a.0) {
            assert!(Instant::now() < by, "{a} still runs");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(table.sends(), vec![(21, libc::SIGTERM), (21, libc::SIGKILL)], "the first's sequence, and nothing of the second's");
    assert!(pids(&outcome(data.path(), &second, 0), "ended").contains(&21));
}

/// A look that found the agent's turn taken is owed at the turn's end, and is never lost,
/// whoever ends the turn: here the lock kept from the sweep before a spawn, ended by the spawn
/// (`spawned`) for one agent and told off (`kill`) for another.
#[test]
fn a_look_owed_at_the_turns_end_is_never_lost() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, h) = rig(data.path(), &table);
    for spawned in [true, false] {
        let agent = AgentId::new();
        rt.sweep(&ActionId::launch(&agent, 1), &SweepTarget::Before { agent: agent.clone(), generation: 1 });
        let by = Instant::now() + Duration::from_secs(10);
        while !rt.exec.hands.has_kept(&agent, 1) {
            assert!(Instant::now() < by, "the sweep before the spawn kept no lock");
            std::thread::sleep(Duration::from_millis(5));
        }
        // A generation other than the one being started: its look finds the turn taken.
        assert_eq!(rt.observe(&agent, 7), crate::agents::runtime::Observed::NotKnown);
        assert!(!h.look_pending(&agent), "owed at the turn's end, not before");
        if spawned {
            let l = rt.exec.hands.kept(&agent, 1).expect("the kept lock");
            rt.exec.hands.spawned(&agent, 1);
            drop(l);
        } else {
            rt.exec.hands.told_off(&agent, 1);
        }
        assert!(h.look_pending(&agent), "the look owed at the turn's end (spawned: {spawned})");
    }
}

/// `agent`'s `harness.json`, whole, naming `pid` started at `start` in generation 1.
fn harness_named(rt: &Sidecars, agent: &AgentId, pid: u32, start: u64) {
    let h = format!(r#"{{"generation":1,"pid":{pid},"start":{start},"pgid":{pid},"sid":{pid},"boot":"{BOOT}"}}"#);
    std::fs::write(rt.dir(agent).join(wl::HARNESS_FILE), h).unwrap();
}

/// The list's read (6.3). What it cannot read is said, never taken for nothing:
/// a harness record that cannot be read, a harness whose row cannot be read, one of another
/// account, an agent an execution acts on. A candidate is admitted as a scan admits one: what
/// stands under the daemon is never listed, and one of which that is not known is said. Each
/// entry carries its command's name.
#[test]
fn the_list_says_what_it_cannot_read_and_admits_as_a_scan_does() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let [a, b, c, d] = [AgentId::new(), AgentId::new(), AgentId::new(), AgentId::new()];
    for x in [&a, &b, &c, &d] {
        launched(&rt, x, 1);
    }
    // a: its harness's row cannot be read.
    table.add(50, 1, 50, 50, 60, None);
    table.unreadable_row(50);
    harness_named(&rt, &a, 50, 60);
    // b: its harness record cannot be read.
    std::fs::write(rt.dir(&b).join(wl::HARNESS_FILE), "{ not json").unwrap();
    // c: its harness is another account's.
    table.foreign(52, 1, 62);
    harness_named(&rt, &c, 52, 62);
    // d: an execution of the daemon has its turn.
    let turn = rt.exec.hands.turn(&d);
    let marker = |g: u32| format!("{}/{g}/test", a.as_str());
    // Under the daemon, with an exact marker: never listed.
    table.add(30, DAEMON, 30, 30, 40, Some(&[(wl::MARKER, marker(1).as_str())]));
    // Its parent not shown: whether it stands under the daemon is not known.
    table.add(32, 29, 32, 32, 42, Some(&[(wl::MARKER, marker(1).as_str())]));
    // A leftover of an older generation, outside the daemon.
    table.add(31, 1, 31, 31, 41, Some(&[(wl::MARKER, marker(0).as_str())]));
    let seen = rt.processes(&[]).unwrap();
    drop(turn);
    let pids: Vec<u32> = seen.procs.iter().map(|p| p.0.pid).collect();
    assert_eq!(pids, vec![31], "{seen:?}");
    assert_eq!(seen.procs[0].2, "p31", "its command's name");
    let said = |what: &str| seen.incomplete.iter().any(|i| i.contains(what));
    for (who, what) in [("a", "(50) cannot be read"), ("b", b.as_str()), ("c", "another account's"), ("d", d.as_str()), ("32", "process 32 is not listed")] {
        assert!(said(what), "{who}: said: {:?}", seen.incomplete);
    }
}

/// B5 in a replay: a part decided under the agent's lock and recorded with its fence, cut short;
/// the agent started again (`launch.json` names another generation) before it is asked again:
/// its open entries are superseded, nothing is sent.
#[test]
fn a_part_under_the_lock_replayed_after_a_new_start_is_superseded() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let marker = format!("{}/1/test", agent.as_str());
    // A leftover of the generation `launch.json` names: ended only with the agent's lock.
    table.add(41, 1, 41, 41, 50, Some(&[(wl::MARKER, marker.as_str())]));
    let cut = cut_at_issued(&rt);
    let action = ActionId("order:fence".into());
    let target = SweepTarget::Processes(vec![leftover(&agent, 41, 50, 1, 1)]);
    run(&rt, &action, &target);
    assert!(table.sends().is_empty(), "{:?}", table.sends());
    launched(&rt, &agent, 2);
    cut.store(false, std::sync::atomic::Ordering::SeqCst);
    run(&rt, &action, &target);
    assert!(table.sends().is_empty(), "nothing sent under another start: {:?}", table.sends());
    let o = outcome(data.path(), &action, 0);
    assert_eq!(pids(&o, "unverifiable"), vec![41], "{o}");
    assert!(o.to_string().contains("superseded"), "{o}");
}
