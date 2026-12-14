//! Baseline for the cuts. Carry today's local Runtime calls to the other
//! process unchanged, including their synchronous returns. No retry, replay,
//! machine opening or recovery here. The sidecars still connect directly to
//! the data end. Steps 5–7 replace this file with the product link.
use super::*;
use serde_json::Value;
use std::os::unix::net::UnixStream;
use workriver_sidecar::protocol::{EntryState, ToDaemon};

fn listen(path: &Path) -> UnixListener {
    if path.exists() {
        fs::remove_file(path).unwrap();
    }
    UnixListener::bind(path).unwrap()
}

fn send(s: &UnixStream, value: &Value) -> std::io::Result<()> {
    serde_json::to_writer(s, value)?;
    s.shutdown(std::net::Shutdown::Write)
}

fn read(s: &UnixStream) -> Value {
    serde_json::from_reader(s).unwrap()
}

fn name(v: &Value) -> AgentId {
    AgentId::parse(v.as_str().unwrap()).unwrap()
}
fn take<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

pub struct Remote {
    root: PathBuf,
    worker: Mutex<Option<Conn>>,
    restarted: bool,
}

impl Remote {
    pub fn new(root: &Path, spy: &Spy) -> Remote {
        let dir = root.to_owned();
        let reports = listen(&root.join("reports"));
        let queue = spy.queue.get().unwrap().clone();
        std::thread::spawn(move || {
            for s in reports.incoming() {
                let v = read(&s.unwrap());
                let report = match v[0].as_str().unwrap() {
                    "spawned" => Event::Report {
                        agent: name(&v[1]), generation: take(&v[2]),
                        report: agents::Report::Spawned(take::<Result<u64, Fail>>(&v[3]).map(ChildId), take(&v[4])),
                    },
                    "exit" => {
                        Event::ChildExited { agent: name(&v[1]), generation: take(&v[2]), child: ChildId(take(&v[3])), error: take(&v[4]) }
                    }
                    "look" => Event::Look { agent: name(&v[1]) },
                    "swept" => Event::Swept(agents::Swept {
                        of: Some((name(&v[1]), take(&v[2]))),
                        action: ActionId(take(&v[3])),
                        outcome: take(&v[4]),
                        incomplete: take(&v[5]),
                        superseded: take(&v[6]),
                        failed: take(&v[7]),
                    }),
                    _ => unreachable!(),
                };
                let late = match &report {
                    Event::Swept(s) if dir.join("late").exists() => Some(s.action.clone()),
                    _ => None,
                };
                queue.put(report);
                if let Some(action) = late {
                    // The next pass after the report was taken proves the
                    // consumer finished applying it, even if it wrote nothing.
                    while queue.swept_waiting(&action) { std::thread::yield_now(); }
                    let pass = queue.passes();
                    queue.changed();
                    while queue.passes() == pass { std::thread::yield_now(); }
                    fs::write(dir.join("handled"), "").unwrap();
                }
            }
        });
        Remote { root: root.to_owned(), worker: Mutex::default(), restarted: root.join("prepared").exists() }
    }

    fn call<T: serde::de::DeserializeOwned>(&self, v: Value) -> T {
        let s = UnixStream::connect(self.root.join("orders")).unwrap();
        s.set_read_timeout(Some(BOUND)).unwrap();
        send(&s, &v).unwrap();
        take(&read(&s))
    }

    pub fn start(&self, l: &Launch) {
        if l.role == Role::Worker {
            hold(&self.root, "A1");
        }
        self.call::<()>(json!([
            "start",
            l.agent.as_str(),
            l.generation,
            l.role.as_str(),
            l.project.as_str(),
            l.intent.as_ref().map(IntentId::as_str),
            l.name,
            l.harness,
            l.harness_path,
            l.model,
            l.dir,
            l.resume,
            l.agent_token,
            l.sidecar_token
        ]));
    }

    pub fn kill(&self, a: &AgentId, g: u32) -> Killed {
        hold(&self.root, "T1");
        self.call(json!(["kill", a.as_str(), g]))
    }

