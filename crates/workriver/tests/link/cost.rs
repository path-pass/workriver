//! Reconnect to one new row, or catch up on every file. One fresh pair per run.
//! A separate writer makes the histories so its allocations never count as a service's.
use super::*;

pub(super) fn positions(root: PathBuf) -> sidecars::OutputTap {
    let count = AtomicU64::new(0);
    Arc::new(move |event| {
        if event.starts_with("position ") {
            count.fetch_add(1, Ordering::Relaxed);
        } else if event == "empty" && count.load(Ordering::Relaxed) != 0 {
            publish_marker(root.join("positions"), count.load(Ordering::Relaxed).to_string()).unwrap();
        } else if event.starts_with("failed ") || event.starts_with("retry ") {
            publish_marker(root.join("error"), event).unwrap();
        }
    })
}

pub fn files(args: &[String]) -> i32 {
    let root = Path::new(&args[0]);
    let rows: u64 = args[1].parse().unwrap();
    for id in fs::read_dir(root).unwrap() {
        let dir = id.unwrap().path();
        if dir.is_dir() {
            day::generate(&dir, false, rows);
            if dir.ends_with(&args[2]) {
                let source = workriver::store::rusqlite::Connection::open(dir.join("output.sqlite")).unwrap();
                source.execute("INSERT INTO event(generation,turn,kind,at,body) VALUES(1,1,'message','2026-01-02T00:00:00Z',?1)",
                    [format!(r#"{{"text":"marked{rows:0111}"}}"#)]).unwrap();
            }
        }
    }
    0
}

#[cfg(target_os = "linux")]
fn memory(pid: u32) -> [u64; 2] {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    ["VmRSS:", "VmHWM:"].map(|key| {
        status.lines().find_map(|s| s.strip_prefix(key)).unwrap().split_whitespace().next().unwrap().parse().unwrap()
    })
}

#[cfg(not(target_os = "linux"))]
fn memory(_: u32) -> Option<()> { None }

pub fn run(args: &[String]) -> i32 {
    let count: usize = args[0].parse().unwrap();
    let rows: u64 = args[1].parse().unwrap();
    if args.len() == 3 { return directories(count, &args[2]); }
    assert!(rows == 0 || rows >= 8 && rows <= 216_000 && rows % 8 == 0);
    let (tx, rx) = std::sync::mpsc::channel();
    let meter = std::sync::OnceLock::new();
    with_pair("cost", |opened, _| {
        let out = opened.parts().output;
        out.check_flush();
        out.writer_times.set(Default::default()).unwrap();
        meter.set(out).ok().unwrap();
        assert!(out.at_commit.set(Box::new(move |ok, agent, seq| {
            if ok { tx.send((sidecars::clock().unwrap(), agent.to_owned(), seq)).unwrap(); }
        })).is_ok());
    }, |server, w, _, _, _, root, run| {
        let intent = w.intent("cost");
        server.gates.cut.send_replace(true);
        run.until("machine offline", End::Event, || server.bound(&w.n.me).is_none().then_some(()));
        let machine = root.join("machine");
        let mut ids: Vec<_> = (0..count).map(|_| {
            let a = w.n.put_agent(Role::Worker, &w.project, Some(&intent), &w.n.me, &node::world::model("codex", None));
            workriver::dev::instance(&machine, &a.id).unwrap();
            a.id.to_string()
        }).collect();
        ids.sort();
        let last = ids.last().unwrap();
        assert!(Command::new(std::env::current_exe().unwrap()).arg("--output-files").arg(machine.join("agents"))
            .arg(rows.to_string()).arg(last).status().unwrap().success());
        workriver::store::machine::sample_launches(&machine,
            &ids.iter().map(|a|(AgentId::parse(a).unwrap(),1)).collect::<Vec<_>>()).unwrap();
        let rss = || [memory(std::process::id()), memory(run.machine.child.id())];
        let before = rss();
        fs::write(root.join("measure"), "").unwrap();
        server.gates.cut.send_replace(false);
        let mut commits = 0;
        let mut ends = 0;
        let mut mark = None;
        let until = run.until("all histories and live mark", End::Event, || {
            assert!(!root.join("error").exists());
            for (at, agent, seq) in rx.try_iter() {
                commits += 1;
                if seq == rows + u64::from(&agent == last) {
                    ends += 1;
                    if &agent == last { mark = Some(at); }
                    if ends == if rows == 0 { 1 } else { count } { return Some(at) }
                }
            }
            None
        });
        run.until("position count", End::Event, || {
            assert!(!root.join("error").exists());
            root.join("positions").exists().then_some(())
        });
        let after = rss();
        let number = |key| fs::read_to_string(root.join(key)).unwrap().parse::<u64>().unwrap();
        let start = number("connected");
        let positions = number("positions");
        assert_eq!(positions, count as u64);
        let [wait,hold] = meter.get().unwrap().writer_times.get().unwrap().each_ref().map(|x| x.load(Ordering::Relaxed));
        assert!(hold > 0);
        let db = workriver::store::rusqlite::Connection::open_with_flags(root.join("data/output.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let (n, bytes, marked): (u64, u64, u64) = db.query_row(
            "SELECT sum(part<=1),sum(octet_length(body)),sum(agent_id=?1 AND seq=?2 AND body LIKE '%marked%') FROM output",
            (last, rows + 1), |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        let large = if rows == 0 { 0 } else { count as u64 * 4_194_305 };
        assert_eq!((n, bytes, marked), (count as u64 * rows + 1, (rows.saturating_sub(1)*128)*count as u64 + large + 128, 1));
        println!("{}", json!({"item":"reconnect","agents":count,"positions":positions,"rows_each":rows,"body_bytes":bytes,
            "large_bytes":large,"live_rank":count,"live_us":(mark.unwrap()-start)/1000,"last_us":(until-start)/1000,
            "longest_wait_ns":wait,"longest_hold_ns":hold,"commits":commits,"start_rss_hwm_kib":before,"end_rss_hwm_kib":after}));
    });
    0
}

// Measure from the successful M1 attempt, and separately from its confirmation.
// A walk is complete only once the sender itself reports an empty queue.
pub(super) fn count(root: PathBuf) -> sidecars::OutputTap {
    #[derive(Default)]
    struct Walk {
        opening: u64, connected: u64, scans: usize, opens: usize, queries: usize, pages: usize, items: usize,
    }
    let walk = Mutex::new(Walk::default());
    Arc::new(move |event| {
        let mut w = guard(&walk);
        match event.split_whitespace().next().unwrap() {
            "opening" => *w = Walk { opening: sidecars::clock().unwrap(), ..Walk::default() },
            "connected" => w.connected = sidecars::clock().unwrap(),
            "scanned" => w.scans += 1,
            "read" => w.opens += 1,
            "position" => w.items += 1,
            "single" => { w.queries += 1; w.opens += 1; }
            "compare" => w.queries += 1,
            "send" => w.pages += 1,
            "failed" | "retry" => publish_marker(root.join("error"), event).unwrap(),
            "empty" if w.items != 0 => {
                assert_eq!(w.scans,w.items,"scanned a file outside the compare");
                let times = [w.opening,w.connected,w.opens as u64,w.queries as u64,w.pages as u64,w.items as u64];
                publish_marker(root.join("positions"), serde_json::to_vec(&times).unwrap()).unwrap();
                w.items = 0;
            }
            _ => {}
        }
    })
}

// A tracked child with the inherited instance lock. Write while offline;
// no hello or head can race the measurement of the walk.
pub(super) fn writer(dir: &Path, root: &Path) {
    let mut wire = std::os::unix::net::UnixStream::connect(root.join("writer")).unwrap();
    let path = dir.join("output.sqlite");
    workriver_sidecar::file::Writer::open(&path,1).unwrap();
    let db = workriver::store::rusqlite::Connection::open(path).unwrap();
    let mut rows = [0;4];
    while wire.read_exact(&mut rows).is_ok() {
        db.execute("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<?1)
            INSERT INTO event(generation,turn,kind,at,body) SELECT 1,1,'message','then','\"marked\"' FROM n",
            [u32::from_le_bytes(rows)]).unwrap();
        wire.write_all(&[1]).unwrap();
    }
}

pub(super) fn start(server: &workriver::link::server::Server, w: &World, last: &AgentId, intent: IntentId, machine: &Path) {
    server.order(agents::MachineOrder::Start(Launch {
        agent: last.clone(), generation: 1, project: w.project.clone(), intent: Some(intent), role: Role::Worker,
        name: "last".into(), harness: "codex".into(), harness_path: Some(std::env::current_exe().unwrap().display().to_string()),
        dir: machine.display().to_string(), resume: None, model: None,
        agent_token: access::Secret::sample(), sidecar_token: access::Secret::sample(),
    }));
}

pub fn backlog() { directories(502,"backlog"); }

fn directories(count: usize, sample: &str) -> i32 {
    use workriver::store::rusqlite::Connection;
    let (tx, rx) = std::sync::mpsc::channel();
    with_pair("directories", |opened,_| {
        let out = opened.parts().output;
        out.check_flush();
        assert!(out.at_commit.set(Box::new(move |ok, agent, seq| {
            if ok { tx.send((sidecars::clock().unwrap(), agent.to_owned(), seq)).unwrap(); }
        })).is_ok());
    }, |server,w,_,_,_,root,run| {
        let machine = root.join("machine");
        let intent = w.intent("directories");
        let mut ids: Vec<_> = (0..count).map(|_| {
            w.n.put_agent(Role::Worker,&w.project,Some(&intent),&w.n.me,&node::world::model("codex",None)).id
        }).collect();
        ids.sort();
        let last = ids.pop().unwrap();
        let mut main = w.n.raw();
        let tx = main.transaction().unwrap();
        for a in &ids {
            tx.prepare_cached("UPDATE agent SET state='stopped' WHERE id=?1").unwrap().execute([a.as_str()]).unwrap();
        }
        tx.execute("UPDATE agent SET state='starting' WHERE id=?1",[last.as_str()]).unwrap();
        tx.commit().unwrap();
        let listener = UnixListener::bind(root.join("writer")).unwrap();
        listener.set_nonblocking(true).unwrap();
        fs::write(root.join("directories"), "").unwrap();
        start(server,w,&last,intent,&machine);
        let mut child = run.until("tracked writer",End::TestAction,||incoming(&listener));
        let mut db = Connection::open(root.join("data/output.sqlite")).unwrap();
        let tx = db.transaction().unwrap();
        for a in &ids {
            let dir = workriver::dev::instance(&machine,a).unwrap();
            let path = dir.join("output.sqlite");
            let (_, loaded) = workriver_sidecar::file::Writer::open(&path,1).unwrap();
            if sample=="backlog" && a==&ids[0] {
                Connection::open(&path).unwrap().execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1001)
                    INSERT INTO event(generation,turn,kind,at,body) SELECT 1,1,'delta','then','{}' FROM n").unwrap();
            }
            if sample == "ended" {
                Connection::open(path).unwrap().execute("INSERT INTO event(generation,turn,kind,at,body) VALUES(1,1,'message','then','{}')",[]).unwrap();
                tx.prepare_cached("INSERT INTO output_file(agent_id,file,generation,seq) VALUES(?1,?2,1,1)").unwrap().execute([a.as_str(),&loaded.file]).unwrap();
                tx.prepare_cached("INSERT INTO output(agent_id,file,seq,part,generation,turn,kind,at,body) VALUES(?1,?2,1,0,1,1,'message','then','{}')").unwrap().execute([a.as_str(),&loaded.file]).unwrap();
            }
        }
        tx.commit().unwrap();
        if sample!="empty" {
            workriver::store::machine::sample_launches(&machine,&ids.iter().map(|a|(a.clone(),1)).collect::<Vec<_>>()).unwrap();
        }
        for pass in 1..=2 {
            server.gates.cut.send_replace(true);
            run.until("machine offline",End::Event,||server.bound(&w.n.me).is_none().then_some(()));
            let backlog = sample=="backlog" && pass==1;
            child.write_all(&u32::to_le_bytes(if backlog {2501} else {1})).unwrap();
            child.read_exact(&mut [0]).unwrap();
            server.gates.cut.send_replace(false);
            let (at,id,seq) = run.receive("marked row committed",End::Event,&rx);
            let first = if backlog { 500 } else if sample=="backlog" { 2502 } else { pass };
            assert_eq!((id.as_str(),seq),(last.as_str(),first));
            let [opening,start,opens,queries,pages,items]: [u64;6] = run.until("walk drained", End::Event, || {
                assert!(!root.join("error").exists());
                fs::read(root.join("positions")).ok().map(|s|serde_json::from_slice(&s).unwrap())
            });
            fs::remove_file(root.join("positions")).unwrap();
            let old = if pass==1 && sample!="empty" { count as u64-1 } else { 0 };
            if backlog {
                // Two old batches, then one page of the long file between
                // successive pages of the child, until the old file ends.
                let old = &ids[0];
                for (a,seq) in [(&last,1000),(&last,1500),(old,500),(&last,2000),
                                (old,1000),(&last,2500),(old,1001),(&last,2501)] {
                    let (_,id,n) = rx.try_recv().expect("commits before the walk drained");
                    assert_eq!((id.as_str(),n),(a.as_str(),seq));
                }
            }
            assert_eq!(pages,if backlog {9} else {1});
            // One ended file in the backlog needs a final read after its last page.
            assert_eq!(opens,items+pages+u64::from(backlog));
            assert_eq!(items,1+old);
            assert_eq!(queries,1+old.div_ceil(500));
            println!("{}",json!({"agents":count,"sample":sample,"pass":pass,"m1_us":(start-opening)/1000,
                "live_us":(at-start)/1000,"queries":queries,"pages":pages,"opens":opens,"items":items}));
        }
    });
    0
}
