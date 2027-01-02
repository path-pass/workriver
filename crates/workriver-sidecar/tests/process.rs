//! The sidecar as a real process (sidecar.md 14.1, N2.1): kills at each step of the record
//! with a fail point named in the environment, a stop and a close acting when read,
//! the instance lock, and the file read after its writer was killed mid-write.
//!
//! This binary has a main of its own (`harness = false`): it re-executes itself as the fake
//! harness (`--fake-harness`), as the sidecar (`--host <dir>`, the loop of
//! `workriver_sidecar::host` with the fake adapter) and as a writer to kill (`--writer
//! <file>`), so that libtest writes nothing into the fake harness's output. Every test makes
//! its own directories, data and daemon endpoint; nothing outside them is read or touched.
//! `cargo test --test process -- <part of a name>` runs the matching tests only.

mod common;


use std::collections::HashSet;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::daemon::{Daemon, Got};
use common::*;
use serde_json::{Value, json};
use workriver_sidecar::core::Input;
use workriver_sidecar::file::{EntryKind, EntryResult, EntryWrite, Page, Read, Reader, Row, Tx, Writer};
use workriver_sidecar::launch::{AGENT_TOKEN, SIDECAR_TOKEN};
use workriver_sidecar::protocol::{EntryState, FromDaemon, Given, Live, ToDaemon, TurnHow};

const TOKEN: &str = "sidecar-token-for-tests";
const WAIT: Duration = Duration::from_secs(10);

// ---- the roles this binary plays --------------------------------------------------------

/// Opens `path` as the sidecar does, commits one transaction of 200 rows, then inserts 200
/// more inside a transaction, says so by making `barrier`, and waits there to be killed.
fn writer(path: &Path, barrier: &Path) -> i32 {
    let (mut w, loaded) = Writer::open(path, 1).unwrap();
    let mut seq = loaded.head;
    let mut rows = |n: usize| {
        (0..n)
            .map(|_| {
                seq += 1;
                Row { seq, generation: 1, turn: 0, kind: "delta".into(), at: "t".into(), body: json!({"text": "x".repeat(2000)}), raw: None }
            })
            .collect::<Vec<_>>()
    };
    w.commit(&Tx { entries: vec![], rows: rows(200) }).unwrap();
    drop(w);
    // The same pragmas as the writer, and a transaction left open in the middle.
    let c = rusqlite::Connection::open(path).unwrap();
    c.pragma_update(None, "journal_mode", "WAL").unwrap();
    c.pragma_update(None, "synchronous", "FULL").unwrap();
    c.execute_batch("BEGIN IMMEDIATE").unwrap();
    for r in rows(200) {
        c.execute("INSERT INTO event(seq, generation, turn, kind, at, body) VALUES (?1, 1, 0, 'delta', 't', ?2)", rusqlite::params![r.seq as i64, r.body.to_string()]).unwrap();
    }
    std::fs::write(barrier, b"in the transaction").unwrap();
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

// ---- helpers ----------------------------------------------------------------------------

struct Instance {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    test_tree: bool,
}

impl Instance {
    /// An instance directory (mode 700) with its `launch.json` for `daemon`.
    fn new(generation: u32, daemon: &str) -> Instance {
        let tmp = output_dir();
        let dir = tmp.path().join("agents").join(AGENT);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let me = std::env::current_exe().unwrap();
        let mut l = launch(generation, &me, daemon, tmp.path());
        // A tag of this instance's own: what a close finds by its marker is this test's alone,
        // whatever else runs on the machine.
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() as u64;
        l.marker = format!("{AGENT}/{generation}/{:012x}", ((std::process::id() as u64) << 30 | nanos) & 0xffff_ffff_ffff);
        std::fs::write(dir.join("launch.json"), serde_json::to_vec(&l).unwrap()).unwrap();
        // This test's process is the daemon: named in the data directory's lock (2.1), as a
        // daemon names itself, so that what a close looks for can drop it (6.0, A2).
        let path = tmp.path().join("lock");
        let lock = workriver_sidecar::host::lock::open_file(&path).unwrap();
        workriver_sidecar::host::lock::Holder::me(None).unwrap().write(&lock, &path).unwrap();
        Instance { _tmp: tmp, dir, test_tree: false }
    }

    fn in_test_tree(daemon: &str) -> Instance {
        Instance { test_tree: true, ..Self::new(1, daemon) }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("output.sqlite")
    }

    fn spawn(&self, fail: Option<&str>) -> Started {
        self.spawn_with(TOKEN, fail)
    }

    /// A sidecar whose harness starts a member of its group at once (`member` names it).
    fn spawn_member(&self, fail: Option<&str>) -> Started {
        let mut s = self.spawn_cmd(TOKEN, fail);
        s.env("FAKE_MEMBER", self.dir.join("member"));
        Started::sidecar(s.spawn().unwrap(), &self.dir)
    }

    fn spawn_with(&self, token: &str, fail: Option<&str>) -> Started {
        Started::sidecar(self.spawn_cmd(token, fail).spawn().unwrap(), &self.dir)
    }

    fn spawn_cmd(&self, token: &str, fail: Option<&str>) -> Command {
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("sidecar.log")).unwrap();
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.arg("--host")
            .arg(&self.dir)
            .env(SIDECAR_TOKEN, token)
            .env(AGENT_TOKEN, "agent-token")
            .env("FAKE_LOG", self.dir.join("harness.log"))
            .env("FAKE_GATE", self.file())
            .env("FAKE_STOP", self.dir.join("stop"))
            .env_remove(workriver_sidecar::host::FAIL)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        if self.test_tree {
            c.arg("--test-tree").arg(std::process::id().to_string());
        }
        if let Some(f) = fail {
            c.env(workriver_sidecar::host::FAIL, f);
        }
        c
    }

    /// The harness's process, as `harness.json` names it.
    fn harness_pid(&self) -> Option<u32> {
        self.harness().map(|h| h.0)
    }

    /// The harness's pid and start time, as harness.json names them.
    fn harness(&self) -> Option<(u32, u64)> {
        let v: Value = serde_json::from_slice(&std::fs::read(self.dir.join("harness.json")).ok()?).ok()?;
        Some((u32::try_from(v["pid"].as_u64()?).ok()?, v["start"].as_u64()?))
    }

    /// The first listing must include even the processes whose absence from the outcome
    /// we assert. Each later listing must show every target still alive at that look.
    fn check_tree(&self, child: &Started, targets: &[(u32, u64)]) {
        let log = std::fs::read_to_string(self.dir.join("sidecar.log")).unwrap();
        type Pairs = Vec<(u32, u64)>;
        let mut listings = log.lines().filter_map(|line| line.strip_prefix("test tree "))
            .map(|line| serde_json::from_str::<(Pairs, Pairs)>(line).unwrap());
        let (seen, _) = listings.next().expect("the host did not list the test tree");
        for pid in [std::process::id(), child.id()] {
            assert!(seen.iter().any(|&(p, _)| p == pid), "missing {pid} in {seen:?}");
        }
        for target in targets {
            assert!(seen.contains(target), "missing {target:?} in {seen:?}");
        }
        assert_eq!(seen.len(), targets.len() + 2, "{seen:?}");
        for (i, (rows, gone)) in listings.enumerate() {
            let missing: Vec<_> = targets.iter()
                .filter(|pair| !rows.contains(pair) && !gone.contains(pair))
                .collect();
            assert!(missing.is_empty(), "listing {} lacks live {missing:?}: {rows:?}, first: {seen:?}, targets: {targets:?}", i + 1);
        }
    }

    /// Every row of the file, page by page.
    fn rows(&self) -> Vec<Row> {
        let rd = Reader::open(&self.file()).unwrap();
        let mut rows: Vec<Row> = Vec::new();
        loop {
            let after = rows.last().map_or(0, |r| r.seq);
            let page: Vec<Row> = rd.page(Page::After(after), 500).unwrap().items.into_iter().filter_map(|i| i.row().cloned()).collect();
            if page.is_empty() {
                return rows;
            }
            rows.extend(page);
        }
    }

    /// What the harness itself received: one entry a line, whole or cut short, with its size.
    fn received(&self) -> Vec<(bool, usize, String)> {
        // The harness may still be appending the last line, even in the middle of a field.
        let log = std::fs::read(self.dir.join("harness.log")).unwrap_or_default();
        let Some(end) = log.iter().rposition(|&b| b == b'\n') else { return Vec::new() };
        std::str::from_utf8(&log[..=end]).unwrap()
            .lines()
            .map(|l| {
                let mut p = l.splitn(3, ' ');
                (p.next() == Some("whole"), p.next().unwrap().parse().unwrap(), p.next().unwrap_or_default().to_owned())
            })
            .collect()
    }

    fn prompts_received(&self) -> usize {
        self.received().iter().filter(|(whole, _, head)| *whole && head.contains("\"t\":\"prompt\"")).count()
    }
}

/// A process a test started, ended and reaped when it is dropped, whether the test passed or
/// failed: a sidecar whose test failed would otherwise go on without a daemon (2.5: it
/// reconnects without limit) and keep its harness. **What the test holds it ends by its
/// handle (the sidecar); what it cannot hold it ends through that process's own stop
/// channel, never by a number**: the fake harness, and the member of its group, watch the
/// file `stop` of the instance directory. Their identities are recorded as their creator
/// read them while it held them (the harness: as `harness.json` names it while it is this
/// sidecar's child; the member: as the harness wrote it), and each is checked gone after
/// the test.
struct Started {
    child: Child,
    dir: Option<PathBuf>,
    /// Its harness (pid and start time), once verified as this sidecar's own child while the
    /// sidecar lived.
    harness: Option<(u32, u64)>,
}

impl Started {
    fn of(child: Child) -> Started {
        Started { child, dir: None, harness: None }
    }

    fn sidecar(child: Child, dir: &Path) -> Started {
        Started { child, dir: Some(dir.to_path_buf()), harness: None }
    }

    /// A sidecar started where another holds the lock, to be refused it: it makes no harness,
    /// and the directory's `harness.json` and stop channel are the owner's, so its guard takes
    /// nothing of the directory and ends its own child alone.
    fn refused(mut self) -> Started {
        self.dir = None;
        self
    }

    /// Takes the harness as `harness.json` names it, the record of the sidecar that made it,
    /// written while it held it: checked gone after the test, never signalled. No file: no
    /// harness was made yet. A file that cannot be read or makes no sense: a process the
    /// test cannot identify, which fails it.
    fn own(&mut self) {
        let Some(dir) = &self.dir else { return };
        let path = dir.join("harness.json");
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => return unknown(format!("{} cannot be read: {e}", path.display())),
        };
        let named = serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| Some((u32::try_from(v["pid"].as_u64()?).ok()?, v["start"].as_u64()?)));
        match named {
            Some(h) => self.harness = Some(h),
            None => unknown(format!("{} names no process: {}", path.display(), String::from_utf8_lossy(&bytes))),
        }
    }
}

impl std::ops::Deref for Started {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.child
    }
}

