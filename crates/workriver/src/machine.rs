//! The machine service. Its only store is the machine's execution record.
//! All sidecars, child exits and looks go through the same queue.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tokio::sync::{mpsc, oneshot, watch};

use crate::agents::{Event, Handle, MachineOrder, Report, Runtime, sidecars::{self, Sidecars}};
use crate::ids::{AgentId, MachineId};
use crate::link::{client::Client, wire::Up};

pub struct Machine {
    pub(crate) id: MachineId,
    pub(crate) socket: PathBuf,
    pub(crate) link: watch::Sender<Option<(String, mpsc::Sender<Up>)>>,
    pub(crate) queue: Handle,
    pub sidecars: &'static Sidecars,
    looks: Mutex<HashMap<AgentId, (u32, bool)>>,
    listener: std::net::TcpListener,
    _lock: std::fs::File,
}

impl Machine {
    pub fn new(id: MachineId, socket: PathBuf, mut settings: sidecars::Settings) -> anyhow::Result<Arc<Self>> {
        crate::link::check_path(&socket)?;
        let lock = crate::node::take_lock(&settings.data)?;
        workriver_sidecar::host::lock::Holder::me(None)?.write(&lock, &settings.data.join("lock"))?;
        let listener = std::net::TcpListener::bind(("127.0.0.1", settings.port))?;
        listener.set_nonblocking(true)?;
        settings.port = listener.local_addr()?.port();
        let queue = Handle::new();
        let sidecars = Box::leak(Box::new(Sidecars::new(settings, queue.clone())));
        Ok(Arc::new(Self {
            id, socket, link: watch::channel(None).0, queue, sidecars,
            looks: Mutex::default(), listener, _lock: lock,
        }))
    }

    pub fn order(&self, order: MachineOrder, pending: &mut Vec<Event>) {
        let target = match &order {
            MachineOrder::Start(l) => Some((&l.agent, l.generation, true)),
            MachineOrder::Observe { agent, generation, starting } => Some((agent, *generation, *starting)),
            _ => None,
        };
        if let Some((agent, generation, starting)) = target {
            self.looks.lock().unwrap().insert(agent.clone(), (generation, starting));
        }
        if matches!(order, MachineOrder::Observe { .. }) {
            let link = self.link.subscribe();
            if link.borrow().is_none() { return }
            let mut observed = Vec::new();
            self.sidecars.order(order, &mut observed);
            for event in observed {
                self.queue.observed(event, || !link.has_changed().unwrap_or(true));
            }
        } else {
            self.sidecars.order(order, pending);
        }
    }

    fn reports(&self, outcome: impl Fn(Event)) {
        loop {
            let (event, link) = self.queue.next_machine(|e| (e, self.link.borrow().clone()));
            let up = match event {
                Event::Frame { conn, frame } => Up::Frame { conn: conn.0, frame },
                Event::Disconnected { conn } => Up::End { conn: conn.0 },
                Event::ChildExited { agent, child, generation, error } => {
                    let exited = Up::Exited { agent: agent.to_string(), generation, child: child.0, error };
                    self.queue.put(Event::Look { agent });
                    exited
                }
                Event::Report { agent, generation, report: Report::Observed { shows, left } } =>
                    Up::Look { agent: agent.to_string(), generation, shows, left },
                Event::Look { agent } => {
                    let look = self.looks.lock().unwrap().get(&agent).copied();
                    if let Some((generation, starting)) = look {
                        self.order(MachineOrder::Observe { agent, generation, starting }, &mut Vec::new());
                    }
                    continue;
                }
                other => { outcome(other); continue }
            };
            if let Some((_, tx)) = link {
                // A closed link discards its unsent observations.
                drop(tx.blocking_send(up));
            }
        }
    }

    pub(crate) fn connected(&self, binding: String) -> mpsc::Receiver<Up> {
        let (send, receive) = mpsc::channel(1);
        self.queue.open_link(|| { self.link.send_replace(Some((binding, send))); });
        receive
    }

    pub(crate) fn disconnected(&self) {
        self.link.send_replace(None);
        self.sidecars.hang_up_all();
    }

    pub fn run(self: Arc<Self>, outcome: impl Fn(Event) + Send + 'static) -> anyhow::Result<()> {
        let client = Client::new(self.id.clone(), self.sidecars.record().map_err(anyhow::Error::msg)?);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let machine = self.clone();
        std::thread::Builder::new().name("machine-reports".into()).spawn(move || machine.reports(outcome))?;
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(self.listener.try_clone()?)?;
            let (_stop, rx) = oneshot::channel();
            let app = crate::http::sidecar::machine(self.clone());
            tokio::select! {
                result = client.run(&self.socket, Vec::new, Some(&self)) => result,
                _ = crate::http::serve_within(listener, app, rx, crate::http::MOST_CONNECTIONS) => anyhow::bail!("machine listener ended"),
            }
        })
    }
}
