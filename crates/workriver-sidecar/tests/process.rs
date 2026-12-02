//! The sidecar as a real process (sidecar.md 14.1, N2.1): kills at each step of the record
//! with a fail point named in the environment, a stop and a close acting when read, each
//! `then`, the instance lock, and the file read after its writer was killed mid-write.
//!
//! This binary has a main of its own (`harness = false`): it re-executes itself as the fake
//! harness (`--fake-harness`), as the sidecar (`--host <dir>`, the loop of
//! `workriver_sidecar::host` with the fake adapter) and as a writer to kill (`--writer
//! <file>`), so that libtest writes nothing into the fake harness's output. Every test makes
//! its own directories, data and daemon endpoint; nothing outside them is read or touched.
//! `cargo test --test process -- <part of a name>` runs the matching tests only.

mod common;

use std::io::{BufRead, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use common::daemon::{Daemon, Got};
use common::*;
use serde_json::{Value, json};
use workriver_sidecar::file::{Action, Evidence, Page, Reader, Row, Step, Tx, Writer};
use workriver_sidecar::launch::{AGENT_TOKEN, SIDECAR_TOKEN};
use workriver_sidecar::protocol::{Done, FromDaemon, How, Live, ToDaemon, TurnHow};

const TOKEN: &str = "sidecar-token-for-tests";
const WAIT: Duration = Duration::from_secs(10);

// ---- the roles this binary plays --------------------------------------------------------

/// The fake harness: the protocol of `testing::fake`, played by a script per prompt's text:
/// `quick` (a turn that ends at once), `hold` (a turn that runs until stopped), `slow` (one
/// that ends after 300 ms), `refuse` (an error reply), `gate` (a turn that ends, then it
/// reads nothing until the file `FAKE_GATE` holds a close's row, and logs how much then
/// reaches it), `chatty` (it ignores TERM, keeps talking every 5 ms and outlives
/// its input), `tool` (a command's item with its own process), `closein` (it closes its own
/// input and lives on). With `FAKE_LOG` it appends every line it reads, whole or cut short,
/// to that file: what the harness itself received.
fn fake_harness() -> i32 {
    let stdin = std::io::stdin();
    let out = std::sync::Arc::new(std::sync::Mutex::new(std::io::stdout()));
    let say = |v: Value| {
        let mut o = out.lock().unwrap();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    };
    // With FAKE_MEMBER it starts at once a process of its own group that outlives it, and
    // names it in that file.
    if let Ok(path) = std::env::var("FAKE_MEMBER") {
        let mut member = Command::new("/bin/sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let tmp = format!("{path}.tmp");
        std::fs::write(&tmp, member.id().to_string()).unwrap();
        std::fs::rename(&tmp, &path).unwrap();
        // Reaped here if it ends while the harness lives; it outlives the harness otherwise.
        std::thread::spawn(move || {
            let _ = member.wait();
        });
    }
    let log = std::env::var("FAKE_LOG").ok().map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap());
    let mut n = 0;
    let mut running: Option<String> = None;
    let mut outlive = false;
    let mut reader = stdin.lock();
    loop {
        let mut raw = Vec::new();
        if reader.read_until(b'\n', &mut raw).unwrap_or(0) == 0 {
            break;
        }
        let whole = raw.last() == Some(&b'\n');
        if let Some(mut l) = log.as_ref() {
            let head = String::from_utf8_lossy(&raw[..raw.len().min(60)]).into_owned();
            let _ = writeln!(l, "{} {} {}", if whole { "whole" } else { "cut" }, raw.len(), head.replace('\n', " "));
        }
        let Ok(v) = serde_json::from_slice::<Value>(&raw) else { continue };
        match v["t"].as_str().unwrap_or_default() {
            "begin" => say(json!({"t": "up", "session": format!("s{}", std::process::id()), "model": "fake-1", "version": "0.1"})),
            "prompt" => {
                n += 1;
                let t = format!("h{n}");
                let id = v["id"].clone();
                match v["text"].as_str().unwrap_or_default() {
                    "refuse" => say(json!({"t": "refused", "id": id, "error": "no"})),
                    "chatty" => {
                        // SAFETY: sets this process's disposition of one signal.
                        unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
                        say(json!({"t": "started", "turn": t}));
                        say(json!({"t": "echo", "id": id, "turn": t}));
                        let out = out.clone();
                        std::thread::spawn(move || loop {
                            {
                                let mut o = out.lock().unwrap();
                                let _ = writeln!(o, "{}", json!({"t": "say", "text": "still here"}));
                                let _ = o.flush();
                            }
                            std::thread::sleep(Duration::from_millis(5));
                        });
                        outlive = true;
                    }
                    "tool" => {
                        say(json!({"t": "started", "turn": t}));
                        say(json!({"t": "echo", "id": id, "turn": t}));
                        say(json!({"t": "tool", "item": "c1", "phase": "started", "title": "itself", "pid": std::process::id()}));
                        // A command that is already gone when its row is written.
                        let mut gone = std::process::Command::new("/usr/bin/true").spawn().unwrap();
                        let pid = gone.id();
                        gone.wait().unwrap();
                        say(json!({"t": "tool", "item": "c2", "phase": "completed", "title": "gone", "pid": pid}));
                        say(json!({"t": "ended", "turn": t, "how": "completed"}));
                    }
                    "gate" => {
                        say(json!({"t": "started", "turn": t}));
                        say(json!({"t": "echo", "id": id, "turn": t}));
                        say(json!({"t": "ended", "turn": t, "how": "completed"}));
                        // It reads nothing until the file says a close was read; then it takes
                        // whatever reaches it until nothing more comes for 200 ms, and logs
                        // how much that was.
                        let db = std::env::var("FAKE_GATE").unwrap();
                        let until = Instant::now() + Duration::from_secs(60);
                        while Instant::now() < until {
                            let seen = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                                .and_then(|c| c.query_row("SELECT COUNT(*) FROM action WHERE kind = 'close'", [], |r| r.get::<_, i64>(0)))
                                .unwrap_or(0);
                            if seen > 0 {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        // SAFETY: changes the flags of this process's own standard input.
                        let flags = unsafe { libc::fcntl(0, libc::F_GETFL) };
                        unsafe { libc::fcntl(0, libc::F_SETFL, flags | libc::O_NONBLOCK) };
                        let mut got = 0;
                        loop {
                            match reader.fill_buf() {
                                Ok([]) => break,
                                Ok(b) => {
                                    let k = b.len();
                                    got += k;
                                    reader.consume(k);
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                    let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
                                    // SAFETY: one valid pollfd.
                                    if unsafe { libc::poll(&mut p, 1, 200) } <= 0 {
                                        break;
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                        // SAFETY: as above.
                        unsafe { libc::fcntl(0, libc::F_SETFL, flags) };
                        if let Some(mut l) = log.as_ref() {
                            let _ = writeln!(l, "cut {got} drained");
                        }
                    }
                    "closein" => {
                        say(json!({"t": "started", "turn": t}));
                        say(json!({"t": "echo", "id": id, "turn": t}));
                        say(json!({"t": "ended", "turn": t, "how": "completed"}));
                        // SAFETY: closes this process's own standard input.
                        unsafe { libc::close(0) };
                        std::thread::sleep(Duration::from_secs(30));
                        return 0;
                    }
                    text => {
                        say(json!({"t": "started", "turn": t}));
                        say(json!({"t": "echo", "id": id, "turn": t}));
                        match text {
                            "hold" => running = Some(t),
                            "slow" => {
                                std::thread::sleep(Duration::from_millis(300));
                                say(json!({"t": "say", "text": "slow work done"}));
                                say(json!({"t": "ended", "turn": t, "how": "completed"}));
                            }
                            _ => {
                                say(json!({"t": "say", "text": "done"}));
                                say(json!({"t": "ended", "turn": t, "how": "completed"}));
                            }
                        }
                    }
                }
            }
            "stop" => {
                let t = v["turn"].as_str().unwrap_or_default().to_owned();
                if running.as_deref() == Some(t.as_str()) {
                    running = None;
                    say(json!({"t": "interrupted", "turn": t}));
                    say(json!({"t": "ended", "turn": t, "how": "interrupted"}));
                } else {
                    say(json!({"t": "nothing", "turn": t}));
                }
            }
            _ => {}
        }
    }
    if outlive {
        std::thread::sleep(Duration::from_secs(60));
    }
    0
}

fn host(dir: &Path) -> i32 {
    let me = std::env::current_exe().unwrap();
    workriver_sidecar::host::run(dir, &|_| Ok(Box::new(fake::Fake::at(me.clone()))))
}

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
    w.commit(&Tx { rows: rows(200), actions: vec![] }).unwrap();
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
}

impl Instance {
    /// An instance directory (mode 700) with its `launch.json` for `daemon`.
    fn new(generation: u32, daemon: &str) -> Instance {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("agents").join(AGENT);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let me = std::env::current_exe().unwrap();
        let l = launch(generation, &me, daemon, tmp.path());
        std::fs::write(dir.join("launch.json"), serde_json::to_vec(&l).unwrap()).unwrap();
        Instance { _tmp: tmp, dir }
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
            .env_remove(workriver_sidecar::host::FAIL)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        if let Some(f) = fail {
            c.env(workriver_sidecar::host::FAIL, f);
        }
        c
    }

    /// The harness's process, as `harness.json` names it.
    fn harness_pid(&self) -> Option<u32> {
        let v: Value = serde_json::from_slice(&std::fs::read(self.dir.join("harness.json")).ok()?).ok()?;
        v["pid"].as_u64().map(|p| p as u32)
    }

    fn rows(&self) -> Vec<Row> {
        Reader::open(&self.file()).unwrap().page(Page::After(0), 500).unwrap().into_iter().filter_map(|i| i.row().cloned()).collect()
    }

    /// What the harness itself received: one entry a line, whole or cut short, with its size.
    fn received(&self) -> Vec<(bool, usize, String)> {
        std::fs::read_to_string(self.dir.join("harness.log"))
            .unwrap_or_default()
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
/// reconnects without limit) and keep its harness. For a sidecar (`dir`), the harness that
/// `harness.json` names is ended first, its group with it, only if it was seen a child of this
/// very sidecar while that lived (checked when the test signals it, waits for it, or drops
/// it) and is still that process (pid and start time): another sidecar of the same directory
/// (the lock's owner, when this one was refused) keeps its own, and this one's harness is
/// ended even when it outlived its sidecar. Then the sidecar. Each is waited for, within a
/// bound.
struct Started {
    child: Child,
    dir: Option<PathBuf>,
    /// Its harness (pid and start time), once verified as this sidecar's own child while the
    /// sidecar lived: it is ended by this even after the sidecar is gone and it was reparented.
    harness: Option<(u32, u64)>,
}

impl Started {
    fn of(child: Child) -> Started {
        Started { child, dir: None, harness: None }
    }

    fn sidecar(child: Child, dir: &Path) -> Started {
        Started { child, dir: Some(dir.to_path_buf()), harness: None }
    }

    /// Takes the harness `harness.json` names as this sidecar's, if it is now its child.
    fn own(&mut self) {
        let named = self.dir.as_ref().and_then(|d| std::fs::read(d.join("harness.json")).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| {
            let (pid, start) = (u32::try_from(v["pid"].as_u64()?).ok()?, v["start"].as_u64()?);
            (workriver_sidecar::process::start(pid) == Some(start) && parent(pid) == Some(self.child.id())).then_some((pid, start))
        });
        if named.is_some() {
            self.harness = named;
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
        // Still that process (its start time), whoever its parent is now.
        let harness = self.harness.filter(|(pid, start)| workriver_sidecar::process::start(*pid) == Some(*start)).map(|(pid, _)| pid);
        if let Some(pid) = harness {
            // SAFETY: signals the group the harness leads, checked to be that harness just now.
            unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(pid) = harness {
            let until = Instant::now() + WAIT;
            while alive(pid) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// The parent of process `pid`, as `ps` reads it.
fn parent(pid: u32) -> Option<u32> {
    let out = Command::new("ps").args(["-o", "ppid=", "-p", &pid.to_string()]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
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

fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid as i32, 0) == 0 }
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

/// `hello`, then the first `owed` with `requests` and `events {after: 0}`.
fn bind(d: &mut Daemon, requests: Vec<workriver_sidecar::protocol::Request>) {
    hello(d);
    d.send(&FromDaemon::Owed { requests });
    d.send(&FromDaemon::Events { after: 0 });
}

fn up(d: &mut Daemon) {
    d.frame(WAIT, |f| matches!(f, ToDaemon::State { state: Live::Idle, session: Some(_), .. })).expect("the harness up");
}

fn outcome(d: &mut Daemon, action: &str) -> How {
    match d.frame(WAIT, |f| matches!(f, ToDaemon::Outcome { action: a, .. } if a == action)) {
        Some(ToDaemon::Outcome { how, .. }) => how,
        other => panic!("no outcome of {action}: {other:?}\n{:?}", d.log),
    }
}

fn kill(child: &mut Started, sig: i32) {
    child.own();
    // SAFETY: signals one child of this process.
    unsafe { libc::kill(child.id() as i32, sig) };
}

// ---- the tests --------------------------------------------------------------------------

/// The order of 4.2 under a kill at each step: the real sidecar killed (SIGKILL) at a fail
/// point; its file says how far the write went, and its harness goes with it.
fn a_kill_at_each_step_leaves_the_record_of_that_step() {
    // Read and nothing more is no attempt, as never read is (B4): no mark.
    let cases: [(&str, Evidence); 6] = [
        ("before:accepted", Evidence::NoMark(None)),
        ("after:accepted", Evidence::NoMark(None)),
        ("after:possibly_issued", Evidence::Marked),
        ("after:write", Evidence::Marked),
        ("before:done", Evidence::Marked),
        ("after:done", Evidence::Echo { turn: 1 }),
    ];
    for (point, want) in cases {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = i.spawn(Some(point));
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "quick") });
        let status = exits(&mut child, WAIT).unwrap_or_else(|| panic!("{point}: the sidecar was not killed"));
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGKILL), "{point}");
        assert_eq!(Reader::evidence_at(&i.file(), 1, "prompt:m1/human"), want, "{point}");
        let pid = i.harness_pid().expect("harness.json names the harness");
        assert!(gone_soon(pid), "{point}: the harness outlived its sidecar");
        // What the harness itself received: nothing before the write, the prompt from it on.
        let written = matches!(point, "after:write" | "before:done" | "after:done");
        assert_eq!(i.prompts_received(), usize::from(written), "{point}: {:?}", i.received());
    }
}

/// One effect for a request delivered twice, by its action id, with the real process.
fn a_request_published_twice_is_written_once() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "quick") });
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "quick") });
    d.send(&FromDaemon::Owed { requests: vec![prompt("prompt:m1/human", 1, "quick")] });
    assert_eq!(outcome(&mut d, "prompt:m1/human"), How::Done(Done::Prompted { turn: 1 }));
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
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "hold") });
    assert_eq!(outcome(&mut d, "prompt:m1/human"), How::Done(Done::Prompted { turn: 1 }));
    // The turn runs until something stops it: the stop does, when read.
    d.send(&FromDaemon::Ask { request: stop("order:o1", 1, 1) });
    assert_eq!(outcome(&mut d, "order:o1"), How::Done(Done::Interrupted { turn: 1 }));
    match d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })) {
        Some(ToDaemon::TurnEnded { how: TurnHow::Interrupted, stopped_by: Some(s), .. }) => {
            assert_eq!(s, "order:o1");
        }
        other => panic!("{other:?}"),
    }
    // A close in the middle of a turn, with a prompt behind it in the same set.
    d.send(&FromDaemon::Ask { request: prompt("prompt:m2/human", 1, "hold") });
    assert_eq!(outcome(&mut d, "prompt:m2/human"), How::Done(Done::Prompted { turn: 2 }));
    let harness = i.harness_pid().unwrap();
    d.send(&FromDaemon::Owed { requests: vec![close(1), prompt("prompt:m3/human", 1, "quick")] });
    match d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })) {
        Some(ToDaemon::Closed { outcome, .. }) => assert!(outcome.ended.iter().any(|p| p.pid == harness), "{outcome:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    assert!(!alive(harness));
    assert_eq!(Reader::evidence_at(&i.file(), 1, "prompt:m3/human"), Evidence::NoMark(Some(workriver_sidecar::protocol::Unwritten::Closed)));
    assert_eq!(i.rows().iter().filter(|r| r.kind == "prompt").count(), 2);
}

fn a_close_in_the_first_owed_starts_no_harness() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![close(1), prompt("prompt:m1/human", 1, "quick")]);
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    assert!(!i.dir.join("harness.json").exists());
    assert_eq!(outcome(&mut d, "prompt:m1/human"), How::NotWritten(workriver_sidecar::protocol::Unwritten::Closed));
}

