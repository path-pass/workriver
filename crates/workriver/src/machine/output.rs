//! M7. One reader for the machine. A head received while reading a page
//! queues another turn, even when that page turns out to have been empty.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

use tokio::sync::{Notify, mpsc, watch};
use workriver_sidecar::protocol::ToDaemon;

use super::{Machine, Up};
use crate::agents::{Conn, Event};
use crate::ids::AgentId;
use crate::link::client::{OutputError, OutputSender};

#[derive(Default)]
struct Turns {
    order: VecDeque<AgentId>,
    waiting: HashSet<AgentId>,
}

#[derive(Default)]
pub(super) struct Output {
    turns: Mutex<Turns>,
    pub drained: Notify,
    ready: Notify,
}

impl Output {
    fn put(&self, agent: &AgentId) {
        let mut turns = self.turns.lock().unwrap();
        if turns.waiting.insert(agent.clone()) {
            turns.order.push_back(agent.clone());
            if turns.order.len() == 1 { self.ready.notify_waiters(); }
        }
    }

    fn take(&self) -> Option<AgentId> {
        let mut turns = self.turns.lock().unwrap();
        let agent = turns.order.pop_front()?;
        turns.waiting.remove(&agent);
        Some(agent)
    }
}

impl Machine {
    #[cfg(feature = "stand-in")]
    pub(super) fn tap(&self, event: &str) {
        if let Some(at) = self.sidecars.gates().output { at(event) }
    }

    pub(super) fn notice(&self, connections: &mut HashMap<Conn,(AgentId,u32)>, event: &Event) {
        let (agent, _kind, _n) = match event {
            Event::Frame { conn, frame: ToDaemon::Hello(h) } => {
                let Ok(agent) = AgentId::parse(&h.agent) else { return };
                connections.insert(*conn,(agent.clone(),h.generation));
                (agent, "hello", conn.0)
            }
            Event::Frame { conn, frame: ToDaemon::Head { head } } => {
                let Some((agent,_)) = connections.get(conn) else { return };
                (agent.clone(), "head", *head)
            }
            Event::Disconnected { conn } => {
                let Some((agent,g)) = connections.remove(conn) else { return };
                (agent, "end", u64::from(g))
            }
            Event::ChildExited { agent, generation, .. } => (agent.clone(), "exit", u64::from(*generation)),
            _ => return,
        };
        self.output.put(&agent);
        #[cfg(feature = "stand-in")]
        self.tap(&format!("{_kind} {agent} {_n}"));
    }

    pub(super) async fn output(self: std::sync::Arc<Self>, table: String, mut link: watch::Receiver<Option<mpsc::Sender<Up>>>) {
        loop {
            let current = link.borrow_and_update().clone();
            if let Some(up) = current {
                tokio::select! {
                    biased;
                    _ = link.changed() => {},
                    result = self.walk(&table) => if let Err(error) = result {
                        tracing::warn!(%error, "output interrupted, reopening the machine link");
                        self.link.send_if_modified(|l| {
                            if l.as_ref().is_none_or(|s| !s.same_channel(&up)) { return false }
                            *l = None;
                            true
                        });
                    }
                }
                #[cfg(feature = "stand-in")]
                self.tap("left");
                continue
            }
            if link.changed().await.is_err() { return }
        }
    }

    async fn walk(&self, table: &str) -> anyhow::Result<()> {
        #[cfg(feature = "stand-in")]
        self.tap("walk");
        for agent in self.sidecars.instance_dirs().map_err(anyhow::Error::msg)? {
            self.output.put(&agent);
            #[cfg(feature = "stand-in")]
            self.tap(&format!("scanned {agent}"));
        }
        #[cfg(feature = "stand-in")]
        self.tap("walked");
        let mut sending = HashMap::new();
        let mut stopped = HashSet::new();
        loop {
            #[cfg(feature = "stand-in")]
            self.tap("schedule");
            // Listen before looking. Only an empty queue wakes a yield,
            // and a signal from an earlier turn cannot survive into this one.
            let drained = self.output.drained.notified();
            if !self.queue.machine_empty() {
                #[cfg(feature = "stand-in")]
                self.tap("yield");
                drained.await;
                continue
            }
            let ready = self.output.ready.notified();
            let Some(agent) = self.output.take() else {
                #[cfg(feature = "stand-in")]
                self.tap("empty");
                ready.await;
                continue
            };
            if stopped.contains(&agent) { continue }
            let turn = async {
                let mut sender = match sending.remove(&agent) {
                    Some(sender) => sender,
                    None => {
                        let path = self.sidecars.dir(&agent).join("output.sqlite");
                        if !path.try_exists().map_err(anyhow::Error::from)? { return Ok(()) }
                        let sender = OutputSender::open(&path,&agent,&self.socket,&self.id,table).await?;
                        #[cfg(feature = "stand-in")]
                        self.tap(&format!("position {agent} {}",sender.position()));
                        sender
                    }
                };
                #[cfg(feature = "stand-in")]
                { sender.tap = self.sidecars.gates().output; }
                let _sent = sender.send().await?;
                if sender.more() { self.output.put(&agent); }
                #[cfg(feature = "stand-in")]
                if _sent {
                    let pending = self.output.turns.lock().unwrap().order.iter().map(|a|a.as_str()).collect::<Vec<_>>().join(" ");
                    self.tap(&format!("round {agent} {} {pending}",sender.position()));
                }
                if sender.more() {
                    sending.insert(agent.clone(),sender);
                } else {
                    #[cfg(feature = "stand-in")]
                    self.tap(&format!("idle {agent} {}",sender.position()));
                }
                Ok::<_,OutputError>(())
            }.await;
            if let Err(e) = turn {
                tracing::warn!(%agent, error = %e, "cannot send agent output");
                if let OutputError::Unavailable(why) = e { return Err(why) }
                #[cfg(feature = "stand-in")]
                self.tap(&format!("failed {agent} {e}"));
                if matches!(e, OutputError::Refused(_)) { stopped.insert(agent); }
            }
        }
    }
}
