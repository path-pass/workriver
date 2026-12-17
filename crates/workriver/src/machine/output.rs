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
use crate::agents::sidecars::output::{Last, Start};
use crate::link::client::{Comparison, OutputError, OutputSender, backoff};
use crate::link::wire::COMPARE;

enum Turn {
    Compare { starts: Vec<Start>, live: bool, retry: Option<Instant> },
    Page { agent: AgentId, live: bool },
}

#[derive(Default)]
struct Walk<'a> {
    first: VecDeque<Turn>,
    old: VecDeque<Turn>,
    left: Option<usize>,
    sending: HashMap<AgentId,OutputSender<'a>>,
    finishing: HashMap<AgentId,u32>,
    retries: HashMap<AgentId,(Instant,Backoff)>,
    stopped: HashSet<AgentId>,
}

#[derive(Default)]
struct Turns {
    order: VecDeque<AgentId>,
    // A real notice survives a cut. A continuation or retry belongs to its link.
    waiting: HashMap<AgentId,bool>,
    exited: HashMap<AgentId,u32>,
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
    fn queue_output(&self, agent: &AgentId, notice: Option<(&str, u64)>) {
        let mut turns = self.output.turns.lock().unwrap();
        if let Some(("exit",g)) = notice { turns.exited.insert(agent.clone(),g as u32); }
        if let Some(noticed) = turns.waiting.get_mut(agent) {
            *noticed |= notice.is_some();
        } else {
            turns.waiting.insert(agent.clone(),notice.is_some());
            turns.order.push_back(agent.clone());
            // The other agents in the queue may all be waiting to retry.
            self.output.ready.notify_waiters();
        }
        #[cfg(feature = "stand-in")]
        if let Some((kind, n)) = notice {
            self.tap(&format!("{kind} {agent} {n}"));
        }
    }

    fn queue_page(&self, walk: &mut Walk<'_>, agent: &AgentId, live: bool) {
        if live { self.queue_output(agent,None); }
        else { walk.old.push_back(Turn::Page { agent: agent.clone(), live }); }
    }

    // Visit each ready agent once before taking one old entry. New
    // notices never extend a round that has already begun.
    fn next_output(&self, walk: &mut Walk<'_>) -> Option<Turn> {
        if let Some(turn) = walk.first.pop_front() { return Some(turn) }
        let mut turns = self.output.turns.lock().unwrap();
        #[cfg(feature = "stand-in")]
        if turns.order.is_empty() && walk.old.is_empty() { self.tap("empty"); }
        let now = Instant::now();
        let ready = |a: &AgentId| walk.retries.get(a).is_none_or(|(at,_)| *at<=now);
        let old = walk.old.iter().position(|turn| match turn {
            Turn::Compare { retry, .. } => retry.is_none_or(|at| at<=now),
            Turn::Page { agent, .. } => ready(agent),
        });
        let left = walk.left.get_or_insert(turns.order.len());
        if (*left > 0 || old.is_none())
            && let Some(i) = turns.order.iter().position(ready)
        {
            *left = left.saturating_sub(1);
            let agent = turns.order.remove(i)?;
            turns.waiting.remove(&agent);
            if let Some(g) = turns.exited.remove(&agent) { walk.finishing.insert(agent.clone(),g); }
            return Some(Turn::Page { agent, live: true })
        }
        walk.left = None;
        walk.old.remove(old?)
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
        {
            let mut turns = self.output.turns.lock().unwrap();
            let Turns { order,waiting,.. } = &mut *turns;
            waiting.retain(|_,noticed| *noticed);
            order.retain(|a|waiting.contains_key(a));
        }
        let mut walk = Walk::default();
        let sidecars = self.sidecars;
        match tokio::task::spawn_blocking(move || sidecars.output_starts()).await.unwrap() {
            Ok((active,old)) => {
                for (starts,queue,live) in [(active,&mut walk.first,true),(old,&mut walk.old,false)] {
                    #[cfg(feature = "stand-in")]
                    for (a,_) in &starts { self.tap(&format!("scanned {a}")); }
                    for batch in starts.chunks(COMPARE) {
                        queue.push_back(Turn::Compare { starts: batch.to_vec(), live, retry: None });
                    }
                }
            }
            Err(error) => tracing::warn!(%error, "cannot read output starts, continuing with notices"),
        }
        #[cfg(feature = "stand-in")]
        self.tap("walked");
        loop {
            #[cfg(feature = "stand-in")]
            self.tap("schedule");
            let drained = self.output.drained.notified();
            if !self.queue.machine_empty() {
                #[cfg(feature = "stand-in")]
                self.tap("yield");
                drained.await;
                continue
            }
            let ready = self.output.ready.notified();
            match self.next_output(&mut walk) {
                Some(Turn::Compare { starts, live, retry }) => self.compare(table,&mut walk,starts,live,retry).await,
                Some(Turn::Page { agent: a, live }) => {
                    if walk.stopped.contains(&a) || (!live && !walk.sending.contains_key(&a) && !walk.retries.contains_key(&a)) { continue }
                    match self.page(table,&mut walk,&a,live).await {
                        Ok(()) => { walk.retries.remove(&a); }
                        Err(e) => self.output_error(table,&mut walk,a,live,e).await,
                    }
                }
                None => if let Some(at) = walk.retries.values().map(|(at,_)| *at).min() {
                    let _ = timeout_at(at, ready).await;
                } else {
                    ready.await;
                },
            }
        }
    }

