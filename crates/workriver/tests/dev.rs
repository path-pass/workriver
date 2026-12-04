//! A0 (docs/design/next/page.md 21.3, 21.7): the development build's executable,
//! `workriver-next`, run as a process: `serve` on a data directory with the fake harness, and
//! `seed`'s profiles (perf.md 1, 5) with their writers (data.md 2). Every case runs the
//! executable on a temporary directory of its own and takes its port from the system; the
//! seeded source of ids and times is set only inside those processes, never in this one.

mod node;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use node::TestFacts;
use tempfile::TempDir;
use workriver::access::{self, Caller, Connection, Standing};
use workriver::ids::IntentId;
use workriver::dev::seed::profile::{self, Profile};
use workriver::projects::{self, Approvals, Here, How, Model, NewProject, PageMachine};
use workriver_chat::{Channel, Chat, Place};
use workriver_store::Sqlite;
use workriver_store::rusqlite::{self, OpenFlags};
use workriver_unit::Backend;

const EXE: &str = env!("CARGO_BIN_EXE_workriver-next");

/// A port nothing listens on now, chosen by the system; never 47820.
fn free_port() -> u16 {
    loop {
        let p = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        if p != 47820 {
            return p;
        }
    }
}

/// A running `serve`; dropping it ends its sidecars and harnesses (the end file), kills it,
/// and waits until no process of its data directory is left.
struct Serve {
    child: Child,
    data: PathBuf,
    port: u16,
    /// What it wrote to stderr, beside the data directory.
    log: PathBuf,
}

impl Serve {
    /// `serve` on `data`, once it said it serves; or what it said when it ended first.
    fn start(data: &Path) -> Result<Serve, String> {
        let port = free_port();
        let log = data.with_extension(format!("serve-{port}.log"));
        let mut child = Command::new(EXE)
            .args(["serve", "--data"])
            .arg(data)
            .args(["--port", &port.to_string()])
            .env("RUST_LOG", "info")
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(line) = rx.recv_timeout(Duration::from_millis(50)) {
                if line.starts_with("serving ") {
                    return Ok(Serve { child, data: data.to_path_buf(), port, log });
                }
            }
            if let Some(status) = child.try_wait().unwrap() {
                return Err(format!("{status}: {}", std::fs::read_to_string(&log).unwrap()));
            }
            assert!(Instant::now() < deadline, "serve did not start in time");
        }
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        std::fs::write(workriver::dev::end_file(&self.data), b"").unwrap();
        let _ = self.child.kill();
        let _ = self.child.wait();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !left(&self.data).is_empty() || listens(self.port) {
            assert!(Instant::now() < deadline, "left after serve: {:?}, listening on {}: {}", left(&self.data), self.port, listens(self.port));
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = std::fs::remove_file(workriver::dev::end_file(&self.data));
    }
}

/// The processes whose arguments or environment name `data` (a sidecar names its instance
/// directory, a fake harness its end file).
fn left(data: &Path) -> Vec<String> {
    let out = Command::new("ps").args(["-E", "-axww", "-o", "pid=,command="]).output().unwrap();
    let me = std::process::id().to_string();
    let needle = data.display().to_string();
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(&needle) && !l.contains(" ps ") && l.split_whitespace().next() != Some(me.as_str())).map(|l| l.chars().take(200).collect()).collect()
}

fn listens(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_err()
}

