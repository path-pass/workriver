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

use crate::store::machine::{Record, Stage, rows};
use super::{Bounds, Settings, Sidecars, lock};
use crate::agents::daemon::Handle;
use crate::agents::runtime::{ActionId, Entry, Found, Local, Runtime, SweepTarget};
use crate::ids::{AgentId, Fresh};

const BOOT: &str = "b1";
const DAEMON: u32 = 100;

/// A runtime on `data` whose sweeps read and signal `table`; the daemon `<data>/lock` names is
/// the table's process `DAEMON`.
fn rig(data: &Path, table: &Scripted) -> (Sidecars, Handle) {
    let h = Handle::new();
    let s = Settings { data: data.to_owned(), port: 0, path: String::new(), tag: "test".into(), command: Vec::new(), bounds: Bounds::default() };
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
    let l = wl::Launch { protocol: 1, agent: agent.as_str().into(), generation, role: "worker".into(), name: "w".into(), harness: "codex".into(), harness_path: "/bin/echo".into(), model: None, dir: "/".into(), resume: None, daemon: "ws://127.0.0.1:0/api/sidecar".into(), home: "/".into(), port: 0, path: String::new(), marker: String::new(), guide: None };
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

fn outcome(data: &Path, action: &ActionId) -> serde_json::Value {
    let rec = Record::open(data).unwrap().read(&action.0).unwrap().expect("its record");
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
    assert!(pids(&outcome(data.path(), &second), "ended").contains(&21));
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
        assert_eq!(rt.observe(&agent, 7), crate::agents::runtime::Observed::NotKnown(crate::agents::runtime::Unknown::Unsure));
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
    // The process is a's, but without its environment the read cannot know that.
    table.add(33, 1, 33, 33, 43, Some(&[(wl::MARKER, marker(1).as_str())]));
    table.failing_env(33);
    // A leftover of an older generation, outside the daemon.
    table.add(31, 1, 31, 31, 41, Some(&[(wl::MARKER, marker(0).as_str())]));
    let seen = rt.processes().unwrap();
    drop(turn);
    let pids: Vec<u32> = seen.procs.iter().map(|p| p.0.pid).collect();
    assert_eq!(pids, vec![31], "{seen:?}");
    assert_eq!(seen.procs[0].2, "p31", "its command's name");
    // An older data service reads the same answer without knowing about owners or git, and an
    // older machine says nothing of either.
    let seen = crate::agents::Seen { git: Some(crate::code::Git::Missing), ..seen };
    let mut older = serde_json::to_value(&seen).unwrap();
    assert_eq!(older.as_object_mut().unwrap().remove("git"), Some(serde_json::json!({"state": "missing"})));
    assert_eq!(serde_json::from_value::<crate::agents::Seen>(older).unwrap().git, None);
    #[derive(serde::Deserialize)]
    struct OldSeen {
        boot: String,
        procs: Vec<(workriver_sidecar::process::Identity, crate::agents::SeenBy, String)>,
        dirs: Vec<crate::agents::DirSeen>,
        incomplete: Vec<String>,
    }
    let old: OldSeen = serde_json::from_slice(&serde_json::to_vec(&seen).unwrap()).unwrap();
    assert_eq!((&old.boot, &old.procs, &old.dirs), (&seen.boot, &seen.procs, &seen.dirs));
    assert_eq!(old.incomplete.len(), 8, "{:?}", old.incomplete);
    for (who, what) in [(&a, "(50) cannot be read"), (&b, b.as_str()), (&c, "another account's"), (&d, d.as_str()), (&a, "process 32 is not listed"), (&e, e.as_str()), (&g, "process 57 is not listed")] {
        assert!(old.incomplete.iter().any(|why| why.contains(what)), "{what}: {:?}", old.incomplete);
        assert!(said_of(&seen, who).iter().any(|i| i.contains(what)), "{who}: said: {seen:?}");
    }
    assert_eq!(old.incomplete, seen.incomplete);
    assert!(seen.owners.iter().zip(&seen.incomplete).any(|(owner, why)| owner.is_none() && why.contains("the environment of 33")), "{seen:?}");
    let left: Vec<u32> = seen.dirs.iter().filter_map(|d| d.left.as_ref().map(|l| l.0.pid)).collect();
    assert_eq!(left, vec![58], "the harness a record names, admitted as every entry is: {:?}", seen.dirs);
}

/// One place takes the lock (B6): a look of 6.5 holds the agent's lock only within the agent's
/// turn, a reader's, which the list waits for: it never says "held, by nothing identified"
/// (the lock's file names the sidecar that is gone), nor that the daemon acts on the agent.
#[test]
fn the_list_never_reads_a_look_of_its_own_as_a_stranger() {
    if crate::alone::in_parent() { return }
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
        rt.processes().unwrap()
    });
    // A reader's turn is waited for by another reader: the list reads the agent after the look.
    assert!(said_of(&seen, &agent).is_empty(), "{seen:?}");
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

