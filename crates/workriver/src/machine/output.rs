//! M7. One reader for the machine. A head received while reading a page
//! queues another turn, even when that page turns out to have been empty.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, timeout_at};
use workriver_sidecar::backoff::Backoff;
use workriver_sidecar::protocol::ToDaemon;

use super::{Machine, Up, command::Attempt};
use crate::agents::{Conn, Event, Report};
use crate::ids::AgentId;
use crate::agents::sidecars::output::{FileId, Last, Start};
use crate::link::client::{Comparison, OutputError, OutputSender, backoff};
use crate::link::wire::COMPARE;

enum Choice { Command, Output(Turn) }

enum Turn {
    Compare { starts: Vec<Start>, live: bool, retry: Option<Instant> },
    Earlier(Start),
    Page { start: Start, live: bool },
}

#[derive(Default)]
struct Walk<'a> {
    first: VecDeque<Turn>,
    old: VecDeque<Turn>,
    left: Option<usize>,
    sending: HashMap<Start,OutputSender<'a>>,
    finishing: HashSet<Start>,
    retries: HashMap<Start,(Instant,Backoff)>,
    stopped: HashSet<Start>,
}

#[derive(Default)]
struct Turns {
    order: VecDeque<Start>,
    // A real notice survives a cut. A continuation or retry belongs to its link.
    waiting: HashMap<Start,bool>,
    exited: HashSet<Start>,
    earlier: HashSet<Start>,
}

#[derive(Default)]
pub(super) struct Output {
    turns: Mutex<Turns>,
    pub drained: Notify,
    pub(super) ready: Notify,
}

impl Machine {
    // Record notices and the empty queue under the same lock as their
    // transitions, so the reader cannot overtake a notice in the trace.
    fn queue_output(&self, start: &Start, notice: Option<(&str, u64)>) {
        let mut turns = self.output.turns.lock().unwrap();
        if let Some(("exit",_)) = notice { turns.exited.insert(start.clone()); }
        if let Some(noticed) = turns.waiting.get_mut(start) {
            *noticed |= notice.is_some();
        } else {
            turns.waiting.insert(start.clone(),notice.is_some());
            turns.order.push_back(start.clone());
            // The other agents in the queue may all be waiting to retry.
            self.output.ready.notify_waiters();
        }
        #[cfg(feature = "stand-in")]
        if let Some((kind, n)) = notice {
            self.tap(&format!("{kind} {} {n}",start.0));
        }
    }

    fn queue_page(&self, walk: &mut Walk<'_>, start: &Start, live: bool) {
        if live { self.queue_output(start,None); }
        else { walk.old.push_back(Turn::Page { start: start.clone(), live }); }
    }

    // Visit each ready agent once before taking one old entry. New
    // notices never extend a round that has already begun.
    fn next_output(&self, walk: &mut Walk<'_>) -> Option<Turn> {
        if let Some(turn) = walk.first.pop_front() { return Some(turn) }
        let mut turns = self.output.turns.lock().unwrap();
        walk.old.extend(turns.earlier.drain().map(Turn::Earlier));
        #[cfg(feature = "stand-in")]
        if turns.order.is_empty() && walk.old.is_empty() { self.tap("empty"); }
        let now = Instant::now();
        let ready = |a: &Start| walk.retries.get(a).is_none_or(|(at,_)| *at<=now);
        let old = walk.old.iter().position(|turn| match turn {
            Turn::Compare { retry, .. } => retry.is_none_or(|at| at<=now),
            Turn::Earlier(_) => true,
            Turn::Page { start, .. } => ready(start),
        });
        let left = walk.left.get_or_insert(turns.order.len());
        if (*left > 0 || old.is_none())
            && let Some(i) = turns.order.iter().position(ready)
        {
            *left = left.saturating_sub(1);
            let start = turns.order.remove(i)?;
            turns.waiting.remove(&start);
            if turns.exited.remove(&start) { walk.finishing.insert(start.clone()); }
            return Some(Turn::Page { start, live: true })
        }
        walk.left = None;
        walk.old.remove(old?)
    }

