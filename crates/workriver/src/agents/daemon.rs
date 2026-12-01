//! The tokio loop around each agent's [`Task`] (runtime.md 12.1 item 4): one task per agent,
//! given its events through a bounded `tokio::sync::mpsc` channel, handling one at a time.
//! "A row changed" is coalesced: a commit that concerns an agent asks for one more
//! `Changed` after it, however many came meanwhile. The deadline is the task's own.
//!
//! What the daemon remembers here (which tasks run) is no record: a restarted daemon starts
//! with [`Agents::tasks_at_start`], and every sidecar says `hello` again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

use super::*;

/// How many events wait for one agent's task before the sender waits: a task that falls
/// behind slows its own sidecar's connection and no other agent's (two-way).
pub const CHANNEL: usize = 64;

struct Handle {
    tx: mpsc::Sender<Event>,
    changed: Arc<Notify>,
}

/// The agents' tasks of one daemon.
pub struct Daemon<B: ChatStore + 'static> {
    agents: Agents<'static, B>,
    tasks: Mutex<HashMap<AgentId, Handle>>,
}

impl<B> Daemon<B>
where
    B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + 'static,
    Agents<'static, B>: Send,
{
    /// Starts a task for each agent of this machine whose close is not accounted for, and
    /// tells each that its rows changed: each observes or publishes. Needs a tokio runtime.
    pub fn start(agents: Agents<'static, B>) -> Result<Arc<Daemon<B>>, Error> {
        let d = Arc::new(Daemon { agents, tasks: Mutex::new(HashMap::new()) });
        for task in agents.tasks_at_start()? {
            let id = task.agent().clone();
            d.run(task);
            d.changed(&id);
        }
        Ok(d)
    }

    /// The entry, or the runtime, gives `agent`'s task an event; it waits only while that
    /// task's channel is full.
    pub async fn tell(&self, agent: &AgentId, event: Event) {
        let tx = self.handle(agent).0;
        if tx.send(event).await.is_err() {
            tracing::warn!(agent = %agent, "the agent's task is gone; an event is dropped");
        }
    }

    /// A row that concerns `agent` changed: its task runs a `Changed` after this.
    pub fn changed(&self, agent: &AgentId) {
        self.handle(agent).1.notify_one();
    }

    /// A commit that may concern any agent of this machine (a watcher that names none).
    pub fn changed_all(&self) {
        for h in self.tasks.lock().unwrap_or_else(PoisonError::into_inner).values() {
            h.changed.notify_one();
        }
    }

    fn handle(&self, agent: &AgentId) -> (mpsc::Sender<Event>, Arc<Notify>) {
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(h) = tasks.get(agent).filter(|h| !h.tx.is_closed()) {
            return (h.tx.clone(), Arc::clone(&h.changed));
        }
        drop(tasks);
        self.run(Task::new(agent.clone()));
        tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        let h = &tasks[agent];
        (h.tx.clone(), Arc::clone(&h.changed))
    }

    fn run(&self, mut task: Task) {
        let (tx, mut rx) = mpsc::channel(CHANNEL);
        let changed = Arc::new(Notify::new());
        let wake = Arc::clone(&changed);
        let agents = self.agents;
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner).insert(task.agent().clone(), Handle { tx, changed });
        tokio::spawn(async move {
            let mut deadline: Option<Instant> = None;
            loop {
                let event = tokio::select! {
                    e = rx.recv() => match e {
                        Some(e) => e,
                        None => break,
                    },
                    () = wake.notified() => Event::Changed,
                    () = sleep(deadline), if deadline.is_some() => Event::Deadline,
                };
                if event == Event::Deadline {
                    deadline = None;
                }
                // Each handling is a few short local units of the store; it waits for no
                // sidecar.
                match task.handle(&agents, event) {
                    Ok(Handled { observe_again: true }) => deadline = Some(Instant::now() + OBSERVE_AGAIN),
                    Ok(_) => {}
                    // The failure ended the binding (`Task::handle`); the task observes again.
                    Err(e) => {
                        tracing::warn!(agent = %task.agent(), error = %e, "an event of the agent's task failed");
                        deadline = Some(Instant::now() + OBSERVE_AGAIN);
                    }
                }
            }
        });
    }
}

async fn sleep(until: Option<Instant>) {
    match until {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}
