//! What a machine's past costs when it joins (perf.md 5): on each connection, from its start to
//! the opening sent, confirmed and the first work, and, as an estimate from a replay, the
//! reading of the highest starts and the opening's text; at a restart of its service alone, the look at each old
//! instance lock. The machine has `count` agents that ran before. A round starts the service,
//! then cuts its connection once: its next waits would be longer each time. Two lines of JSON,
//! with every sample: 3 rounds before the 50 that count.
use super::*;
use workriver::link::wire::Opening;
use workriver::store::rusqlite::Connection;

const WARM: usize = 3;
/// The statement of `Record::acted` (store/machine.rs), which only the service can call.
const ACTED: &str = "SELECT agent, MAX(generation) FROM action JOIN beside USING(id)
    WHERE kind = 'launch' AND (state IN ('possibly_issued', 'done') OR may_have_run = 1 OR launch_outcome IS NOT NULL)
    GROUP BY agent ORDER BY agent";

fn rounds() -> usize { WARM + if std::env::var_os("PERF_SMOKE").is_some() { 2 } else { 50 } }

fn append(path: &Path, line: &str) {
    fs::OpenOptions::new().create(true).append(true).open(path).unwrap()
        .write_all(format!("{} {line}\n", sidecars::clock().unwrap()).as_bytes()).unwrap();
}

/// The machine service's own marks. `HOLD` is the control: a known wait before "opening-sent".
pub(super) fn gates(root: &Path) -> sidecars::Gates {
    let (output, work) = (root.join("joins"), root.join("joins"));
    let hold = root.join("hold");
    sidecars::Gates {
        output: Some(Arc::new(move |event| {
            if event == "opening" && hold.exists() {
                append(&output, "opening");
                return std::thread::sleep(HOLD);
            }
            if matches!(event, "opening" | "opening-sent" | "confirmed" | "connected" | "walked") { append(&output, event) }
            assert!(!event.starts_with("failed ") && !event.starts_with("retry "), "{event}");
        })),
        sweep_at: Some(Arc::new(move |_, a| if a.0.starts_with("order:") { append(&work, &format!("work {a}")) })),
        ..Default::default()
    }
}
const HOLD: Duration = Duration::from_millis(200);

/// `count` agents that ran here once, each with its directory, its output and its lock's file.
fn past(w: &World, root: &Path, count: usize) -> Vec<AgentId> {
    let intent = w.intent("joining");
    let machine = root.join("machine");
    let ids: Vec<_> = (0..count).map(|_|
        w.n.put_agent(Role::Worker, &w.project, Some(&intent), &w.n.me, &node::world::model("codex", None)).id).collect();
    let mut main = w.n.raw();
    let mut db = Connection::open(root.join("data/output.sqlite")).unwrap();
    let (stopped, copied) = (main.transaction().unwrap(), db.transaction().unwrap());
    for a in &ids {
        stopped.prepare_cached("UPDATE agent SET state='stopped' WHERE id=?1").unwrap().execute([a.as_str()]).unwrap();
        let dir = workriver::dev::instance(&machine, a).unwrap();
        let path = dir.join("output.sqlite");
        let (_, loaded) = workriver_sidecar::file::Writer::open(&path, 1).unwrap();
        Connection::open(path).unwrap().execute("INSERT INTO event(generation,turn,kind,at,body) VALUES(1,1,'message','then','{}')", []).unwrap();
        copied.prepare_cached("INSERT INTO output_file(agent_id,file,generation,seq) VALUES(?1,?2,1,1)").unwrap().execute([a.as_str(), &loaded.file]).unwrap();
        copied.prepare_cached("INSERT INTO output(agent_id,file,seq,part,generation,turn,kind,at,body) VALUES(?1,?2,1,0,1,1,'message','then','{}')").unwrap()
            .execute([a.as_str(), &loaded.file]).unwrap();
        let launch = json!({"protocol": PROTOCOL, "agent": a, "generation": 1, "role": "worker", "name": "past", "harness": "codex",
            "harness_path": "/never-started", "dir": dir, "daemon": "ws://127.0.0.1:1/api/sidecar", "home": dir, "port": 1, "path": "",
            "marker": format!("{a}/1/past")});
        fs::write(dir.join("launch.json"), launch.to_string()).unwrap();
        drop(workriver_sidecar::host::lock::try_once(&dir).unwrap());
    }
    stopped.commit().unwrap();
    copied.commit().unwrap();
    workriver::store::machine::sample_launches(&machine, &ids.iter().map(|a| (a.clone(), 1)).collect::<Vec<_>>()).unwrap();
    ids
}