    #[cfg(feature = "stand-in")]
    pub(super) fn tap(&self, event: &str) {
        if let Some(at) = self.sidecars.gates().output { at(event) }
    }

    pub(super) fn notice(&self, connections: &mut HashMap<Conn,(AgentId,u32)>, event: &Event) {
        let (start, kind, n) = match event {
            Event::Report { agent, generation, report: Report::Spawned(..) } if *generation > 1 => {
                self.output.turns.lock().unwrap().earlier.insert((agent.clone(),*generation));
                self.output.ready.notify_waiters();
                return
            }
            Event::Frame { conn, frame: ToDaemon::Hello(h) } => {
                let Ok(agent) = AgentId::parse(&h.agent) else { return };
                connections.insert(*conn,(agent.clone(),h.generation));
                ((agent,h.generation), "hello", conn.0)
            }
            Event::Frame { conn, frame: ToDaemon::Head { head, .. } } => {
                let Some(start) = connections.get(conn) else { return };
                (start.clone(), "head", *head)
            }
            Event::Disconnected { conn } => {
                let Some((agent,g)) = connections.remove(conn) else { return };
                ((agent,g), "end", u64::from(g))
            }
            Event::ChildExited { agent, generation, .. } => ((agent.clone(),*generation), "exit", u64::from(*generation)),
            _ => return,
        };
        self.queue_output(&start, Some((kind, n)));
    }

    pub(crate) async fn output(self: std::sync::Arc<Self>, table: String, mut link: watch::Receiver<Option<mpsc::Sender<Up>>>) {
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
        let mut available = Some(walk);
        let mut output = None;
        let mut command = None;
        let mut blocked = false;
        let mut command_first = true;
        let mut retry = None;
        let mut wait = backoff();
        loop {
            // Poll both transfers to completion independently. A busy side
            // cannot compete for another turn, even with a backlog.
            let free = !blocked && command.is_none();
            tokio::select! {
                biased;
                done = async { output.as_mut().unwrap().await }, if output.is_some() => {
                    output = None;
                    available = Some(done);
                }
                attempt = async { command.as_mut().unwrap().await }, if command.is_some() => {
                    command = None;
                    match attempt {
                        Attempt::Saved => { retry = None; wait = backoff(); }
                        Attempt::Retry => retry = Some(Instant::now() + wait.after(Duration::ZERO)),
                        Attempt::Blocked => blocked = true,
                    }
                }
                choice = self.next_turn(&mut available, &mut command_first, free, retry) => {
                    #[cfg(feature = "stand-in")]
                    if let Some(at) = self.sidecars.gates().output {
                        match &choice {
                            Choice::Command => at("chose-command"),
                            Choice::Output(Turn::Compare { starts, .. }) => at(&format!("chose-compare {}", starts.len())),
                            Choice::Output(Turn::Earlier(_)) => at("chose-earlier"),
                            Choice::Output(Turn::Page { start:(agent,_), .. }) => at(&format!("chose-page {agent}")),
                        }
                    }
                    match choice {
                        Choice::Command => command = Some(Box::pin(self.send_command(table))),
                        Choice::Output(turn) => {
                            output = Some(Box::pin(self.transfer(table,available.take().unwrap(),turn)));
                        }
                    }
                }
            }
        }
    }

    async fn next_turn(&self, walk: &mut Option<Walk<'_>>, command_first: &mut bool,
                       free: bool, retry: Option<Instant>) -> Choice {
        loop {
            let ready = self.output.ready.notified();
            if walk.is_none() && (!free || !self.command_ready()) {
                ready.await;
                continue
            }
            #[cfg(feature = "stand-in")]
            self.tap("schedule");
            let drained = self.output.drained.notified();
            if !self.queue.machine_empty() {
                #[cfg(feature = "stand-in")]
                self.tap("yield");
                drained.await;
                continue
            }
            let now = Instant::now();
            let command = (free && self.command_ready()).then_some(retry.unwrap_or(now));
            if let Some(choice) = self.choose(walk.as_mut(),command_first,command,now) { return choice }
            let output = walk.as_ref().and_then(|w| w.retries.values().map(|(at,_)| *at).min());
            if let Some(at) = output.into_iter().chain(command).min() {
                let _ = timeout_at(at, ready).await;
            } else {
                ready.await;
            }
        }
    }