impl std::ops::DerefMut for Started {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        self.own();
        let mut theirs = Vec::new();
        if let Some(dir) = &self.dir {
            // The stop channel of the harness and of the member of its group.
            let _ = std::fs::write(dir.join("stop"), "");
            theirs.extend(self.harness);
            // The member of its group, as the harness wrote it while it held it: none written,
            // none made; one that cannot be read, or without its start, cannot be identified.
            let path = dir.join("member");
            match std::fs::read_to_string(&path) {
                Ok(t) => {
                    let mut w = t.split_whitespace();
                    match (w.next().and_then(|p| p.parse().ok()), w.next().and_then(|s| s.parse().ok())) {
                        (Some(pid), Some(start)) => theirs.push((pid, start)),
                        _ => unknown(format!("{} names no identity: {t:?}", path.display())),
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => unknown(format!("{} cannot be read: {e}", path.display())),
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        for (pid, start) in theirs {
            made(pid, start);
            let until = Instant::now() + WAIT;
            while System.row(pid).ok().flatten().is_some_and(|r| r.start == start && !r.exited) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn exits(child: &mut Started, within: Duration) -> Option<ExitStatus> {
    child.own();
    let until = Instant::now() + within;
    while Instant::now() < until {
        if let Some(s) = child.try_wait().unwrap() {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// Whether `pid` runs, by the table: signal 0 also finds one that ended and is not reaped yet.
fn alive(pid: u32) -> bool {
    System.row(pid).unwrap_or_else(|e| panic!("{pid} cannot be checked: {e}")).is_some_and(|r| !r.exited)
}

fn gone_soon(pid: u32) -> bool {
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn hello(d: &mut Daemon) {
    d.frame(WAIT, |f| matches!(f, ToDaemon::Hello(_))).expect("hello");
}

/// `hello`, then the first `give` with `deliveries` and `events {after: 0}`.
fn bind(d: &mut Daemon, deliveries: Vec<Given>) {
    hello(d);
    d.send(&FromDaemon::Give { deliveries });
    d.send(&FromDaemon::Events { after: 0 });
}

/// The harness up, and its start recorded.
fn up(d: &mut Daemon) {
    let Some(ToDaemon::State { seq, .. }) = d.frame(WAIT, |f| matches!(f, ToDaemon::State { state: Live::Idle, session: Some(_), .. })) else { panic!("the harness up") };
    d.send(&FromDaemon::Recorded { seq });
}

/// The first statement of entry `id` in a state `state` holds, as its word.
fn stated(d: &mut Daemon, id: &str, state: fn(&EntryState) -> bool) -> String {
    match d.frame(WAIT, |f| matches!(f, ToDaemon::Entry(e) if e.id == id && state(&e.state))) {
        Some(ToDaemon::Entry(e)) => word(&e),
        other => panic!("no statement of {id} in that state: {other:?}\n{:?}", d.log),
    }
}

/// How entry `id` ended, as the sidecar stated it.
fn ended(d: &mut Daemon, id: &str) -> String {
    stated(d, id, |s| matches!(s, EntryState::Ended { .. }))
}

/// Entry `id` as the file has it: its state's word (`todo`, `begun`, or the result, with its
/// reason for `not_done`); none when the file has no such entry.
fn kept(path: &Path, id: &str) -> Option<String> {
    let c = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let row = c.query_row("SELECT state, result, reason FROM entry WHERE id = ?1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)));
    match row {
        Ok((_, Some(result), Some(reason))) => Some(format!("{result}:{reason}")),
        Ok((_, Some(result), None)) => Some(result),
        Ok((state, None, _)) => Some(state),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => panic!("{e}"),
    }
}

/// Waits until the harness has said the echo of `id`: it read the message and ran it.
fn echoed(i: &Instance, id: &str) {
    use workriver_sidecar::file::Read;
    let path = i.file();
    let reader = Reader::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let said = || {
        let page = reader.read(&Read { raw: true, ..Read::page(Page::After(0), 1000) }).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        page.items.iter().filter_map(|x| x.row()?.raw.as_ref()).any(|raw| {
            let line = String::from_utf8_lossy(raw);
            line.contains(r#""t":"echo""#) && line.contains(id)
        })
    };
    let until = Instant::now() + WAIT;
    while !said() {
        assert!(Instant::now() < until, "the harness never echoed {id}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The `seq` of each of the first `n` requests the sidecar reported, in order.
fn asked(d: &mut Daemon, n: usize) -> Vec<u64> {
    let until = Instant::now() + WAIT;
    loop {
        d.drain();
        let seqs: Vec<u64> = d.frames().iter().filter_map(|f| match f {
            ToDaemon::PendingAdded(a) => Some(a.seq),
            _ => None,
        }).collect();
        if seqs.len() >= n {
            return seqs[..n].to_vec();
        }
        assert!(Instant::now() < until, "{} of {n} requests reported", seqs.len());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// An answer of the one long option to each of `seqs`, `order:a<k>`.
fn long_answers(seqs: &[u64]) -> Vec<Given> {
    let option = workriver_sidecar::testing::program::long_option();
    seqs.iter().enumerate().map(|(k, seq)| Given { no: k as i64, ..answer(&format!("order:a{k}"), 1, *seq, &option) }).collect()
}

/// Waits until entry `id` is no longer to do in the file.
fn begun_in_file(i: &Instance, id: &str) {
    let until = Instant::now() + WAIT;
    while kept(&i.file(), id).is_none_or(|k| k == "todo") {
        assert!(Instant::now() < until, "{id} was never begun");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn kill(child: &mut Started, sig: i32) {
    child.own();
    // Only while it is not reaped: its pid is still its own.
    if child.try_wait().unwrap().is_none() {
        // SAFETY: signals one child of this process, not reaped.
        unsafe { libc::kill(child.id() as i32, sig) };
    }
}

/// Whether the process recorded as `pid` and `start` is still there; one that cannot be
/// read fails the test.
fn still(pid: u32, start: u64) -> bool {
    System.row(pid).unwrap_or_else(|e| panic!("{pid} cannot be checked: {e}")).is_some_and(|r| r.start == start && !r.exited)
}

// ---- the tests --------------------------------------------------------------------------

/// Keep the writer between fields, then just before the newline, while the test reads.
fn the_harness_log_is_read_only_through_its_last_newline() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let i = Instance { dir: tmp.path().to_owned(), _tmp: tmp, test_tree: false };
    let mut log = std::fs::File::create(i.dir.join("harness.log")).unwrap();
    log.write_all(b"whole 1 x\ncut ").unwrap();
    assert_eq!(heads(&i), [(true, "x".into())]);
    log.write_all(b"42 drained").unwrap();
    assert_eq!(heads(&i), [(true, "x".into())]);
    log.write_all(b"\n").unwrap();
    assert_eq!(i.received(), [(true, 1, "x".into()), (false, 42, "drained".into())]);
}

/// The order of 4.2 and R5 under a kill at each step: the real sidecar killed (SIGKILL) at a
/// fail point of the entry of its first message; its file says how far the entry went, its
/// harness goes with it, and the harness has the message's bytes only from its `begun` on.
/// The next start ends what was begun `unknown` and goes on with what is to do (R7).
fn a_kill_at_each_step_leaves_the_record_of_that_step() {
    let cases: [(&str, Option<&str>); 6] = [
        ("before:todo", None),
        ("after:todo", Some("todo")),
        ("after:begun", Some("begun")),
        ("after:write", Some("begun")),
        ("before:ended", Some("begun")),
        ("after:ended", Some("effect")),
    ];
    for (point, want) in cases {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = i.spawn(Some(point));
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "reply")] });
        let status = exits(&mut child, WAIT).unwrap_or_else(|| panic!("{point}: the sidecar was not killed"));
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGKILL), "{point}");
        assert_eq!(kept(&i.file(), "prompt:m1/human").as_deref(), want, "{point}");
        let pid = i.harness_pid().expect("harness.json names the harness");
        assert!(gone_soon(pid), "{point}: the harness outlived its sidecar");
        // What the harness itself received: nothing before the write, the prompt from it on.
        let written = matches!(point, "after:write" | "before:ended" | "after:ended");
        assert_eq!(i.prompts_received(), usize::from(written), "{point}: {:?}", i.received());
        // The next start of the agent, on the same file.
        let mut r = Rig::on(&i.file(), 2);
        r.step(Input::Connected);
        let next = want.map(|w| if w == "begun" { "unknown" } else { w });
        assert_eq!(r.kept("prompt:m1/human").map(|k| k.0).as_deref(), next, "{point}");
    }
}

/// One effect for a delivery given twice, by its id, with the real process (R3, N1).
fn a_delivery_given_twice_is_written_once() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    let m = prompt("prompt:m1/human", 1, "reply");
    d.send(&FromDaemon::Give { deliveries: vec![m.clone()] });
    d.send(&FromDaemon::Give { deliveries: vec![m.clone()] });
    d.send(&FromDaemon::Give { deliveries: vec![m] });
    assert_eq!(ended(&mut d, "prompt:m1/human"), "effect");
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).unwrap();
    // The harness's own count, after the turn it answered.
    assert_eq!(i.prompts_received(), 1, "{:?}", i.received());
    assert_eq!(i.rows().iter().filter(|r| r.kind == "prompt").count(), 1);
    kill(&mut child, libc::SIGTERM);
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

fn a_stop_and_a_close_act_when_read() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "hold")] });
    stated(&mut d, "prompt:m1/human", |s| *s == EntryState::Begun);
    // The turn runs until something stops it: the stop does, when read.
    d.send(&FromDaemon::Give { deliveries: vec![stop("order:o1", 1, 1)] });
    assert_eq!(ended(&mut d, "order:o1"), "effect");
    match d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })) {
        Some(ToDaemon::TurnEnded { how: TurnHow::Interrupted, .. }) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(ended(&mut d, "prompt:m1/human"), "not_done:no_output");
    // A close in the middle of a turn, with a message behind it in the same `give`.
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m2/human", 2, "hold")] });
    stated(&mut d, "prompt:m2/human", |s| *s == EntryState::Begun);
    let harness = i.harness_pid().unwrap();
    d.send(&FromDaemon::Give { deliveries: vec![close(1), prompt("prompt:m3/human", 3, "quick")] });
    match d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })) {
        Some(ToDaemon::Closed { outcome, .. }) => assert!(outcome.ended.iter().any(|p| p.pid == harness), "{outcome:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    assert!(!alive(harness));
    for (id, want) in [("prompt:m2/human", "unknown"), ("prompt:m3/human", "todo"), ("close:c1", "effect")] {
        assert_eq!(kept(&i.file(), id).as_deref(), Some(want), "{id}");
    }
    assert_eq!(i.rows().iter().filter(|r| r.kind == "prompt").count(), 2);
}

fn a_close_in_the_first_give_starts_no_harness() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![close(1), prompt("prompt:m1/human", 1, "quick")]);
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    assert!(!i.dir.join("harness.json").exists());
    assert_eq!(stated(&mut d, "prompt:m1/human", |s| *s == EntryState::Todo), "todo");
    assert_eq!(kept(&i.file(), "prompt:m1/human").as_deref(), Some("todo"), "the agent's next start has it");
}

/// The frames as the fixtures have them, sent as they are: an empty `give` binds; a delivery
/// of a kind this build does not have ends `cannot_read`; `give.json` closes, and settles what
/// it gives with the close.
fn the_fixture_frames_drive_a_real_sidecar() {
    let fixture = |side: &str, name: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/__fixtures__/frames").join(side).join(format!("{name}.json"))).unwrap();
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(2, &d.url);
    let mut child = i.spawn(None);
    hello(&mut d);
    d.send_text(&fixture("from_daemon", "give_empty"));
    // A new generation's position is 0 (3.5); the fixture's `events` names another.
    d.send(&FromDaemon::Events { after: 0 });
    up(&mut d);
    d.send_text(&fixture("give", "unknown_kind"));
    assert_eq!(ended(&mut d, "order:o20"), "not_done:cannot_read");
    d.send_text(&fixture("from_daemon", "give"));
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    for (id, want) in [("close:c4", "effect"), ("order:o7", "not_done:turn_ended"), ("order:o8", "not_done:request_ended"), ("prompt:m12/manager", "unknown"), ("prompt:m13/019b76df-1027-7003-9e2d-990293127cf3", "taken_back")] {
        assert_eq!(kept(&i.file(), id).as_deref(), Some(want), "{id}");
    }
}

fn a_refused_token_with_no_harness_exits() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn_with("another-token", None);
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::core::EXIT_UNAUTHORIZED));
    assert!(d.wait(Duration::from_millis(100), |g| matches!(g, Got::Refused)).is_some());
    assert!(!i.dir.join("harness.json").exists());
}