/// The frames as the fixtures have them, sent as they are.
fn the_fixture_frames_drive_a_real_sidecar() {
    let fixture = |side: &str, name: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/__fixtures__/frames").join(side).join(format!("{name}.json"))).unwrap();
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(2, &d.url);
    let mut child = i.spawn(None);
    hello(&mut d);
    d.send_text(&fixture("from_daemon", "owed_empty"));
    // A new generation's position is 0 (3.5); the fixture's `events` names another.
    d.send(&FromDaemon::Events { after: 0 });
    up(&mut d);
    d.send_text(&fixture("unknown", "from_daemon_unknown_method"));
    d.send_text(&fixture("unknown", "from_daemon_unknown_what"));
    assert_eq!(outcome(&mut d, "order:o8"), How::NotWritten(workriver_sidecar::protocol::Unwritten::CannotRead));
    d.send_text(&fixture("from_daemon", "ask_close"));
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

fn each_then_is_carried_out() {
    // `close`, absent, or unknown: at once.
    for then in [Some("close"), None, Some("wait_for_me")] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = i.spawn(None);
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Refused { reason: "protocol".into(), speaks: Some(vec![2]), then: then.map(str::to_owned) });
        d.close();
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0), "{then:?}");
        assert!(i.rows().iter().any(|r| r.kind == "closed"), "{then:?}");
        assert_eq!(d.connections(), 1, "{then:?}: it connected again");
    }
    // `after_turn`: the turn goes on without a daemon, then it closes.
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = i.spawn(None);
        bind(&mut d, vec![]);
        up(&mut d);
        d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "slow") });
        assert_eq!(outcome(&mut d, "prompt:m1/human"), How::Done(Done::Prompted { turn: 1 }));
        d.send(&FromDaemon::Refused { reason: "protocol".into(), speaks: None, then: Some("after_turn".into()) });
        d.close();
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
        let rows = i.rows();
        let end = rows.iter().position(|r| r.kind == "turn" && r.body["phase"] == "ended").expect("the turn ended");
        let closed = rows.iter().position(|r| r.kind == "closed").expect("closed");
        assert!(end < closed);
        assert!(rows.iter().any(|r| r.kind == "message" && r.body["text"] == "slow work done"));
        d.drain();
        assert_eq!(d.connections(), 1);
    }
    // `stay`: nothing changes; it tries again only after 60 s.
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let mut child = i.spawn(None);
        bind(&mut d, vec![]);
        up(&mut d);
        let harness = i.harness_pid().unwrap();
        d.send(&FromDaemon::Refused { reason: "protocol".into(), speaks: Some(vec![2]), then: Some("stay".into()) });
        d.close();
        assert!(exits(&mut child, Duration::from_millis(1500)).is_none(), "a staying sidecar exited");
        assert!(alive(harness));
        d.drain();
        assert_eq!(d.connections(), 1);
        // A signal is a close by hand.
        kill(&mut child, libc::SIGTERM);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
        assert!(i.rows().iter().any(|r| r.kind == "closed"));
        assert!(gone_soon(harness));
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