fn stage(data: &Path, action: &ActionId) -> Stage {
    Record::open(data).unwrap().read(&action.0).unwrap().expect("its record").stage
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
    let (rt, h) = rig(data.path(), &table);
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
    assert_eq!(stage(data.path(), &action), Stage::Issued, "{case}");
    cut.store(false, std::sync::atomic::Ordering::SeqCst);
    run(&rt, &action, &target);
    assert_eq!(table.sends(), sent, "{case}: nothing more is sent under that id");
    assert_eq!(stage(data.path(), &action), Stage::Done, "{case}: done, for good");
    let o = outcome(data.path(), &action);
    assert!(why_of(&o, 16).contains("interrupted"), "{case}: what it was about to signal: {o}");
    assert!(!why_of(&o, 15).is_empty() && !why_of(&o, 15).contains("interrupted"), "{case}: what it refused, with its reason: {o}");
    assert!(o["incomplete"].as_array().unwrap().iter().any(|i| i.as_str().unwrap().contains("interrupted")), "{case}: {o}");
    if kind == "processes" {
        assert!(why_of(&o, 18).contains("interrupted") && table.alive(18), "{case}: the agent not reached yet: {o}");
    }
    if kind == "before" {
        assert!(!rt.exec.hands.keeps(&agent, rg), "{case}: an interrupted sweep before a spawn keeps no lock");
        assert!(h.swept(&action).last().is_some_and(|s| s.superseded && s.failed.is_none()), "{case}: and is answered as superseded: it starts no spawn");
    }
    // A new id reads the machine afresh: what is still there is ended now.
    let alive = table.alive(16);
    let (again, target, _) = ask(2);
    run(&rt, &again, &target);
    let more: Vec<(u32, i32)> = table.sends()[sent.len()..].iter().copied().filter(|s| s.0 == 16).collect();
    if alive {
        assert_eq!(more, vec![(16, libc::SIGTERM), (16, libc::SIGKILL)], "{case}: a new id decides afresh");
    } else {
        assert!(more.is_empty(), "{case}: {more:?}");
    }
    assert_eq!(stage(data.path(), &again), Stage::Done, "{case}");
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
        resume: None,
        agent_token: crate::access::Secret::sample(),
        sidecar_token: crate::access::Secret::sample(),
    };
    assert!(rt.spawn(&l).is_err(), "no lock kept: nothing started");
    assert!(rt.exec.hands.look_turn(&agent).is_none(), "the other execution still has the turn");
    drop(other);
}

/// Rule 1 (B4): an action's record is found by its id alone. Marked and asked again under its
/// id as another kind or another generation: one row, nothing sent, answered from the record.
#[test]
fn an_id_is_one_action_whatever_it_is_asked_as() {
    for first in ["marker", "processes", "before"] {
        let data = tempfile::tempdir().unwrap();
        let table = Scripted::new(BOOT);
        let (rt, _h) = rig(data.path(), &table);
        let agent = AgentId::new();
        launched(&rt, &agent, 1);
        // What each form would end if it were carried out: generation 1's and 2's markers, and
        // an old generation's leftover.
        for (pid, g) in [(16, 1), (17, 2), (18, 0)] {
            let marker = format!("{}/{g}/test", agent.as_str());
            table.add(pid, 1, pid, pid, 20 + pid as u64, Some(&[(wl::MARKER, marker.as_str())]));
        }
        let asks = [
            ("marker", SweepTarget::Marker { agent: agent.clone(), generation: 1 }),
            ("marker", SweepTarget::Marker { agent: agent.clone(), generation: 2 }),
            ("processes", SweepTarget::Processes(vec![leftover(&agent, 18, 38, 0, 1)])),
            ("before", SweepTarget::Before { agent: agent.clone(), generation: 2 }),
            ("before", SweepTarget::Before { agent: agent.clone(), generation: 3 }),
        ];
        let action = ActionId("act:one".into());
        let (_, target) = asks.iter().find(|(k, _)| *k == first).unwrap();
        let cut = cut_at(&rt, "issued");
        run(&rt, &action, target);
        assert!(table.sends().is_empty(), "{first}: cut at its mark");
        cut.store(false, std::sync::atomic::Ordering::SeqCst);
        for (kind, again) in &asks {
            run(&rt, &action, again);
            assert!(table.sends().is_empty(), "{first}, asked as {kind} {again:?}: nothing sent");
            assert_eq!(rows(data.path(), &action.0), (1, 1), "{first}, asked as {kind} {again:?}: one record");
        }
    }
}