fn ms(ns: u64) -> f64 { ns as f64 / 1e6 }

/// The marks of the one connection made since `from`, each named once and in this order.
fn joined(lines: &str, asked: usize) -> Option<[u64; 5]> {
    let marks: Vec<(u64, &str)> = lines.lines().map(|l| l.split_once(' ').unwrap()).map(|(at, k)| (at.parse().unwrap(), k)).collect();
    let work = format!("work order:{asked}");
    let first = |k: &str| marks.iter().find(|m| m.1 == k).map(|m| m.0);
    first("walked")?;
    let times = ["opening", "opening-sent", "confirmed", "connected", &work].map(first);
    let times = [times[0]?, times[1]?, times[2]?, times[3]?, times[4]?];
    assert_eq!(marks.iter().filter(|m| m.1 == "opening").count(), 1, "one connection a round");
    assert!(times.is_sorted(), "marks out of order: {times:?}");
    Some(times)
}

/// When the service says it begins to look at the directories (processes.rs).
struct Begins(Arc<Mutex<Option<(u64, String)>>>);
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Begins {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        struct Text(String);
        impl tracing::field::Visit for Text {
            fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) { self.0 += &format!("{}={v:?} ", f.name()); }
        }
        let at = sidecars::clock().unwrap();
        let mut text = Text(String::new());
        event.record(&mut text);
        if text.0.contains("instance directories at machine start") { *self.0.lock().unwrap() = Some((at, text.0)); }
    }
}

/// Opens the machine service, and marks what the look at the directories took of it.
pub(super) fn open<T>(root: &Path, open: impl FnOnce() -> T) -> T {
    use tracing_subscriber::layer::SubscriberExt as _;
    let begins = Arc::new(Mutex::new(None));
    let from = sidecars::clock().unwrap();
    let machine = tracing::subscriber::with_default(tracing_subscriber::registry().with(Begins(begins.clone())), open);
    let end = sidecars::clock().unwrap();
    let (at, said) = begins.lock().unwrap().take().expect("the look at the directories is logged");
    let count: usize = said.split("count=").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    fs::write(root.join("looked"), json!({"look": ms(end - at), "whole": ms(end - from), "count": count}).to_string()).unwrap();
    machine
}

/// A measurement longer than the guard of its process still ends and prints both its lines.
pub fn long() {
    let run = Command::new(std::env::current_exe().unwrap()).args(["--joining", "2"])
        .env("PERF_SMOKE", "1").env("CASE_SPENT", "1").stderr(std::process::Stdio::inherit()).output().unwrap();
    assert!(run.status.success(), "{}", run.status);
    let items: Vec<_> = String::from_utf8(run.stdout).unwrap().lines().filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["item"].as_str().unwrap().to_owned()).collect();
    assert_eq!(items, ["joining", "restart"]);
}