fn the_lock_is_taken_on_a_retry_and_refused_to_a_second_sidecar() {
    let hold = |dir: &Path| {
        let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("lock")).unwrap();
        // SAFETY: `f` owns the descriptor.
        assert_eq!(unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
        f
    };
    // A holder that lets go within the retry: the sidecar takes the lock and goes on.
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let f = hold(&i.dir);
        let mut child = i.spawn(None);
        // The sidecar's first try found the lock held: it says so before it tries again.
        let until = Instant::now() + WAIT;
        while !std::fs::read_to_string(i.dir.join("sidecar.log")).unwrap_or_default().contains("the instance lock is held") {
            assert!(Instant::now() < until, "the sidecar never tried the lock");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(d.wait(Duration::ZERO, |g| matches!(g, Got::Connected(_))).is_none(), "connected before it held the lock");
        drop(f);
        bind(&mut d, vec![]);
        up(&mut d);
        kill(&mut child, libc::SIGTERM);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    }
    // A holder that stays: the sidecar exits with 75 after about 2 s, having done nothing.
    {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        let _f = hold(&i.dir);
        let started = Instant::now();
        let mut child = i.spawn(None);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_LOCKED));
        assert!(started.elapsed() >= Duration::from_millis(1900));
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
        let harness = i.harness_pid().expect("the owner's harness");
        let mut second = i.spawn(None);
        assert_eq!(exits(&mut second, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_LOCKED));
        assert_eq!(d.connections(), 1);
        // The refused one is let go while the owner runs: the owner's harness is not its.
        drop(second);
        assert!(alive(harness), "the refused sidecar's guard ended the owner's harness");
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
        r.step(workriver_sidecar::core::Input::Ended { reason: Some("gone".into()), group: Default::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    }
    let head = Reader::open(&i.file()).unwrap().head().unwrap();
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Ask { request: close(2) });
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
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("output.sqlite");
    for round in 0..3 {
        let barrier = tmp.path().join(format!("barrier{round}"));
        let before = Reader::open(&path).map(|r| r.head().unwrap()).unwrap_or(0);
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
            let page = reader.page(Page::After(after), 500).unwrap();
            let Some(last) = page.last() else { break };
            after = last.seq();
            seqs.extend(page.iter().map(|r| r.seq()));
        }
        let head = reader.head().unwrap();
        // The committed transaction whole, the one cut by the kill not at all.
        assert_eq!(head, before + 200, "round {round}");
        assert_eq!(seqs.len() as u64, head, "round {round}: the committed rows, whole");
        assert!(seqs.windows(2).all(|w| w[0] + 1 == w[1]));
        assert_eq!(reader.evidence(1, "x"), Evidence::NoMark(None));
        // The reader stays open; a writer opens the file again, commits, and checkpoints.
        let (mut w, loaded) = Writer::open(&path, 1).unwrap();
        assert_eq!(loaded.head, head);
        w.commit(&Tx { rows: vec![Row { seq: head + 1, generation: 1, turn: 0, kind: "delta".into(), at: "t".into(), body: json!({}), raw: None }], actions: vec![] }).unwrap();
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
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "gate") });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the first turn's end");
    // A prompt larger than any pipe: its write blocks; then the close.
    let big = "b".repeat(400_000);
    d.send(&FromDaemon::Ask { request: prompt("prompt:m2/human", 1, &big) });
    d.frame(WAIT, |f| matches!(f, ToDaemon::State { state: Live::Working, turn: 2, .. })).expect("the large prompt written");
    d.send(&FromDaemon::Ask { request: close(1) });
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
    assert_eq!(outcome(&mut d, "prompt:m2/human"), How::InDoubt(workriver_sidecar::protocol::Doubt::Gone));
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
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "chatty") });
    assert_eq!(outcome(&mut d, "prompt:m1/human"), How::Done(Done::Prompted { turn: 1 }));
    let harness = i.harness_pid().unwrap();
    let asked = Instant::now();
    d.send(&FromDaemon::Ask { request: close(1) });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed");
    let took = asked.elapsed();
    assert!(took < workriver_sidecar::host::CLOSE_ALL + Duration::from_secs(1), "the close took {took:?}");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    assert!(gone_soon(harness), "the harness that ignored TERM outlived the forced end");
}