/// The lock, once (2.3; 6.0, B1): a sidecar born holding it (the descriptor handed over, as
/// the daemon does) names itself in the lock's file and keeps it alone once its giver's copy
/// is closed; one handed a descriptor of another file, or started by hand on a lock another
/// holds, exits with 75 at once, having done nothing. A second sidecar of a running one is
/// refused the same way.
fn a_sidecar_takes_its_lock_once_and_only_its_own() {
    use workriver_sidecar::host::lock::{Holder, try_once};
    let hold = |path: &Path| {
        let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).unwrap();
        // SAFETY: `f` owns the descriptor.
        assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
        f
    };
    // Handed over: the child inherits this one descriptor, cleared to stay open at its exec.
    let handed = |i: &Instance, f: &std::fs::File| {
        let fd = f.as_raw_fd();
        let mut c = i.spawn_cmd(TOKEN, None);
        c.arg("--lock-fd").arg(fd.to_string());
        // SAFETY: fcntl between fork and exec, no allocation.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut c, move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Started::sidecar(c.spawn().unwrap(), &i.dir)
    };
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let f = hold(&i.dir.join("lock"));
        let mut child = handed(&i, &f);
        drop(f);
        bind(&mut d, vec![]);
        up(&mut d);
        let named = Holder::read(&i.dir.join("lock")).expect("the sidecar named itself in the lock's file");
        assert_eq!((named.pid, named.generation), (child.id(), Some(1)));
        assert_eq!(Some(named.start), workriver_sidecar::process::start(child.id()));
        assert!(matches!(try_once(&i.dir), Err(workriver_sidecar::host::lock::Refused::Held)), "the giver's copy closed, the sidecar holds it");
        kill(&mut child, libc::SIGTERM);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
        assert!(try_once(&i.dir).is_ok(), "free after its holder's exit");
    }
    {
        // Who holds it cannot be written (a descriptor of the lock opened for reading only):
        // whole or not at all, it exits with 78 before it connects or starts anything.
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        drop(hold(&i.dir.join("lock")));
        let f = std::fs::File::open(i.dir.join("lock")).unwrap();
        // SAFETY: `f` owns the descriptor.
        assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
        let mut child = handed(&i, &f);
        drop(f);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_LAUNCH));
        assert!(std::fs::read_to_string(i.dir.join("sidecar.log")).unwrap().contains("cannot be written"));
        assert!(d.wait(Duration::ZERO, |g| matches!(g, Got::Connected(_))).is_none(), "no connection");
        assert!(!i.dir.join("harness.json").exists() && !i.dir.join("harness.log").exists(), "no harness started");
        assert!(try_once(&i.dir).is_ok(), "the lock free afterwards");
    }
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        // The lock's file is there; the descriptor handed over is another's.
        std::fs::write(i.dir.join("lock"), "").unwrap();
        let other = hold(&i.dir.join("other"));
        let started = Instant::now();
        let mut child = handed(&i, &other);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_LOCKED), "a descriptor of another file");
        assert!(started.elapsed() < Duration::from_millis(1500), "nothing tried twice");
        assert!(std::fs::read_to_string(i.dir.join("sidecar.log")).unwrap().contains("is not"));
        assert!(d.wait(Duration::ZERO, |g| matches!(g, Got::Connected(_))).is_none());
        assert!(!i.file().exists());
    }
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let _f = hold(&i.dir.join("lock"));
        let started = Instant::now();
        let mut child = i.spawn(None);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_LOCKED), "started by hand on a lock another holds");
        assert!(started.elapsed() < Duration::from_millis(1500), "nothing tried twice");
        assert!(d.wait(Duration::ZERO, |g| matches!(g, Got::Connected(_))).is_none());
        assert!(!i.file().exists());
    }
    // A second sidecar of a running one.
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut first = i.spawn(None);
        bind(&mut d, vec![]);
        up(&mut d);
        let (harness, start) = i.harness().expect("the owner's harness");
        // The owner's files, as they are before the second starts: what it was given, what it
        // made, who holds the lock; and no stop asked of its harness.
        let files = |i: &Instance| ["launch.json", "harness.json", "lock"].map(|f| std::fs::read(i.dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}")));
        let before = files(&i);
        assert!(!i.dir.join("stop").exists());
        let mut second = i.spawn(None).refused();
        assert_eq!(exits(&mut second, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_LOCKED));
        assert_eq!(d.connections(), 1);
        assert!(files(&i) == before, "the refused sidecar changed the owner's launch.json, harness.json or lock");
        assert!(!i.dir.join("stop").exists(), "the refused sidecar asked the owner's harness to stop");
        // The refused one is let go while the owner runs: the owner's harness is not its. Alive
        // by its identity and not exited (a harness that exited and is not reaped yet is no
        // live one).
        drop(second);
        let runs = System.row(harness).ok().flatten().is_some_and(|r| r.start == start && !r.exited);
        assert!(runs, "the refused sidecar's guard ended the owner's harness");
        assert!(files(&i) == before && !i.dir.join("stop").exists(), "the refused sidecar's guard changed the owner's files");
        kill(&mut first, libc::SIGTERM);
        assert_eq!(exits(&mut first, WAIT).and_then(|s| s.code()), Some(0));
    }
}

fn a_new_generation_of_a_real_sidecar_sends_no_row_of_an_earlier_one() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(2, &d.url);
    // Generation 1 in the same file, ended by its harness's death (`stopped`); the core's
    // test of the same name also has a generation that closed.
    {
        let mut r = Rig::on(&i.file(), 1);
        r.up();
        r.step(workriver_sidecar::core::Input::Ended { reason: Some("gone".into()), group: Default::default(), unlisted: false, left: std::time::Duration::from_secs(5), leader_gone: true });
    }
    let head = Reader::open(&i.file()).unwrap().head().unwrap();
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![close(2)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    exits(&mut child, WAIT).unwrap();
    let frames = d.frames();
    assert_eq!(frames.iter().filter(|f| matches!(f, ToDaemon::Stopped { .. })).count(), 0, "{frames:?}");
    assert_eq!(frames.iter().filter(|f| matches!(f, ToDaemon::Closed { .. })).count(), 1);
    assert!(frames.iter().filter_map(ToDaemon::seq).all(|s| s > head));
    match frames.first() {
        Some(ToDaemon::Hello(h)) => assert_eq!(h.head, head),
        other => panic!("{other:?}"),
    }
}

/// The file opened read-only after its writer was killed (SIGKILL) inside a transaction
/// (the writer says when it is there); a reader that holds no transaction open lets the
/// writer's successor go on.
fn the_file_is_read_after_its_writer_is_killed_mid_write() {
    let tmp = output_dir();
    let path = tmp.path().join("output.sqlite");
    for round in 0..3 {
        let barrier = tmp.path().join(format!("barrier{round}"));
        let before = if round == 0 { 0 } else { Reader::open(&path).unwrap().head().unwrap() };
        let mut child = Started::of(Command::new(std::env::current_exe().unwrap()).arg("--writer").arg(&path).arg(&barrier).stdout(Stdio::null()).spawn().unwrap());
        let until = Instant::now() + WAIT;
        while !barrier.exists() {
            assert!(Instant::now() < until, "the writer never reached its transaction");
            std::thread::sleep(Duration::from_millis(5));
        }
        kill(&mut child, libc::SIGKILL);
        child.wait().unwrap();
        let reader = Reader::open(&path).expect("opened read-only after the kill");
        let mut seqs = Vec::new();
        let mut after = 0;
        loop {
            let page = reader.page(Page::After(after), 500).unwrap().items;
            let Some(last) = page.last() else { break };
            after = last.seq();
            seqs.extend(page.iter().map(|r| r.seq()));
        }
        let head = reader.head().unwrap();
        // The committed transaction whole, the one cut by the kill not at all.
        assert_eq!(head, before + 200, "round {round}");
        assert_eq!(seqs.len() as u64, head, "round {round}: the committed rows, whole");
        assert!(seqs.windows(2).all(|w| w[0] + 1 == w[1]));
        // The reader stays open; a writer opens the file again, commits, and checkpoints.
        let (mut w, loaded) = Writer::open(&path, 1).unwrap();
        assert_eq!(loaded.head, head);
        w.commit(&Tx { entries: vec![], rows: vec![Row { seq: head + 1, generation: 1, turn: 0, kind: "delta".into(), at: "t".into(), body: json!({}), raw: None }] }).unwrap();
        let busy: i64 = rusqlite::Connection::open(&path).unwrap().query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0)).unwrap();
        assert_eq!(busy, 0, "round {round}: a reader held a transaction");
        assert_eq!(reader.head().unwrap(), head + 1);
        drop(w);
        rusqlite::Connection::open(&path).unwrap().execute("DELETE FROM event WHERE seq = ?1", [head as i64 + 1]).unwrap();
    }
}

/// A close is a fence at the harness itself: nothing that was not in its pipe when the file
/// first said the close was read reaches it, a write blocked on the full pipe included. The
/// sidecar is held right after that commit (`pause:close`); the harness, which read nothing
/// until the close was in the file, takes whatever reaches it in that moment.
fn nothing_reaches_the_harness_after_its_close_was_read() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(Some("pause:close"));
    bind(&mut d, vec![]);
    up(&mut d);
    // The harness ends a turn and then reads nothing until the close is in the file.
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "gate")] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the first turn's end");
    // A prompt larger than any pipe: its write blocks; then the close.
    let big = "b".repeat(400_000);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m2/human", 2, &big)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::State { state: Live::Working, turn: 2, .. })).expect("the large prompt written");
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    let until = Instant::now() + WAIT;
    let drained = loop {
        if let Some((_, n, _)) = i.received().into_iter().find(|(_, _, head)| head == "drained") {
            break n;
        }
        assert!(Instant::now() < until, "the harness never saw the close in the file");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(drained < 400_000, "the harness took {drained} bytes after the close was in the file");
    std::fs::write(i.dir.join("resume"), b"").unwrap();
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(kept(&i.file(), "prompt:m2/human").as_deref(), Some("unknown"));
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    // It never received the large prompt whole.
    let got = i.received();
    assert!(!got.iter().any(|(whole, size, _)| *whole && *size > 300_000), "{got:?}");
}

/// The forced end of a close fires by its deadline whatever the harness does: here it
/// ignores TERM, outlives its input and writes a line every 5 ms.
fn a_close_ends_by_its_deadline_whatever_the_harness_does() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "chatty")] });
    echoed(&i, "prompt:m1/human");
    let harness = i.harness_pid().unwrap();
    let asked = Instant::now();
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    let took = asked.elapsed();
    assert!(took < workriver_sidecar::host::CLOSE_ALL + Duration::from_secs(1), "the close took {took:?}");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    assert!(gone_soon(harness), "the harness that ignored TERM outlived the forced end");
}

/// A harness that closes its own input: the next write fails, and the sidecar ends it and
/// says so, the message it wrote `unknown`.
fn a_harness_that_closes_its_input_is_ended() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "closein")] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the turn's end");
    std::thread::sleep(Duration::from_millis(100));
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m2/human", 2, "quick")] });
    match d.frame(WAIT, |f| matches!(f, ToDaemon::Stopped { .. })) {
        Some(ToDaemon::Stopped { reason: Some(r), .. }) => assert!(r.contains("input"), "{r}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(ended(&mut d, "prompt:m2/human"), "unknown");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

/// A sidecar started with SIGCHLD ignored (inherited across its exec, as a parent's may
/// leave it) keeps its harness waitable all the same: it sets the action back before it
/// starts anything, so the harness's exit is seen held, never lost to the system's own reap.
fn a_sidecar_started_with_sigchld_ignored_holds_its_harness() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut c = i.spawn_cmd(TOKEN, None);
    // SAFETY: sets the child's action for SIGCHLD between fork and exec.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut c, || {
            libc::signal(libc::SIGCHLD, libc::SIG_IGN);
            Ok(())
        });
    }
    let mut child = Started::sidecar(c.spawn().unwrap(), &i.dir);
    bind(&mut d, vec![]);
    up(&mut d);
    child.own();
    // The harness ends by itself, through its own stop channel.
    std::fs::write(i.dir.join("stop"), "").unwrap();
    match d.frame(WAIT, |f| matches!(f, ToDaemon::Stopped { .. })) {
        Some(ToDaemon::Stopped { reason: Some(r), .. }) => assert!(r.contains("exited with status 0"), "{r}"),
        other => panic!("{other:?}"),
    }
}

/// T8. A command's process in its `tool` row (4.3, decision 97): the adapter gives `pid`;
/// the loop reads its start, its session and the session's leader when it writes the row,
/// only for a process under the harness by the parent walk; no frame says it. A live process
/// of the test's own, and one already gone: `pid` alone.
fn a_tool_row_holds_its_process_as_the_loop_read_it() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "tool")] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the turn's end");
    kill(&mut child, libc::SIGTERM);
    exits(&mut child, WAIT).unwrap();
    let rows = i.rows();
    let tool = rows.iter().find(|r| r.kind == "tool" && r.body["item"] == "c1").expect("a tool row");
    let pid = tool.body["pid"].as_u64().unwrap();
    let start = tool.body["start"].as_u64().expect("its start, read while it was under the harness");
    assert_eq!(tool.body["sid"].as_u64(), Some(pid), "it leads its session: {}", tool.body);
    assert_eq!(tool.body["leader"].as_u64(), Some(start), "the leader is itself: {}", tool.body);
    let launch = rows.iter().find(|r| r.kind == "launch").unwrap();
    assert_eq!(launch.body["boot"].as_str(), Some(workriver_sidecar::process::boot().unwrap().as_str()), "the launch row carries its boot");
    // A process already gone, and a live one not under the harness: their pid alone.
    for item in ["c2", "c3"] {
        let r = rows.iter().find(|r| r.kind == "tool" && r.body["item"] == item).expect("its row");
        assert!(r.body["pid"].is_u64() && ["start", "sid", "leader"].iter().all(|k| r.body.get(k).is_none()), "{item}: {}", r.body);
    }
    let c3 = rows.iter().find(|r| r.kind == "tool" && r.body["item"] == "c3").unwrap();
    assert_eq!(c3.body["pid"].as_u64(), Some(u64::from(std::process::id())), "the test's own process");
    assert!(!d.frames().iter().any(|f| f.encode().contains("\"sid\"")));
}

/// A frame of the data service that does not decode is a program error (3.2): the sidecar
/// says so in one line of its log and ends the connection as a lost one, reading nothing after
/// it, and connects again. What came after it on that connection is not acted on: a `give`
/// whose outer part does not parse makes no entry, and the prompt sent behind it none either.
fn a_frame_that_does_not_decode_ends_the_connection_of_the_real_sidecar() {
    let fixture = |name: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/__fixtures__/frames/undecodable").join(format!("{name}.json"))).unwrap();
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send_text(&fixture("from_daemon_give_outer_part_missing"));
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "quick")] });
    assert!(d.wait(WAIT, |g| matches!(g, Got::Closed(1))).is_some(), "the connection ended");
    assert!(d.wait(WAIT, |g| matches!(g, Got::Frame(2, f) if matches!(**f, ToDaemon::Hello(_)))).is_some(), "it connected again: {:?}", d.log);
    let log = std::fs::read_to_string(i.dir.join("sidecar.log")).unwrap();
    assert_eq!(log.matches("a frame of the data service does not decode").count(), 1, "{log}");
    assert_eq!(kept(&i.file(), "prompt:m9/human"), None, "the frame that does not decode makes no entry");
    assert_eq!(kept(&i.file(), "prompt:m1/human"), None, "nothing after it on that connection is read");
    assert!(!d.frames().iter().any(|f| matches!(f, ToDaemon::Entry(_))), "nothing stated: {:?}", d.log);
    d.send(&FromDaemon::Refused { reason: "protocol".into() });
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