pub fn measure(count: usize) -> i32 {
    with_pair("joining", |_, _| {}, |server, w, port, _, _, root, run| {
        let ids = past(w, root, count);
        let log = root.join("joins");
        // `n` names the first work asked for: its own mark, and never an earlier round's.
        let round = |run: &mut Run, n: usize| {
            run.by = Instant::now() + 4 * Bounds::default().launch;
            run.machine.kill();
            fs::write(&log, "").unwrap();
            run.machine = Service::start(root, "--link-machine-service", port, "joining");
            let done = |run: &mut Run| run.until("walked", End::Event, || fs::read_to_string(&log).unwrap().contains(" walked\n").then_some(()));
            done(run);
            let looked: serde_json::Value = serde_json::from_slice(&fs::read(root.join("looked")).unwrap()).unwrap();
            assert!(looked["count"].as_u64().unwrap() >= count as u64, "{looked}: not every directory was there");
            server.gates.cut.send_replace(true);
            run.until("machine cut off", End::Event, || server.bound(&w.n.me).is_none().then_some(()));
            fs::write(&log, "").unwrap();
            server.gates.cut.send_replace(false);
            // The first work is asked for as soon as the data service has it bound.
            while server.bound(&w.n.me).is_none() {
                run.machine.check();
                assert!(Instant::now() < run.by, "the machine did not come back");
                std::thread::sleep(Duration::from_micros(100));
            }
            server.order(agents::MachineOrder::Sweep(ActionId(format!("order:{n}")), SweepTarget::Processes(vec![]), w.n.me.to_string()));
            done(run);
            let times = run.until("its first work begun", End::Event, || joined(&fs::read_to_string(&log).unwrap(), n));
            ([1, 2, 3, 4].map(|i| ms(times[i] - times[0])), ["look", "whole"].map(|k| looked[k].as_f64().unwrap()))
        };
        let samples: Vec<_> = (1..=rounds()).map(|n| round(run, n)).skip(WARM).collect();
        // The controls: a known wait before the opening is sent, and one lock held by somebody
        // unknown, which is looked at until the bound.
        fs::write(root.join("hold"), "").unwrap();
        let dir = root.join("machine/agents").join(ids[0].as_str());
        // The service itself can have it for a moment, in a look of its own.
        // The rounds may have taken longer than this process's own guard: this wait has its own.
        run.by = Instant::now() + 4 * Bounds::default().launch;
        let held = run.until("the lock", End::Released, || workriver_sidecar::host::lock::try_once(&dir).ok());
        let control = round(run, rounds() + 1);
        drop(held);
        assert!(control.0[0] >= ms(HOLD.as_nanos() as u64), "the wait is not seen: {control:?}");
        assert!(control.1[0] >= ms(Bounds::default().look_most.as_nanos() as u64), "the lock is not seen: {control:?}");

        // A replay on the same record, after the rounds and outside any connection: an estimate of
        // the reading and of the text's making, no part measured of a real connection.
        let record = Connection::open(root.join("machine/agents/machine.sqlite")).unwrap();
        let table: String = record.query_row("SELECT id FROM identity", [], |r| r.get(0)).unwrap();
        let mut bytes = 0;
        let replay: Vec<_> = (0..rounds()).map(|_| {
            let from = sidecars::clock().unwrap();
            let acted: Vec<(String, u32)> = record.prepare(ACTED).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
            let read = sidecars::clock().unwrap();
            assert_eq!(acted.len(), count, "every agent of the past");
            let opening = Opening { version: Some(env!("CARGO_PKG_VERSION").into()), data: Some(root.join("machine")), ssh: None, machine: w.n.me.to_string(),
                start: workriver_unit::new_id(), command_table: table.clone(), remaining: vec![], acted, lines: false };
            let text = serde_json::to_string(&opening).unwrap();
            let composed = sidecars::clock().unwrap();
            bytes = text.len();
            [ms(read - from), ms(composed - read)]
        }).skip(WARM).collect();
        println!("{}", json!({"item": "joining", "agents": count, "columns": ["sent", "confirmed", "connected", "first_work"],
            "samples": samples.iter().map(|s| s.0).collect::<Vec<_>>(), "control": control.0, "control_hold_ms": ms(HOLD.as_nanos() as u64),
            "replay": {"columns": ["read", "compose"], "samples": replay, "bytes": bytes}}));
        println!("{}", json!({"item": "restart", "agents": count, "columns": ["look", "whole"],
            "samples": samples.iter().map(|s| s.1).collect::<Vec<_>>(), "control": control.1}));
    });
    0
}