/// A harness that closes its own input: the next write fails, and the sidecar ends it and
/// says so, the request it wrote in doubt.
fn a_harness_that_closes_its_input_is_ended() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "closein") });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the turn's end");
    std::thread::sleep(Duration::from_millis(100));
    d.send(&FromDaemon::Ask { request: prompt("prompt:m2/human", 1, "quick") });
    match d.frame(WAIT, |f| matches!(f, ToDaemon::Stopped { .. })) {
        Some(ToDaemon::Stopped { reason: Some(r), .. }) => assert!(r.contains("input"), "{r}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(outcome(&mut d, "prompt:m2/human"), How::InDoubt(workriver_sidecar::protocol::Doubt::Gone));
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

/// A command's process in its `tool` row (4.3, decision 97): the adapter gives `pid`; the
/// loop reads its start and its session when it writes the row; no frame says it.
fn a_tool_row_holds_its_process_as_the_loop_read_it() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "tool") });
    d.frame(WAIT, |f| matches!(f, ToDaemon::TurnEnded { .. })).expect("the turn's end");
    let harness = i.harness_pid().unwrap();
    kill(&mut child, libc::SIGTERM);
    exits(&mut child, WAIT).unwrap();
    let rows = i.rows();
    let tool = rows.iter().find(|r| r.kind == "tool" && r.body["item"] == "c1").expect("a tool row");
    // A process already gone: its pid alone.
    let gone = rows.iter().find(|r| r.kind == "tool" && r.body["item"] == "c2").expect("the gone one's row");
    assert!(gone.body["pid"].is_u64() && gone.body.get("start").is_none() && gone.body.get("sid").is_none(), "{}", gone.body);
    assert_eq!(tool.body["pid"].as_u64(), Some(u64::from(harness)));
    let start = workriver_sidecar::launch::HarnessFile::read(&i.dir).unwrap().start.unwrap();
    assert_eq!(tool.body["start"].as_u64(), Some(start), "the same reading as harness.json's");
    assert_eq!(tool.body["sid"].as_u64(), Some(u64::from(harness)), "the harness leads its session");
    assert!(!d.frames().iter().any(|f| f.encode().contains("\"sid\"")));
}

