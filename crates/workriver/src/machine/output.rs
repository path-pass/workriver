//! M7. One reader for the machine. A head received while reading a page
//! queues another turn, even when that page turns out to have been empty.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, timeout_at};
use workriver_sidecar::backoff::Backoff;
use workriver_sidecar::protocol::ToDaemon;

use super::{Machine, Up};
use crate::agents::{Conn, Event};
use crate::ids::AgentId;
use crate::link::client::{OutputError, OutputSender, backoff};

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

impl Machine {
    // Record notices and the empty queue under the same lock as their
    // transitions, so the reader cannot overtake a notice in the trace.
    fn queue_output(&self, agent: &AgentId, _notice: Option<(&str, u64)>) {
        let mut turns = self.output.turns.lock().unwrap();
        if turns.waiting.insert(agent.clone()) {
            turns.order.push_back(agent.clone());
            // The other agents in the queue may all be waiting to retry.
            self.output.ready.notify_waiters();
        }
        #[cfg(feature = "stand-in")]
        if let Some((kind, n)) = _notice {
            self.tap(&format!("{kind} {agent} {n}"));
        }
    }

    fn next_output(&self, retries: &HashMap<AgentId, (Instant, Backoff)>) -> Option<AgentId> {
        let mut turns = self.output.turns.lock().unwrap();
        #[cfg(feature = "stand-in")]
        if turns.order.is_empty() { self.tap("empty"); }
        let now = Instant::now();
        let next = turns.order.iter().position(|a| retries.get(a).is_none_or(|(at, _)| *at <= now))?;
        let agent = turns.order.remove(next)?;
        turns.waiting.remove(&agent);
        Some(agent)
    }

    #[cfg(feature = "stand-in")]
    pub(super) fn tap(&self, event: &str) {
        if let Some(at) = self.sidecars.gates().output { at(event) }
    }

    pub(super) fn notice(&self, connections: &mut HashMap<Conn,(AgentId,u32)>, event: &Event) {
        let (agent, kind, n) = match event {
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
        self.queue_output(&agent, Some((kind, n)));
    }

    pub(super) async fn output(self: std::sync::Arc<Self>, table: String, mut link: watch::Receiver<Option<mpsc::Sender<Up>>>) {
        loop {
            if link.borrow_and_update().is_some() {
                tokio::select! {
                    biased;
                    _ = link.changed() => {},
                    _ = self.walk(&table) => {},
                }
                #[cfg(feature = "stand-in")]
                self.tap("left");
                continue
            }
            if link.changed().await.is_err() { return }
        }
    }

    async fn walk(&self, table: &str) {
        #[cfg(feature = "stand-in")]
        self.tap("walk");
        match self.sidecars.instance_dirs() {
            Ok(agents) => for agent in agents {
                self.queue_output(&agent, None);
                #[cfg(feature = "stand-in")]
                self.tap(&format!("scanned {agent}"));
            },
            Err(error) => tracing::warn!(%error, "cannot list agent output, continuing with notices"),
        }
        #[cfg(feature = "stand-in")]
        self.tap("walked");
        let mut sending = HashMap::new();
        let mut stopped = HashSet::new();
        let mut retries = HashMap::new();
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
            let Some(agent) = self.next_output(&retries) else {
                if let Some(at) = retries.values().map(|(at, _)| *at).min() {
                    let _ = timeout_at(at, ready).await;
                } else {
                    ready.await;
                }
                continue
            };
            if stopped.contains(&agent) { continue }
            let retry = retries.remove(&agent);
            let turn = async {
                let mut sender = match sending.remove(&agent) {
                    Some(sender) => sender,
                    None => {
                        let path = self.sidecars.dir(&agent).join("output.sqlite");
                        if !path.try_exists().map_err(anyhow::Error::from)? { return Ok(()) }
                        #[cfg(feature = "stand-in")]
                        self.tap("single");
                        let Some(sender) = OutputSender::open(&path,&agent,&self.socket,&self.id,table).await? else { return Ok(()) };
                        #[cfg(feature = "stand-in")]
                        self.tap(&format!("position {agent} {}",sender.position()));
                        sender
                    }
                };
                #[cfg(feature = "stand-in")]
                { sender.tap = self.sidecars.gates().output; }
                let _sent = sender.send().await?;
                if sender.more() { self.queue_output(&agent, None); }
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
                // Report on this turn so a later page cannot overtake the report.
                let e = if matches!(e, OutputError::Source(_))
                    && let Err(report) = OutputSender::unreadable(&self.socket, &self.id, table, &agent).await
                {
                    tracing::warn!(%agent, error = %report, "cannot report unreadable output");
                    report
                } else { e };
                #[cfg(feature = "stand-in")]
                {
                    // A service cut can reach the HTTP request before the link.
                    let event = if matches!(e, OutputError::Unavailable(_)) { "retry" } else { "failed" };
                    self.tap(&format!("{event} {agent} {e}"));
                }
                match e {
                    OutputError::Unavailable(_) => {
                        let mut wait = retry.map_or_else(backoff, |(_, wait)| wait);
                        let at = Instant::now() + wait.after(Duration::ZERO);
                        self.queue_output(&agent, None);
                        retries.insert(agent, (at, wait));
                    }
                    OutputError::Refused(_) => { stopped.insert(agent); }
                    OutputError::Source(_) => {}
                }
            }
        }
    }
}