/// `seed`, and what it reported.
fn seed(data: &Path, profile: &str, seed: u64) -> serde_json::Value {
    let out = Command::new(EXE).args(["seed", "--data"]).arg(data).args(["--profile", profile, "--seed", &seed.to_string()]).output().unwrap();
    assert!(out.status.success(), "seed {profile}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A read-only connection to a data directory's store (while `serve` may be running).
fn peek(data: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open_with_flags(data.join("workriver.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn one<T: rusqlite::types::FromSql>(c: &rusqlite::Connection, sql: &str) -> T {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// The store of a stopped data directory, with the user's caller over `facts`.
fn open(data: &Path) -> (workriver::ids::MachineId, Sqlite) {
    let me = workriver::dev::machine_of(data, false).unwrap().expect("a data directory names its machine");
    let b = Sqlite::open(&data.join("workriver.sqlite"), &me, &workriver::dev::schema()).unwrap();
    (me, b)
}

fn user<'a>(b: &Sqlite, me: &workriver::ids::MachineId, facts: &'a TestFacts) -> Caller<'a, Sqlite> {
    let secret = access::standing(b, me, Standing::User).unwrap();
    Caller::new(access::authenticate(b, secret.expose()).unwrap(), Connection::default(), facts)
}

/// A data directory not made yet: `serve` makes it.
fn private(data: &Path) -> PathBuf {
    data.join("data")
}

// ---- serve ------------------------------------------------------------------------------

#[test]
fn serve_holds_the_data_directory_and_a_second_serve_is_refused() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    let first = Serve::start(&data).unwrap();
    // The directory is the daemon's alone: private, and locked against a second daemon.
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
    let second = Serve::start(&data).err().expect("a second serve on the same directory is refused");
    assert!(second.contains("another daemon"), "{second}");
    // The first still serves.
    assert!(first.child.id() > 0 && listens(first.port));
    drop(first);
    // Once it is stopped, the directory can be served again.
    drop(Serve::start(&data).unwrap());
}

#[test]
fn a_new_directory_takes_the_page_machines_role() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    drop(Serve::start(&data).unwrap());
    let hub = {
        let (me, b) = open(&data);
        let hub = b.read(|v| projects::newest_hub(&b, v)).unwrap().expect("the page machine's role is taken");
        assert_eq!(hub.machine, me, "this machine holds it");
        assert_eq!(hub.how, How::First);
        hub
    };
    // Served again, it keeps the role: no second claim.
    drop(Serve::start(&data).unwrap());
    let (_, b) = open(&data);
    let again = b.read(|v| projects::newest_hub(&b, v)).unwrap().unwrap();
    assert_eq!((again.id, again.n), (hub.id, hub.n));
    assert_eq!(one::<i64>(&peek(&data), "SELECT COUNT(*) FROM hub"), 1);
}

#[test]
fn a_fake_agent_starts_and_its_sidecar_connects() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    drop(Serve::start(&data).unwrap());
    // The one route there is: a project, whose manager the daemon starts when it starts.
    {
        let (me, b) = open(&data);
        let facts = TestFacts::default();
        let user = user(&b, &me, &facts);
        let hub = b.read(|v| projects::newest_hub(&b, v)).unwrap().unwrap();
        let page = PageMachine { n: hub.n, machine: hub.machine };
        let here = Here { me: me.clone(), service_runs: true, remembered: Box::new(move |_| Ok(Some(page.clone()))) };
        let new = NewProject { title: "harbor".into(), manager: Model { harness: "claude".into(), model: None }, lead: Model { harness: "codex".into(), model: None }, approvals: Approvals::Ask };
        projects::add_project(&b, &here, &user, &new).unwrap();
    }
    let serve = Serve::start(&data).unwrap();
    let c = peek(&data);
    let deadline = Instant::now() + Duration::from_secs(60);
    let id: String = loop {
        let row: Option<(String, String, Option<String>)> = c.query_row("SELECT id, state, start_error FROM agent WHERE role = 'manager'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok();
        if let Some((id, state, _)) = &row {
            if state == "idle" {
                break id.clone();
            }
        }
        if Instant::now() >= deadline {
            panic!("the manager did not come up: {row:?}\n{}", std::fs::read_to_string(&serve.log).unwrap());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Its sidecar connected and wrote its output: the state it reported is in the file.
    let output = data.join("agents").join(&id).join("output.sqlite");
    let states: i64 = rusqlite::Connection::open_with_flags(&output, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap().query_row("SELECT COUNT(*) FROM event WHERE kind = 'state'", [], |r| r.get(0)).unwrap();
    assert!(states > 0, "no state in {}", output.display());
    drop(serve);
    assert!(left(&data).is_empty());
}

// ---- seed -------------------------------------------------------------------------------

/// Every synced row of a store (the tables with an owner) and every row of every output file,
/// ids and times included, each table's rows in the order of all their columns.
fn generated(data: &Path) -> BTreeMap<String, Vec<String>> {
    fn dump(c: &rusqlite::Connection, tables: &[String], prefix: &str, into: &mut BTreeMap<String, Vec<String>>) {
        for t in tables {
            let cols: Vec<String> = c.prepare(&format!("SELECT name FROM pragma_table_info('{t}')")).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            let order: Vec<String> = (1..=cols.len()).map(|i| i.to_string()).collect();
            let mut st = c.prepare(&format!("SELECT * FROM \"{t}\" ORDER BY {}", order.join(","))).unwrap();
            let rows = st
                .query_map([], |r| {
                    let vals: Vec<String> = (0..cols.len())
                        .map(|i| match r.get_ref(i).unwrap() {
                            rusqlite::types::ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                            v => format!("{v:?}"),
                        })
                        .collect();
                    Ok(vals.join("|"))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            into.insert(format!("{prefix}{t}"), rows);
        }
    }
    let mut out = BTreeMap::new();
    let c = peek(data);
    let synced: Vec<String> = c
        .prepare("SELECT m.name FROM sqlite_master m WHERE m.type = 'table' AND EXISTS (SELECT 1 FROM pragma_table_info(m.name) p WHERE p.name = 'owner') ORDER BY m.name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(synced.len() > 20, "{synced:?}");
    dump(&c, &synced, "", &mut out);
    let mut files: Vec<PathBuf> = std::fs::read_dir(data.join("agents")).unwrap().map(|e| e.unwrap().path().join("output.sqlite")).collect();
    files.sort();
    for f in files {
        let c = rusqlite::Connection::open_with_flags(&f, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        // Every table but `meta`, which holds the file's own identity (random, made by the
        // sidecar crate's writer) and its format: not a row of the output.
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'meta' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let name = f.parent().unwrap().file_name().unwrap().to_string_lossy().to_string();
        dump(&c, &tables, &format!("{name}/"), &mut out);
    }
    out.insert("machine".into(), vec![std::fs::read_to_string(data.join("machine")).unwrap()]);
    out
}

#[test]
fn seed_twice_with_one_seed_generates_the_same_rows() {
    let tmp = TempDir::new().unwrap();
    let (a, b, c) = (tmp.path().join("a"), tmp.path().join("b"), tmp.path().join("c"));
    seed(&a, "demo", 7);
    seed(&b, "demo", 7);
    seed(&c, "demo", 8);
    let (ga, gb, gc) = (generated(&a), generated(&b), generated(&c));
    let rows: usize = ga.values().map(Vec::len).sum();
    assert!(rows > 1000 && ga.keys().any(|k| k.contains("/event")), "{rows} rows");
    for (k, v) in &ga {
        assert_eq!(Some(v), gb.get(k), "{k} differs between two runs of one seed");
    }
    assert_eq!(ga.len(), gb.len());
    // The comparison can tell: another seed gives other rows.
    assert_ne!(ga, gc);
}

/// perf.md 1's counts and shapes, for A0's tables, as profile `p`'s parameters give them: the
/// one check of a profile's shape, on the year and on the year scaled down.
fn has_perfs_shapes(data: &Path, p: &Profile) {
    let c = peek(data);
    let n = |sql: &str| one::<i64>(&c, sql) as usize;
    let list = |sql: &str| -> Vec<usize> { c.prepare(sql).unwrap().query_map([], |r| r.get::<_, i64>(0)).unwrap().map(|x| x.unwrap() as usize).collect() };
    // The counts.
    assert_eq!(n("SELECT COUNT(*) FROM project"), p.projects);
    assert_eq!(n("SELECT COUNT(*) FROM machine"), p.machines);
    assert_eq!(n("SELECT COUNT(*) FROM intent"), p.intents);
    assert_eq!(n("SELECT COUNT(*) FROM line"), p.lines);
    assert_eq!(n("SELECT COUNT(*) FROM task"), p.tasks);
    assert_eq!(n("SELECT COUNT(*) FROM finding"), p.findings);
    assert_eq!(n("SELECT COUNT(*) FROM message"), p.messages);
    assert_eq!(n("SELECT COUNT(*) FROM agent"), p.agents);
    // Long channels and threads, the longest first, each at least its size.
    let channels = list(&format!("SELECT COUNT(*) AS k FROM chat_order WHERE intent_id <> '' AND thread_root = '' GROUP BY intent_id ORDER BY k DESC LIMIT {}", p.long_channels.len()));
    assert!(channels.iter().zip(&p.long_channels).all(|(have, want)| have >= want) && channels.len() == p.long_channels.len(), "channels {channels:?} for {:?}", p.long_channels);
    let threads = list(&format!("SELECT COUNT(*) AS k FROM chat_order WHERE thread_root <> '' GROUP BY thread_root ORDER BY k DESC LIMIT {}", p.long_threads.len()));
    assert!(threads.iter().zip(&p.long_threads).all(|(have, want)| have >= want) && threads.len() == p.long_threads.len(), "threads {threads:?} for {:?}", p.long_threads);
    // Long messages (2 to 20 KB): their share, within a point.
    let long = n("SELECT COUNT(*) FROM message WHERE length(text) BETWEEN 2048 AND 20480");
    let share = long as f64 * 100.0 / p.messages as f64;
    assert!((share - p.long_messages as f64).abs() <= 1.0, "{long} long messages: {share:.2}%");
    // Many at once: the intents under way, on every machine they can be, the live agent rows,
    // the intents with a gate waiting for the user.
    assert_eq!(n("SELECT COUNT(*) FROM intent WHERE state = 'delegated'"), p.live);
    assert_eq!(n("SELECT COUNT(DISTINCT machine_id) FROM intent WHERE state = 'delegated'"), p.live.min(p.machines));
    assert_eq!(n("SELECT COUNT(*) FROM agent WHERE state <> 'closed'"), p.live_agents);
    assert_eq!(n("SELECT COUNT(DISTINCT intent_id) FROM task WHERE kind = 'gate' AND state = 'waiting'"), p.needing_you);
    assert_eq!(n("SELECT COUNT(*) FROM intent WHERE state = 'draft'"), p.drafts);
    // The large intent.
    if let Some(large) = p.large {
        let have: (i64, i64, i64) = c
            .query_row(
                "SELECT (SELECT COUNT(*) FROM line l WHERE l.intent_id = i.id), (SELECT COUNT(*) FROM task t WHERE t.intent_id = i.id),
                        (SELECT COUNT(*) FROM finding f JOIN task t ON t.id = f.task_id WHERE t.intent_id = i.id)
                 FROM intent i ORDER BY 2 DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((have.0 as usize, have.1 as usize, have.2 as usize), large);
    }
}

/// The year itself takes minutes in a release build and about an hour in a debug one: run it
/// with `cargo test --release -p workriver --test dev -- --ignored seed_year_has_perfs_shapes`.
/// The default suite runs the same generator and the same check on the year scaled down.
#[test]
#[ignore = "the year profile: run in a release build (see the comment)"]
fn seed_year_has_perfs_shapes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year");
    let report = seed(&data, "year", 1);
    has_perfs_shapes(&data, &profile::named("year").unwrap());
    eprintln!("year: {report}");
}

#[test]
fn seed_year_scaled_down_has_perfs_shapes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year-10");
    seed(&data, "year/10", 1);
    has_perfs_shapes(&data, &profile::named("year/10").unwrap());
}

#[test]
fn every_seeded_row_is_in_its_writers_stream() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("small");
    seed(&data, "small", 3);
    let c = peek(&data);
    let page: String = std::fs::read_to_string(data.join("machine")).unwrap();
    // The team's machine of an intent; a row of a team's record must be on it.
    let team = "(SELECT machine_id FROM intent WHERE id = x.intent_id)";
    let of_task = "(SELECT i.machine_id FROM task t JOIN intent i ON i.id = t.intent_id WHERE t.id = x.task_id)";
    let agent_side = "(SELECT CASE WHEN a.role = 'manager' THEN 'hub' ELSE a.owner END FROM agent a WHERE a.id = x.agent_id)";
    // data.md 2, table by table: the stream each row must be in.
    let rules: Vec<(&str, String)> = vec![
        ("hub", "'hub'".into()),
        ("machine", "'hub'".into()),
        ("project", "'hub'".into()),
        ("repository", "'hub'".into()),
        ("project_machine", "'hub'".into()),
        ("intent", "'hub'".into()),
        ("todo", "'hub'".into()),
        ("merge", "'hub'".into()),
        ("chat_read", "'hub'".into()),
        ("team", team.into()),
        ("line", team.into()),
        ("task", team.into()),
        ("merge_request", team.into()),
        ("note", team.into()),
        ("task_dep", of_task.into()),
        ("evidence", of_task.into()),
        ("finding", of_task.into()),
        ("merge_result", "(SELECT i.machine_id FROM merge_request r JOIN intent i ON i.id = r.intent_id WHERE r.id = x.request_id)".into()),
        // Every agent's row, the manager's too, on the machine it runs on: a manager on the
        // page machine, a team's agents on the team's machine.
        ("agent", format!("CASE WHEN x.role = 'manager' THEN '{page}' ELSE {team} END")),
        // A delivery to a manager on P, to a teamlead or worker on its machine; its tries
        // with it.
        ("delivery", format!("COALESCE({agent_side}, CASE WHEN x.recipient = 'manager' THEN 'hub' ELSE {team} END)")),
        ("delivery_attempt", agent_side.into()),
        // The project channel ordered by P, an intent's channel by its team's machine (P while
        // it has none).
        ("chat_order", format!("CASE WHEN x.intent_id = '' THEN 'hub' ELSE COALESCE({team}, 'hub') END")),
        // A manager's or the user's words on P, a teamlead's or worker's on its machine, a
        // system message in the stream of the record it shows.
        (
            "message",
            format!(
                "CASE WHEN x.author = 'human' THEN 'hub'
                      WHEN x.author = 'system' THEN CASE WHEN x.record_kind IN ('merge', 'intent', '') THEN 'hub' ELSE {team} END
                      ELSE (SELECT CASE WHEN a.role = 'manager' THEN 'hub' ELSE a.owner END FROM agent a WHERE a.id = x.author) END"
            ),
        ),
        // The arrival numbers in the stream of the deliveries they number; what a side has
        // arrived, by that side.
        ("counter", "x.owner".into()),
        ("delivery_seen", "x.owner".into()),
        ("machine_harness", "x.machine_id".into()),
        ("reminder", "x.owner".into()),
    ];
    let synced: Vec<String> = c
        .prepare("SELECT m.name FROM sqlite_master m WHERE m.type = 'table' AND EXISTS (SELECT 1 FROM pragma_table_info(m.name) p WHERE p.name = 'owner')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for t in &synced {
        assert!(rules.iter().any(|(r, _)| r == t), "no writer rule for table {t}");
    }
    let mut checked = 0;
    for (t, want) in &rules {
        let rows = one::<i64>(&c, &format!("SELECT COUNT(*) FROM \"{t}\""));
        let wrong: Vec<String> = c
            .prepare(&format!("SELECT x.owner || ' <> ' || COALESCE({want}, 'NULL') FROM \"{t}\" x WHERE x.owner IS NOT {want} LIMIT 5"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(wrong.is_empty(), "{t}: rows in the wrong stream: {wrong:?}");
        checked += rows;
    }
    // Both kinds of stream are written: P, the page machine's and the other machine's.
    let owners: i64 = one(&c, "SELECT COUNT(DISTINCT owner) FROM message");
    assert_eq!(owners, 3);
    // Every row a machine's or P's: what the packets of each stream carried.
    for stream in ["hub".to_string(), page.trim().to_string()] {
        assert!(one::<i64>(&c, &format!("SELECT COUNT(*) FROM agent WHERE owner = '{stream}'")) + one::<i64>(&c, &format!("SELECT COUNT(*) FROM intent WHERE owner = '{stream}'")) > 0);
    }
    assert!(checked > 5000, "{checked}");
}

#[test]
fn the_store_opens_what_seed_wrote() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 5);
    // The owners' reads read it.
    {
        let (me, b) = open(&data);
        let facts = TestFacts::default();
        let user = user(&b, &me, &facts);
        let projects = b.read(|v| Ok::<_, workriver_unit::Fault>(projects::open_projects(&b, v, &user))).unwrap().unwrap();
        assert_eq!(projects.len(), 2);
        let longest: String = one(&peek(&data), "SELECT intent_id FROM chat_order WHERE intent_id <> '' AND thread_root = '' GROUP BY intent_id ORDER BY COUNT(*) DESC LIMIT 1");
        let intent = IntentId::parse(&longest).unwrap();
        let shown = b.read(|v| workriver::work::intent(&b, v, &intent)).unwrap().expect("its intent");
        assert_eq!(shown.id, intent);
        let b = Arc::new(b);
        let chat = Chat::new(Arc::clone(&b), |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i));
        let page = b
            .read(|v| {
                let scope = access::chat::scope(&*b, v, &user.principal(v).unwrap()).unwrap();
                Ok::<_, workriver_unit::Fault>(chat.read(v, &scope, Place { channel: Channel::Intent(intent.clone()), root: None }, None, 50, scope.hub.clone()).unwrap())
            })
            .unwrap();
        assert_eq!(page.messages.len(), 50);
        assert!(page.older.is_some());
    }
    // The daemon opens it, and serves.
    let serve = Serve::start(&data).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(listens(serve.port));
    drop(serve);
}