/// A refusal this version cannot read whole is carried out as `close` (3.2, D10).
fn a_refusal_it_cannot_read_whole_closes_the_real_sidecar() {
    let fixture = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/__fixtures__/frames/unknown/from_daemon_refused_then_object.json")).unwrap();
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    d.send_text(&fixture);
    d.close();
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    assert!(i.rows().iter().any(|r| r.kind == "closed"));
    d.drain();
    assert_eq!(d.connections(), 1, "it connected again");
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
    d.send(&FromDaemon::Ask { request: close(1) });
    d.frame(WAIT, |f| matches!(f, ToDaemon::Closed { .. })).expect("closed reached the daemon");
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
}

/// A sidecar started on a generation whose file already records that generation's close,
/// in any of its states: one sidecar per generation, and never a second (section 1). It
/// starts no harness, connects to no daemon, writes nothing, and exits with its own status.
fn a_second_sidecar_of_a_closed_generation_starts_nothing() {
    for state in [Step::Accepted, Step::PossiblyIssued, Step::Done] {
        let mut d = Daemon::start(TOKEN);
        let i = Instance::new(1, &d.url);
        {
            let (mut w, _) = Writer::open(&i.file(), 1).unwrap();
            let outcome = (state == Step::Done).then(|| json!({"ended": [], "alive": [], "unverifiable": []}));
            let close = Action { id: "close:a7/1".into(), generation: 1, kind: "close".into(), target: Some(json!("close")), state, outcome, seq: None, at: "t".into() };
            w.commit(&Tx { rows: vec![], actions: vec![close] }).unwrap();
        }
        let before = Reader::open(&i.file()).unwrap().evidence(1, "close:a7/1");
        let mut child = i.spawn(None);
        assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(workriver_sidecar::host::EXIT_SECOND), "{state:?}");
        assert!(!i.dir.join("harness.json").exists(), "{state:?}: a harness was started");
        assert!(d.wait(Duration::ZERO, |g| matches!(g, Got::Connected(_))).is_none(), "{state:?}: it connected");
        let r = Reader::open(&i.file()).unwrap();
        assert_eq!(r.head().unwrap(), 0, "{state:?}: it wrote a row");
        assert_eq!(r.evidence(1, "close:a7/1"), before);
    }
}