    async fn compare<'a>(&'a self, table: &'a str, walk: &mut Walk<'a>, mut starts: Vec<Start>, live: bool, retry: Option<Instant>) {
        // A notice may already have taken an agent's turn. Only reclaim
        // retries still sharing this batch's deadline and backoff.
        let mut wait = backoff();
        starts.retain(|(a,_)| {
            if walk.sending.contains_key(a) || walk.stopped.contains(a)
                || walk.retries.get(a).map(|r|r.0) != retry { return false }
            if let Some((_,previous)) = walk.retries.remove(a) { wait = previous; }
            true
        });
        let sidecars = self.sidecars;
        let reads = tokio::task::spawn_blocking(move || starts.into_iter().map(|(a,g)| {
            let read = sidecars.output_head(&a);
            (a,g,read)
        }).collect::<Vec<_>>()).await.unwrap();
        let mut heads = Vec::new();
        let mut proved = Vec::new();
        for (a,g,read) in reads {
            match read {
                Ok((free,Some((file,n)))) => heads.push((a,g,file,n,free)),
                Ok((true,None)) => proved.push((a,g)),
                Ok((false,None)) => {}
                Err(e) => self.output_error(table,walk,a,live,OutputError::Source(e)).await,
            }
        }
        if !heads.is_empty() {
            let items = heads.iter().map(|(a,_,f,n,_)|(a.clone(),f.clone(),*n)).collect();
            #[cfg(feature = "stand-in")]
            self.tap("compare");
            let answer = OutputSender::compare(&self.socket,&self.id,table,items).await;
            match answer {
                Ok(diff) => {
                    for ((a,g,file,_head,free),state) in heads.into_iter().zip(diff) {
                        let at = match state {
                            Comparison::Refused => {
                                self.output_error(table,walk,a,live,OutputError::Refused("401: not this machine's agent".into())).await;
                                continue
                            }
                            Comparison::Behind(at) => at,
                            Comparison::Level => {
                                #[cfg(feature = "stand-in")]
                                {
                                    self.tap(&format!("position {a} {_head}"));
                                    self.tap(&format!("idle {a} {_head}"));
                                }
                                if free { proved.push((a,g)); }
                                continue
                            }
                        };
                        #[cfg(feature = "stand-in")]
                        self.tap(&format!("position {a} {}",at.seq));
                        let path = sidecars.dir(&a).join("output.sqlite");
                        if free { walk.finishing.insert(a.clone(),g); }
                        let sender = OutputSender::at(&path,&a,&self.socket,&self.id,table,file,at);
                        walk.sending.insert(a.clone(),sender);
                        self.queue_page(walk,&a,live);
                    }
                }
                Err(OutputError::Unavailable(error)) if !live => {
                    tracing::warn!(%error,"cannot compare old output");
                    #[cfg(feature = "stand-in")]
                    for (a,..) in &heads { self.tap(&format!("retry {a} {error}")); }
                    let at = Instant::now() + wait.after(Duration::ZERO);
                    let starts = heads.into_iter().map(|(a,g,_,_,_)| {
                        walk.retries.insert(a.clone(),(at,wait));
                        (a,g)
                    }).collect();
                    walk.old.push_back(Turn::Compare { starts, live, retry: Some(at) });
                }
                Err(e) => for (a,g,_,_,free) in heads {
                    if free { walk.finishing.insert(a.clone(),g); }
                    let error = match &e {
                        OutputError::Refused(reason) => OutputError::Refused(reason.clone()),
                        _ => OutputError::Unavailable(anyhow::anyhow!("{e}")),
                    };
                    self.output_error(table,walk,a,live,error).await;
                }
            }
        }
        if !proved.is_empty() { self.store_ends(proved,None).await; }
    }

    async fn store_ends(&self, proved: Vec<Start>, last: Option<Last>) {
        let sidecars = self.sidecars;
        if let Err(error) = tokio::task::spawn_blocking(move || sidecars.store_ends(proved,last)).await.unwrap() {
            tracing::warn!(%error,"cannot record stored output");
        }
    }

    async fn page<'a>(&'a self, table: &'a str, walk: &mut Walk<'a>, agent: &AgentId, live: bool) -> Result<(),OutputError> {
        let sender = match walk.sending.remove(agent) {
            Some(sender) => Some(sender),
            None => {
                let path = self.sidecars.dir(agent).join("output.sqlite");
                if path.try_exists().map_err(anyhow::Error::from)? {
                    #[cfg(feature = "stand-in")]
                    self.tap("single");
                    let sender = OutputSender::open(&path,agent,&self.socket,&self.id,table).await?;
                    #[cfg(feature = "stand-in")]
                    if let Some(s) = &sender { self.tap(&format!("position {agent} {}",s.position())); }
                    sender
                } else { None }
            }
        };
        let mut confirmed = None;
        if let Some(mut sender) = sender {
            #[cfg(feature = "stand-in")]
            { sender.tap = self.sidecars.gates().output; }
            let _sent = sender.send().await?;
            if sender.more() {
                self.queue_page(walk,agent,live);
            }
            #[cfg(feature = "stand-in")]
            if _sent {
                let pending = self.output.turns.lock().unwrap().order.iter().map(|a|a.as_str()).collect::<Vec<_>>().join(" ");
                self.tap(&format!("round {agent} {} {pending}",sender.position()));
            }
            if sender.more() {
                walk.sending.insert(agent.clone(),sender);
                return Ok(())
            }
            confirmed = sender.confirmed();
            #[cfg(feature = "stand-in")]
            self.tap(&format!("idle {agent} {}",sender.position()));
        }
        if let Some(g) = walk.finishing.remove(agent) {
            self.store_ends(Vec::new(),Some(Last { start: (agent.clone(),g), confirmed })).await;
        }
        Ok(())
    }

    async fn output_error(&self, table: &str, walk: &mut Walk<'_>, agent: AgentId, live: bool, e: OutputError) {
        let retry = walk.retries.remove(&agent);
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
                self.queue_page(walk,&agent,live);
                walk.retries.insert(agent, (at, wait));
            }
            OutputError::Refused(_) => { walk.stopped.insert(agent); }
            OutputError::Source(_) => {}
        }
    }
}
