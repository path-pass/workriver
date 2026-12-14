//! Test gates around the two services. Every order and report uses api.sock.
use super::*;
use agents::MachineOrder;
use workriver_sidecar::protocol::{EntryState, ToDaemon};

pub struct Remote {
    root: PathBuf,
    worker: Mutex<Option<Conn>>,
    restarted: bool,
}

impl Remote {
    pub fn observe(root: &Path, opened: &Opened) {
        let gates = &opened.link().gates;
        let remote = Arc::new(Remote { root: root.to_owned(), worker: Mutex::default(), restarted: root.join("prepared").exists() });
        let orders = remote.clone();
        let frames = remote.clone();
        assert!(gates.before_order.set(Box::new(move |order| orders.before_order(order))).is_ok());
        assert!(gates.before_frame.set(Box::new(move |conn, frame| frames.frame(conn, frame))).is_ok());
        assert!(gates.notice.set(Arc::new(move |event| remote.notice(event))).is_ok());
    }

    fn before_order(&self, order: &MachineOrder) {
        match order {
            MachineOrder::Start(l) if l.role == Role::Worker => {
                fs::write(self.root.join("worker"), l.agent.as_str()).unwrap();
                hold(&self.root, "A1");
            }
            MachineOrder::Kill(..) => hold(&self.root, "T1"),
            MachineOrder::Sweep(_, SweepTarget::Marker { .. }) => hold(&self.root, "C3"),
            _ => {}
        }
    }

    fn frame(&self, conn: Conn, frame: &FromDaemon) {
        if *guard(&self.worker) == Some(conn)
            && let FromDaemon::Give { deliveries } = frame
        {
            hold(&self.root, "A4");
            if deliveries.iter().any(|g| g.id.starts_with("prompt:")) {
                hold(&self.root, "P1");
            }
        }
    }

    fn notice(&self, e: &Event) {
        let reopened = self.restarted || self.root.join("restore").exists();
        match e {
            Event::Connected { agent, conn, .. } => {
                if reopened {
                    fs::write(self.root.join(agent.as_str()), "").unwrap();
                }
                if fs::read_to_string(self.root.join("worker")).ok().as_deref() == Some(agent.as_str()) {
                    fs::write(self.root.join("worker-bound"), "").unwrap();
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
    let lock = daemon_node::take_lock(&data).unwrap();
    let settings = sidecars::Settings {
        data: data.clone(),
        port: args[1].parse().unwrap(),
        path: daemon_node::login_path(),
        tag: sidecars::tag(&data).unwrap(),
        command: vec![std::env::current_exe().unwrap().into_os_string(), "--host".into(), "--link-host".into()],
        bounds: Bounds::default(),
    };
    let file = workriver::settings::read(&data).unwrap();
    let machine = workriver::machine::Machine::new(file.machine_id, file.socket, settings, lock).unwrap();
    if args[2] == "check" {
        let dir = root.clone();
        assert!(machine.checking.set(Arc::new(move |status| match status {
            None => hold(&dir, "checking"),
            Some(code) => fs::write(dir.join("checked"), code.to_string()).unwrap(),
        })).is_ok());
    }
    let rt = machine.sidecars;
    let path = root.clone();
    let read = root.clone();
    let table = Arc::new(Held::default());
    rt.gate(sidecars::Gates {
        table: Some(table.clone()),
        listing: Some(Arc::new(move || {
            table.unlistable.store(read.join("unreadable").exists(), Ordering::SeqCst);
            fs::write(read.join("listed"), "").unwrap();
        })),
        sweep_at: Some(Arc::new(move |p, a| match p {
            "guarded" if a.launch_of().is_some() => hold(&path, "A2"),
            "launch:done" if a.launch_of().is_some_and(|(agent, _)| {
                fs::read_to_string(path.join("worker")).ok().as_deref() == Some(agent.as_str())
            }) => hold(&path, "A3"),
            "signalled" => {
                writeln!(fs::OpenOptions::new().create(true).append(true).open(path.join("signals")).unwrap(), "{a}").unwrap();
                hold(&path, "T3");
            }
            // Hold the exit on the reporting machine. When that machine
            // dies the report goes with it and the data service sees EOF.
            "exited" if path.join("wait-exit").exists() => wait(|| !path.join("wait-exit").exists()),
            "end:done" => {
                if path.join("T2").exists() {
                    let worker = AgentId::parse(&fs::read_to_string(path.join("worker")).unwrap()).unwrap();
                    assert_eq!(rt.deadline(&worker, 1), Ok(Some(Duration::ZERO)));
                }
                hold(&path, "T2");
                if path.join("wait-exit").exists() { fs::remove_file(path.join("wait-exit")).unwrap(); }
            }
            "processes:confirmed" => fs::write(path.join("processes-confirmed"), a.as_str()).unwrap(),
            "confirmed" if a.0.starts_with("order:") => {
                fs::write(path.join("sweep-confirmed"), a.as_str()).unwrap();
            }
            "confirmed" if a.0.starts_with("end:") => {
                fs::write(path.join("confirmed-end"), a.as_str()).unwrap();
            }
            "confirmed" if a.0.starts_with("close:") => {
                let name = if path.join("late").exists() { "handled" } else { "first-close" };
                fs::write(path.join(name), a.as_str()).unwrap();
            }
            "confirmed" if a.launch_of().is_some() => {
                let (agent, _) = a.launch_of().unwrap();
                fs::write(path.join(format!("confirmed-{agent}")), a.as_str()).unwrap();
            }
            "termed" if a.0.starts_with("close:") => hold(&path, "C4"),
            "swept:done" if a.0.starts_with("close:") => hold(&path, "C5"),
            _ => {}
        })),
        ..Default::default()
    });
    fs::write(root.join("ready"), "").unwrap();
    machine.run().unwrap();
    unreachable!()
}