    fn choose(&self, walk: Option<&mut Walk<'_>>, command_first: &mut bool,
              command: Option<Instant>, now: Instant) -> Option<Choice> {
        let ready = command.is_some_and(|at| at <= now);
        if (!ready || !*command_first) && let Some(turn) = walk.and_then(|w| self.next_output(w)) {
            *command_first = true;
            return Some(Choice::Output(turn))
        }
        if !ready { return None }
        *command_first = false;
        Some(Choice::Command)
    }

    async fn transfer<'a>(&'a self, table: &'a str, mut walk: Walk<'a>, turn: Turn) -> Walk<'a> {
        match turn {
            Turn::Compare { starts, live, retry } => self.compare(table,&mut walk,starts,live,retry).await,
            Turn::Earlier(start) => {
                let sidecars = self.sidecars;
                let earlier = tokio::task::spawn_blocking(move || sidecars.record()?.owed_before(Some(&start))).await.unwrap();
                match earlier {
                    Ok(starts) => {
                        // An earlier start may already be sending or waiting to retry.
                        // Its last page can now prove it complete.
                        walk.finishing.extend(starts.iter().filter(|s| walk.sending.contains_key(*s)
                            || walk.retries.contains_key(*s)).cloned());
                        let mut batches = starts.chunks(COMPARE);
                        if let Some(first) = batches.next() {
                            self.compare(table,&mut walk,first.to_vec(),false,None).await;
                        }
                        for batch in batches {
                            walk.old.push_back(Turn::Compare { starts:batch.to_vec(), live:false, retry:None });
                        }
                    }
                    Err(error) => tracing::warn!(%error, "cannot read earlier output starts"),
                }
            }
            Turn::Page { start: a, live } => {
                if walk.stopped.contains(&a) || (!live && !walk.sending.contains_key(&a) && !walk.retries.contains_key(&a)) { return walk }
                match self.page(table,&mut walk,&a,live).await {
                    Ok(()) => { walk.retries.remove(&a); }
                    Err(e) => self.output_error(table,&mut walk,a,live,e).await,
                }
            }
        }
        walk
    }

    async fn compare<'a>(&'a self, table: &'a str, walk: &mut Walk<'a>, mut starts: Vec<Start>, live: bool, retry: Option<Instant>) {
        // A notice may already have taken an agent's turn. Only reclaim
        // retries still sharing this batch's deadline and backoff.
        let mut wait = backoff();
        starts.retain(|a| {
            if walk.sending.contains_key(a) || walk.stopped.contains(a)
                || walk.retries.get(a).map(|r|r.0) != retry { return false }
            if let Some((_,previous)) = walk.retries.remove(a) { wait = previous; }
            true
        });
        let sidecars = self.sidecars;
        let reads = tokio::task::spawn_blocking(move || starts.into_iter().map(|start| {
            let read = sidecars.output_head(&start);
            (start,read)
        }).collect::<Vec<_>>()).await.unwrap();
        let mut heads = Vec::new();
        let mut proved = Vec::new();
        for (start,read) in reads {
            match read {
                Ok((free,Some((file,n)))) => heads.push((start,file,n,free)),
                Ok((true,None)) => proved.push(start),
                Ok((false,None)) => {}
                Err(e) => {
                    let file = e.downcast_ref::<FileId>().map(|f|f.0.clone());
                    self.output_error(table,walk,start,live,OutputError::Source(file,e)).await
                }
            }
        }
        if !heads.is_empty() {
            let items = heads.iter().map(|((a,g),f,n,_)|(a.clone(),f.clone(),*g,*n)).collect();
            #[cfg(feature = "stand-in")]
            self.tap("compare");
            let answer = OutputSender::compare(&self.socket,&self.id,table,items).await;
            match answer {
                Ok(diff) => {
                    for ((start,file,_head,free),state) in heads.into_iter().zip(diff) {
                        let (a,g) = &start;
                        let at = match state {
                            Comparison::Refused => {
                                self.output_error(table,walk,start,live,OutputError::Refused("401: not this machine's agent".into())).await;
                                continue
                            }
                            Comparison::Behind(at) => at,
                            Comparison::Level => {
                                #[cfg(feature = "stand-in")]
                                {
                                    self.tap(&format!("position {a} {_head}"));
                                    self.tap(&format!("idle {a} {_head}"));
                                }
                                if free { proved.push(start); }
                                continue
                            }
                        };
                        #[cfg(feature = "stand-in")]
                        self.tap(&format!("position {a} {}",at.seq));
                        let path = sidecars.dir(a).join("output.sqlite");
                        if free { walk.finishing.insert(start.clone()); }
                        let sender = OutputSender::at(&path,a,*g,&self.socket,&self.id,table,file,at);
                        walk.sending.insert(start.clone(),sender);
                        self.queue_page(walk,&start,live);
                    }
                }
                Err(OutputError::Unavailable(error)) if !live => {
                    tracing::warn!(%error,"cannot compare old output");
                    #[cfg(feature = "stand-in")]
                    for ((a,_),..) in &heads { self.tap(&format!("retry {a} {error}")); }
                    let at = Instant::now() + wait.after(Duration::ZERO);
                    let starts = heads.into_iter().map(|(start,_,_,_)| {
                        walk.retries.insert(start.clone(),(at,wait));
                        start
                    }).collect();
                    walk.old.push_back(Turn::Compare { starts, live, retry: Some(at) });
                }
                Err(e) => for (start,_,_,free) in heads {
                    if free { walk.finishing.insert(start.clone()); }
                    let error = match &e {
                        OutputError::Refused(reason) => OutputError::Refused(reason.clone()),
                        OutputError::Removed => OutputError::Removed,
                        _ => OutputError::Unavailable(anyhow::anyhow!("{e}")),
                    };
                    self.output_error(table,walk,start,live,error).await;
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

    async fn page<'a>(&'a self, table: &'a str, walk: &mut Walk<'a>, start: &Start, live: bool) -> Result<(),OutputError> {
        let (agent,g) = start;
        let sender = match walk.sending.remove(start) {
            Some(sender) => Some(sender),
            None => {
                let path = self.sidecars.dir(agent).join("output.sqlite");
                if path.try_exists().map_err(|e| OutputError::Source(None,e.into()))? {
                    #[cfg(feature = "stand-in")]
                    self.tap("single");
                    let sender = OutputSender::open(&path,agent,*g,&self.socket,&self.id,table).await?;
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
                self.queue_page(walk,start,live);
            }
            #[cfg(feature = "stand-in")]
            if _sent {
                let pending = self.output.turns.lock().unwrap().order.iter().map(|(a,_)|a.as_str()).collect::<Vec<_>>().join(" ");
                self.tap(&format!("round {agent} {} {pending}",sender.position()));
            }
            if sender.more() {
                walk.sending.insert(start.clone(),sender);
                return Ok(())
            }
            confirmed = Some(sender.confirmed());
            #[cfg(feature = "stand-in")]
            self.tap(&format!("idle {agent} {}",sender.position()));
        }
        if walk.finishing.remove(start) {
            self.store_ends(Vec::new(),Some(Last { start:start.clone(), confirmed })).await;
        }
        Ok(())
    }

    async fn output_error(&self, table: &str, walk: &mut Walk<'_>, start: Start, live: bool, e: OutputError) {
        let (agent,g) = &start;
        let retry = walk.retries.remove(&start);
        tracing::warn!(%agent, error = %e, "cannot send agent output");
        // Report on this turn so a later page cannot overtake the report.
        let e = if let OutputError::Source(file,_) = &e
            && let Err(report) = OutputSender::unreadable(&self.socket, &self.id, table, agent, *g, file.clone()).await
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
                self.queue_page(walk,&start,live);
                walk.retries.insert(start, (at, wait));
            }
            OutputError::Refused(_) => { walk.stopped.insert(start); }
            OutputError::Removed => {
                self.was_removed();
                walk.stopped.insert(start);
            }
            OutputError::Source(..) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Fresh;

    fn machine() -> (tempfile::TempDir,std::sync::Arc<Machine>) {
        let root = tempfile::tempdir().unwrap();
        let data = crate::node::data_dir(&root.path().join("machine")).unwrap();
        let lock = crate::node::machine_lock(&data).unwrap();
        let m = Machine::new(crate::ids::MachineId::parse(&workriver_unit::new_id()).unwrap(),
            root.path().join("api.sock"), None, crate::agents::sidecars::Settings {
                data: data.path().to_owned(), command: vec![], port: 0, path: String::new(), tag: "test".into(), bounds: Default::default(),
            }, lock).unwrap();
        (root,m)
    }

    #[test]
    fn a_ready_command_alternates_with_each_page_or_batch_and_backoff_yields() {
        let (_root,m) = machine();
        let mut w = Walk::default();
        let mut command_first = true;
        let batch = vec![(AgentId::new(),1); COMPARE];
        w.old.push_back(Turn::Compare { starts:batch,live:false,retry:None });
        for _ in 0..3 { m.queue_output(&(AgentId::new(),1),None); }
        let now = Instant::now();
        let mut choose = |when| m.choose(Some(&mut w),&mut command_first,Some(when),now);
        assert!(matches!(choose(now),Some(Choice::Command)));
        assert!(matches!(choose(now),Some(Choice::Output(Turn::Page { .. }))));
        assert!(matches!(choose(now + Duration::from_secs(1)),Some(Choice::Output(Turn::Page { .. }))));
        assert!(matches!(choose(now),Some(Choice::Command)));
        assert!(matches!(choose(now),Some(Choice::Output(Turn::Page { .. }))));
        assert!(matches!(choose(now),Some(Choice::Command)));
        assert!(matches!(choose(now),Some(Choice::Output(Turn::Compare { starts,.. })) if starts.len()==COMPARE));
        assert!(matches!(choose(now),Some(Choice::Command)));
        assert!(matches!(choose(now),Some(Choice::Command)));
    }

    #[tokio::test]
    async fn a_commit_at_empty_wakes_the_sender_but_reports_still_go_first() {
        use futures_util::FutureExt;
        let (_root,m) = machine();
        let weak = std::sync::Arc::downgrade(&m);
        let a = AgentId::new();
        let agent = a.clone();
        m.sidecars.gate(crate::agents::sidecars::Gates {
            output: Some(std::sync::Arc::new(move |at| if at == "empty" {
                let m = weak.upgrade().unwrap();
                m.keep(&crate::store::machine::Command {
                    agent:agent.clone(),generation:1,operation:"post".into(),method:"POST".into(),
                    path:"/api/chat/post".into(),content_type:None,filenames:vec![],body:b"{}".to_vec(),
                }).unwrap();
            })), ..Default::default()
        });
        let mut walk = Some(Walk::default());
        let mut first = true;
        assert!(matches!(m.next_turn(&mut walk,&mut first,true,None).now_or_never(),Some(Choice::Command)));
        m.queue.put(Event::Look { agent:a.clone() });
        m.queue_output(&(a,1),None);
        let turn = m.next_turn(&mut walk,&mut first,true,None);
        tokio::pin!(turn);
        assert!(turn.as_mut().now_or_never().is_none());
        m.queue.next_machine(|_,empty| { assert!(empty); m.output.drained.notify_waiters(); });
        assert!(matches!(turn.now_or_never(),Some(Choice::Output(Turn::Page { .. }))));
    }
}

#[cfg(test)]
mod starts;