/// A shutdown has one deadline (6.1, 2.8 step 4). A close in the first owed, with no harness:
/// the sidecar is held 2 s at the commit of the close's row and the daemon sends no `events`;
/// it still exits within the forced end counted from when it read the close.
fn a_shutdown_ends_by_one_deadline_whatever_holds_it() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(Some("pause:close"));
    hello(&mut d);
    let read = Instant::now();
    d.send(&FromDaemon::Owed { requests: vec![close(1)] });
    // The hold: the close's row is in the file, the loop waits for `resume`.
    let until = Instant::now() + WAIT;
    // The close's row is in the file (its state is not what is waited for: read and nothing
    // more is no mark, B4).
    let recorded = |p: &std::path::Path| rusqlite::Connection::open_with_flags(p, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).and_then(|c| c.query_row("SELECT COUNT(*) FROM action WHERE id = 'close:a7/1'", [], |r| r.get::<_, i64>(0))).unwrap_or(0) > 0;
    while !i.file().exists() || !recorded(&i.file()) {
        assert!(Instant::now() < until, "the close was never recorded");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_secs(2));
    std::fs::write(i.dir.join("resume"), b"").unwrap();
    assert_eq!(exits(&mut child, WAIT).and_then(|s| s.code()), Some(0));
    let took = read.elapsed();
    assert!(took < workriver_sidecar::host::CLOSE_ALL + Duration::from_millis(700), "it exited {took:?} after it read the close");
    assert!(matches!(Reader::evidence_at(&i.file(), 1, "close:a7/1"), Evidence::Closed(_)));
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
        let member: u32 = std::fs::read_to_string(i.dir.join("member")).unwrap().parse().unwrap();
        let until = Instant::now() + WAIT;
        while alive(member) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let left = alive(member);
        if left {
            // SAFETY: the member this test's harness started, named in its file.
            unsafe { libc::kill(member as i32, libc::SIGKILL) };
        }
        assert!(!left, "{point}: the member {member} of the harness's group outlived the failed start");
        let stopped = i.rows().into_iter().find(|r| r.kind == "stopped").unwrap();
        assert!(stopped.body["group"]["ended"].as_array().unwrap().iter().any(|p| p["pid"] == member), "{point}: {}", stopped.body);
    }
}