/// A report the data service cannot apply hangs its sidecar up at each `hello` (the consumer
/// looks again and nothing counts it): the real sidecar's reconnects back off, the gaps
/// between its `hello`s doubling from 250 ms up to 5 s, since none of those connections
/// lived. A connection that lived longer than that ends the backing off: the next reconnect
/// comes after the first wait again. Each wait is the one the sidecar chose at the failure, as
/// its log says, checked exactly; real time is held only to no less than the wait, and a
/// deadline is loose.
fn a_sidecar_hung_up_at_each_hello_backs_off_to_the_bound() {
    use workriver_sidecar::host::{RECONNECT_FIRST, RECONNECT_MOST};
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    let hello_on = |d: &mut Daemon, conn: u64| {
        d.wait(Duration::from_secs(15), |g| matches!(g, Got::Frame(c, f) if *c == conn && matches!(**f, ToDaemon::Hello(_)))).unwrap_or_else(|| panic!("hello on connection {conn}: {:?}", d.log));
        Instant::now()
    };
    let mut at = Vec::new();
    for conn in 1..=7 {
        at.push(hello_on(&mut d, conn));
        d.close();
    }
    // The waits: 250 ms, 500 ms, 1 s, 2 s, 4 s, then 5 s, each at least.
    for (k, w) in at.windows(2).enumerate() {
        let want = (RECONNECT_FIRST * 2u32.pow(k as u32)).min(RECONNECT_MOST);
        let gap = w[1] - w[0];
        assert!(gap >= want, "hello {} came {gap:?} after the one before, within its wait {want:?}", k + 2);
    }
    // Connection 8 lives longer than the longest wait; when it ends, the next comes soon.
    hello_on(&mut d, 8);
    std::thread::sleep(RECONNECT_MOST + Duration::from_millis(500));
    d.close();
    let closed = Instant::now();
    let gap = hello_on(&mut d, 9) - closed;
    assert!(gap >= RECONNECT_FIRST, "hello 9 came {gap:?} after the close, within its wait");
    let log = std::fs::read_to_string(i.dir.join("sidecar.log")).unwrap();
    let chosen: Vec<u64> = log.lines().filter_map(|l| l.split_once("connects again in ")?.1.split_once(" ms")?.0.parse().ok()).collect();
    assert_eq!(chosen, [250, 500, 1000, 2000, 4000, 5000, 5000, 250], "the waits chosen: {log}");
    d.send(&FromDaemon::Refused { reason: "protocol".into() });
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

/// A test daemon that is dropped stops listening, and its thread ends.
fn a_dropped_test_daemon_listens_no_more() {
    let d = Daemon::start(TOKEN);
    let addr = d.url.trim_start_matches("ws://").trim_end_matches("/api/sidecar").to_owned();
    assert!(std::net::TcpStream::connect(&addr).is_ok());
    drop(d);
    assert!(std::net::TcpStream::connect(&addr).is_err(), "still listening after the drop");
}

/// The connection's writer acknowledges what it sent before `closed` while `closed` itself
/// is not yet sent (`early:drained`: then it sends it 1.6 s later). The sidecar exits only
/// once `closed` is sent, and the daemon receives it.
fn closed_reaches_the_daemon_though_an_older_acknowledgment_comes_first() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(Some("early:drained"));
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed reached the daemon");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

/// A sidecar started on a generation whose file already records that generation's close,
/// in any of its states: one sidecar per generation, and never a second (section 1). It
/// starts no harness, connects to no daemon, writes nothing, and exits with its own status.
fn a_second_sidecar_of_a_closed_generation_starts_nothing() {
    for state in ["todo", "begun", "effect"] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        {
            let (mut w, _) = Writer::open(&i.file(), 1).unwrap();
            let id = || "close:c1".to_owned();
            let mut entries = vec![EntryWrite::Make { id: id(), kind: EntryKind::Close, what: json!({"close": {"generation": 1}}), order_no: 100, no: 0, void: false, at: "t".into() }];
            if state != "todo" {
                entries.push(EntryWrite::Begin { id: id(), generation: 1, turn: 0, at: "t".into() });
            }
            if state == "effect" {
                entries.push(EntryWrite::End { id: id(), result: EntryResult::Effect, at: "t".into() });
            }
            w.commit(&Tx { entries, ..Tx::default() }).unwrap();
        }
        let mut child = i.spawn(None);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_SECOND), "{state}");
        assert!(!i.dir.join("harness.json").exists(), "{state}: a harness was started");
        assert!(d.wait(Duration::ZERO, |g| matches!(g, Got::Connected(_))).is_none(), "{state}: it connected");
        let r = Reader::open(&i.file()).unwrap();
        assert_eq!(r.head().unwrap(), 0, "{state}: it wrote a row");
        assert_eq!(kept(&i.file(), "close:c1").as_deref(), Some(state));
    }
}

/// A shutdown has one deadline (6.1, 2.8 step 4). A close in the first `give`, with no
/// harness: the sidecar is held 2 s at the commit that begins the close's entry and the daemon
/// sends no `events`; it still exits within the forced end counted from when it read the close.
fn a_shutdown_ends_by_one_deadline_whatever_holds_it() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(Some("pause:close"));
    hello(&mut d);
    let read = Instant::now();
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    // The hold: the close's entry is begun in the file, the loop waits for `resume`.
    let until = Instant::now() + WAIT;
    while !i.file().exists() || kept(&i.file(), "close:c1").as_deref() != Some("begun") {
        assert!(Instant::now() < until, "the close was never begun");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_secs(2));
    std::fs::write(i.dir.join("resume"), b"").unwrap();
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    let took = read.elapsed();
    assert!(took < workriver_sidecar::host::CLOSE_ALL + Duration::from_millis(700), "it exited {took:?} after it read the close");
    assert_eq!(kept(&i.file(), "close:c1").as_deref(), Some("effect"));
}

/// A start that fails after the harness is running (one of its three helper threads cannot
/// start) ends the harness's group as an end does, not its leader alone, and records what it
/// ended (2.8). The fake harness has a member of its group that would outlive its leader.
fn a_start_that_fails_ends_the_harness_group() {
    for point in ["start:output", "start:errors", "start:exit"] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = i.spawn_member(Some(point));
        bind(&mut d, vec![]);
        d.frame(WAIT, |f| matches!(f, ToDaemon::Stopped { .. })).unwrap_or_else(|| panic!("{point}: no stopped"));
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0), "{point}");
        let named = std::fs::read_to_string(i.dir.join("member")).unwrap();
        let mut named = named.split_whitespace().map(|n| n.parse::<u64>().unwrap());
        let (member, start) = (named.next().unwrap() as u32, named.next().unwrap());
        let until = Instant::now() + WAIT;
        while still(member, start) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!still(member, start), "{point}: the member {member} of the harness's group outlived the failed start");
        let stopped = i.rows().into_iter().find(|r| r.kind == "stopped").unwrap();
        assert!(stopped.body["group"]["ended"].as_array().unwrap().iter().any(|p| p["pid"] == member), "{point}: {}", stopped.body);
    }
}

/// A sidecar that died before its guard is dropped: its harness, reparented once the sidecar
/// is gone, is still its own and is ended with it, through the harness's own stop channel.
fn a_dead_sidecars_guard_ends_its_reparented_harness() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    // A harness that ignores TERM and outlives its input.
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "chatty")] });
    echoed(&i, "prompt:m1/human");
    let (harness, start) = i.harness().expect("the harness");
    kill(&mut child, libc::SIGKILL);
    child.wait().unwrap();
    assert!(workriver_sidecar::process::start(harness) == Some(start), "the harness went with its sidecar: nothing to test");
    drop(child);
    assert!(!still(harness, start), "the guard left its dead sidecar's harness {harness} running");
}

/// A test that fails ends nothing by itself: what it started (the sidecar, and through it the
/// harness) is ended and reaped as its guard is dropped.
fn a_failing_test_leaves_no_process_behind() {
    let (mut host, mut harness) = (0, 0);
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let child = i.spawn(None);
        bind(&mut d, vec![]);
        up(&mut d);
        host = child.id();
        harness = i.harness_pid().expect("the harness is up");
        panic!("a test that fails here, its sidecar and harness running");
    }));
    assert!(failed.is_err());
    assert!(host != 0 && !alive(host), "the sidecar {host} outlived its test");
    assert!(harness != 0 && !alive(harness), "the harness {harness} outlived its test");
}

/// A process that ended and is not reaped yet is no survivor, though a signal still finds it.
fn a_dead_process_not_reaped_yet_is_not_alive() {
    let mut child = Started::of(Command::new("/bin/cat").stdin(Stdio::piped()).spawn().unwrap());
    let pid = child.id();
    assert!(alive(pid), "{pid} runs");
    child.kill().unwrap();
    workriver_sidecar::process::wait_exit(pid, || ()).unwrap();
    assert!(!alive(pid), "{pid} ended and is only not reaped");
}

// ---- 14.1.2: what a close ends --------------------------------------------------------

use workriver_sidecar::launch::MARKER;
use workriver_sidecar::process::{Env, FileId, Holds, Linked, Listed, System, Table, Until, Var, table::{Hold, NoHold}};
use workriver_sidecar::testing::shapes::{Shapes, left_made, made, unknown};
use workriver_sidecar::protocol::{CloseOutcome, Process};

/// T1, T2, T5, T9 and L3 require a complete look. Limit only the listing to this test's
/// processes, keeping the real parent links and every read and signal through Until.
struct TestTree {
    real: Until,
    root: u32,
    seen: Arc<Mutex<HashSet<(u32, u64)>>>,
}

impl TestTree {
    fn retain<R: Linked>(&self, rows: &mut Vec<R>) {
        let mut tree = HashSet::from([self.root]);
        loop {
            let before = tree.len();
            for r in rows.iter() {
                if tree.contains(&r.parent()) {
                    tree.insert(r.pid());
                }
            }
            if tree.len() == before {
                break;
            }
        }
        // A survivor can lose its link to the test when the harness exits.
        let mut seen = self.seen.lock().unwrap();
        rows.retain(|r| tree.contains(&r.pid()) || seen.contains(&(r.pid(), r.start())));
        let kept: Vec<_> = rows.iter().map(|r| (r.pid(), r.start())).collect();
        // Check missing identities now, before more targets can exit while the close finishes.
        let gone: Vec<_> = seen.iter().copied()
            .filter(|&(pid, start)| !kept.contains(&(pid, start)) && !still(pid, start))
            .collect();
        seen.extend(kept.iter().copied());
        eprintln!("test tree {}", serde_json::to_string(&(kept, gone)).unwrap());
    }
}

impl Table for TestTree {
    fn listing(&self, by: Option<Instant>) -> std::io::Result<Listed> {
        let mut listed = self.real.listing(by)?;
        match &mut listed {
            Listed::Whole(rows) => self.retain(rows),
            Listed::Rows(rows) => self.retain(rows),
        }
        Ok(listed)
    }
    fn list(&self, by: Option<Instant>) -> std::io::Result<Vec<workriver_sidecar::process::Row>> {
        let mut rows = self.real.list(by)?;
        self.retain(&mut rows);
        Ok(rows)
    }
    fn boot(&self) -> std::io::Result<String> {
        self.real.boot()
    }
    fn row(&self, pid: u32) -> std::io::Result<Option<workriver_sidecar::process::Row>> {
        self.real.row(pid)
    }
    fn env(&self, pid: u32, names: &[&str]) -> Env {
        self.real.env(pid, names)
    }
    fn holds(&self, pid: u32, file: FileId) -> std::io::Result<Holds> {
        self.real.holds(pid, file)
    }
    fn hold(&self, pid: u32) -> Result<Hold, NoHold> {
        self.real.hold(pid)
    }
    fn signal(&self, hold: &Hold, sig: libc::c_int) -> std::io::Result<bool> {
        self.real.signal(hold, sig)
    }
    fn signal_child(&self, pid: u32, sig: libc::c_int) -> std::io::Result<bool> {
        self.real.signal_child(pid, sig)
    }
}