/// Rule 1: a retry that names another agent is answered for the record's: its `Swept` names
/// the recorded agent, and the other agent's launch is left as it was.
#[test]
fn a_retry_naming_another_agent_is_the_recorded_agents() {
    for kind in ["marker", "before"] {
        let data = tempfile::tempdir().unwrap();
        let table = Scripted::new(BOOT);
        let (rt, h) = rig(data.path(), &table);
        let (a, b) = (AgentId::new(), AgentId::new());
        for x in [&a, &b] {
            launched(&rt, x, 1);
        }
        let target = |x: &AgentId| match kind {
            "marker" => SweepTarget::Marker { agent: x.clone(), generation: 1 },
            _ => SweepTarget::Before { agent: x.clone(), generation: 2 },
        };
        let action = ActionId(format!("{kind}:retry"));
        let cut = cut_at(&rt, "lock");
        run(&rt, &action, &target(&a));
        cut.store(false, std::sync::atomic::Ordering::SeqCst);
        // b's launch of generation 2 was told off: a retry that names b changes nothing of it.
        rt.exec.hands.asked(&b, 2);
        rt.exec.hands.told_off(&b, 2);
        run(&rt, &action, &target(&b));
        let of: Vec<_> = h.swept(&action).into_iter().map(|s| s.of).collect();
        let g = if kind == "marker" { 1 } else { 2 };
        assert_eq!(of.last().cloned().flatten(), Some((a.clone(), g)), "{kind}: the record's agent: {of:?}");
        assert!(rt.exec.hands.is_told_off(&b, 2) && !rt.exec.hands.not_started(&b, 2), "{kind}: b's launch untouched");
        if kind == "before" {
            assert!(rt.exec.hands.keeps(&a, 2), "the recorded agent's lock is kept for its spawn");
            rt.exec.hands.told_off(&a, 2);
        }
    }
}

/// Rule 1: every asked id has a record, an empty list's too: asked again with an entry, it is
/// answered from its record, and nothing is sent.
#[test]
fn an_empty_lists_receipt_is_never_replaced() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let marker = format!("{}/0/test", agent.as_str());
    table.add(18, 1, 18, 18, 38, Some(&[(wl::MARKER, marker.as_str())]));
    let action = ActionId("order:empty".into());
    run(&rt, &action, &SweepTarget::Processes(Vec::new()));
    assert_eq!(rows(data.path(), &action.0), (1, 1), "the empty list has its record");
    run(&rt, &action, &SweepTarget::Processes(vec![leftover(&agent, 18, 38, 0, 1)]));
    assert!(table.sends().is_empty(), "the receipt stands: {:?}", table.sends());
    assert!(table.alive(18));
}

/// The outcome beside the mark is made of the decisions already taken: in the sequence for a
/// sidecar that holds the lock, an entry refused before the mark (here: the listing failed)
/// keeps its reason when the action is interrupted; only what was about to be signalled and
/// what was not decided yet are "interrupted".
#[test]
fn the_mark_keeps_each_entrys_own_decision() {
    if crate::alone::in_parent() { return }
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    // The sidecar: this test's process holds the lock, and the lock's file names it.
    let dir = rt.dir(&agent);
    let held = workriver_sidecar::host::lock::try_once(&dir).unwrap_or_else(|_| panic!("the lock"));
    let me = Holder::me(Some(1)).unwrap();
    me.write(held.file(), &dir.join("lock")).unwrap();
    let sidecar = Entry { pid: me.pid, start: me.start, boot: me.boot.clone(), found: Found::Marker(format!("{}={}/1/test", wl::MARKER, agent.as_str())), agent: agent.clone(), sidecar: true, fence: Some(1), command: "sidecar".into() };
    let other = Entry { sidecar: false, ..leftover(&agent, 19, 39, 1, 1) };
    // The execution's one listing fails: the sidecar's entry is refused for it.
    table.unlist(true);
    let action = ActionId("order:held".into());
    let target = SweepTarget::Processes(vec![sidecar.clone(), other]);
    let cut = cut_at(&rt, "issued");
    run(&rt, &action, &target);
    cut.store(false, std::sync::atomic::Ordering::SeqCst);
    run(&rt, &action, &target);
    drop(held);
    let o = outcome(data.path(), &action);
    assert!(why_of(&o, me.pid as u64).contains("cannot be listed"), "the sidecar's own reason: {o}");
    assert!(why_of(&o, 19).contains("interrupted"), "the entry not decided yet: {o}");
    assert!(table.sends().is_empty());
}

/// What the list says of `agent` that it could not read.
fn said_of(seen: &crate::agents::runtime::Seen, agent: &AgentId) -> Vec<String> {
    assert_eq!(seen.owners.len(), seen.incomplete.len(), "{seen:?}");
    seen.owners.iter().zip(&seen.incomplete).filter(|(owner, _)| owner.as_ref() == Some(agent)).map(|(_, why)| why.clone()).collect()
}

/// `agent`'s lock held by this test (a stranger: the lock's file names a process that is gone).
fn stranger(rt: &Sidecars, agent: &AgentId) -> workriver_sidecar::host::lock::Lock {
    let dir = rt.dir(agent);
    let l = workriver_sidecar::host::lock::try_once(&dir).unwrap_or_else(|_| panic!("the lock"));
    let gone = Holder { pid: 59, start: 69, boot: BOOT.into(), generation: Some(1) };
    std::fs::write(dir.join("lock"), serde_json::to_vec(&gone).unwrap()).unwrap();
    l
}

