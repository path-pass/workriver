//! The machine service. Its only store is the machine's execution record.
//! All sidecars, child exits and looks go through the same queue.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tokio::sync::{mpsc, oneshot, watch};

use crate::agents::{Local, Killed, Event, Handle, MachineOrder, Report, Runtime, sidecars::{self, Sidecars}};
#[cfg(feature = "stand-in")]
use crate::agents::ActionId;
use crate::ids::{AgentId, MachineId};
use crate::link::{client::Client, ssh::Ssh, wire::{Outcome, Up}};
use crate::settings::File;
use crate::node::DataDir;

mod output;
pub(crate) mod code;
pub(crate) mod command;
pub(crate) mod files;

pub struct Machine {
    output: output::Output,
    pub(crate) load: Arc<crate::metrics::Load>,
    pub(crate) data: PathBuf,
    commands: Mutex<command::Commands>,
    pub(crate) code: Arc<code::Code>,
    pub(crate) id: MachineId,
    /// The data service's, or our end of the ssh that brings it here.
    pub(crate) socket: PathBuf,
    pub(crate) ssh: Option<Ssh>,
    /// The data service said that this machine was removed.
    removed: watch::Sender<bool>,
    pub(crate) link: watch::Sender<Option<mpsc::Sender<Up>>>,
    pub(crate) queue: Handle,
    pub sidecars: &'static Sidecars,
    #[cfg(feature = "stand-in")]
    pub checking: std::sync::OnceLock<Arc<dyn Fn(Option<u16>) + Send + Sync>>,
    orders: std::sync::OnceLock<mpsc::Sender<MachineOrder>>,
    selections: Mutex<HashMap<String,String>>,
    looks: Mutex<HashMap<AgentId, (u32, bool)>>,
    listener: std::net::TcpListener,
    remaining: Vec<(AgentId, Option<u32>)>,
    _lock: std::fs::File,
}

impl Machine {
    /// The machine entry in both builds. Only the development entry
    /// lets its caller choose the port of the sidecar listener.
    /// Its sidecars run this version of the program: macOS names the installer's link to it, and
    /// an upgrade moves that link while this service still runs.
    pub fn open(data: &DataDir, port: u16) -> anyhow::Result<Arc<Self>> {
        let program = std::env::current_exe()?.canonicalize()?;
        Self::open_with(data, port, vec![program.into_os_string(), "host".into()])
    }

    pub fn open_with(data: &DataDir, port: u16, command: Vec<std::ffi::OsString>) -> anyhow::Result<Arc<Self>> {
        let lock = crate::node::machine_lock(data)?;
        let data = data.path();
        let (id, socket, ssh) = match crate::settings::file(data)? {
            File::Own(s) => (s.machine_id, s.socket, None),
            File::Joined(j) => {
                let ssh = Ssh::new(j.ssh, j.socket, data)?;
                (j.machine_id, ssh.here.clone(), Some(ssh))
            }
        };
        let settings = sidecars::Settings {
            data: data.to_owned(), port, path: crate::node::login_path(),
            tag: sidecars::tag(data).map_err(anyhow::Error::msg)?,
            command, bounds: sidecars::Bounds::default(),
        };
        Self::new(id, socket, ssh, settings, lock)
    }

    /// The caller holds the lock and has already recorded its identity.
    fn new(id: MachineId, socket: PathBuf, ssh: Option<Ssh>, settings: sidecars::Settings, lock: std::fs::File) -> anyhow::Result<Arc<Self>> {
        crate::link::check_path(&socket)?;
        let queue = Handle::new();
        let port = settings.port;
        let data = settings.data.clone();
        let mut sidecars = Sidecars::new(settings, queue.clone());
        let last = sidecars.record().and_then(|r| r.last_pending()).map_err(|e| anyhow::anyhow!("{}: {e}", data.display()))?;
        let remaining = sidecars.end_old_sidecars().map_err(|e| anyhow::anyhow!("{}: {e}", data.display()))?;
        let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
        listener.set_nonblocking(true)?;
        sidecars.set_port(listener.local_addr()?.port());
        let sidecars = Box::leak(Box::new(sidecars));
        let far = ssh.as_ref().map(Ssh::far).transpose()?;
        Ok(Arc::new(Self {
            output: Default::default(), load: Arc::default(), code: Arc::new(code::Code::new(data.clone(), far)), data,
            commands: Mutex::new(command::Commands::new(last)),
            id, socket, ssh, removed: watch::channel(false).0, link: watch::channel(None).0, queue, sidecars,
            #[cfg(feature = "stand-in")]
            checking: Default::default(),
            selections: Default::default(), orders: Default::default(), looks: Mutex::default(), listener, remaining, _lock: lock,
        }))
    }