/// The guard never ends a process it only remembers by number: a shape's file that names a
/// pid with no start recorded by its creator (here the number of a process this test holds,
/// unrelated to any shape) is not taken, whatever process has that number now, and the
/// guard signals nothing at all; and such a line is a process the test cannot identify,
/// which fails the check after it.
fn a_guard_never_ends_a_process_it_only_remembers() {
    let tmp = tempfile::tempdir().unwrap();
    let mut decoy = Command::new(std::env::current_exe().unwrap()).arg("--shape").arg("wait").arg(tmp.path().join("decoy.stop")).arg("-").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let list = tmp.path().join("spawned");
    for (k, line) in [format!("own! {}", decoy.id()), format!("command! {} ?", decoy.id())].iter().enumerate() {
        std::fs::write(format!("{}.{k}", list.display()), line).unwrap();
    }
    // The ledger names both shapes, their own starts not recorded either.
    std::fs::write(format!("{}.ledger", list.display()), "0 own\n1 command").unwrap();
    drop(Shapes { stop: PathBuf::from(format!("{}.stop", list.display())), list, procs: Default::default() });
    let alive = decoy.try_wait().unwrap().is_none();
    let _ = decoy.kill();
    let _ = decoy.wait();
    let left = left_made();
    assert!(alive, "the guard ended a process it only remembered by number");
    assert_eq!(left.iter().filter(|w| w.contains("could not be identified")).count(), 4, "{left:?}");
}

/// The guard reads exactly the manifests the ledger names: one that is missing, one that is
/// empty, and a ledger line of a start not recorded each fail the check after it, whatever
/// comes after a gap; and a ledger that cannot be read is said once, never a loop.
fn a_guard_accounts_for_every_manifest_its_ledger_names() {
    let tmp = tempfile::tempdir().unwrap();
    let list = tmp.path().join("spawned");
    std::fs::write(format!("{}.ledger", list.display()), "0 own\n1 quiet\n2 other").unwrap();
    // 0 missing, 1 empty, 2 there (naming nothing that runs).
    std::fs::write(format!("{}.1", list.display()), "").unwrap();
    std::fs::write(format!("{}.2", list.display()), "other 999999 1").unwrap();
    drop(Shapes { stop: PathBuf::from(format!("{}.stop", list.display())), list: list.clone(), procs: Default::default() });
    let left = left_made();
    for what in ["spawned.0 cannot be read", "spawned.1 is empty", "shape 0 was being started", "shape 2 was being started"] {
        assert!(left.iter().any(|w| w.contains(what)), "{what}: {left:?}");
    }
    // A ledger that is a directory: said once.
    let bad = tmp.path().join("bad");
    std::fs::create_dir_all(format!("{}.ledger", bad.display())).unwrap();
    drop(Shapes { stop: PathBuf::from(format!("{}.stop", bad.display())), list: bad, procs: Default::default() });
    let left = left_made();
    assert_eq!(left.iter().filter(|w| w.contains("bad.ledger cannot be read")).count(), 1, "{left:?}");
    assert_eq!(left.len(), 1, "{left:?}");
}

/// A shape whose process cannot watch the stop file by itself (macOS: `/bin/sh` on the FIFO)
/// and that starts after its guard has written the stop file and the FIFO's line (no reader
/// was there then) still ends, by the stop file, within seconds; and the one under it too.
fn a_shape_started_after_its_stop_still_ends() {
    let tmp = tempfile::tempdir().unwrap();
    let list = tmp.path().join("spawned");
    let out = PathBuf::from(format!("{}.0", list.display()));
    let stop = PathBuf::from(format!("{}.stop", list.display()));
    // The FIFO as a sidecar's fixture makes it, then the guard's teardown before any reader:
    // the stop file, and a line nobody reads.
    let fifo = std::ffi::CString::new(format!("{}.fifo", stop.display())).unwrap();
    // SAFETY: a path that is a valid C string.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0, "{}", std::io::Error::last_os_error());
    drop(Shapes { stop: stop.clone(), list: list.clone(), procs: Default::default() });
    let mut own = Command::new(std::env::current_exe().unwrap()).arg("--shape").arg("own").arg(&stop).arg(&out).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    let mut ended = None;
    while Instant::now() < until && ended.is_none() {
        ended = own.try_wait().unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    if ended.is_none() {
        let _ = own.kill();
        let _ = own.wait();
    }
    // What it made, by the starts it wrote: gone within the same bound.
    let text = std::fs::read_to_string(&out).unwrap();
    let mut below = Vec::new();
    for l in text.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        let (pid, start) = (w[1].parse::<u32>().unwrap(), w[2].parse::<u64>().unwrap());
        made(pid, start);
        below.push((pid, start));
    }
    let until = Instant::now() + Duration::from_secs(3);
    while below.iter().any(|(p, s)| still(*p, *s)) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(ended.is_some(), "the shape started after its stop waited on");
    assert!(!below.iter().any(|(p, s)| still(*p, *s)), "what it made started after its stop waited on: {below:?}");
}

/// A sidecar bound to `d` whose harness is up and ran the script `spawn` with `shapes`, the
/// sidecar's command changed by `more` first.
fn spawned(d: &mut Daemon, i: &Instance, shapes: &[&str], more: impl FnOnce(&mut Command)) -> (Started, Shapes) {
    let list = i.dir.join("shapes");
    std::fs::write(&list, shapes.join("\n")).unwrap();
    let out = i.dir.join("spawned");
    let mut c = i.spawn_cmd(TOKEN, None);
    c.env("FAKE_SPAWN", &list).env("FAKE_SPAWNED", &out);
    more(&mut c);
    let mut child = Started::sidecar(c.spawn().unwrap(), &i.dir);
    let shapes = Shapes { stop: PathBuf::from(format!("{}.stop", out.display())), list: out.clone(), procs: Default::default() };
    bind(d, vec![]);
    up(d);
    child.own();
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "spawn")] });
    stated(d, "prompt:m1/human", |s| *s == EntryState::Begun);
    let until = Instant::now() + WAIT;
    while !out.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut shapes = shapes;
    for l in std::fs::read_to_string(&out).expect("the shapes started").lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        shapes.procs.insert(w[1].to_string(), (w[2].parse().unwrap(), w[3].parse().unwrap()));
    }
    (child, shapes)
}

/// The harness's pid, group and session, read now.
fn harness_row(i: &Instance) -> workriver_sidecar::process::Row {
    System.row(i.harness_pid().unwrap()).unwrap().unwrap()
}

fn marker_of(i: &Instance) -> String {
    let l: Value = serde_json::from_slice(&std::fs::read(i.dir.join("launch.json")).unwrap()).unwrap();
    l["marker"].as_str().unwrap().to_string()
}

/// A close of generation 1, and the outcome its `closed` carries.
fn close_now(d: &mut Daemon) -> CloseOutcome {
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    closed(d)
}

fn closed(d: &mut Daemon) -> CloseOutcome {
    match d.frame(Duration::from_secs(15), |f| matches!(f, ToDaemon::Closed { .. })) {
        Some(ToDaemon::Closed { outcome, .. }) => outcome,
        other => panic!("no closed: {other:?}"),
    }
}

fn listed(o: &CloseOutcome, pid: u32) -> bool {
    [&o.ended, &o.alive, &o.unverifiable].iter().any(|l| l.iter().any(|p: &Process| p.pid == pid))
}

fn ended_as(o: &CloseOutcome, pid: u32) -> Option<String> {
    o.ended.iter().find(|p| p.pid == pid).map(|p| p.marker.clone())
}

/// The fake harness asked to resume a session reports that session (14.1.2, commit 5), not
/// one made from its pid.
fn a_resumed_session_is_reported_as_the_one_asked() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut l: Value = serde_json::from_slice(&std::fs::read(i.dir.join("launch.json")).unwrap()).unwrap();
    l["resume"] = json!("s-resumed");
    std::fs::write(i.dir.join("launch.json"), serde_json::to_vec(&l).unwrap()).unwrap();
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    match d.frame(WAIT, |f| matches!(f, ToDaemon::State { state: Live::Idle, session: Some(_), .. })) {
        Some(ToDaemon::State { session, .. }) => assert_eq!(session.as_deref(), Some("s-resumed")),
        other => panic!("{other:?}"),
    }
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    closed(&mut d);
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
}

/// A session the file's own earlier generation started and never gave a prompt is not resumed
/// (5B.2): the harness is started with no session to resume, and "up" names a new one,
/// `resumed: false`.
fn a_session_never_given_a_prompt_is_not_resumed() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(2, &d.url);
    drop(Writer::open(&i.file(), 2).unwrap());
    let c = rusqlite::Connection::open(i.file()).unwrap();
    c.execute("INSERT INTO event(generation, turn, kind, at, body) VALUES (1, 0, 'launch', 't', ?1)", [json!({"harness": "fake", "session": "s-fresh", "resumed": false}).to_string()]).unwrap();
    drop(c);
    let mut l: Value = serde_json::from_slice(&std::fs::read(i.dir.join("launch.json")).unwrap()).unwrap();
    l["resume"] = json!("s-fresh");
    std::fs::write(i.dir.join("launch.json"), serde_json::to_vec(&l).unwrap()).unwrap();
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    match d.frame(WAIT, |f| matches!(f, ToDaemon::State { state: Live::Idle, session: Some(_), .. })) {
        Some(ToDaemon::State { session, .. }) => assert_ne!(session.as_deref(), Some("s-fresh")),
        other => panic!("{other:?}"),
    }
    let launch = i.rows().into_iter().rfind(|r| r.kind == "launch").expect("this generation's launch row");
    assert_eq!((launch.generation, launch.body["resumed"].as_bool()), (2, Some(false)));
    d.send(&FromDaemon::Give { deliveries: vec![close(2)] });
    closed(&mut d);
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
}

/// T1: `own` (a child that leads a session of its own, its environment unreadable) and the
/// process under it are tied by the tree alone, and ended by the close.
fn t1_a_child_in_a_session_of_its_own_with_no_marker_is_ended_by_the_tree() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::in_test_tree(&d.url);
    let (mut child, s) = spawned(&mut d, &i, &["own"], |_| {});
    let h = harness_row(&i);
    // Before the close: neither has a marker read, nor the harness's session.
    for role in ["own", "own-under"] {
        assert_eq!(s.var(role, MARKER), Var::Unreadable, "{role}");
        assert_ne!(s.row(role).session, h.session, "{role}");
    }
    assert_eq!(s.row("own").parent, h.pid);
    assert_eq!(s.row("own-under").parent, s.pid("own"));
    let o = close_now(&mut d);
    i.check_tree(&child, &[(h.pid, h.start), s.of("own"), s.of("own-under")]);
    for role in ["own", "own-under"] {
        assert_eq!(ended_as(&o, s.pid(role)).as_deref(), Some(""), "{role}: {o:?}");
        assert!(!s.alive(role), "{role} outlived the close");
    }
    assert!(o.incomplete.is_empty(), "{o:?}");
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
}

/// T2: `other` (in the harness's group, another start's marker), the unmarked process under it
/// and `child` are the agent's by the tree, whatever `other`'s marker says (decision 154): all
/// three are ended by the close.
fn t2_another_starts_subtree_in_the_tree_is_ended_with_the_agent() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::in_test_tree(&d.url);
    let (mut child, s) = spawned(&mut d, &i, &["other", "child"], |_| {});
    let h = harness_row(&i);
    let ours = marker_of(&i);
    assert_eq!((s.row("other").group, s.row("other").parent), (h.group, h.pid));
    assert!(matches!(s.var("other", MARKER), Var::Value(v) if v != ours && v.split('/').take(2).eq(ours.split('/').take(2))));
    assert_eq!(s.var("other-under", MARKER), Var::Absent);
    assert_eq!(s.var("other-under", "FAKE_UNRELATED"), Var::Value("1".into()));
    assert_eq!(s.row("other-under").parent, s.pid("other"));
    assert_eq!((s.row("child").group, s.row("child").session), (h.group, h.session));
    assert_eq!(s.var("child", MARKER), Var::Value(ours.clone()));
    let o = close_now(&mut d);
    i.check_tree(&child, &[(h.pid, h.start), s.of("other"), s.of("other-under"), s.of("child")]);
    for role in ["child", "other", "other-under"] {
        assert!(ended_as(&o, s.pid(role)).is_some(), "{role}: {o:?}");
        assert!(!s.alive(role), "{role} outlived the close");
    }
    assert!(o.incomplete.is_empty(), "{o:?}");
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
}