fn until(what: &str, ok: impl Fn() -> bool) {
    let by = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < by, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Rule 2 (B6): the daemon uses an agent's lock only inside the agent's turn; its waiter's
/// kernel wait obtains it only to let it go. While an execution is put aside, and at the
/// waiter's instant, the list says the daemon acts on the agent, never "held, by nothing
/// identified".
#[test]
fn the_list_never_reads_the_waiter_as_a_stranger() {
    if crate::alone::in_parent() { return }
    for at in ["aside", "instant"] {
        let data = tempfile::tempdir().unwrap();
        let table = Scripted::new(BOOT);
        let (rt, _h) = rig(data.path(), &table);
        let agent = AgentId::new();
        launched(&rt, &agent, 1);
        let held = stranger(&rt, &agent);
        let (reached, release) = (Arc::new(std::sync::atomic::AtomicBool::new(false)), Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let (r, l) = (Arc::clone(&reached), Arc::clone(&release));
        *lock(&rt.exec.hands.at) = Some(Arc::new(move |point: &str| {
            if point != "waiter_got" {
                return;
            }
            r.store(true, std::sync::atomic::Ordering::SeqCst);
            let by = Instant::now() + Duration::from_secs(20);
            while !l.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < by {
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
        let action = ActionId::launch(&agent, 2);
        if at == "aside" {
            rt.sweep(&action, &SweepTarget::Before { agent: agent.clone(), generation: 2 });
        } else {
            // A look starts the waiter with nothing put aside: the lock is held.
            assert_eq!(rt.observe(&agent, 1), crate::agents::runtime::Observed::NotKnown(crate::agents::runtime::Unknown::Held));
        }
        until("the waiter runs", || rt.exec.hands.waiting(&agent));
        if at == "instant" {
            drop(held);
            until("the waiter's wait returned", || reached.load(std::sync::atomic::Ordering::SeqCst));
            let seen = rt.processes().unwrap();
            let said = said_of(&seen, &agent);
            assert!(!said.iter().any(|i| i.contains("by nothing identified")) && said.iter().any(|i| i.contains("an execution of the daemon acts on it")), "{at}: {said:?}");
            release.store(true, std::sync::atomic::Ordering::SeqCst);
        } else {
            let seen = rt.processes().unwrap();
            let said = said_of(&seen, &agent);
            assert!(!said.iter().any(|i| i.contains("by nothing identified")) && said.iter().any(|i| i.contains("an execution of the daemon acts on it")), "{at}: {said:?}");
            release.store(true, std::sync::atomic::Ordering::SeqCst);
            drop(held);
            until("the sweep put aside runs and keeps its lock", || rt.exec.hands.keeps(&agent, 2));
            rt.exec.hands.told_off(&agent, 2);
        }
        until("the waiter ends", || !rt.exec.hands.waiting(&agent));
    }
}

/// Rule 2: a reader's turn is waited for by another reader. A list read held inside its turn
/// (a barrier at its admission), a second one queued behind it (a barrier where it waits):
/// neither says the daemon acts on the agent, neither says "held, by nothing identified": each
/// reads its lock and its harness.
#[test]
fn two_list_reads_at_once_each_read_the_agent() {
    if crate::alone::in_parent() { return }
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    table.add(58, 1, 58, 58, 68, None);
    harness_named(&rt, &agent, 58, 68);
    let [inside, queued, release] = [(); 3].map(|_| Arc::new(AtomicBool::new(false)));
    {
        let (i, q, r) = (Arc::clone(&inside), Arc::clone(&queued), Arc::clone(&release));
        *lock(&rt.exec.hands.at) = Some(Arc::new(move |point: &str| match point {
            "read" if !i.swap(true, SeqCst) => {
                let by = Instant::now() + Duration::from_secs(20);
                while !r.load(SeqCst) && Instant::now() < by {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            "read_queued" => q.store(true, SeqCst),
            _ => {}
        }));
    }
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| rt.processes().unwrap());
        until("the first reader inside its turn", || inside.load(SeqCst));
        let b = s.spawn(|| rt.processes().unwrap());
        until("the second reader queued behind it", || queued.load(SeqCst));
        release.store(true, SeqCst);
        (a.join().unwrap(), b.join().unwrap())
    });
    for seen in [&a, &b] {
        assert!(said_of(seen, &agent).is_empty(), "{seen:?}");
        assert!(seen.dirs.iter().any(|d| d.left.as_ref().is_some_and(|l| l.0.pid == 58)), "the harness its record names: {:?}", seen.dirs);
    }
}

/// Rule 2: a reader queued behind another reader loses the turn to an execution queued too
/// (a barrier where the reader is woken, until the execution has the turn): it reads nothing
/// and says the daemon acts on the agent.
#[test]
fn a_queued_reader_loses_the_turn_to_an_execution() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let [read_queued, turn_queued, executing, done] = [(); 4].map(|_| Arc::new(AtomicBool::new(false)));
    {
        let (rq, tq, e) = (Arc::clone(&read_queued), Arc::clone(&turn_queued), Arc::clone(&executing));
        *lock(&rt.exec.hands.at) = Some(Arc::new(move |point: &str| match point {
            "read_queued" => rq.store(true, SeqCst),
            "turn_queued" => tq.store(true, SeqCst),
            "read_woken" => {
                let by = Instant::now() + Duration::from_secs(20);
                while !e.load(SeqCst) && Instant::now() < by {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            _ => {}
        }));
    }
    let first = rt.exec.hands.read(&agent, false).expect("the first reader's turn");
    let seen = std::thread::scope(|s| {
        let reader = s.spawn(|| rt.processes().unwrap());
        until("the reader queued", || read_queued.load(SeqCst));
        s.spawn(|| {
            let t = rt.exec.hands.turn(&agent);
            executing.store(true, SeqCst);
            until("the reader answered", || done.load(SeqCst));
            drop(t);
        });
        until("the execution queued", || turn_queued.load(SeqCst));
        drop(first);
        let seen = reader.join().unwrap();
        done.store(true, SeqCst);
        seen
    });
    let said = said_of(&seen, &agent);
    assert!(said.iter().any(|i| i.contains("an execution of the daemon acts on it")), "{said:?}");
}

/// Rule 2: a third holder takes the lock between the waiter's wake and the try in the turn
/// (a barrier where the execution is woken): the execution is put aside again, holding
/// nothing, and is served when that holder lets go.
#[test]
fn a_lock_taken_between_the_wake_and_the_try_puts_the_execution_aside_again() {
    if crate::alone::in_parent() { return }
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let held = stranger(&rt, &agent);
    let asides = Arc::new(AtomicUsize::new(0));
    let third = Arc::new(std::sync::Mutex::new(None));
    {
        let (n, t, dir) = (Arc::clone(&asides), Arc::clone(&third), rt.dir(&agent));
        lock(&rt.exec.gates).sweep_at = Some(Arc::new(move |point: &str, _: &ActionId| match point {
            "aside" => {
                n.fetch_add(1, SeqCst);
            }
            // The first wake only: the third holder takes it once.
            "woken" if n.load(SeqCst) == 1 => {
                let mut t = lock(&t);
                if t.is_none() {
                    *t = Some(workriver_sidecar::host::lock::try_once(&dir).unwrap_or_else(|_| panic!("the lock let go by the waiter")));
                }
            }
            _ => {}
        }));
    }
    rt.sweep(&ActionId::launch(&agent, 2), &SweepTarget::Before { agent: agent.clone(), generation: 2 });
    until("put aside", || asides.load(SeqCst) == 1);
    drop(held);
    until("put aside again", || asides.load(SeqCst) == 2);
    assert!(!rt.exec.hands.keeps(&agent, 2), "nothing kept while the third holds it");
    assert!(rt.exec.hands.look_turn(&agent).is_some(), "no turn held while put aside");
    lock(&third).take();
    until("served when the third lets go", || rt.exec.hands.keeps(&agent, 2));
    assert_eq!(asides.load(SeqCst), 2);
    rt.exec.hands.told_off(&agent, 2);
}

/// Rule 2 (P2-5): the turn of the sweep before a spawn ends, its told-off read and its lock kept
/// or let go, in one operation of the hand: a launch told off after `done` and before the keep
/// keeps no lock and holds no turn.
#[test]
fn a_launch_told_off_before_the_keep_keeps_nothing() {
    if crate::alone::in_parent() { return }
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let (hands, a) = (Arc::clone(&rt.exec.hands), agent.clone());
    lock(&rt.exec.gates).sweep_at = Some(Arc::new(move |point: &str, _: &ActionId| {
        if point == "keep" {
            hands.told_off(&a, 2);
        }
    }));
    run(&rt, &ActionId::launch(&agent, 2), &SweepTarget::Before { agent: agent.clone(), generation: 2 });
    assert!(!rt.exec.hands.keeps(&agent, 2), "no lock kept for a launch told off");
    assert!(rt.exec.hands.look_turn(&agent).is_some(), "no turn left held");
    assert!(workriver_sidecar::host::lock::try_once(&rt.dir(&agent)).is_ok(), "the lock is free");
}

/// P2-1 (rule 1): only the request that makes an action's record touches the launch's state;
/// every end of an action is recorded. A sweep before a spawn told off while it is put aside
/// ends `done`, superseded; asked again under its id, it is answered from the record: no sweep,
/// no lock kept, and the launch stays told off.
#[test]
fn a_launch_told_off_while_aside_is_answered_when_asked_again() {
    if crate::alone::in_parent() { return }
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let held = stranger(&rt, &agent);
    let (action, before) = (ActionId::launch(&agent, 2), SweepTarget::Before { agent: agent.clone(), generation: 2 });
    rt.sweep(&action, &before);
    until("put aside for the lock", || rt.exec.hands.waiting(&agent));
    rt.exec.hands.told_off(&agent, 2);
    drop(held);
    until("the sweep ends", || !lock(&rt.exec.running).contains(&action.0));
    assert_eq!(stage(data.path(), &action), Stage::Done, "its end is recorded");
    assert!(outcome(data.path(), &action)["superseded"].as_bool().unwrap(), "as superseded");
    run(&rt, &action, &before);
    assert!(rt.exec.hands.is_told_off(&agent, 2) && !rt.exec.hands.not_started(&agent, 2), "the launch stays told off");
    assert!(!rt.exec.hands.keeps(&agent, 2), "no lock kept");
    assert!(workriver_sidecar::host::lock::try_once(&rt.dir(&agent)).is_ok(), "the lock is free");
    assert!(table.sends().is_empty(), "nothing sent");
    assert!(h.swept(&action).iter().all(|s| s.superseded && s.failed.is_none()), "each answer superseded: it starts nothing");
}

/// P2-1: a sweep before a spawn asked again after its spawn is answered from its record and
/// leaves the launch's state alone: the generation spawned is not "not started" again.
#[test]
fn a_done_launch_asked_again_leaves_its_spawn_alone() {
    if crate::alone::in_parent() { return }
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let (action, before) = (ActionId::launch(&agent, 2), SweepTarget::Before { agent: agent.clone(), generation: 2 });
    run(&rt, &action, &before);
    let l = rt.exec.hands.kept(&agent, 2).expect("the kept lock");
    rt.exec.hands.spawned(&agent, 2, true);
    drop(l);
    assert!(!rt.exec.hands.not_started(&agent, 2));
    run(&rt, &action, &before);
    assert!(!rt.exec.hands.not_started(&agent, 2), "the spawned generation is not \"not started\" again");
    assert_ne!(rt.observe(&agent, 2), crate::agents::runtime::Observed::NotStarted);
}

/// The launch state only moves forward (nothing, pending, then spawned or off): `kill` and the
/// ask of the sweep before the spawn, in either order, end off: the generation is not "not
/// started", no lock is kept, and the sweep starts nothing.
#[test]
fn kill_and_the_ask_in_either_order_end_off() {
    for kill_first in [true, false] {
        let data = tempfile::tempdir().unwrap();
        let table = Scripted::new(BOOT);
        let (rt, h) = rig(data.path(), &table);
        let agent = AgentId::new();
        launched(&rt, &agent, 1);
        let held = stranger(&rt, &agent);
        let rt = Box::leak(Box::new(rt));
        let action = ActionId::launch(&agent, 2);
        let mut launch = super::tests::launch(&agent);
        launch.generation = 2;
        let (aside, waiting) = std::sync::mpsc::channel();
        lock(&rt.exec.gates).sweep_at = Some(Arc::new(move |point, _| {
            if point == "aside" { aside.send(()).unwrap(); }
        }));
        if kill_first {
            rt.kill(&agent, 2);
        }
        rt.start(launch, &mut Vec::new());
        if !kill_first {
            waiting.recv().unwrap();
            rt.kill(&agent, 2);
        }
        // The old lock can outlive the deadline indefinitely. O2 alone
        // must end the execution, including the launch it owns.
        let crate::agents::Event::Swept(s) = h.next_report() else { panic!("expected the superseded sweep") };
        assert_eq!(s.action, action);
        assert_eq!(stage(data.path(), &action), Stage::Done);
        assert_ne!(rt.observe(&agent, 2), crate::agents::runtime::Observed::NotStarted);
        drop(held);
        assert_eq!((&s.of, s.superseded, &s.failed, s.outcome.is_empty(), s.incomplete.is_empty()), (&Some((agent.clone(), 2)), true, &None, true, true), "kill first: {kill_first}: it starts nothing: {s:?}");
        assert!(!rt.exec.hands.keeps(&agent, 2), "kill first: {kill_first}: no lock kept");
        assert!(table.sends().is_empty());
        rt.release_record();
    }
}

/// 2.2: the launch is pending from its ask, the asks of one id alike. The first ask is held
/// just past the guard that keeps one execution per id; a second ask of that id returns there;
/// a look after it finds the generation not started, never as if nothing was asked.
#[test]
fn an_ask_answered_by_the_running_one_finds_the_launch_pending() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    let (action, before) = (ActionId::launch(&agent, 1), SweepTarget::Before { agent: agent.clone(), generation: 1 });
    let (reached, go) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    {
        let (reached, go) = (Arc::clone(&reached), Arc::clone(&go));
        lock(&rt.exec.gates).sweep_at = Some(Arc::new(move |at: &str, _: &ActionId| {
            if at == "guarded" && !reached.swap(true, SeqCst) {
                let by = Instant::now() + Duration::from_secs(20);
                while !go.load(SeqCst) && Instant::now() < by {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }));
    }
    std::thread::scope(|s| {
        s.spawn(|| rt.sweep(&action, &before));
        until("the first ask past the guard", || reached.load(SeqCst));
        rt.sweep(&action, &before);
        let seen = rt.observe(&agent, 1);
        go.store(true, SeqCst);
        assert_eq!(seen, crate::agents::runtime::Observed::NotStarted);
    });
}

/// Rule A: a failed read is never an answer. An entry listed while its fence could not be read
/// is refused for that, not as superseded: no start is known to have happened.
#[test]
fn an_entry_listed_without_its_fence_is_refused_for_that() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 2);
    let marker = format!("{}/2/test", agent.as_str());
    table.add(19, 1, 19, 19, 39, Some(&[(wl::MARKER, marker.as_str())]));
    let action = ActionId("order:no-fence".into());
    run(&rt, &action, &SweepTarget::Processes(vec![Entry { fence: None, ..leftover(&agent, 19, 39, 2, 2) }]));
    let o = outcome(data.path(), &action);
    assert!(table.sends().is_empty(), "nothing sent");
    let why = o["unverifiable"].to_string();
    assert!(why.contains("not read when it was listed") && !why.contains("superseded"), "{o}");
}

/// An entry found by its maker's record (no marker to read again), listed under a fence that
/// has moved on: superseded at once, nothing sent, the process alive.
#[test]
fn an_entry_found_by_its_record_under_another_fence_is_superseded() {
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 2);
    table.add(21, 1, 21, 21, 41, None);
    let action = ActionId("order:record".into());
    let e = Entry { found: Found::Record, ..leftover(&agent, 21, 41, 1, 1) };
    run(&rt, &action, &SweepTarget::Processes(vec![e]));
    let o = outcome(data.path(), &action);
    assert!(table.sends().is_empty(), "nothing sent");
    assert!(o["unverifiable"].to_string().contains("superseded"), "{o}");
}

// ---- A dead generation is looked for by our marker alone (sidecar.md 6.2; delivery.md row 17) ----

/// `agent`'s generations, each with its launch record marked and a `launch` row in the
/// agent's file on the session `s-kept`; `launch.json` names `fence`.
fn history(rt: &Sidecars, data: &Path, agent: &AgentId, generations: &[u32], fence: u32) {
    launched(rt, agent, fence);
    let record = Record::open(data).unwrap();
    let path = rt.dir(agent).join(wl::OUTPUT_FILE);
    for g in generations {
        let id = ActionId::launch(agent, *g);
        let target = serde_json::json!({"before": {"agent": agent.as_str(), "generation": g}}).to_string();
        record.accept(&id.0, "launch", *g, &target, Some(agent), None).unwrap();
        record.mark(agent, *g).unwrap();
        let (mut writer, loaded) = workriver_sidecar::file::Writer::open(&path, *g).unwrap();
        let body = serde_json::json!({"harness": "codex", "version": "1.0", "session": "s-kept", "resumed": *g > 1, "boot": BOOT});
        let row = workriver_sidecar::file::Row { seq: loaded.head + 1, generation: *g, turn: 0, kind: "launch".into(), at: "2026-12-01T00:00:00.000Z".into(), body, raw: None };
        writer.commit(&workriver_sidecar::file::Tx { entries: vec![], rows: vec![row] }).unwrap();
    }
}

/// Whether the sweep `action` asked with `target` took the process `pid`.
fn took(rt: &Sidecars, data: &Path, action: &ActionId, target: &SweepTarget, pid: u32) -> bool {
    run(rt, action, target);
    let o = outcome(data, action);
    ["ended", "alive", "unverifiable"].iter().any(|l| pids(&o, l).contains(&(pid as u64)))
}

/// The marker sweep of a close and the sweep before a spawn take a process of generation 1's
/// exact marker, and never one that carries only the session its rows recorded: nothing of
/// what the dead generation wrote is read.
#[test]
fn a_dead_generation_is_looked_for_by_our_marker_alone() {
    for action in ["close", "before"] {
        let data = tempfile::tempdir().unwrap();
        let table = Scripted::new(BOOT);
        let (rt, _h) = rig(data.path(), &table);
        let agent = AgentId::new();
        history(&rt, data.path(), &agent, &[1], 1);
        let marker = format!("{}/1/test", agent.as_str());
        table.add(30, 1, 30, 30, 40, Some(&[("FAKE_SESSION", "s-kept")]));
        table.add(31, 1, 31, 31, 41, Some(&[(wl::MARKER, marker.as_str())]));
        let (id, target) = if action == "close" {
            (ActionId("close:c1".into()), SweepTarget::Marker { agent: agent.clone(), generation: 1 })
        } else {
            (ActionId::launch(&agent, 2), SweepTarget::Before { agent: agent.clone(), generation: 2 })
        };
        assert!(took(&rt, data.path(), &id, &target, 31), "{action}: our marker");
        let o = outcome(data.path(), &id);
        assert!(!["ended", "alive", "unverifiable"].iter().any(|l| pids(&o, l).contains(&30)), "{action}: no marker of ours: {o}");
        assert!(o["incomplete"].as_array().is_none_or(Vec::is_empty), "{action}: nothing said of what it could not read: {o}");
    }
}

/// A start that recorded no harness, past its young bound, whose marker no process shows while
/// a process could not be read: not known to run, only unsure, and looked at again (P2-1 of
/// the code review). A process that shows it: it runs.
#[test]
fn an_unrecorded_start_with_no_match_and_an_unread_process_is_unsure_not_running() {
    use crate::agents::runtime::{Observed, Unknown};
    let data = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _h) = rig(data.path(), &table);
    let agent = AgentId::new();
    launched(&rt, &agent, 1);
    let dir = rt.dir(&agent);
    let made = std::fs::File::create(dir.join(wl::HARNESS_FILE)).unwrap();
    made.set_modified(std::time::SystemTime::now() - Duration::from_secs(60)).unwrap();
    table.add(300, 1, 300, 300, 20, Some(&[("PATH", "/bin")]));
    table.failing_env(300);
    assert_eq!(rt.unrecorded(&agent, 1, &dir, &table), Observed::NotKnown(Unknown::Unsure));
    let marker = format!("{agent}/1/test");
    table.add(301, 1, 301, 301, 21, Some(&[(wl::MARKER, marker.as_str())]));
    assert_eq!(rt.unrecorded(&agent, 1, &dir, &table), Observed::NotKnown(Unknown::Runs));
}

#[test]
fn the_harness_gets_the_full_grace_after_term_returns() {
    let d = tempfile::tempdir().unwrap();
    let table = Scripted::new(BOOT);
    let (rt, _) = rig(d.path(), &table);
    let agent = AgentId::new();
    let id = workriver_sidecar::process::Identity { pid: 201, start: 21, boot: BOOT.into() };
    table.add(id.pid, 1, id.pid, id.pid, id.start, Some(&[]));
    table.edit(id.pid, |p| p.dies_at = None);

    let clock = Arc::new(std::sync::Mutex::new(Instant::now()));
    let look = || rt.grace(&agent, 1, &id, &table, || *lock(&clock));
    look();
    *lock(&clock) += rt.s.bounds.harness_term;
    let sending = clock.clone();
    table.at("signal 201", Box::new(move |_, _| *lock(&sending) += Duration::from_millis(300)));
    look();
    assert_eq!(table.sends_to(id.pid), [libc::SIGTERM]);
    *lock(&clock) += rt.s.bounds.harness_kill - Duration::from_nanos(1);
    look();
    assert_eq!(table.sends_to(id.pid), [libc::SIGTERM]);
    *lock(&clock) += Duration::from_nanos(1);
    look();
    assert_eq!(table.sends_to(id.pid), [libc::SIGTERM, libc::SIGKILL]);
}

#[test]
fn process_target_rechecks_the_listed_identity_before_signalling() {
    for change in ["pid","boot","start","marker","agent","tag","fence","none"] {
        let data = tempfile::tempdir().unwrap();
        let table = Scripted::new(BOOT);
        let (rt,_h) = rig(data.path(),&table);
        let agent = AgentId::new();
        launched(&rt,&agent,1);
        let tag = if change == "tag" { "other" } else { "test" };
        let marker = format!("{agent}/1/{tag}");
        table.add(77,1,77,77,123,Some(&[(wl::MARKER,&marker)]));
        let mut e = leftover(&agent,77,123,1,1);
        match change {
            "pid" => e.pid += 1,
            "boot" => e.boot.push('x'),
            "start" => e.start += 1,
            "marker" => e.found = Found::Marker(format!("{}={agent}/1/other",wl::MARKER)),
            "agent" => e.agent = AgentId::new(),
            "tag" => e.found = Found::Marker(format!("{}={marker}",wl::MARKER)),
            "fence" => e.fence = None,
            _ => {}
        }
        run(&rt,&ActionId("order:test".into()),&SweepTarget::Processes(vec![e]));
        let sent = table.sends_to(77);
        assert_eq!(!sent.is_empty(),change=="none","{change}: {sent:?}");
    }
}

#[test]
fn read_the_right_machine_never_lists_a_linked_directory() {
    for parent in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let (rt, _h) = rig(data.path(), &Scripted::new(BOOT));
        let agents = data.path().join("agents");
        let id = AgentId::new();
        if parent {
            std::fs::create_dir(other.path().join(id.as_str())).unwrap();
            std::os::unix::fs::symlink(other.path(), &agents).unwrap();
        } else {
            std::fs::create_dir_all(&agents).unwrap();
            std::os::unix::fs::symlink(other.path(), rt.dir(&id)).unwrap();
        }
        assert!(rt.processes().is_err(), "linked parent: {parent}");
        assert!(!rt.dir(&id).join("lock").exists());
    }
}