    pub fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        let (a, g) = match target {
            SweepTarget::Marker { agent, generation } => {
                hold(&self.root, "C3");
                (agent, generation)
            }
            SweepTarget::Before { agent, generation } => (agent, generation),
            SweepTarget::Processes(_) => unreachable!("these cases have no user sweep"),
        };
        self.call::<()>(json!(["sweep", a.as_str(), g, action.as_str()]));
    }

    pub fn observe(&self, a: &AgentId, g: u32) -> Observed {
        self.call(json!(["look", a.as_str(), g]))
    }
    pub fn deadline(&self, a: &AgentId, g: u32) -> Result<Option<Duration>, String> {
        self.call(json!(["deadline", a.as_str(), g]))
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
        match e {
            Event::Connected { agent, conn, .. } => {
                if fs::read_to_string(self.root.join("worker")).ok().as_deref() == Some(agent.as_str()) {
                    *guard(&self.worker) = Some(*conn);
                }
            }
            Event::Frame { conn, frame } if *guard(&self.worker) == Some(*conn) => match frame {
                // Only a give on this new worker binding can elicit the
                // existing prompt's entry while the harness is held.
                ToDaemon::Entry(e) if self.restarted && e.id.starts_with("prompt:") => {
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

pub fn machine_end(args: &[String]) -> i32 {
    let root = PathBuf::from(&args[0]);
    let data = root.join("machine");
    fs::create_dir_all(&data).unwrap();
    let lock = daemon_node::take_lock(&data).unwrap();
    workriver_sidecar::host::lock::Holder::me(None).unwrap().write(&lock, &data.join("lock")).unwrap();
    let queue = Handle::new();
    let settings = sidecars::Settings {
        data: data.clone(),
        port: args[1].parse().unwrap(),
        path: std::env::var("PATH").unwrap(),
        tag: "test".into(),
        command: vec![std::env::current_exe().unwrap().into_os_string(), "--host".into(), "--link-host".into()],
        bounds: Bounds::default(),
    };
    let rt: &'static Sidecars = Box::leak(Box::new(Sidecars::new(settings, queue.clone())));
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
    std::thread::spawn(move || {
        loop {
            let v = match queue.next_report() {
                Event::Report { agent, generation, report: agents::Report::Spawned(result, before) } => {
                    if fs::read_to_string(path.join("worker")).ok().as_deref() == Some(agent.as_str()) {
                        hold(&path, "A3");
                    }
                    json!(["spawned", agent.as_str(), generation, result.map(|c| c.0), before])
                }
                Event::ChildExited { agent, generation, child, error } => json!(["exit", agent.as_str(), generation, child.0, error]),
                Event::Look { agent } => json!(["look", agent.as_str()]),
                Event::Swept(s) => {
                    let (a, g) = s.of.unwrap();
                    json!(["swept", a.as_str(), g, s.action.0, s.outcome, s.incomplete, s.superseded, s.failed])
                }
                _ => unreachable!(),
            };
            // A report to an end the test killed is lost on today's runtime.
            if let Ok(s) = UnixStream::connect(&reports) {
                drop(send(&s, &v));
            }
        }
    });
    let orders = listen(&root.join("orders"));
    fs::write(root.join("ready"), "").unwrap();
    for s in orders.incoming() {
        let s = s.unwrap();
        let v = read(&s);
        let (agent, generation) = (name(&v[1]), take(&v[2]));
        let answer = match v[0].as_str().unwrap() {
            "start" => {
                let role = match v[3].as_str().unwrap() {
                    "manager" => Role::Manager,
                    "teamlead" => Role::Teamlead,
                    "worker" => Role::Worker,
                    _ => unreachable!(),
                };
                if role == Role::Worker {
                    fs::write(root.join("worker"), agent.as_str()).unwrap();
                    if args[2].starts_with('T') {
                        let mute = rt.dir(&agent).join("mute");
                        if generation == 1 {
                            fs::write(mute, "").unwrap();
                        } else if mute.exists() {
                            fs::remove_file(mute).unwrap();
                        }
                    }
                }
                rt.start(Launch {
                    agent,
                    generation,
                    role,
                    project: workriver::ids::ProjectId::parse(v[4].as_str().unwrap()).unwrap(),
                    intent: v[5].as_str().map(|i| IntentId::parse(i).unwrap()),
                    name: take(&v[6]),
                    harness: take(&v[7]),
                    harness_path: take(&v[8]),
                    model: take(&v[9]),
                    dir: take(&v[10]),
                    resume: take(&v[11]),
                    agent_token: take(&v[12]),
                    sidecar_token: take(&v[13]),
                }, &mut Vec::new());
                Value::Null
            }
            "kill" => {
                let result = rt.kill(&agent, generation);
                if result == Killed::Signalled {
                    writeln!(fs::OpenOptions::new().create(true).append(true).open(root.join("signals")).unwrap(), "{agent} {generation}")
                        .unwrap();
                    hold(&root, "T3");
                    hold(&root, "T2");
                }
                json!(result)
            }
            "look" => json!(rt.observe(&agent, generation)),
            "deadline" => json!(rt.deadline(&agent, generation)),
            "sweep" => {
                let id = ActionId(take(&v[3]));
                let target = if id.launch_of().is_some() {
                    SweepTarget::Before { agent, generation }
                } else {
                    SweepTarget::Marker { agent, generation }
                };
                rt.sweep(&id, &target);
                Value::Null
            }
            _ => unreachable!(),
        };
        drop(send(&s, &answer));
    }
    unreachable!()
}