/// T4: the harness ends by itself and is reaped (2.8: its group only); a close given in a new
/// sidecar's first `give` then ends `session` and `far` by their markers alone, and leaves
/// `quiet` (no marker, in the harness's former session) alive and in no list.
fn t4_a_close_after_the_harness_was_reaped_goes_by_the_markers_alone() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let end = i.dir.join("end-harness");
    let (mut child, s) = spawned(&mut d, &i, &["session", "far", "quiet"], |c| {
        c.env("FAKE_END", &end);
    });
    let h = harness_row(&i);
    let ours = marker_of(&i);
    for role in ["session", "far"] {
        assert_eq!(s.var(role, MARKER), Var::Value(ours.clone()), "{role}");
        assert_ne!(s.row(role).session, h.session, "{role}");
    }
    assert_eq!(s.row("far").parent, 1);
    assert_eq!(s.row("quiet").session, h.session);
    assert_ne!(s.row("quiet").group, h.group);
    assert_eq!(s.var("quiet", MARKER), Var::Unreadable);
    std::fs::write(&end, "").unwrap();
    d.frame(WAIT, |f| matches!(f, ToDaemon::Stopped { .. })).expect("stopped");
    assert!(i.rows().iter().any(|r| r.kind == "stopped"));
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
    // 2.8 ended its group alone: the three live.
    for role in ["session", "far", "quiet"] {
        assert!(s.alive(role), "{role} was ended with the harness's group");
    }
    // A new endpoint, the close in its first `give`, before `events`.
    let mut d2 = Daemon::start(TOKEN);
    let mut l: Value = serde_json::from_slice(&std::fs::read(i.dir.join("launch.json")).unwrap()).unwrap();
    l["daemon"] = json!(d2.url);
    std::fs::write(i.dir.join("launch.json"), serde_json::to_vec(&l).unwrap()).unwrap();
    let mut again = i.spawn(None);
    hello(&mut d2);
    d2.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d2.send(&FromDaemon::Events { after: 0 });
    let o = closed(&mut d2);
    for role in ["session", "far"] {
        assert_eq!(ended_as(&o, s.pid(role)), Some(format!("{MARKER}={ours}")), "{role}: {o:?}");
        assert!(!s.alive(role), "{role} outlived the close");
    }
    assert!(s.alive("quiet"), "quiet was ended");
    assert!(!listed(&o, s.pid("quiet")), "{o:?}");
    assert_eq!(exits(&mut again, WAIT).and_then(|x| x.code()), Some(0));
}

/// T5, the control of T4 (14.1.1's E5 again): no harness was started; the same close path gives
/// an empty outcome.
fn t5_a_close_with_no_harness_ever_gives_an_empty_outcome() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::in_test_tree(&d.url);
    let mut child = i.spawn(None);
    hello(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d.send(&FromDaemon::Events { after: 0 });
    let o = closed(&mut d);
    i.check_tree(&child, &[]);
    assert_eq!(o, CloseOutcome::default());
    assert!(!i.dir.join("harness.json").exists());
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
}

/// T6: a close while the leader has exited and is held (a member of its group that ignores TERM
/// keeps 2.8's end open): `quiet` is ended by the session alone; a process whose parent is the
/// dead leader's former child, unmarked and in a session of its own, is not signalled. The
/// second claim cannot fail here on either system: when the leader exits its former child is
/// given another parent, so a tree asked by mistake would not reach `parent-under` either. It
/// is held by `an_exited_leader_ties_by_its_session_not_its_tree` (tests/host.rs), on a
/// scripted table with a control.
fn t6_a_close_while_the_leader_is_held_ties_by_the_session_not_the_parent() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let end = i.dir.join("end-harness");
    let (mut child, s) = spawned(&mut d, &i, &["stubborn", "quiet", "parent"], |c| {
        c.env("FAKE_END", &end);
    });
    let h = harness_row(&i);
    assert_eq!(s.row("stubborn").group, h.group);
    assert_eq!(s.row("quiet").session, h.session);
    assert_eq!(s.var("quiet", MARKER), Var::Unreadable);
    assert_eq!(s.row("parent").parent, h.pid);
    assert_eq!(s.row("parent-under").parent, s.pid("parent"));
    assert_eq!(s.var("parent-under", MARKER), Var::Absent);
    assert_ne!(s.row("parent-under").session, h.session);
    std::fs::write(&end, "").unwrap();
    // The leader exited and is held: a zombie of the sidecar's while `stubborn` lives.
    let until = Instant::now() + WAIT;
    while !System.row(h.pid).ok().flatten().is_some_and(|r| r.exited) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(System.row(h.pid).unwrap().is_some_and(|r| r.exited), "the leader is not held exited");
    assert!(s.alive("stubborn"));
    let o = close_now(&mut d);
    assert_eq!(ended_as(&o, s.pid("quiet")).as_deref(), Some(""), "{o:?}");
    assert!(!s.alive("quiet"));
    assert!(s.alive("parent-under"), "the parent tied it");
    assert!(!listed(&o, s.pid("parent-under")), "{o:?}");
    assert!(!s.alive("stubborn"));
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
}

/// T9: this directory's daemon under the harness (`daemon`, named in the data directory's
/// `lock`) and the process under it live and are in no list; the rest is ended. With the
/// `lock` unreadable, or cut short, only the harness is signalled and the others are
/// `unverifiable`, the outcome `incomplete`. A daemon of another directory under the harness
/// is the agent's (decision 154): it, its sidecar, its harness and what that started are
/// ended by the close.
///
/// **What stands in for the other directory's daemon**: not the daemon. A process of
/// this test binary (`foreign`) that does what a daemon does to be one, as far as a close
/// sees: it removes `WORKRIVER_AGENT` from its environment, takes its own `<out>.data/lock`
/// and names itself in it with the one holder write; under it `fsidecar`, `fharness` and a
/// `child` of that, each carrying the other directory's tag in the marker. So this holds the
/// rule a close applies (the tree takes them, whatever marker they show), not the real
/// daemon's wiring of a nested launch.
fn t9_the_daemon_is_never_taken_and_another_directorys_is() {
    for lock in ["named", "unreadable", "cut short"] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::in_test_tree(&d.url);
        let (mut child, s) = spawned(&mut d, &i, &["daemon", "child"], |_| {});
        let h = harness_row(&i);
        let session = format!("s{}", h.pid);
        assert_eq!((s.row("daemon").parent, s.row("daemon").session), (h.pid, h.session));
        assert_eq!(s.var("daemon", MARKER), Var::Absent);
        assert_eq!(s.var("daemon", "FAKE_SESSION"), Var::Value(session));
        assert_eq!(s.row("daemon-under").parent, s.pid("daemon"));
        let path = i._tmp.path().join("lock");
        let (pid, start) = s.of("daemon");
        let named = workriver_sidecar::host::lock::Holder { pid, start, boot: workriver_sidecar::process::boot().unwrap(), generation: None };
        let bytes = serde_json::to_vec(&named).unwrap();
        match lock {
            "named" => std::fs::write(&path, &bytes).unwrap(),
            "unreadable" => {
                std::fs::write(&path, &bytes).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
                assert!(std::fs::read(&path).is_err(), "the lock can be read: this run cannot test the refusal");
            }
            _ => std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap(),
        }
        let o = close_now(&mut d);
        i.check_tree(&child, &[(h.pid, h.start), s.of("daemon"), s.of("daemon-under"), s.of("child")]);
        let harness = h.pid;
        if lock == "named" {
            assert!(ended_as(&o, harness).is_some() && ended_as(&o, s.pid("child")).is_some(), "{lock}: {o:?}");
            for role in ["daemon", "daemon-under"] {
                assert!(s.alive(role), "{lock}: {role} was ended");
                assert!(!listed(&o, s.pid(role)), "{lock}: {role} is listed: {o:?}");
            }
            assert!(o.incomplete.is_empty(), "{lock}: {o:?}");
        } else {
            assert!(ended_as(&o, harness).is_some(), "{lock}: {o:?}");
            for role in ["daemon", "daemon-under", "child"] {
                assert!(o.unverifiable.iter().any(|p| p.pid == s.pid(role)), "{lock}: {role} is not unverifiable: {o:?}");
                assert!(s.alive(role), "{lock}: {role} was signalled");
            }
            assert!(!o.incomplete.is_empty(), "{lock}: {o:?}");
        }
        assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    // A daemon of another directory, which names itself in its own `lock` and runs an agent
    // of its own tag with a `child`.
    let mut d = Daemon::start(TOKEN);
    let i = Instance::in_test_tree(&d.url);
    let (mut child, s) = spawned(&mut d, &i, &["foreign"], |_| {});
    let ours = marker_of(&i);
    let h = harness_row(&i);
    assert_eq!(s.row("foreign").parent, h.pid);
    assert_eq!(s.row("fsidecar").parent, s.pid("foreign"));
    assert_eq!(s.row("fharness").parent, s.pid("fsidecar"));
    assert_eq!(s.row("foreign-child").parent, s.pid("fharness"));
    for role in ["fsidecar", "fharness", "foreign-child"] {
        assert!(matches!(s.var(role, MARKER), Var::Value(v) if v != ours), "{role}");
    }
    let o = close_now(&mut d);
    i.check_tree(&child, &[(h.pid, h.start), s.of("foreign"), s.of("fsidecar"), s.of("fharness"), s.of("foreign-child")]);
    for role in ["foreign", "fsidecar", "fharness", "foreign-child"] {
        assert!(ended_as(&o, s.pid(role)).is_some(), "{role}: {o:?}");
        assert!(!s.alive(role), "{role} outlived the close");
    }
    assert!(o.incomplete.is_empty(), "{o:?}");
    assert_eq!(exits(&mut child, WAIT).and_then(|x| x.code()), Some(0));
}

/// The children of this process still there, as the process table gives them; a table that
/// cannot be read is said, never taken as none.
fn children() -> Result<Vec<u32>, String> {
    let me = std::process::id();
    let rows = System.list(None).map_err(|e| format!("the process table cannot be read: {e}"))?;
    Ok(rows.into_iter().filter(|r| r.parent == me && !r.exited).map(|r| r.pid).collect())
}

// ---- the runner -------------------------------------------------------------------------

/// H6 (sidecar.md 14.1.3): a request that holds nothing, with a limit of 300 ms, settles at
/// its limit with the daemon connected and with the endpoint shut until after it: the
/// `settled` row is in the file without the endpoint, and its notice comes with the replay.
/// The test waits for the row, not a time.
fn h6_a_limit_is_the_sidecars_whatever_its_connection() {
    for shut in [false, true] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = i.spawn(None);
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "offer")] });
        let seq = match d.frame(WAIT, |f| matches!(f, ToDaemon::PendingAdded(_))) {
            Some(ToDaemon::PendingAdded(a)) => a.seq,
            other => panic!("no request: {other:?}"),
        };
        if shut {
            d.shut(true);
        }
        let settled = |i: &Instance| i.rows().iter().any(|r| r.kind == "settled" && r.body["request"] == seq && r.body["how"] == "withdrawn");
        let until = Instant::now() + WAIT;
        while !settled(&i) {
            assert!(Instant::now() < until, "shut {shut}: no settled row in the file");
            std::thread::sleep(Duration::from_millis(20));
        }
        if shut {
            d.drain();
            d.shut(false);
            // The next connection the endpoint takes is its second.
            d.wait(WAIT, |g| matches!(g, Got::Frame(2, f) if matches!(**f, ToDaemon::Hello(_)))).unwrap_or_else(|| panic!("no hello again"));
            d.send(&FromDaemon::Give { deliveries: vec![] });
            d.send(&FromDaemon::Events { after: 0 });
        }
        let conn = if shut { 2 } else { 1 };
        d.wait(WAIT, |g| matches!(g, Got::Frame(c, f) if *c == conn && matches!(**f, ToDaemon::PendingSettled { request, .. } if request == seq))).unwrap_or_else(|| panic!("shut {shut}: no pending_settled on connection {conn}"));
        kill(&mut child, libc::SIGTERM);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0), "shut {shut}");
    }
}