    /// On redispatch the same durable action answers the current request.
    pub(crate) async fn selected(&self, request: String, order: MachineOrder) -> anyhow::Result<()> {
        let MachineOrder::Sweep(action, crate::agents::SweepTarget::Processes(_), machine) = &order else {
            anyhow::bail!("expected a process selection")
        };
        anyhow::ensure!(machine == self.id.as_str(), "a selection for another machine");
        self.selections.lock().unwrap().insert(action.0.clone(), request);
        self.submit(order).await
    }

    pub(crate) async fn submit(&self, order: MachineOrder) -> anyhow::Result<()> {
        if let MachineOrder::Sweep(_, _, machine) = &order {
            anyhow::ensure!(machine == self.id.as_str(), "a sweep for another machine");
        }
        self.orders.get().expect("the order worker starts before opening").send(order).await
            .map_err(|_| anyhow::anyhow!("machine orders ended"))
    }

    fn order(&self, order: MachineOrder) {
        // The opening asks again for everything still owed. A panic
        // must not take away the worker for all subsequent orders.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.execute(order))).is_err() {
            tracing::error!("a machine order panicked, ending the link");
            self.cut();
        }
    }

    fn execute(&self, order: MachineOrder) {
        if let MachineOrder::Kill(a, g) = &order {
            let report = self.end(a, *g).unwrap_or_else(|why| Report::Killed(Killed::NotNow(why), false));
            self.queue.put(Event::Report { agent: a.clone(), generation: *g, report });
            return;
        }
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
            let mut pending = Vec::new();
            self.sidecars.order(order, &mut pending);
            for event in pending { self.queue.put(event); }
        }
    }

    /// O2 never extends O1's time. A temporary inability to signal
    /// leaves the order owed. An end is answered from its first result.
    fn end(&self, agent: &AgentId, generation: u32) -> Result<Report, String> {
        let record = self.sidecars.record()?;
        let id = format!("end:{agent}/{generation}");
        if let Some(s) = record.read(&id)?.and_then(|r| r.outcome) {
            return serde_json::from_str(&s).map_err(|e| e.to_string());
        }
        let mut events = Vec::new();
        self.sidecars.order(MachineOrder::Kill(agent.clone(), generation), &mut events);
        let Some(Event::Report { report, .. }) = events.pop() else { unreachable!() };
        if matches!(report, Report::Killed(Killed::Signalled | Killed::NoChild, _)) {
            record.accept(&id, "end", generation, agent.as_str(), Some(agent), None)?;
            record.done(&id, &serde_json::to_string(&report).map_err(|e| e.to_string())?)?;
            #[cfg(feature = "stand-in")]
            if let Some(at) = self.sidecars.gates().sweep_at { at("end:done", &ActionId(id)); }
        }
        Ok(report)
    }

    fn reports(self: Arc<Self>, runtime: tokio::runtime::Handle, table: String) {
        let mut connections = HashMap::new();
        let mut current = self.link.subscribe();
        loop {
            let (event, link) = self.queue.next_machine(|e, empty| {
                if empty { self.output.drained.notify_waiters(); }
                if current.has_changed().unwrap() { connections.clear(); }
                (e, current.borrow_and_update().clone())
            });
            self.notice(&mut connections, &event);
            if let Event::Frame { frame: workriver_sidecar::protocol::ToDaemon::TurnEnded { .. }, .. } = &event { self.code.turn_ended() }
            let up = match event {
                Event::Frame { conn, frame } => Up::Frame { conn: conn.0, frame },
                Event::Disconnected { conn } => Up::End { conn: conn.0 },
                Event::ChildExited { agent, child, generation, error } => {
                    #[cfg(feature = "stand-in")]
                    if let Some(at) = self.sidecars.gates().sweep_at { at("exited", &ActionId::launch(&agent, generation)); }
                    let exited = Up::Exited { agent: agent.clone(), generation, child: child.0, error };
                    self.queue.put(Event::Look { agent });
                    exited
                }
                Event::Look { agent } => {
                    let look = self.looks.lock().unwrap().get(&agent).copied();
                    if let Some((generation, starting)) = look {
                        self.order(MachineOrder::Observe { agent, generation, starting });
                    }
                    continue;
                }
                Event::Report { agent, generation, report: report @ (Report::Observed { .. }
                    | Report::Accepted { .. } | Report::Deadline { .. } | Report::KillDeferred { .. }) } =>
                    Up::Observation { agent, generation, report },
                other => {
                    let result = match other {
                        Event::Report { agent, generation, report: Report::Spawned(result, before) } => {
                            let left = self.sidecars.deadline(&agent, generation);
                            Outcome::Start { agent, generation, result, before, left }
                        }
                        Event::Report { agent, generation, report: Report::Killed(result, not_started) } =>
                            Outcome::End { agent, generation, result, not_started },
                        Event::Swept(swept) if swept.action.0.starts_with("order:") => {
                            let Some(request) = self.selections.lock().unwrap().remove(&swept.action.0) else { continue };
                            Outcome::Selected { request, swept }
                        }
                        Event::Swept(s) => Outcome::Sweep(s),
                        _ => unreachable!("only machine reports reach this queue"),
                    };
                    let machine = self.clone();
                    let table = table.clone();
                    runtime.spawn(async move {
                        #[cfg(feature = "stand-in")]
                        let action = match &result {
                            Outcome::Sweep(s) | Outcome::Selected { swept:s, .. } => s.action.clone(),
                            Outcome::Start { agent, generation, .. } => ActionId::launch(agent, *generation),
                            Outcome::End { agent, generation, .. } => ActionId(format!("end:{agent}/{generation}")),
                        };
                        machine.report(&table, result).await;
                        #[cfg(feature = "stand-in")]
                        if let Some(at) = machine.sidecars.gates().sweep_at { at("confirmed", &action); }
                    });
                    continue;
                }
            };
            #[cfg(feature = "stand-in")]
            if let Up::Frame { frame: workriver_sidecar::protocol::ToDaemon::Head { head, .. }, .. } = &up {
                self.tap(&format!("take {head}"));
            }
            if let Some(tx) = link {
                // A closed link discards its unsent observations.
                drop(tx.blocking_send(up));
            }
        }
    }

    pub(crate) fn connected(&self) -> mpsc::Receiver<Up> {
        #[cfg(feature = "stand-in")]
        self.tap("connected");
        if let Some(ssh) = &self.ssh { ssh.connected() }
        let (send, receive) = mpsc::channel(1);
        self.code.linked(send.downgrade());
        self.queue.open_link(|| { self.link.send_replace(Some(send)); });
        receive
    }

    /// Until the result is confirmed, or anything tells the machine it was removed.
    pub(crate) async fn report(&self, table: &str, outcome: Outcome) {
        tokio::select! {
            biased;
            _ = self.gone() => {}
            status = crate::link::client::report(&self.socket, &self.id, table, outcome) =>
                if status == hyper::StatusCode::GONE { self.was_removed() }
        }
    }

    pub(crate) fn is_removed(&self) -> bool { *self.removed.borrow() }

    pub(crate) async fn gone(&self) { self.removed.subscribe().wait_for(|r| *r).await.expect("the machine holds the sender"); }

    pub(crate) fn disconnected(&self) {
        self.cut();
        self.sidecars.hang_up_all();
    }

    pub fn run(self: Arc<Self>) -> anyhow::Result<()> {
        let record = self.sidecars.record().map_err(anyhow::Error::msg)?;
        let table = record.identity().map_err(anyhow::Error::msg)?;
        #[cfg(feature = "stand-in")]
        if let Some(at) = self.sidecars.gates().output { record.observe_command(at); }
        let client = Client::new(self.id.clone(), record);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let machine = self.clone();
        runtime.spawn(crate::metrics::sample(self.load.clone()));
        // Not the runtime's: its end would wait for a git that does not answer.
        std::thread::spawn(|| crate::code::Git::say_if_missing("the code of this machine's lines is not copied"));
        let (send, mut orders) = mpsc::channel(256);
        self.orders.set(send).expect("one order worker");
        std::thread::Builder::new().name("machine-orders".into()).spawn(move || {
            while let Some(order) = orders.blocking_recv() { machine.order(order); }
        })?;
        for _ in 0..code::AT_ONCE {
            let code = self.code.clone();
            std::thread::Builder::new().name("machine-code".into()).spawn(move || code.run())?;
        }
        let machine = self.clone();
        let handle = runtime.handle().clone();
        let output = self.clone().output(table.clone(), self.link.subscribe());
        let reader = handle.clone();
        std::thread::Builder::new().name("machine-output".into()).spawn(move || reader.block_on(output))?;
        std::thread::Builder::new().name("machine-reports".into()).spawn(move || machine.reports(handle, table))?;
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(self.listener.try_clone()?)?;
            let (_stop, rx) = oneshot::channel();
            let app = crate::http::sidecar::machine(self.clone());
            tokio::select! {
                result = client.run(&self.socket, &self.remaining, Some(&self)) => result,
                _ = crate::http::serve_within(listener, app, rx, crate::http::MOST_CONNECTIONS) => anyhow::bail!("machine listener ended"),
            }
        })
    }
}

