//! Rule B's executions (sidecar.md 6.0) on a table the test scripts. B4: one worker ever
//! passes an action's `possibly_issued` (a case cuts an execution short at a point between its
//! mark and its `done`, its worker panicking there as the daemon's end would leave it, then
//! asks the same action again); and every execution on an agent takes the agent's turn.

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

/// The worker of every action panics at `point` (`issued`: its record `possibly_issued`,
/// before its first signal; `termed`: after its first TERM; `ended`: after its KILL, before its
/// `done`) while `cut` holds.
fn cut_at(rt: &Sidecars, point: &'static str) -> Arc<std::sync::atomic::AtomicBool> {
    let cut = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let c = Arc::clone(&cut);
    lock(&rt.exec.gates).sweep_at = Some(Arc::new(move |at: &str, _: &ActionId| {
        if at == point && c.load(std::sync::atomic::Ordering::SeqCst) {
            panic!("cut short at {point} (a test's)");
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
        while !rt.exec.hands.keeps(&agent, 1) {
            assert!(Instant::now() < by, "the sweep before the spawn kept no lock");
            std::thread::sleep(Duration::from_millis(5));
        }
        // A generation other than the one being started: its look finds the turn taken.
        assert_eq!(rt.observe(&agent, 7), crate::agents::runtime::Observed::NotKnown);
        assert!(!h.look_pending(&agent), "owed at the turn's end, not before");
        if spawned {
            let l = rt.exec.hands.kept(&agent, 1).expect("the kept lock");
            rt.exec.hands.spawned(&agent, 1, true);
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
/// a harness record that cannot be read or is not whole, a harness whose row cannot be read,
/// one of another account, an agent an execution acts on. A candidate is admitted as a scan
/// admits one, the harness a record names too (A1's one admission): what stands under the
/// daemon is never listed, and one of which that is not known is said. Each entry carries its
/// command's name.
#[test]
fn the_list_says_what_it_cannot_read_and_admits_as_a_scan_does() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let [a, b, c, d, e, f, g, h] = [(); 8].map(|_| AgentId::new());
    for x in [&a, &b, &c, &d, &e, &f, &g, &h] {
        launched(&rt, x, 1);
    }
    // e: its harness record names a pid and no start: not whole.
    std::fs::write(rt.dir(&e).join(wl::HARNESS_FILE), r#"{"generation":1,"pid":55}"#).unwrap();
    // f: its harness stands under the daemon; g: its harness's parent is not shown; h: a
    // harness its record names, outside the daemon.
    table.add(56, DAEMON, 56, 56, 66, None);
    harness_named(&rt, &f, 56, 66);
    table.add(57, 47, 57, 57, 67, None);
    harness_named(&rt, &g, 57, 67);
    table.add(58, 1, 58, 58, 68, None);
    harness_named(&rt, &h, 58, 68);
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
    for (who, what) in [("a", "(50) cannot be read"), ("b", b.as_str()), ("c", "another account's"), ("d", d.as_str()), ("32", "process 32 is not listed"), ("e", e.as_str()), ("g", "process 57 is not listed"), ("no marker", "")] {
        assert!(said(what), "{who}: said: {:?}", seen.incomplete);
    }
    let left: Vec<u32> = seen.dirs.iter().filter_map(|d| d.left.as_ref().map(|l| l.0.pid)).collect();
    assert_eq!(left, vec![58], "the harness a record names, admitted as every entry is: {:?}", seen.dirs);
}

/// One place takes the lock (B6): a look of 6.5 holds the agent's lock only within the agent's
/// turn, so the list read meanwhile says the daemon acts on it, never "held, by nothing
/// identified" (the lock's file names the sidecar that is gone).
#[test]
fn the_list_never_reads_a_look_of_its_own_as_a_stranger() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    table.add(58, 1, 58, 58, 68, None);
    harness_named(&rt, &agent, 58, 68);
    let gone = Holder { pid: 59, start: 69, boot: BOOT.into(), generation: Some(1) };
    std::fs::write(rt.dir(&agent).join("lock"), serde_json::to_vec(&gone).unwrap()).unwrap();
    // Each call of the table takes 300 ms: the look holds the lock across its reads.
    table.slow(Duration::from_millis(300));
    let seen = std::thread::scope(|s| {
        s.spawn(|| rt.observe(&agent, 1));
        std::thread::sleep(Duration::from_millis(100));
        rt.processes(&[]).unwrap()
    });
    assert!(!seen.incomplete.iter().any(|i| i.contains("by nothing identified")), "{:?}", seen.incomplete);
    assert!(seen.incomplete.iter().any(|i| i.contains("an execution of the daemon acts on it")), "{:?}", seen.incomplete);
}

/// One listing per execution, shared by its entries (A2): a list's sweep of three entries of
/// two agents lists the table once.
#[test]
fn a_list_sweep_lists_the_table_once() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let (a, b) = (AgentId::new(), AgentId::new());
    let mut entries = Vec::new();
    for (agent, pids) in [(&a, [71, 72]), (&b, [73, 74])] {
        launched(&rt, agent, 1);
        let marker = format!("{}/0/test", agent.as_str());
        for pid in pids {
            table.add(pid, 1, pid, pid, 80 + pid as u64, Some(&[(wl::MARKER, marker.as_str())]));
            entries.push(leftover(agent, pid, 80 + pid as u64, 0, 1));
        }
    }
    entries.pop();
    table.clear_trace();
    run(&rt, &ActionId("order:once".into()), &SweepTarget::Processes(entries));
    let lists = table.trace().iter().filter(|c| *c == "list").count();
    assert_eq!(lists, 1, "{:?}", table.trace());
    assert_eq!(table.sends().iter().filter(|s| s.1 == libc::SIGTERM).count(), 3);
}

fn stage(data: &Path, action: &ActionId, generation: u32) -> Stage {
    Record::open(data).unwrap().read(&action.0, generation).unwrap().expect("its record").stage
}

fn why_of(outcome: &serde_json::Value, pid: u64) -> String {
    outcome["unverifiable"].as_array().unwrap().iter().find(|p| p["pid"] == pid).map(|p| p["why"].as_str().unwrap_or_default().to_string()).unwrap_or_default()
}

/// One worker ever passes an action's `possibly_issued` (B4). For each target (a dead
/// generation's close, the user's list sweep, the sweep before a spawn), cut short at each point
/// between its mark and its `done`, then asked again under the same id: nothing more is sent,
/// and it is done with the outcome written beside the mark: what it was about to signal
/// `unverifiable`, "interrupted"; what it refused, with its reason; "interrupted" in
/// `incomplete`. The sweep before a spawn keeps no lock then. Asked under a new id, the machine
/// is read afresh.
#[test]
fn an_interrupted_action_is_never_carried_on() {
    for point in ["issued", "termed", "ended"] {
        for kind in ["marker", "processes", "before"] {
            interrupted(point, kind);
        }
    }
}

fn interrupted(point: &'static str, kind: &str) {
    let case = format!("{kind} cut at {point}");
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    // The list's entries are leftovers of a generation `launch.json` does not name (no lock).
    let g = if kind == "processes" { 0 } else { 1 };
    let marker = format!("{}/{g}/test", agent.as_str());
    // 16 survives TERM and ends at KILL; 15's parent is not shown: refused.
    table.add(16, 1, 16, 16, 21, Some(&[(wl::MARKER, marker.as_str())]));
    table.edit(16, |p| p.dies_at = Some(libc::SIGKILL));
    table.add(15, 14, 15, 15, 20, Some(&[(wl::MARKER, marker.as_str())]));
    // A list's entry of another agent, decided after the cut: interrupted as well.
    let later = AgentId::new();
    launched(&rt, &later, 1);
    let marker_later = format!("{}/0/test", later.as_str());
    table.add(18, 1, 18, 18, 23, Some(&[(wl::MARKER, marker_later.as_str())]));
    let ask = |n: u32| match kind {
        "marker" => (ActionId(format!("close:{n}")), SweepTarget::Marker { agent: agent.clone(), generation: 1 }, 1),
        "processes" => (ActionId(format!("order:{n}")), SweepTarget::Processes(vec![leftover(&agent, 16, 21, 0, 1), leftover(&agent, 15, 20, 0, 1), leftover(&later, 18, 23, 0, 1)]), 0),
        _ => (ActionId::launch(&agent, n + 1), SweepTarget::Before { agent: agent.clone(), generation: n + 1 }, n + 1),
    };
    let (action, target, rg) = ask(1);
    let cut = cut_at(&rt, point);
    run(&rt, &action, &target);
    let sent = table.sends();
    let expected: Vec<(u32, i32)> = match point {
        "issued" => vec![],
        "termed" => vec![(16, libc::SIGTERM)],
        _ => vec![(16, libc::SIGTERM), (16, libc::SIGKILL)],
    };
    assert_eq!(sent, expected, "{case}: cut short");
    assert_eq!(stage(data.path(), &action, rg), Stage::Issued, "{case}");
    cut.store(false, std::sync::atomic::Ordering::SeqCst);
    run(&rt, &action, &target);
    assert_eq!(table.sends(), sent, "{case}: nothing more is sent under that id");
    assert_eq!(stage(data.path(), &action, rg), Stage::Done, "{case}: done, for good");
    let o = outcome(data.path(), &action, rg);
    assert!(why_of(&o, 16).contains("interrupted"), "{case}: what it was about to signal: {o}");
    assert!(!why_of(&o, 15).is_empty() && !why_of(&o, 15).contains("interrupted"), "{case}: what it refused, with its reason: {o}");
    assert!(o["incomplete"].as_array().unwrap().iter().any(|i| i.as_str().unwrap().contains("interrupted")), "{case}: {o}");
    if kind == "processes" {
        assert!(why_of(&o, 18).contains("interrupted") && table.alive(18), "{case}: the agent not reached yet: {o}");
    }
    if kind == "before" {
        assert!(!rt.exec.hands.keeps(&agent, rg), "{case}: an interrupted sweep before a spawn keeps no lock");
        assert!(rt.exec.before(&action, rg).unwrap().1, "{case}: and is answered as superseded: it starts no spawn");
    }
    // A new id reads the machine afresh: what is still there is ended now.
    let alive = table.alive(16);
    let (again, target, rg) = ask(2);
    run(&rt, &again, &target);
    let more: Vec<(u32, i32)> = table.sends()[sent.len()..].iter().copied().filter(|s| s.0 == 16).collect();
    if alive {
        assert_eq!(more, vec![(16, libc::SIGTERM), (16, libc::SIGKILL)], "{case}: a new id decides afresh");
    } else {
        assert!(more.is_empty(), "{case}: {more:?}");
    }
    assert_eq!(stage(data.path(), &again, rg), Stage::Done, "{case}");
}

/// The record is read before the request (B4): an action begun and cut before its mark, asked
/// again under its id with another target, acts on the target it was first asked with.
#[test]
fn an_action_acts_on_its_recorded_target() {
    for kind in ["marker", "processes"] {
        let data = tempfile::tempdir().unwrap();
        let table = Scripted::new(BOOT);
        let (rt, _h) = rig(data.path(), &table);
        let (a, b) = (AgentId::new(), AgentId::new());
        for (agent, pid) in [(&a, 16), (&b, 17)] {
            launched(&rt, agent, 2);
            // A list's entry of the generation `launch.json` names is swept with the lock.
            let g = if kind == "marker" { 1 } else { 2 };
            let marker = format!("{}/{g}/test", agent.as_str());
            table.add(pid, 1, pid, pid, 20 + pid as u64, Some(&[(wl::MARKER, marker.as_str())]));
        }
        let target = |agent: &AgentId, pid: u32| match kind {
            "marker" => SweepTarget::Marker { agent: agent.clone(), generation: 1 },
            _ => SweepTarget::Processes(vec![leftover(agent, pid, 20 + pid as u64, 2, 2)]),
        };
        let action = ActionId(format!("{kind}:first"));
        let cut = cut_at(&rt, "lock");
        run(&rt, &action, &target(&a, 16));
        assert!(table.sends().is_empty(), "{kind}: cut before anything");
        cut.store(false, std::sync::atomic::Ordering::SeqCst);
        run(&rt, &action, &target(&b, 17));
        assert_eq!(table.sends(), vec![(16, libc::SIGTERM)], "{kind}: the recorded target, never the request's");
        assert!(table.alive(17), "{kind}");
    }
}

/// The lock is kept only from the sweep before a spawn to that spawn (B3): a spawn without it
/// starts nothing and never ends a turn it does not hold (here another execution's).
#[test]
fn a_spawn_without_the_kept_lock_ends_no_turn_it_does_not_hold() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    let other = rt.exec.hands.turn(&agent);
    let l = crate::agents::runtime::Launch {
        agent: agent.clone(),
        generation: 1,
        role: crate::access::Role::Worker,
        project: crate::ids::ProjectId::new(),
        intent: None,
        name: "w".into(),
        harness: "codex".into(),
        harness_path: Some("/bin/echo".into()),
        model: None,
        dir: "/".into(),
        approvals: crate::projects::Approvals::Ask,
        resume: None,
        agent_token: "a".into(),
        sidecar_token: "s".into(),
    };
    assert!(rt.spawn(&l).is_err(), "no lock kept: nothing started");
    assert!(rt.exec.hands.look_turn(&agent).is_none(), "the other execution still has the turn");
    drop(other);
}
