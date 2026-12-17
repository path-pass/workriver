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
