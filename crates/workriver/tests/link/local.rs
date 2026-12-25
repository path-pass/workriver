//! Test gates around the two services. Every order and report uses api.sock.
use super::*;
use agents::MachineOrder;
use workriver_sidecar::protocol::{EntryState, ToDaemon};

pub struct Remote {
    root: PathBuf,
    worker: Mutex<Option<Conn>>,
    restarted: bool,
    pending: Mutex<std::collections::HashMap<AgentId, Conn>>,
}

impl Remote {
    pub fn observe(root: &Path, opened: &Opened) {
        let gates = &opened.link().gates;
        let remote = Arc::new(Remote {
            root: root.to_owned(), worker: Mutex::default(),
            restarted: root.join("prepared").exists(), pending: Mutex::default(),
        });
        let orders = remote.clone();
        let frames = remote.clone();
        assert!(gates.before_order.set(Box::new(move |order| orders.before_order(order))).is_ok());
        assert!(gates.before_frame.set(Box::new(move |conn, frame| frames.frame(conn, frame))).is_ok());
        assert!(gates.notice.set(Arc::new(move |event| remote.notice(event))).is_ok());
    }

    fn before_order(&self, order: &MachineOrder) {
        match order {
            MachineOrder::Start(_) | MachineOrder::Sweep(..) if self.root.join("redispatch").exists() => {
                if !self.root.join("ordered").exists() {
                    // Hold the first dispatch across a real cut and reopening.
                    fs::write(self.root.join("ordered"), "").unwrap();
                    Fixture.until("machine reconnected", End::Event, || {
                        (output::trace(&self.root).lines().filter(|line| *line == "connected").count() >= 2).then_some(())
                    });
                } else {
                    // Let the execution finish, then ask for its stored answer
                    // while the proxy still holds the first request.
                    fs::write(self.root.join("again"), "").unwrap();
                    Fixture.until("first outcome held", End::Event, || self.root.join("captured").exists().then_some(()));
                }
            }
            MachineOrder::Start(l) if l.role == Role::Worker => {
                publish_marker(self.root.join("worker"), l.agent.as_str()).unwrap();
                hold(&self.root, "A1");
            }
            MachineOrder::Kill(..) => hold(&self.root, "T1"),
            MachineOrder::Sweep(_, SweepTarget::Marker { .. }, _) => hold(&self.root, "C3"),
            _ => {}
        }
    }

