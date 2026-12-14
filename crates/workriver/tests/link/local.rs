//! Only orders and their outcomes still use the temporary test sockets.
use super::*;
use agents::MachineOrder;
use std::os::unix::net::UnixStream;
use workriver_sidecar::protocol::{EntryState, ToDaemon};

fn listen(path: &Path) -> UnixListener {
    if path.exists() {
        fs::remove_file(path).unwrap();
    }
    UnixListener::bind(path).unwrap()
}

fn send(s: &UnixStream, value: &impl serde::Serialize) -> std::io::Result<()> {
    serde_json::to_writer(s, value)?;
    s.shutdown(std::net::Shutdown::Write)
}

fn read<T: serde::de::DeserializeOwned>(s: &UnixStream) -> T {
    serde_json::from_reader(s).unwrap()
}

pub struct Remote {
    root: PathBuf,
    worker: Mutex<Option<Conn>>,
    pub server: Arc<workriver::link::server::Server>,
    restarted: bool,
}

impl Remote {
    pub fn new(root: &Path, spy: &Arc<Spy>, opened: &mut Opened) -> Remote {
        let dir = root.to_owned();
        let reports = listen(&root.join("reports"));
        let queue = spy.queue.get().unwrap().clone();
        std::thread::spawn(move || {
            for s in reports.incoming() {
                let report: Event = read(&s.unwrap());
                let late = match &report {
                    Event::Swept(s) if dir.join("late").exists() => Some(s.action.clone()),
                    _ => None,
                };
                queue.put(report);
                if let Some(action) = late {
                    // The next pass after the report was taken proves the
                    // consumer finished applying it, even if it wrote nothing.
                    wait(|| !queue.swept_waiting(&action));
                    let pass = queue.passes();
                    queue.changed();
                    wait(|| queue.passes() != pass);
                    assert_eq!(queue.begun(), 1, "the same consumer handled the late report");
                    fs::write(dir.join("handled"), action.as_str()).unwrap();
                }
            }
        });
        let mut server = opened.machine_server();
        let tap = Arc::downgrade(spy);
        server.notice = Some(Arc::new(move |event| {
            if let Some(spy) = tap.upgrade() { spy.remote.get().unwrap().notice(event) }
        }));
        Remote { root: root.to_owned(), worker: Mutex::default(), server: Arc::new(server), restarted: root.join("prepared").exists() }
    }

    pub fn order(&self, order: MachineOrder, pending: &mut Vec<Event>) {
        match &order {
            MachineOrder::Start(l) if l.role == Role::Worker => hold(&self.root, "A1"),
            MachineOrder::Kill(..) => hold(&self.root, "T1"),
            MachineOrder::Sweep(_, SweepTarget::Marker { .. }) => hold(&self.root, "C3"),
            _ => {}
        }
        let s = UnixStream::connect(self.root.join("orders")).unwrap();
        send(&s, &order).unwrap();
        pending.extend(read::<Vec<Event>>(&s));
    }

    pub fn frame(&self, conn: Conn, frame: &FromDaemon) {
        if *guard(&self.worker) == Some(conn)
            && let FromDaemon::Give { deliveries } = frame
        {
            hold(&self.root, "A4");
            if deliveries.iter().any(|g| g.id.starts_with("prompt:")) {
                hold(&self.root, "P1");
            }
        }
    }

    pub fn notice(&self, e: &Event) {
        let reopened = self.restarted || self.root.join("restore").exists();
        match e {
            Event::Connected { agent, conn, .. } => {
                if reopened {
                    fs::write(self.root.join(agent.as_str()), "").unwrap();
                }
                if fs::read_to_string(self.root.join("worker")).ok().as_deref() == Some(agent.as_str()) {
                    *guard(&self.worker) = Some(*conn);
                }
            }
            Event::Frame { conn, frame } if *guard(&self.worker) == Some(*conn) => match frame {
                // Only a give on this new worker binding can elicit the
                // existing prompt's entry while the harness is held.
                ToDaemon::Entry(e) if reopened && e.id.starts_with("prompt:") && !matches!(e.state, EntryState::Ended { .. }) => {
                    fs::write(self.root.join("regiven"), &e.id).unwrap();
                }
                ToDaemon::Entry(e) if matches!(e.state, EntryState::Ended { .. }) && e.id.starts_with("prompt:") => hold(&self.root, "P2"),
                ToDaemon::Entry(e) if matches!(e.state, EntryState::Ended { .. }) && e.id.starts_with("close:") => hold(&self.root, "C2"),
                ToDaemon::Closed { .. } => hold(&self.root, "C2"),
                _ => {}
            },
            _ => {}
        }
    }
}

pub fn machine_service(args: &[String]) -> i32 {
    let root = PathBuf::from(&args[0]);
    let data = root.join("machine");
    let settings = sidecars::Settings {
        data: data.clone(),
        port: args[1].parse().unwrap(),
        path: std::env::var("PATH").unwrap(),
        tag: "test".into(),
        command: vec![std::env::current_exe().unwrap().into_os_string(), "--host".into(), "--link-host".into()],
        bounds: Bounds::default(),
    };
    let machine = workriver::machine::Machine::new(node::mid(node::A), root.join("data/api.sock"), settings).unwrap();
    let rt = machine.sidecars;
    let path = root.clone();
    rt.gate(sidecars::Gates {
        sweep_at: Some(Arc::new(move |p, a| match p {
            "guarded" if a.launch_of().is_some() => hold(&path, "A2"),
            "termed" if a.0.starts_with("close:") => hold(&path, "C4"),
            "swept:done" if a.0.starts_with("close:") => hold(&path, "C5"),
            _ => {}
        })),
        ..Default::default()
    });
    let reports = root.join("reports");
    let path = root.clone();
    let runner = machine.clone();
    std::thread::spawn(move || {
        runner.run(move |event| {
            if let Event::Report { agent, report: agents::Report::Spawned(result, _), .. } = &event
                && fs::read_to_string(path.join("worker")).ok().as_deref() == Some(agent.as_str())
            {
                assert!(result.is_ok(), "the worker spawn failed: {result:?}");
                hold(&path, "A3");
            }
            // A report to a service the test killed is lost on today's runtime.
            if let Ok(s) = UnixStream::connect(&reports) {
                drop(send(&s, &event));
            }
        }).unwrap();
    });
    let orders = listen(&root.join("orders"));
    fs::write(root.join("ready"), "").unwrap();
    for s in orders.incoming() {
        let s = s.unwrap();
        let order: MachineOrder = read(&s);
        if let MachineOrder::Start(l) = &order && l.role == Role::Worker {
            fs::write(root.join("worker"), l.agent.as_str()).unwrap();
        }
        let mut pending = Vec::new();
        machine.order(order, &mut pending);
        for event in &pending {
            if let Event::Report { agent, generation, report: agents::Report::Killed(Killed::Signalled, _) } = event {
                writeln!(fs::OpenOptions::new().create(true).append(true).open(root.join("signals")).unwrap(), "{agent} {generation}").unwrap();
                hold(&root, "T3");
                hold(&root, "T2");
            }
        }
        drop(send(&s, &pending));
    }
    unreachable!()
}