/// K3a (sidecar.md 14.1.3): answers to a harness that reads nothing, most of them queued
/// behind its full input. The harness dies: each answer written whole took effect at its
/// write (rule E) and its request is `answered`; each other one is `unknown`, its request
/// `gone`. The sidecar is killed instead: they are left begun, and the next start ends them
/// `unknown`.
fn k3a_an_answer_to_a_harness_that_reads_nothing_is_unknown_at_its_end() {
    const ASKS: usize = 400;
    for way in ["the harness dies", "the sidecar is killed"] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let end = i.dir.join("end");
        let mut c = i.spawn_cmd(TOKEN, None);
        c.env("FAKE_ASKS", ASKS.to_string()).env("FAKE_END", &end);
        let mut child = Started::sidecar(c.spawn().unwrap(), &i.dir);
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "deaf")] });
        let seqs = asked(&mut d, ASKS);
        d.send(&FromDaemon::Give { deliveries: long_answers(&seqs) });
        begun_in_file(&i, &format!("order:a{}", ASKS - 1));
        let words = |i: &Instance| (0..ASKS).map(|k| kept(&i.file(), &format!("order:a{k}")).unwrap()).collect::<Vec<_>>();
        if way == "the harness dies" {
            std::fs::write(&end, "").unwrap();
            d.frame(WAIT, |f| matches!(f, ToDaemon::Stopped { .. })).expect("stopped");
            assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
            let words = words(&i);
            assert!(words.iter().all(|w| w == "effect" || w == "unknown"), "{way}: {words:?}");
            assert!(words.iter().any(|w| w == "unknown"), "{way}: none was queued");
            let rows = i.rows();
            for (k, seq) in seqs.iter().enumerate() {
                let how: Vec<&Value> = rows.iter().filter(|r| r.kind == "settled" && r.body["request"] == *seq).map(|r| &r.body["how"]).collect();
                let want = if words[k] == "effect" { "answered" } else { "gone" };
                assert!(matches!(how.as_slice(), [h] if *h == want), "{way}: request {seq}, answer {}: {how:?}", words[k]);
            }
        } else {
            kill(&mut child, libc::SIGKILL);
            child.wait().unwrap();
            let before = words(&i);
            assert!(before.iter().any(|w| w == "begun"), "{way}: none was left begun: {before:?}");
            let mut r = Rig::on(&i.file(), 2);
            r.step(Input::Connected);
            for (k, was) in before.iter().enumerate() {
                let now = r.kept(&format!("order:a{k}")).unwrap().0;
                let want = if was == "begun" { "unknown" } else { was.as_str() };
                assert_eq!(now, want, "{way}: order:a{k} was {was}");
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--fake-harness") => std::process::exit(workriver_sidecar::testing::program::fake_harness()),
        Some("--shape") => std::process::exit(workriver_sidecar::testing::program::shape(&args[2..])),
        Some("--host") => {
            let dir = Path::new(&args[2]);
            if args.get(3).is_some_and(|a| a == "--test-tree") {
                let root = args[4].parse().unwrap();
                let home = dir.parent().unwrap().parent().unwrap();
                // The host asks for a fresh table at each look.
                let seen = Arc::new(Mutex::new(HashSet::new()));
                workriver_sidecar::host::tied::table_by(home, Arc::new(move |by| {
                    Box::new(TestTree { real: Until(by), root, seen: Arc::clone(&seen) })
                }));
            }
            std::process::exit(workriver_sidecar::testing::program::host(dir, workriver_sidecar::testing::program::lock_fd(&args)));
        }
        Some("--writer") => std::process::exit(writer(Path::new(&args[2]), Path::new(&args[3]))),
        // The first argument the Claude adapter gives its harness.
        Some("-p") => std::process::exit(scripted_claude()),
        _ => {}
    }
    let tests: Vec<(&str, fn())> = vec![
        ("a_kill_at_each_step_leaves_the_record_of_that_step", a_kill_at_each_step_leaves_the_record_of_that_step),
        ("a_delivery_given_twice_is_written_once", a_delivery_given_twice_is_written_once),
        ("a_stop_and_a_close_act_when_read", a_stop_and_a_close_act_when_read),
        ("a_close_in_the_first_give_starts_no_harness", a_close_in_the_first_give_starts_no_harness),
        ("the_fixture_frames_drive_a_real_sidecar", the_fixture_frames_drive_a_real_sidecar),
        ("a_refused_token_with_no_harness_exits", a_refused_token_with_no_harness_exits),
        ("a_sidecar_takes_its_lock_once_and_only_its_own", a_sidecar_takes_its_lock_once_and_only_its_own),
        ("a_new_generation_of_a_real_sidecar_sends_no_row_of_an_earlier_one", a_new_generation_of_a_real_sidecar_sends_no_row_of_an_earlier_one),
        ("the_file_is_read_after_its_writer_is_killed_mid_write", the_file_is_read_after_its_writer_is_killed_mid_write),
        ("the_harness_log_is_read_only_through_its_last_newline", the_harness_log_is_read_only_through_its_last_newline),
        ("nothing_reaches_the_harness_after_its_close_was_read", nothing_reaches_the_harness_after_its_close_was_read),
        ("a_close_ends_by_its_deadline_whatever_the_harness_does", a_close_ends_by_its_deadline_whatever_the_harness_does),
        ("a_harness_that_closes_its_input_is_ended", a_harness_that_closes_its_input_is_ended),
        ("a_sidecar_started_with_sigchld_ignored_holds_its_harness", a_sidecar_started_with_sigchld_ignored_holds_its_harness),
        ("a_tool_row_holds_its_process_as_the_loop_read_it", a_tool_row_holds_its_process_as_the_loop_read_it),
        ("a_frame_that_does_not_decode_ends_the_connection_of_the_real_sidecar", a_frame_that_does_not_decode_ends_the_connection_of_the_real_sidecar),
        ("a_sidecar_hung_up_at_each_hello_backs_off_to_the_bound", a_sidecar_hung_up_at_each_hello_backs_off_to_the_bound),
        ("a_dropped_test_daemon_listens_no_more", a_dropped_test_daemon_listens_no_more),
        ("a_failing_test_leaves_no_process_behind", a_failing_test_leaves_no_process_behind),
        ("a_dead_process_not_reaped_yet_is_not_alive", a_dead_process_not_reaped_yet_is_not_alive),
        ("a_guard_never_ends_a_process_it_only_remembers", a_guard_never_ends_a_process_it_only_remembers),
        ("a_guard_accounts_for_every_manifest_its_ledger_names", a_guard_accounts_for_every_manifest_its_ledger_names),
        ("a_shape_started_after_its_stop_still_ends", a_shape_started_after_its_stop_still_ends),
        ("a_start_that_fails_ends_the_harness_group", a_start_that_fails_ends_the_harness_group),
        ("a_dead_sidecars_guard_ends_its_reparented_harness", a_dead_sidecars_guard_ends_its_reparented_harness),
        ("a_shutdown_ends_by_one_deadline_whatever_holds_it", a_shutdown_ends_by_one_deadline_whatever_holds_it),
        ("a_second_sidecar_of_a_closed_generation_starts_nothing", a_second_sidecar_of_a_closed_generation_starts_nothing),
        ("closed_reaches_the_daemon_though_an_older_acknowledgment_comes_first", closed_reaches_the_daemon_though_an_older_acknowledgment_comes_first),
        ("a_resumed_session_is_reported_as_the_one_asked", a_resumed_session_is_reported_as_the_one_asked),
        ("a_session_never_given_a_prompt_is_not_resumed", a_session_never_given_a_prompt_is_not_resumed),
        ("h6_a_limit_is_the_sidecars_whatever_its_connection", h6_a_limit_is_the_sidecars_whatever_its_connection),
        ("k3a_an_answer_to_a_harness_that_reads_nothing_is_unknown_at_its_end", k3a_an_answer_to_a_harness_that_reads_nothing_is_unknown_at_its_end),
        ("l1_leave_is_read_before_the_input_ends", l1_leave_is_read_before_the_input_ends),
        ("l2_leave_never_holds_the_close", l2_leave_never_holds_the_close),
        ("l3_a_leave_the_harness_cannot_take_ends_nothing_early_or_late", l3_a_leave_the_harness_cannot_take_ends_nothing_early_or_late),
        ("c1_the_harness_and_its_adapter_have_one_environment", c1_the_harness_and_its_adapter_have_one_environment),
        ("g4_a_harness_the_table_does_not_have_fails_the_start", g4_a_harness_the_table_does_not_have_fails_the_start),
        ("the_file_holds_every_piece_and_every_frame_of_a_claude_turn", the_file_holds_every_piece_and_every_frame_of_a_claude_turn),
        ("t1_a_child_in_a_session_of_its_own_with_no_marker_is_ended_by_the_tree", t1_a_child_in_a_session_of_its_own_with_no_marker_is_ended_by_the_tree),
        ("t2_another_starts_subtree_in_the_tree_is_ended_with_the_agent", t2_another_starts_subtree_in_the_tree_is_ended_with_the_agent),
        ("t4_a_close_after_the_harness_was_reaped_goes_by_the_markers_alone", t4_a_close_after_the_harness_was_reaped_goes_by_the_markers_alone),
        ("t5_a_close_with_no_harness_ever_gives_an_empty_outcome", t5_a_close_with_no_harness_ever_gives_an_empty_outcome),
        ("t6_a_close_while_the_leader_is_held_ties_by_the_session_not_the_parent", t6_a_close_while_the_leader_is_held_ties_by_the_session_not_the_parent),
        ("t9_the_daemon_is_never_taken_and_another_directorys_is", t9_the_daemon_is_never_taken_and_another_directorys_is),
    ];
    let chosen = workriver_sidecar::testing::chosen(&args[1..]);
    let mut failed = Vec::new();
    let mut ran = 0;
    for (name, test) in tests {
        if !chosen(name) {
            continue;
        }
        ran += 1;
        let started = Instant::now();
        let mut ok = std::panic::catch_unwind(test).is_ok();
        // Every test ends and reaps what it started, whether it passed or failed.
        let left = children();
        let made = left_made();
        if left.as_ref().map_or(true, |l| !l.is_empty()) || !made.is_empty() {
            println!("{name} left processes, or could not check: children {left:?}, recorded {made:?}");
            ok = false;
        }
        println!("test {name} ... {} ({:.1} s)", if ok { "ok" } else { "FAILED" }, started.elapsed().as_secs_f32());
        if !ok {
            failed.push(name);
        }
    }
    println!("\ntest result: {}. {} passed; {} failed", if failed.is_empty() { "ok" } else { "FAILED" }, ran - failed.len(), failed.len());
    if !failed.is_empty() {
        std::process::exit(1);
    }
}

// ---- commit 3 of N2.4: what crosses beyond requests (sidecar.md 14.1.3) ------------------

const LEAVE: &str = r#"{"t":"leave"}"#;

/// A sidecar of `i` whose fake's `leave` writes `leave`'s line, when given.
fn spawn_leaving(i: &Instance, leave: Option<&str>) -> Started {
    let mut c = i.spawn_cmd(TOKEN, None);
    if let Some(l) = leave {
        c.env("FAKE_LEAVE", l);
    }
    Started::sidecar(c.spawn().unwrap(), &i.dir)
}

/// What the harness took, by head, in order.
fn heads(i: &Instance) -> Vec<(bool, String)> {
    i.received().into_iter().map(|(whole, _, h)| (whole, h)).collect()
}

/// L1: the harness reads `leave`'s line and then its input's end; with no `leave`, the end
/// alone, as merged.
fn l1_leave_is_read_before_the_input_ends() {
    for leave in [true, false] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = spawn_leaving(&i, leave.then_some(LEAVE));
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "quick")] });
        d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the turn's end");
        d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
        d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
        let got = heads(&i);
        let end = got.iter().position(|(_, h)| h == "end").unwrap_or_else(|| panic!("its input's end: {got:?}"));
        assert_eq!(end, got.len() - 1, "{got:?}");
        let left: Vec<usize> = got.iter().enumerate().filter(|(_, (_, h))| h.contains(LEAVE)).map(|(k, _)| k).collect();
        if leave {
            assert_eq!(left, vec![end - 1], "leave's line whole, just before the end: {got:?}");
            assert!(got[end - 1].0);
        } else {
            assert!(left.is_empty(), "{got:?}");
        }
    }
}

/// L2: a harness that never reads, its pipe full when the close comes: the close ends by
/// its one deadline all the same, and what was queued before the fence never reaches it.
/// `leave` is larger than any pipe, so that it can never be written whole there. And a
/// write cut by the fence in its middle: no byte of `leave` is written.
fn l2_leave_never_holds_the_close() {
    // The pipe full on a line's boundary: the harness's requests are answered, and every
    // answer line is shorter than PIPE_BUF, so no write of one is ever cut; what does not fit
    // stays queued. (A message is begun one at a time, so messages cannot fill it.)
    // Larger than a pipe (64 KiB at most) and smaller than the 128 KiB Linux allows one
    // environment string, which is how the fake is given it.
    let long = format!(r#"{{"t":"leave","pad":"{}"}}"#, "p".repeat(100_000));
    let is_leave = |h: &str| h.starts_with(r#"{"t":"leave""#);
    const SENT: usize = 600;
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut c = i.spawn_cmd(TOKEN, None);
    c.env("FAKE_LEAVE", &long).env("FAKE_ASKS", SENT.to_string());
    let mut child = Started::sidecar(c.spawn().unwrap(), &i.dir);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "deaf")] });
    let seqs = asked(&mut d, SENT);
    d.send(&FromDaemon::Give { deliveries: long_answers(&seqs) });
    // Every answer is begun in the file, so each was given to the pipe's queue.
    begun_in_file(&i, &format!("order:a{}", SENT - 1));
    std::thread::sleep(Duration::from_millis(300));
    let asked = Instant::now();
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    let took = asked.elapsed();
    assert!(took < workriver_sidecar::host::CLOSE_ALL + Duration::from_secs(1), "the close took {took:?}");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    let got = heads(&i);
    assert!(got.iter().any(|(_, h)| h == "deaf-end"), "the harness took its input at the TERM: {got:?}");
    // An answer's line, by its head (the log keeps 200 bytes; its keys come in order).
    let is_answer = |h: &str| h.starts_with(r#"{"instance":"#);
    let fillers = got.iter().filter(|(_, h)| is_answer(h)).count();
    assert!(fillers > 0 && fillers < SENT, "the pipe was full and the rest dropped: {fillers} of {SENT}");
    // After the last answer: at most a piece of `leave`, then the harness's end; every
    // answer whole, and no other line.
    let last = got.iter().rposition(|(_, h)| is_answer(h)).unwrap();
    assert!(got[..=last].iter().all(|(whole, _)| *whole), "a line cut before the fence: {got:?}");
    let after: Vec<&String> = got[last + 1..].iter().map(|(_, h)| h).collect();
    assert!(matches!(after.as_slice(), [e] if *e == "deaf-end") || matches!(after.as_slice(), [l, e] if is_leave(l) && *e == "deaf-end"), "{after:?}");

    // A write cut by the fence in its middle.
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = spawn_leaving(&i, Some(LEAVE));
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "gate")] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the first turn's end");
    let big = "b".repeat(400_000);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m2/human", 2, &big)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::State { state: Live::Working, turn: 2, .. })).expect("the large prompt written");
    std::thread::sleep(Duration::from_millis(200));
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    let got = heads(&i);
    assert!(got.iter().any(|(_, h)| h == "drained"), "the harness never drained its input: {got:?}");
    assert!(!got.iter().any(|(_, h)| h == "left"), "leave written behind a torn line: {got:?}");
}