/// A sidecar that died before its guard is dropped: its harness, reparented once the sidecar
/// is gone, is still its own and is ended with it.
fn a_dead_sidecars_guard_ends_its_reparented_harness() {
    let mut d = Daemon::start(TOKEN);
    let i = Instance::new(1, &d.url);
    let mut child = i.spawn(None);
    bind(&mut d, vec![]);
    up(&mut d);
    // A harness that ignores TERM and outlives its input.
    d.send(&FromDaemon::Ask { request: prompt("prompt:m1/human", 1, "chatty") });
    assert_eq!(outcome(&mut d, "prompt:m1/human"), How::Done(Done::Prompted { turn: 1 }));
    let harness = i.harness_pid().expect("the harness");
    kill(&mut child, libc::SIGKILL);
    child.wait().unwrap();
    assert!(alive(harness), "the harness went with its sidecar: nothing to test");
    drop(child);
    let left = alive(harness);
    if left {
        // SAFETY: the harness this test's sidecar started, as harness.json names it.
        unsafe { libc::kill(harness as i32, libc::SIGKILL) };
    }
    assert!(!left, "the guard left its dead sidecar's harness {harness} running");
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

/// The children of this process still there (`pgrep -P`).
fn children() -> Vec<u32> {
    let out = Command::new("pgrep").arg("-P").arg(std::process::id().to_string()).output().map(|o| o.stdout).unwrap_or_default();
    String::from_utf8_lossy(&out).split_whitespace().filter_map(|p| p.parse().ok()).collect()
}

// ---- the runner -------------------------------------------------------------------------

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--fake-harness") => std::process::exit(fake_harness()),
        Some("--host") => std::process::exit(host(Path::new(&args[2]))),
        Some("--writer") => std::process::exit(writer(Path::new(&args[2]), Path::new(&args[3]))),
        _ => {}
    }
    let tests: Vec<(&str, fn())> = vec![
        ("a_kill_at_each_step_leaves_the_record_of_that_step", a_kill_at_each_step_leaves_the_record_of_that_step),
        ("a_request_published_twice_is_written_once", a_request_published_twice_is_written_once),
        ("a_stop_and_a_close_act_when_read", a_stop_and_a_close_act_when_read),
        ("a_close_in_the_first_owed_starts_no_harness", a_close_in_the_first_owed_starts_no_harness),
        ("the_fixture_frames_drive_a_real_sidecar", the_fixture_frames_drive_a_real_sidecar),
        ("each_then_is_carried_out", each_then_is_carried_out),
        ("a_refused_token_with_no_harness_exits", a_refused_token_with_no_harness_exits),
        ("the_lock_is_taken_on_a_retry_and_refused_to_a_second_sidecar", the_lock_is_taken_on_a_retry_and_refused_to_a_second_sidecar),
        ("a_new_generation_of_a_real_sidecar_sends_no_row_of_an_earlier_one", a_new_generation_of_a_real_sidecar_sends_no_row_of_an_earlier_one),
        ("the_file_is_read_after_its_writer_is_killed_mid_write", the_file_is_read_after_its_writer_is_killed_mid_write),
        ("nothing_reaches_the_harness_after_its_close_was_read", nothing_reaches_the_harness_after_its_close_was_read),
        ("a_close_ends_by_its_deadline_whatever_the_harness_does", a_close_ends_by_its_deadline_whatever_the_harness_does),
        ("a_harness_that_closes_its_input_is_ended", a_harness_that_closes_its_input_is_ended),
        ("a_tool_row_holds_its_process_as_the_loop_read_it", a_tool_row_holds_its_process_as_the_loop_read_it),
        ("a_refusal_it_cannot_read_whole_closes_the_real_sidecar", a_refusal_it_cannot_read_whole_closes_the_real_sidecar),
        ("a_dropped_test_daemon_listens_no_more", a_dropped_test_daemon_listens_no_more),
        ("a_failing_test_leaves_no_process_behind", a_failing_test_leaves_no_process_behind),
        ("a_start_that_fails_ends_the_harness_group", a_start_that_fails_ends_the_harness_group),
        ("a_dead_sidecars_guard_ends_its_reparented_harness", a_dead_sidecars_guard_ends_its_reparented_harness),
        ("a_shutdown_ends_by_one_deadline_whatever_holds_it", a_shutdown_ends_by_one_deadline_whatever_holds_it),
        ("a_second_sidecar_of_a_closed_generation_starts_nothing", a_second_sidecar_of_a_closed_generation_starts_nothing),
        ("closed_reaches_the_daemon_though_an_older_acknowledgment_comes_first", closed_reaches_the_daemon_though_an_older_acknowledgment_comes_first),
    ];
    // libtest's own flags are accepted and ignored; any other argument filters by name.
    let filters: Vec<&String> = args[1..].iter().filter(|a| !a.starts_with('-')).collect();
    let mut failed = Vec::new();
    let mut ran = 0;
    for (name, test) in tests {
        if !filters.is_empty() && !filters.iter().any(|f| name.contains(f.as_str())) {
            continue;
        }
        ran += 1;
        let started = Instant::now();
        let mut ok = std::panic::catch_unwind(test).is_ok();
        // Every test ends and reaps what it started, whether it passed or failed.
        let left = children();
        if !left.is_empty() {
            println!("{name} left processes: {left:?}");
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