#[cfg(all(test, feature = "stand-in"))]
mod tests {
    use super::*;
    use crate::agents::SweepTarget;
    use crate::ids::Fresh;

    fn machine(root: &tempfile::TempDir) -> Arc<Machine> {
        let data = crate::node::data_dir(&root.path().join("machine")).unwrap();
        let settings = sidecars::Settings {
            data: data.path().to_owned(), command: vec![], port: 0,
            path: String::new(), tag: "test".into(), bounds: sidecars::Bounds::default(),
        };
        let lock = crate::node::machine_lock(&data).unwrap();
        Machine::new(MachineId::parse(&workriver_unit::new_id()).unwrap(), root.path().join("api.sock"), None, settings, lock).unwrap()
    }

    #[tokio::test]
    async fn process_target_rejects_another_machines_order_before_the_worker() {
        let root = tempfile::tempdir().unwrap();
        let m = machine(&root);
        let (tx, mut worker) = mpsc::channel(2);
        assert!(m.orders.set(tx).is_ok());
        let other = workriver_unit::new_id();
        let sweep = |id: &str| MachineOrder::Sweep(ActionId("order:x".into()), SweepTarget::Processes(vec![]), id.into());

        assert!(m.selected("r".into(), sweep(&other)).await.is_err());
        assert!(m.selections.lock().unwrap().is_empty());
        assert!(m.submit(sweep(&other)).await.is_err());
        assert!(matches!(worker.try_recv(), Err(mpsc::error::TryRecvError::Empty)));

        m.selected("r".into(), sweep(m.id.as_str())).await.unwrap();
        assert!(matches!(worker.try_recv(), Ok(MachineOrder::Sweep(_, _, id)) if id == m.id.as_str()));
    }

    #[test]
    fn an_order_panic_ends_the_link_and_leaves_the_worker_for_the_next_order() {
        let root = tempfile::tempdir().unwrap();
        let m = machine(&root);
        let first = m.connected();
        let id = ActionId(format!("order:{}", workriver_unit::new_id()));
        m.sidecars.gate(sidecars::Gates {
            sweep_at: Some(Arc::new(|at, _| assert_ne!(at, "guarded", "order panic"))),
            ..Default::default()
        });
        m.order(MachineOrder::Sweep(id.clone(), SweepTarget::Processes(vec![]), m.id.to_string()));
        assert!(first.is_closed());
        assert!(matches!(m.queue.next_report(), Event::Swept(s) if s.action == id && s.failed.is_some()));
        let _second = m.connected();
        let agent = AgentId::new();
        m.order(MachineOrder::Deadline { agent: agent.clone(), generation: 1 });
        assert!(matches!(m.queue.next_report(), Event::Report { agent: a, report: Report::Deadline { .. }, .. } if a == agent));
    }
}