    fn frame(&self, conn: Conn, frame: &FromDaemon) {
        let FromDaemon::Give { deliveries } = frame else { return };
        // Only the first give on the latest connection proves the consumer bound it.
        guard(&self.pending).retain(|agent, latest| {
            if *latest != conn { return true }
            fs::write(self.root.join(agent.as_str()), "").unwrap();
            false
        });
        if *guard(&self.worker) == Some(conn) {
            let batch = self.root.join("first-batch");
            if self.restarted && self.root.join("Restart").exists() && !batch.exists() {
                publish_marker(batch, serde_json::to_vec(deliveries).unwrap()).unwrap();
            }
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
                    let mut pending = guard(&self.pending);
                    let marker = self.root.join(agent.as_str());
                    if marker.try_exists().unwrap() { fs::remove_file(marker).unwrap(); }
                    pending.insert(agent.clone(), *conn);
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
                    publish_marker(self.root.join("regiven"), &e.id).unwrap();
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
    let data = daemon_node::data_dir(&root.join("machine")).unwrap();
    // A successful spawn can be acknowledged without writing a row. Make the
    // actual spawn fail so it is the Start report that settles the launch.
    let program = if args[2] == "Start" { root.join("absent") } else { std::env::current_exe().unwrap() };
    let command = vec![program.into_os_string(), "--host".into(), "--link-host".into()];
    let open = || workriver::machine::Machine::open_with(&data, args[1].parse().unwrap(), command).unwrap();
    let machine = if args[2] == "joining" { joining::open(&root, open) } else { open() };
    // Check before a replacement can take the same lock. A dying sidecar
    // can still appear to be running after the kernel freed its lock.
    for agent in &args[3..] {
        workriver_sidecar::host::lock::try_once(&data.path().join("agents").join(agent))
            .unwrap_or_else(|e| panic!("machine reopened without a free instance lock for {agent}: {e:?}"));
    }
    if args[2] == "check" {
        let dir = root.clone();
        assert!(machine.checking.set(Arc::new(move |status| match status {
            None => hold(&dir, "checking"),
            Some(code) => publish_marker(dir.join("checked"), code.to_string()).unwrap(),
        })).is_ok());
    }
    let rt = machine.sidecars;
    let path = root.clone();
    let read = root.clone();
    let table = Arc::new(Held::default());
    rt.gate(sidecars::Gates {
        command_socket: matches!(args[2].as_str(),"KHalf"|"KMark").then(|| root.join("relay")),
        connected: matches!(args[2].as_str(), "day" | "cost").then(|| {
            let dir = root.clone();
            Arc::new(move || {
                let now = sidecars::clock().unwrap();
                if dir.join("measure").exists() {
                    let marker = dir.join("connected");
                    written_marker(&marker, now.to_string()).unwrap().persist_noclobber(marker).unwrap();
                }
            }) as Arc<dyn Fn() + Send + Sync>
        }),
        output: if args[2]=="directories" { Some(cost::count(root.clone())) }
                else if args[2]=="cost" { Some(cost::positions(root.clone())) }
                else { (args[2].starts_with(['O','K']) || args[2]=="check").then(|| output::observe(root.clone())) },
        table: Some(table.clone()),
        listing: Some(Arc::new(move || {
            table.unlistable.store(read.join("unreadable").exists(), Ordering::SeqCst);
            fs::write(read.join("listed"), "").unwrap();
        })),
        sweep_at: Some(Arc::new(move |p, a| match p {
            "keep" | "launch_written" | "marked" if a.launch_of().is_some() => hold(&path,p),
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
            "exited" if path.join("wait-exit").exists() => {
                Fixture.until("release the exit report", End::TestAction, || (!path.join("wait-exit").exists()).then_some(()));
            }
            "end:done" => {
                if path.join("T2").exists() {
                    let worker = AgentId::parse(&fs::read_to_string(path.join("worker")).unwrap()).unwrap();
                    assert_eq!(rt.deadline(&worker, 1), Ok(Some(Duration::ZERO)));
                }
                hold(&path, "T2");
                if path.join("wait-exit").exists() { fs::remove_file(path.join("wait-exit")).unwrap(); }
            }
            "processes:confirmed" => publish_marker(path.join("processes-confirmed"), a.as_str()).unwrap(),
            "confirmed" if a.0.starts_with("order:") => {
                publish_marker(path.join("sweep-confirmed"), a.as_str()).unwrap();
            }
            "confirmed" if a.0.starts_with("end:") => {
                publish_marker(path.join("confirmed-end"), a.as_str()).unwrap();
            }
            "confirmed" if a.0.starts_with("close:") => {
                let name = if path.join("late").exists() { "handled" } else { "first-close" };
                publish_marker(path.join(name), a.as_str()).unwrap();
            }
            "confirmed" if a.launch_of().is_some() => {
                let (agent, _) = a.launch_of().unwrap();
                publish_marker(path.join(format!("confirmed-{agent}")), a.as_str()).unwrap();
            }
            "termed" if a.0.starts_with("close:") => hold(&path, "C4"),
            "swept:done" if a.0.starts_with("close:") => hold(&path, "C5"),
            _ => {}
        })),
        ..Default::default()
    });
    if args[2] == "joining" { rt.gate(joining::gates(&root)); }
    if matches!(args[2].as_str(), "Start" | "End" | "Sweep") {
        let end = args[2] == "End";
        let record = output::observe(root.clone());
        let connected = record.clone();
        let path = root.clone();
        let mut gates = rt.gates();
        gates.connected = Some(Arc::new(move || connected("connected")));
        gates.sweep_at = Some(Arc::new(move |p, a| {
            record(&format!("{p} {a}"));
            // Keep the first execution pending through the opening's look.
            if p == "lock" && path.join("redispatch").exists() {
                Fixture.until("opening repeated the order", End::Event, || path.join("again").exists().then_some(()));
            }
            // O2 must find the launch pending. A signal alone does not
            // settle a launch. Advance just this launch's clock before O1 returns.
            if end && let Some((agent, generation)) = a.launch_of() {
                if p == "guarded" {
                    rt.gate(sidecars::Gates { advance: Some((agent, generation, Bounds::default().launch)), ..rt.gates() });
                } else if p == "lock" {
                    output::reached(&Fixture, &path, &format!("confirmed end:{agent}/{generation}"));
                }
            }
        }));
        rt.gate(gates);
    }
    fs::write(root.join("ready"), "").unwrap();
    machine.run().unwrap();
    unreachable!()
}