/// L3: a harness that closed its own input: `leave`'s write fails, and the close goes on at
/// once, as it does with no `leave`.
fn l3_a_leave_the_harness_cannot_take_ends_nothing_early_or_late() {
    let mut outcomes = Vec::new();
    for leave in [true, false] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::in_test_tree(&d.url);
        let mut child = spawn_leaving(&i, leave.then_some(LEAVE));
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "closein")] });
        d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the turn's end");
        std::thread::sleep(Duration::from_millis(200));
        let (harness, start) = i.harness().unwrap();
        let asked = Instant::now();
        d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
        let outcome = match d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })) {
            Some(ToDaemon::Closed { outcome, .. }) => outcome,
            other => panic!("{other:?}"),
        };
        let took = asked.elapsed();
        i.check_tree(&child, &[(harness, start)]);
        // TERM 1 s after step 4 began: the harness ends at it, whatever became of `leave`.
        assert!(took < workriver_sidecar::host::CLOSE_TERM + Duration::from_millis(900), "leave {leave}: the close took {took:?}");
        assert!(outcome.ended.iter().any(|p| p.pid == harness), "{outcome:?}");
        assert!(outcome.alive.is_empty() && outcome.unverifiable.is_empty() && outcome.incomplete.is_empty(), "leave {leave}: {outcome:?}");
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
        outcomes.push(outcome.ended.len());
    }
    assert_eq!(outcomes[0], outcomes[1], "the same close with and without leave");
}

/// C1: the environment the harness runs with is the one its adapter was made with; the
/// agent's token is written nowhere of the sidecar's.
fn c1_the_harness_and_its_adapter_have_one_environment() {
    let token = "agent-token-made-up-c1-5d1f";
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let check = i.dir.join("envcheck");
    let mut c = i.spawn_cmd(TOKEN, None);
    c.env(AGENT_TOKEN, token).env("FAKE_ENV", "1").env("FAKE_ENVCHECK", &check);
    let mut child = Started::sidecar(c.spawn().unwrap(), &i.dir);
    bind(&mut d, vec![]);
    up(&mut d);
    let until = Instant::now() + WAIT;
    while !check.exists() {
        assert!(Instant::now() < until, "the harness never reported");
        std::thread::sleep(Duration::from_millis(20));
    }
    let report = std::fs::read_to_string(&check).unwrap();
    let lines: Vec<&str> = report.lines().collect();
    for name in ["WORKRIVER_TOKEN", "WORKRIVER_AGENT", "WORKRIVER_HOME", "WORKRIVER_PORT", "PATH"] {
        assert!(lines.contains(&format!("{name} equal").as_str()), "{name}: {report}");
    }
    assert!(!report.contains("differs"), "{report}");
    let own = std::env::current_exe().unwrap().parent().unwrap().display().to_string();
    let launch: Value = serde_json::from_slice(&std::fs::read(i.dir.join("launch.json")).unwrap()).unwrap();
    let path = lines.iter().find_map(|l| l.strip_prefix("PATH= ")).expect("PATH whole");
    assert_eq!(path, format!("{own}:{}", launch["path"].as_str().unwrap()), "{report}");
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    // Not in launch.json, not in the sidecar's log, not in the file (any of its files).
    let holds = |p: &Path| std::fs::read(p).is_ok_and(|b| b.windows(token.len()).any(|w| w == token.as_bytes()));
    assert!(!holds(&i.dir.join("launch.json")));
    assert!(!holds(&i.dir.join("sidecar.log")));
    for e in std::fs::read_dir(&i.dir).unwrap() {
        let p = e.unwrap().path();
        if p.file_name().unwrap().to_string_lossy().starts_with("output.sqlite") {
            assert!(!holds(&p), "{p:?}");
        }
    }
    assert!(Reader::open(&i.file()).unwrap().read(&workriver_sidecar::file::Read { raw: true, ..workriver_sidecar::file::Read::page(Page::After(0), 1000) }).unwrap().items.iter().all(|r| !format!("{r:?}").contains(token)));
}

/// G4: the adapters' table has no adapter for the harness: the sidecar's start fails with
/// that reason, as a failed `make` does.
fn g4_a_harness_the_table_does_not_have_fails_the_start() {
    let d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut c = i.spawn_cmd(TOKEN, None);
    c.env("FAKE_TABLE", "1");
    let mut child = Started::sidecar(c.spawn().unwrap(), &i.dir);
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_LAUNCH));
    let log = std::fs::read_to_string(i.dir.join("sidecar.log")).unwrap();
    assert!(log.contains("no adapter for the harness \"fake\""), "{log}");
}

/// A harness that speaks as Claude does: it answers the handshake, and a prompt with the lines
/// of the file `FAKE_LINES`, the prompt's uuid where they say `UUID`. It ends with its input.
fn scripted_claude() -> i32 {
    let lines = std::fs::read_to_string(std::env::var_os("FAKE_LINES").unwrap()).unwrap();
    for line in std::io::stdin().lines() {
        let v: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if v["type"] == "control_request" {
            println!("{}", json!({"type": "control_response", "response": {"subtype": "success", "request_id": v["request_id"], "response": {"claude_code_version": "1", "models": []}}}));
        } else if v["type"] == "user" {
            print!("{}", lines.replace("UUID", v["uuid"].as_str().unwrap()));
        }
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
    }
    0
}

/// Nothing a harness returned is lost between its pipe and the file (4.1), through the real
/// sidecar, the Claude adapter and the reader: the text of all `delta` rows is that of all
/// pieces, byte for byte, in fewer rows; every other line is in the `raw` of exactly one row, as
/// it came; and a picture that left a row's body is read back from that row's `raw`, of the
/// length and the SHA-256 the body gives. A count of thinking tokens is in no row a read without
/// `raw` gives. So in a new file, whose frames are compressed, and in one of format 3 that is
/// written on, whose frames are not. Red: a piece dropped or out of its order; a picture taken
/// from a row without its frame; a line with no row; a frame compressed in an older file.
fn the_file_holds_every_piece_and_every_frame_of_a_claude_turn() {
    for format in ["3", "4"] {
        every_piece_and_every_frame(format);
    }
}

fn every_piece_and_every_frame(format: &str) {
    use base64::prelude::*;
    use sha2::{Digest, Sha256};
    let ev = |event: Value| json!({"type": "stream_event", "event": event, "session_id": "s", "parent_tool_use_id": null});
    let assistant = |block: Value| json!({"type": "assistant", "message": {"id": "m", "role": "assistant", "content": [block]}, "parent_tool_use_id": null, "session_id": "s"});
    let count = json!({"type": "system", "subtype": "thinking_tokens", "estimated_tokens": 50});
    // More than one joined body holds, with what JSON escapes and what UTF-8 has in many bytes.
    let pieces: Vec<String> = (0..3000).map(|n| format!("{n} \"字\"\n\u{1}🙂 \\")).collect();
    let text = pieces.concat();
    let (data, _) = workriver_sidecar::testing::picture(300_000);
    let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": data}});
    let mut lines = vec![
        json!({"type": "command_lifecycle", "state": "started", "command_uuid": "UUID", "session_id": "s"}),
        ev(json!({"type": "message_start", "message": {"id": "m", "role": "assistant", "content": []}})),
        count.clone(),
        ev(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
    ];
    for (n, text) in pieces.iter().enumerate() {
        lines.push(ev(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}})));
        if n % 100 == 0 {
            lines.push(json!({"type": "system", "subtype": "status", "status": n}));
        }
    }
    lines.extend([
        assistant(json!({"type": "text", "text": text})),
        ev(json!({"type": "content_block_stop", "index": 0})),
        ev(json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "t", "name": "Read", "input": {}}})),
        assistant(json!({"type": "tool_use", "id": "t", "name": "Read", "input": {"file_path": "a.png"}})),
        ev(json!({"type": "content_block_stop", "index": 1})),
        json!({"type": "user", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": [image], "is_error": false}]}, "parent_tool_use_id": null}),
        json!({"type": "result", "subtype": "success", "is_error": false, "terminal_reason": "completed", "result": "", "usage": {}, "modelUsage": {}}),
    ]);

    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let at = i.dir.join("launch.json");
    let mut launch: Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    launch["harness"] = json!("claude");
    std::fs::write(&at, launch.to_string()).unwrap();
    if format == "3" {
        drop(old_file(&i.file()));
    }
    let script = i.dir.join("lines");
    std::fs::write(&script, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let mut c = i.spawn_cmd(TOKEN, None);
    c.env("FAKE_TABLE", "1").env("FAKE_LINES", script);
    let mut child = Started::sidecar(c.spawn().unwrap(), &i.dir);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Give { deliveries: vec![prompt("prompt:m1/human", 1, "look")] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the turn's end");
    d.send(&FromDaemon::Give { deliveries: vec![close(1)] });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));

    let drawn = i.rows();
    let joined: Vec<&str> = drawn.iter().filter(|r| r.kind == "delta").map(|r| r.body["text"].as_str().unwrap()).collect();
    assert!(joined.concat() == text, "{} rows, {} of {} bytes", joined.len(), joined.concat().len(), text.len());
    assert!(joined.len() > 1 && joined.len() < pieces.len() / 10, "{} rows of {} pieces", joined.len(), pieces.len());
    assert!(drawn.iter().all(|r| !r.body.to_string().contains("thinking_tokens")));

    let rd = Reader::open(&i.file()).unwrap();
    let mut rows: Vec<Row> = Vec::new();
    loop {
        let after = Page::After(rows.last().map_or(0, |r| r.seq));
        let page: Vec<Row> = rd.read(&Read { raw: true, ..Read::page(after, 500) }).unwrap().items.into_iter().filter_map(|i| i.row().cloned()).collect();
        if page.is_empty() {
            break;
        }
        rows.extend(page);
    }
    let uuid = rows.iter().filter_map(|r| r.raw.as_ref()).find_map(|b| serde_json::from_slice::<Value>(b).unwrap()["command_uuid"].as_str().map(str::to_owned)).unwrap();
    let whole: Vec<String> = lines.iter().filter(|l| l["event"]["type"] != "content_block_delta").map(|l| l.to_string().replace("UUID", &uuid)).collect();
    let kept: Vec<String> = rows.iter().filter_map(|r| r.raw.clone()).map(|b| String::from_utf8(b).unwrap()).collect();
    // Before them the handshake's answer, and nothing else.
    assert_eq!(kept.len(), whole.len() + 1);
    assert!(kept[1..] == whole, "the first that differs: {:?}", kept[1..].iter().zip(&whole).position(|(a, b)| a != b));
    assert_eq!(rows.iter().filter(|r| r.raw.as_deref() == Some(count.to_string().as_bytes())).map(|r| r.kind.as_str()).collect::<Vec<_>>(), ["frame"]);

    let tool = rows.iter().find(|r| r.body["phase"] == "completed").unwrap();
    let source = &tool.body["output"][0]["source"];
    assert!(source["data"].is_null(), "the picture is in the body still");
    let frame: Value = serde_json::from_slice(tool.raw.as_ref().unwrap()).unwrap();
    let bytes = BASE64_STANDARD.decode(frame["message"]["content"][0]["content"][0]["source"]["data"].as_str().unwrap()).unwrap();
    let sha256: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(*source, json!({"type": "base64", "media_type": "image/png", "bytes": 300_000, "sha256": sha256}));
    assert_eq!(tool.body["pictures"], json!([0]));
    assert_eq!(bytes.len(), 300_000);

    let c = rusqlite::Connection::open(i.file()).unwrap();
    let text = |sql: &str| c.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(text("SELECT value FROM meta WHERE key = 'format'"), format);
    // The picture's frame, which is packed in a new file, comes out as it came in both.
    assert_eq!(text(&format!("SELECT typeof(raw) FROM event WHERE seq = {}", tool.seq)), if format == "3" { "text" } else { "blob" });
}
