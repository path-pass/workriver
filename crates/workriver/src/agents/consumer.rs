//! The daemon's one consumer (runtime.md 12.1 item 4): it takes the events of the daemon's
//! one queue one at a time. It is the only writer of what a sidecar says is so, the only one
//! that binds a connection, publishes and spawns.
//!
//! What a bound sidecar says goes two ways, both from one frame: what it says of the agent
//! (runtime.md 12.3's table, `Agents::rule`) and what it says of a delivery, which is the
//! delivery module's entry ([`seam::entry`]). Each stream the frame writes has its own event
//! position (sidecar.md 3.5), a position in one file of one generation (the file's identity
//! is in every `hello`), written in that stream's unit and applied only above it: an agent's
//! frame is one unit of its machine; a manager's is a unit of its machine (the agent's part,
//! the M position), then a unit of P (the entry, the P position), so whichever of the two
//! failed is the only one done again. A stream whose position names another file is at this
//! file's start; nothing resets a position. A live frame of a generation the row has left
//! ends its binding, before any other exit and in every unit that moves a position; one after
//! that generation's close is accounted for only moves the position. What the delivery
//! module hands is published after its unit commits: the `ask` of a `take`, `more` to the
//! sidecars its `Done` names, the sweep of a dead generation.
//!
//! A frame whose entry cannot be applied yet is held, and the frames of its connection after
//! it are held behind it, in order: the next pass ("rows changed", which every commit of the
//! store's owners gives) tries them again. A connection with [`SHARE`] held is hung up: its
//! sidecar says `hello` again and sends from the positions, which did not move. Every binding
//! ends once, under its cause: normally (its connection's end, or a new `hello` that replaced
//! it), or on a report, by a failure or a panic; one that ends on the same report of the same
//! file three times in a row has that report passed over (`agent_stuck`, a row the daemon's
//! start keeps). A generation known dead is owed a read of its file to its end
//! (`agent_unread`, written with the death): the pass reads it, and no new generation of that
//! agent is claimed before.
//!
//! [`Consumer::handle`] is a plain function of one event; the daemon's thread
//! ([`super::Daemon`]) is a loop around it, and the tests are the queue. Its memory is no
//! record (runtime.md 12.1, the same list): per agent, its binding (the connection, the
//! generation, the binding's file and what it carries) and the frames held for it; the child
//! it holds for the row's generation or a spawn under way; a launch failure not yet written
//! (a child's exit). The connections' map. The generations it found `starting` when it began
//! and the agents whose row it could not read then. The action ids of the marker sweeps it
//! started. The report it is applying. The walk under way: where each of its reads on each
//! side stands (arrival's fair progress among them), and whether a change came meanwhile. A
//! consumer begun again reads the rows and observes first.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, SystemTime};

use workriver_sidecar::protocol::{FromDaemon, Hello, Live};

use super::*;
use crate::delivery::Paged;

/// How many notices of a dead generation's file one read takes (sidecar.md 4.2 step 1).
const NOTICES: usize = 64;
/// How many pages of what is owed, and of the roles' channels, one pass reads on each side:
/// the rest is the next pass's, which runs at once.
const DUE_PAGES: usize = 4;

/// The connection bound for an agent, its generation, and what its sidecar carries.
#[derive(Clone, Debug)]
struct Binding {
    conn: Conn,
    generation: u32,
    /// The identity of the file its sidecar writes: its `seq`s are positions in it.
    file: String,
    carries: delivery::Carries,
}

/// One agent's entry in the consumer's memory (runtime.md 12.1 item 4).
#[derive(Debug, Default)]
struct Entry {
    bound: Option<Binding>,
    /// Frames of the bound connection whose entry waits for a stream (the first) and those
    /// that came after it, in order.
    held: VecDeque<Decoded<ToDaemon>>,
    /// The sidecar child it holds, and its generation.
    child: Option<(ChildId, u32)>,
    /// The generation it spawned in its life, whether or not its child still runs.
    spawned: Option<u32>,
    /// How this generation's launch failed, known to the consumer and not yet written.
    failed_launch: Option<FailedLaunch>,
}

impl Entry {
    /// Nothing of it is left to track.
    fn idle(&self) -> bool {
        self.bound.is_none() && self.child.is_none() && self.failed_launch.is_none() && self.held.is_empty()
    }
}

/// A launch's failure the consumer knows of and has not written yet.
#[derive(Clone, Debug)]
struct FailedLaunch {
    generation: u32,
    why: String,
    /// The harness is not installed: its row on this machine is updated too.
    missing: bool,
}

/// What a handling leaves for the daemon's loop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handled {
    /// The agents whose deadline is (re)set: observe each again at [`OBSERVE_AGAIN`], for a
    /// step of the consumer's own that did not complete. Never after `NotKnown`: the runtime
    /// owes that look (sidecar.md 2.6).
    pub deadlines: Vec<AgentId>,
    /// The launch timers asked for, each with what is left by the time kept with the launch
    /// (sidecar.md 2.7: the runtime's [`Runtime::deadline`]): a generation met `starting` for
    /// the first time in this consumer's life, or one whose timer fired before its time. At
    /// each, [`Event::LaunchDue`].
    pub launches: Vec<(AgentId, u32, std::time::Duration)>,
    /// The launch deadlines whose handling failed: each comes again after the pause, until a
    /// read settles it (sidecar.md 2.7; an owed event is never dropped).
    pub launches_again: Vec<(AgentId, u32)>,
    /// The pass could not read its rows, or a reaction of its own failed: one more "rows
    /// changed" after a pause, coalesced with any already waiting.
    pub pass_again: bool,
    /// The arrival goes on: one more "rows changed" behind the events now in the queue.
    pub walk_on: bool,
    /// When the next idle reminder is due (X14), if one is.
    pub remind_at: Option<SystemTime>,
    /// What failed in this handling (logged, and left for the next event).
    pub failures: Vec<String>,
}

/// What a launch deadline came to.
enum Due {
    /// Done with: the kill sent, no child held, or the row no longer starting in it.
    Settled,
    /// Its kill could not be done now: owed again.
    Again,
}

/// Why a step wrote nothing.
#[derive(Debug)]
enum Step {
    /// A stream the entry needs is not here as it will be (data.md 5.5): its unit rolled back;
    /// it is tried again when the store changes.
    NotYet(String),
    Failed(Error),
}

impl From<Error> for Step {
    fn from(e: Error) -> Step {
        Step::Failed(e)
    }
}

impl From<Fault> for Step {
    fn from(f: Fault) -> Step {
        Step::Failed(f.into())
    }
}

impl From<delivery::Error> for Step {
    fn from(e: delivery::Error) -> Step {
        match e {
            delivery::Error::NotYet(what) => Step::NotYet(what),
            delivery::Error::Fault(f) => Step::Failed(f.into()),
        }
    }
}

/// What applying one frame left to do after its units committed.
#[derive(Default)]
struct After {
    ask: Option<delivery::Ask>,
    done: delivery::Done,
}

/// The daemon's one consumer.
#[derive(Debug)]
pub struct Consumer {
    agents: HashMap<AgentId, Entry>,
    /// Which agent each bound connection is: only the consumer writes it.
    conns: HashMap<Conn, AgentId>,
    /// The generations found `starting` when it began: an earlier consumer may have spawned
    /// them, so each is observed before any spawn (runtime.md 12.2).
    unsure: HashSet<(AgentId, u32)>,
    /// The agents whose row it could not read when it began.
    unreadable: HashSet<AgentId>,
    /// How many things one arrival of a pass takes at most.
    page: u32,
    /// The report of a bound sidecar it is applying now: the agent, its generation, its file
    /// and the report's `seq`. A panic of its handling is counted on it
    /// ([`Consumer::panicked`]).
    applying: Option<(AgentId, u32, String, u64)>,
    /// The generations met `starting` in this consumer's life, whose launch timer it asked for
    /// (sidecar.md 2.7: once per generation, when first met).
    met: HashSet<(AgentId, u32)>,
    /// The walk under way over what this machine keeps ([`Consumer::walk`]): where each read
    /// of each side stands, and whether a change came meanwhile. None when the last one ended
    /// on rows that did not change. Memory only: the bounds and rows are the record.
    walk: Option<Walk>,
    /// The sweeps asked whose `Swept` has not come back: not asked again meanwhile (its one
    /// end comes, sidecar.md 6.0 B7).
    asked: HashSet<String>,
    /// The sweeps whose last `Swept` failed, and when: each is asked again only after the
    /// pause ([`PASS_AGAIN`], sidecar.md 14.1.2 W5), whatever pass comes before it.
    failed_sweeps: HashMap<String, std::time::Instant>,
    /// A sweep was held back for its pause in this handling: a pass comes again.
    held_back: bool,
}

/// One walk over what this machine keeps (runtime.md 12.1 item 4).
#[derive(Debug)]
struct Walk {
    /// The reads not at their end yet, each where it stands.
    left: Vec<(Side, Reader, At)>,
    /// A change came while the walk was under way: one more whole walk follows it.
    changed: bool,
}

impl Walk {
    /// A whole walk, every read of every side this machine keeps at its start.
    fn new<B>(ag: &Agents<'_, B>) -> Result<Walk, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let (sides, current) = ag.b.read(|view| Ok::<_, Error>((ag.sides(view)?, ag.others.current(view)?)))?;
        let mut left = Vec::new();
        for side in sides {
            for &source in Deliveries::<B>::sources(current) {
                left.push((side.clone(), Reader::Arrival(source), At::Start));
            }
            for reader in [Reader::TakeBacks, Reader::Owing, Reader::Roles] {
                left.push((side.clone(), reader, At::Start));
            }
        }
        left.push((ag.mine(), Reader::DeadFiles, At::Start));
        Ok(Walk { left, changed: false })
    }
}

/// The reads of a walk.
#[derive(Clone, Debug)]
enum Reader {
    /// Arrival from one source (delivery.md 4.1).
    Arrival(workriver_chat::Source),
    /// What was taken back while it waited (4.2).
    TakeBacks,
    /// What the rows owe agents and generations.
    Owing,
    /// The roles' channels with a message unclaimed.
    Roles,
    /// The dead generations' files not read to their end (this machine's, once).
    DeadFiles,
}

/// Where a read of a walk stands.
#[derive(Clone, Debug)]
enum At {
    Start,
    /// A record's mark: arrival's fair progress, or a take-back's arrival number.
    Mark(i64),
    Owing(AgentId, Option<u32>),
    Role(Box<(workriver_chat::Recipient, ProjectId, Option<IntentId>)>),
    Agent(AgentId),
}

impl Default for Consumer {
    fn default() -> Consumer {
        Consumer { agents: HashMap::new(), conns: HashMap::new(), unsure: HashSet::new(), unreadable: HashSet::new(), page: MOST_PER_PAGE, applying: None, met: HashSet::new(), walk: None, asked: HashSet::new(), failed_sweeps: HashMap::new(), held_back: false }
    }
}

impl Consumer {
    /// A consumer begun as at the daemon's start (runtime.md 12.7): it reads the rows of the
    /// agents whose close is not accounted for, takes every `starting` generation as one to
    /// observe before any spawn, observes each, and runs a pass.
    pub fn begin<B>(ag: &Agents<'_, B>) -> Result<(Consumer, Handled), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        Consumer::begin_paged(ag, MOST_PER_PAGE)
    }

    /// As [`Consumer::begin`], taking at most `page` things in one arrival.
    pub fn begin_paged<B>(ag: &Agents<'_, B>, page: u32) -> Result<(Consumer, Handled), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let ids = ag.b.read(|view| Ok::<_, Error>(ag.b.open(O, view, ag.me())?))?;
        let mut c = Consumer { page: page.clamp(1, MOST_PER_PAGE), ..Consumer::default() };
        let mut out = Handled::default();
        let mut read = Vec::new();
        for id in ids {
            match ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, &id)?)) {
                Ok(Some(a)) => {
                    if a.state == AgentState::Starting {
                        c.unsure.insert((a.id.clone(), a.generation));
                        c.meet(ag, &a, &mut out);
                    }
                    read.push(id);
                }
                Ok(None) => {}
                Err(e) => {
                    c.unreadable.insert(id.clone());
                    c.failed(ag, &id, Err(Step::Failed(e)), &mut out);
                }
            }
        }
        let mut more = More::new();
        for id in &read {
            let r = c.observe(ag, id, &mut out, &mut more);
            c.failed(ag, id, r, &mut out);
        }
        c.pass(ag, true, &mut out, &mut more);
        c.tell_more(ag, &more);
        Ok((c, out))
    }

    /// The daemon's loop caught a panic of this consumer's handling (runtime.md 12.7), before it
    /// lets the consumer go: a binding that ended on a report by a panic is counted as one
    /// that ended on it by a failure (sidecar.md 3.5).
    pub fn panicked<B>(&self, ag: &Agents<'_, B>)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if let Some((agent, generation, file, seq)) = &self.applying {
            self.ended_on(ag, agent, file, *generation, *seq, &Error::Invalid("the daemon's consumer panicked as it applied it".into()));
        }
    }

    /// The connection bound now for `agent`, and its generation.
    pub fn bound(&self, agent: &AgentId) -> Option<(Conn, u32)> {
        self.agents.get(agent).and_then(|e| e.bound.as_ref()).map(|b| (b.conn, b.generation))
    }

    /// How many frames of `agent`'s connection are held.
    pub fn held(&self, agent: &AgentId) -> usize {
        self.agents.get(agent).map_or(0, |e| e.held.len())
    }

    fn entry(&mut self, agent: &AgentId) -> &mut Entry {
        self.agents.entry(agent.clone()).or_default()
    }

    /// The agent's row as read now, and what it tells of an agent whose row it could not
    /// read when it began.
    fn read<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<Option<Agent>, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let a = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))?;
        if let Some(a) = &a
            && self.unreadable.remove(id)
            && a.state == AgentState::Starting
        {
            self.unsure.insert((id.clone(), a.generation));
        }
        Ok(a)
    }

    /// Handles one event of the daemon's one queue. A failure of a unit is that agent's: it
    /// is logged, the agent's binding is ended (runtime.md 12.3) and its deadline set.
    pub fn handle<B>(&mut self, ag: &Agents<'_, B>, event: Event) -> Handled
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let mut out = self.handle_one(ag, event);
        if std::mem::take(&mut self.held_back) {
            out.pass_again = true;
        }
        out
    }

    fn handle_one<B>(&mut self, ag: &Agents<'_, B>, event: Event) -> Handled
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let mut out = Handled::default();
        let mut more = More::new();
        match event {
            Event::Connected { conn, agent, generation, hello } => {
                let r = self.connected(ag, conn, &agent, generation, &hello, &mut out, &mut more);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Frame { conn, frame } => {
                let Some(agent) = self.conns.get(&conn).cloned().filter(|a| self.bound(a).map(|(c, _)| c) == Some(conn)) else {
                    // Not the connection bound now: it changes nothing, and it is hung up.
                    tracing::info!(?conn, "a frame of a connection that is not bound now is dropped");
                    self.conns.remove(&conn);
                    ag.runtime.hang_up(conn);
                    return out;
                };
                let r = self.frame(ag, &agent, frame, &mut more);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Disconnected { conn } => {
                let Some(agent) = self.conns.remove(&conn) else { return out };
                let Some(e) = self.agents.get_mut(&agent).filter(|e| e.bound.as_ref().map(|b| b.conn) == Some(conn)) else { return out };
                e.bound = None;
                e.held.clear();
                self.ended_normally(ag, &agent);
                let r = self.observe(ag, &agent, &mut out, &mut more);
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            Event::ChildExited { agent, child, generation, error } => {
                let held = self.agents.get(&agent).and_then(|e| e.child);
                if held == Some((child, generation)) {
                    self.entry(&agent).child = None;
                    let r = self.exited(ag, &agent, generation, error, &mut out, &mut more);
                    self.failed(ag, &agent, r, &mut out);
                } else if held.is_none() && self.bound(&agent).is_none() {
                    // A child it does not hold (spawned before a consumer's panic): observed
                    // when the generation is the row's and no sidecar is bound.
                    let r = match self.read(ag, &agent) {
                        Ok(Some(a)) if a.generation == generation && !a.accounted() => self.observe(ag, &agent, &mut out, &mut more),
                        Ok(_) => Ok(()),
                        Err(e) => Err(Step::Failed(e)),
                    };
                    self.failed(ag, &agent, r, &mut out);
                }
                self.retire(ag, &agent);
            }
            Event::Changed => self.pass(ag, true, &mut out, &mut more),
            Event::WalkOn => self.pass(ag, false, &mut out, &mut more),
            Event::Look { agent } => {
                let r = if self.bound(&agent).is_some() { self.release(ag, &agent, &mut more) } else { self.observe(ag, &agent, &mut out, &mut more) };
                self.failed(ag, &agent, r, &mut out);
            }
            Event::LaunchDue { agent, generation } => {
                let r = self.launch_due(ag, &agent, generation, &mut out);
                if !matches!(r, Ok(Due::Settled)) {
                    // Not settled: the deadline comes again after the pause, and its row and
                    // generation are read again then (2.7).
                    out.launches_again.push((agent.clone(), generation));
                }
                self.failed(ag, &agent, r.map(drop), &mut out);
            }
            Event::Swept(s) => {
                // Its end came back: if it is not applied, the rows still say a sweep is owed
                // and the next pass asks for it again (one execution per action id is the
                // runtime's, sidecar.md 6.0 B4).
                self.asked.remove(&s.action.0);
                if s.failed.is_some() {
                    self.failed_sweeps.insert(s.action.0.clone(), std::time::Instant::now());
                } else {
                    self.failed_sweeps.remove(&s.action.0);
                }
                if let Some(why) = &s.failed {
                    // A sweep that could not run to its end changes no row (sidecar.md 12.2):
                    // a pass again after the pause, which asks for it again while the rows owe
                    // it; the sweep before a spawn, the look again after the pause.
                    tracing::warn!(action = %s.action, why, "a sweep failed; the pass asks for it again after a pause");
                    out.pass_again = true;
                    if let Some((agent, _)) = s.action.launch_of() {
                        out.deadlines.push(agent);
                    }
                    return out;
                }
                if let Some((agent, generation)) = s.action.launch_of() {
                    let r = self.launch_swept(ag, &agent, generation, &s);
                    self.failed(ag, &agent, r, &mut out);
                    self.retire(ag, &agent);
                    self.tell_more(ag, &more);
                    return out;
                }
                let Some((agent, generation)) = s.of.clone() else {
                    // A user's sweep: `inputs`' to settle by its action id (its slice).
                    tracing::info!(action = %s.action, "a user's sweep completed");
                    return out;
                };
                let r = self.swept(ag, &agent, generation, &s, &mut more);
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            // `more` is for bound sidecars only (delivery.md 1): what an unbound agent's dead
            // generation is owed, the pass reads from the rows.
            Event::More { agents } => more.extend(agents),
        }
        self.tell_more(ag, &more);
        out
    }

    /// `more` to the bound sidecar of each agent named (delivery.md 1: "there is something").
    fn tell_more<B>(&self, ag: &Agents<'_, B>, more: &More)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        for a in more {
            if let Some((conn, _)) = self.bound(a) {
                ag.runtime.publish(conn, FromDaemon::More);
            }
        }
    }

    /// Lets go of what it keeps of `id` once there is nothing left to track and the agent's
    /// close is accounted for (or its row is gone).
    fn retire<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if !self.agents.get(id).is_none_or(Entry::idle) {
            return;
        }
        if let Ok(a) = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))
            && a.is_none_or(|a| a.accounted())
        {
            self.forget(id);
        }
    }

    fn forget(&mut self, id: &AgentId) {
        self.agents.remove(id);
        self.met.retain(|(a, _)| a != id);
        self.unsure.retain(|(a, _)| a != id);
        self.unreadable.remove(id);
    }

    /// A unit of `agent` failed: logged; its binding ended; its deadline set. "Not yet" is no
    /// failure: what waits is tried again when the store changes.
    fn failed<B>(&mut self, ag: &Agents<'_, B>, agent: &AgentId, r: Result<(), Step>, out: &mut Handled)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let e = match r {
            Ok(()) => return,
            Err(Step::NotYet(what)) => {
                tracing::info!(agent = %agent, what, "an entry waits for a stream");
                return;
            }
            Err(Step::Failed(e)) => e,
        };
        tracing::warn!(agent = %agent, error = %e, "an event of the agent failed; its binding is ended and it is observed again");
        out.failures.push(format!("{agent}: {e}"));
        let entry = self.entry(agent);
        let ended_on = entry.bound.as_ref().zip(entry.held.front()).and_then(|(b, f)| Some((b.generation, b.file.clone(), seam::seq(f)?)));
        if let Some((generation, file, seq)) = ended_on {
            self.ended_on(ag, agent, &file, generation, seq, &e);
        }
        let entry = self.entry(agent);
        entry.held.clear();
        if let Some(b) = entry.bound.take() {
            self.conns.remove(&b.conn);
            ag.runtime.hang_up(b.conn);
        }
        out.deadlines.push(agent.clone());
    }

    /// A binding of `agent` ended on the report `seq` of `generation` in `file` (sidecar.md
    /// 3.5), by a failure or a panic: the count of bindings in a row that ended on that report
    /// (its identity, whether or not it would move a position), a row that a daemon's start
    /// keeps. A failure to write it is logged; the next binding that ends on it counts again.
    fn ended_on<B>(&self, ag: &Agents<'_, B>, agent: &AgentId, file: &str, generation: u32, seq: u64, e: &Error)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let r = ag.b.write(&ag.mine(), |unit| {
            let was = ag.b.stuck(O, B::view(unit), agent)?;
            let bindings = match was {
                Some(s) if s.is(file, generation, seq) => s.bindings.saturating_add(1),
                _ => 1,
            };
            ag.b.put_stuck(O, unit, agent, &Stuck { file: file.to_string(), generation, seq, bindings, error: e.to_string() })?;
            Ok::<_, Error>(bindings)
        });
        match r {
            Ok(n) if n >= Stuck::BINDINGS => tracing::error!(agent = %agent, generation, seq, error = %e, "a report of the agent's sidecar cannot be applied: it is passed over from now on"),
            Ok(_) => {}
            Err(f) => tracing::warn!(agent = %agent, seq, error = %f, "the count of bindings ended on one report is not written"),
        }
    }

    /// A binding of `agent` ended normally (its connection ended, nothing failed): it breaks the
    /// streak of bindings that ended on one report, unless that report is already passed over.
    fn ended_normally<B>(&self, ag: &Agents<'_, B>, agent: &AgentId)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let r = ag.b.write(&ag.mine(), |unit| {
            if ag.b.stuck(O, B::view(unit), agent)?.is_some_and(|s| s.bindings < Stuck::BINDINGS) {
                ag.b.drop_stuck(O, unit, agent)?;
            }
            Ok::<_, Error>(())
        });
        if let Err(e) = r {
            tracing::warn!(agent = %agent, error = %e, "the end of a streak of failed bindings is not written");
        }
    }

    /// S1: a `hello` of a protocol this daemon does not speak is refused first (sidecar.md 3.2:
    /// `refused`, the connection closed, nothing bound, nothing owed, the row left as the
    /// observation says). Otherwise it binds its connection, in one unit of the agent's machine
    /// with what it says of the agent (its quota taken, at the position in this `hello`'s
    /// file: sidecar.md 8.2); then, in one unit of the side that keeps its deliveries, a close
    /// that waits is handed (delivery.md 7: in the unit that binds, first in `owed`); then
    /// `owed` (row 12) and `events` from the lowest position in this file (0 for a stream whose
    /// position names another: no position is written here). A later `hello` of the agent,
    /// once taken, ends the binding of an earlier connection, normally; one that fails before
    /// it is taken ends its own connection only (a failure in `out`, no binding's end).
    #[allow(clippy::too_many_arguments)]
    fn connected<B>(&mut self, ag: &Agents<'_, B>, conn: Conn, id: &AgentId, generation: u32, hello: &Hello, out: &mut Handled, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if !SPEAKS.contains(&hello.protocol) {
            tracing::info!(agent = %id, generation, protocol = hello.protocol, "a hello of a protocol this daemon does not speak is refused");
            ag.runtime.publish(conn, FromDaemon::Refused { reason: "protocol".into(), speaks: Some(SPEAKS.to_vec()), then: Some(REFUSED_THEN.into()) });
            ag.runtime.hang_up(conn);
            return Ok(());
        }
        let taken = ag.b.write(&ag.mine(), |unit| {
            let Some(mut a) = ag.b.agent(O, B::view(unit), id)? else { return Ok(Err(format!("no agent {id} here"))) };
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation {
                return Ok(Err(format!("generation {generation} of agent {id} is not its present one")));
            }
            if a.accounted() {
                return Ok(Err(format!("the close of generation {generation} of agent {id} is accounted for")));
            }
            if a.state == AgentState::Stopped {
                return Ok(Err(format!("generation {generation} of agent {id} is known dead")));
            }
            let was = a.clone();
            if hello.session.is_some() {
                a.session = hello.session.clone();
            }
            if hello.runs_model.is_some() {
                a.runs_model = hello.runs_model.clone();
            }
            if hello.runs_version.is_some() {
                a.runs_version = hello.runs_version.clone();
            }
            // A row `starting` stays so: the launch completes on the first report that the
            // harness is up (12.1 item 5).
            if running(&a) {
                if let Some(state) = hello.state {
                    s2(&mut a, state, hello.turn);
                }
                // sidecar.md 8.2: a quota notice at or below the position was applied, and its
                // message posted, before: the row is `waiting_quota` with its `until`, nothing
                // posted. One above it comes in the replay, as a `quota` frame.
                let at = at(ag, B::view(unit), id, &ag.mine(), generation, &hello.file)?.min(hello.head);
                if let Some(q) = hello.quota.as_ref().filter(|q| q.seq <= at) {
                    if a.state != AgentState::WaitingQuota {
                        a.state = AgentState::WaitingQuota;
                        a.state_since = crate::ids::now();
                    }
                    a.quota_until = q.until.clone().or(a.quota_until.take());
                    if let Some(h) = ag.b.harnesses(O, B::view(unit), ag.me())?.into_iter().find(|h| h.harness == a.harness) {
                        ag.b.put_harness(O, unit, &Harness { quota: Quota::Exhausted, quota_until: a.quota_until.clone(), quota_seen_at: Some(crate::ids::now()), ..h })?;
                    }
                }
            }
            if a != was {
                ag.b.update_agent(O, unit, &a)?;
            }
            Ok::<_, Error>(Ok(a))
        });
        let a = match taken {
            Ok(Ok(a)) => a,
            Ok(Err(why)) => {
                tracing::info!(agent = %id, generation, why, "a hello is refused");
                ag.runtime.hang_up(conn);
                return Ok(());
            }
            Err(e) => {
                // A hello that fails before it is taken ends nothing of the binding there
                // (that binding's end is its own connection's): its own connection only.
                tracing::warn!(agent = %id, generation, error = %e, "a hello could not be taken; its connection is ended");
                out.failures.push(format!("{id}: the hello: {e}"));
                ag.runtime.hang_up(conn);
                return Ok(());
            }
        };
        // The `hello` is taken: a binding it replaces ended normally, here and once (its
        // connection's later end finds it no more), whatever comes of this one.
        let e = self.entry(id);
        e.held.clear();
        if let Some(old) = e.bound.take() {
            self.conns.remove(&old.conn);
            ag.runtime.hang_up(old.conn);
            self.ended_normally(ag, id);
        }
        let carries = seam::carries(&hello.carries);
        let side = keeper(&a);
        let bound = ag
            .b
            .write(&side, |unit| {
                let (_, done) = ag.delivery.take(unit, id, generation, &seam::binding(), &carries)?;
                Ok::<_, Step>(done)
            })
            .and_then(|done| {
                let (owed, after) = ag.b.read(|view| Ok::<_, Step>((ag.delivery.owed(view, &side, id, generation)?, lowest(ag, view, &a, generation, &hello.file)?)))?;
                Ok((done, owed, after))
            });
        let (done, owed, after) = match bound {
            Ok(x) => x,
            Err(e) => {
                ag.runtime.hang_up(conn);
                return Err(e);
            }
        };
        self.entry(id).bound = Some(Binding { conn, generation, file: hello.file.clone(), carries });
        self.conns.insert(conn, id.clone());
        ag.runtime.publish(conn, FromDaemon::Owed { requests: owed.iter().map(seam::request).collect() });
        // sidecar.md 3.5: the cursor is always given, from the lowest of its streams'
        // positions; a report three bindings ended on is passed over when it comes
        // ([`Consumer::apply`]), so a close is taken and its outcome applied all the same.
        ag.runtime.publish(conn, FromDaemon::Events { after });
        self.effects(ag, done, more);
        Ok(())
    }

    /// One frame of `id`'s bound connection, in order behind any held.
    fn frame<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, frame: Decoded<ToDaemon>, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let e = self.entry(id);
        let waiting = !e.held.is_empty();
        if e.held.len() >= SHARE {
            return Err(Step::Failed(Error::Invalid(format!("{SHARE} frames held behind one that waits for a stream").into())));
        }
        e.held.push_back(frame);
        if waiting {
            return Ok(());
        }
        self.release(ag, id, more)
    }

    /// Applies the held frames of `id`'s bound connection, in order, until one waits.
    fn release<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        while let Some(frame) = self.entry(id).held.front().cloned() {
            let Some(b) = self.agents.get(id).and_then(|e| e.bound.clone()) else { return Ok(()) };
            self.applying = seam::seq(&frame).map(|s| (id.clone(), b.generation, b.file.clone(), s));
            let after = self.apply(ag, id, b.generation, &b.file, &b.carries, &frame, true);
            self.applying = None;
            let after = after?;
            self.entry(id).held.pop_front();
            if let Some(ask) = after.ask {
                ag.runtime.publish(b.conn, FromDaemon::Ask { request: seam::request(&ask) });
            }
            self.effects(ag, after.done, more);
        }
        Ok(())
    }

    /// One frame of `id`'s `generation` in `file`, a live one or one read from its file
    /// (`live` false): what it says of the agent (12.3), its delivery entry and its position,
    /// in one unit of the side that keeps the agent's deliveries when that is the agent's own
    /// machine; for a manager, whose deliveries are P's, the agent's part with M's position in
    /// a unit of its machine, then the entry with P's position in one of P. Each stream keeps
    /// its own position in a file, and a frame is applied to a stream only above it
    /// (sidecar.md 3.5): a stream whose position names another file is at this one's start,
    /// so the two units are each idempotent whichever failed. A live frame of a generation the
    /// row has left is refused and the binding ends, before any other exit and in every unit
    /// that writes; one after the close is accounted for is evidence of nothing and only moves
    /// the position. A frame read from the file moves a position only while its generation is
    /// the row's. An outcome given again from the record is applied, neither checked against a
    /// position nor moving one. The report three bindings in a row ended on is passed over:
    /// not applied, the positions moved past it.
    #[allow(clippy::too_many_arguments)]
    fn apply<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, file: &str, carries: &delivery::Carries, frame: &Decoded<ToDaemon>, live: bool) -> Result<After, Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let seq = seam::position(frame);
        let Some(a) = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))? else { return Ok(After::default()) };
        let side = keeper(&a);
        let own = side == ag.mine();
        let left = || Step::Failed(Error::Invalid(format!("a frame of generation {generation} of agent {id}, which is not its present one").into()));
        // permissions.md 7.1 and runtime.md 12.3: whether the row is still of this
        // generation, read where it is used. A live frame of another fails; one read from the
        // file writes nothing of it.
        let present = |view: &B::View<'_>| -> Result<bool, Step> {
            let a = ag.row(view, id)?;
            if a.generation == generation {
                Ok(true)
            } else if live {
                Err(left())
            } else {
                Ok(false)
            }
        };
        let applied = |view: &B::View<'_>, stream: &Side| -> Result<bool, Fault> {
            Ok(match seq {
                Some(s) => s <= at(ag, view, id, stream, generation, file)?,
                None => false,
            })
        };
        let moved = |unit: &mut B::Unit<'_>, stream: &Side| -> Result<(), Step> {
            if !present(B::view(unit))? {
                return Ok(());
            }
            match seq {
                Some(s) if at(ag, B::view(unit), id, stream, generation, file)? < s => {
                    Ok(ag.b.put_position(O, unit, id, stream, &Position { generation, file: file.to_string(), seq: s })?)
                }
                _ => Ok(()),
            }
        };
        if live && a.generation != generation {
            return Err(left());
        }
        if let Some(s) = seam::seq(frame)
            && ag.b.read(|view| Ok::<_, Error>(ag.b.stuck(O, view, id)?))?.is_some_and(|st| st.holds(file, generation, s))
        {
            tracing::warn!(agent = %id, generation, seq = s, "a report of the agent's sidecar is passed over: three bindings ended on it");
            if !own {
                ag.b.write(&ag.mine(), |unit| moved(unit, &ag.mine()))?;
            }
            ag.b.write(&side, |unit| moved(unit, &side))?;
            return Ok(After::default());
        }
        if ag.b.read(|view| Ok::<_, Error>(applied(view, &ag.mine())? && applied(view, &side)?))? {
            return Ok(After::default());
        }
        let known = match frame {
            Decoded::Known(f) => Some(f),
            Decoded::Unknown { method, .. } => {
                tracing::info!(agent = %id, method, "a frame the daemon cannot read moves the position only");
                None
            }
        };
        let entry = known.map_or(seam::Entry::Nothing, seam::entry);
        // Whether the frame is evidence, in the writing unit: of the present generation, and,
        // live, before that generation's close is accounted for.
        let eligible = |view: &B::View<'_>| -> Result<bool, Step> { Ok(present(view)? && !(live && ag.row(view, id)?.accounted())) };
        if !own {
            ag.b.write(&ag.mine(), |unit| {
                if applied(B::view(unit), &ag.mine())? {
                    return Ok(());
                }
                if eligible(B::view(unit))?
                    && let Some(f) = known
                {
                    ag.rule_in(unit, id, generation, f)?;
                }
                moved(unit, &ag.mine())
            })?;
        }
        ag.b.write(&side, |unit| {
            if applied(B::view(unit), &side)? {
                return Ok(After::default());
            }
            let mut after = After::default();
            if eligible(B::view(unit))? {
                if own && let Some(f) = known {
                    ag.rule_in(unit, id, generation, f)?;
                }
                let (ask, done) = seam::apply(ag.delivery, unit, id, generation, carries, &entry)?;
                after = After { ask, done };
            }
            moved(unit, &side)?;
            Ok::<_, Step>(after)
        })
    }

    /// What a delivery entry's `Done` asks after its unit committed: `more` to the sidecars it
    /// names, and the sweep of each dead generation a close was handed to (row 18).
    fn effects<B>(&mut self, ag: &Agents<'_, B>, done: delivery::Done, more: &mut More)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        more.extend(done.more);
        for s in done.sweep {
            self.sweep(ag, s);
        }
    }

    /// Asks for the sweep of a close handed to a dead generation, under the close's action id
    /// (delivery.md 9): one that runs starts nothing again, one that is done is answered from
    /// its record (the runtime's, sidecar.md 6.0 B4).
    fn sweep<B>(&mut self, ag: &Agents<'_, B>, s: delivery::Sweep)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        self.ask(ag, ActionId(s.action), SweepTarget::Marker { agent: s.agent, generation: s.generation });
    }

    /// The one place the consumer asks for a sweep: one asked whose `Swept` has not come is not
    /// asked again; one whose last `Swept` failed is held back until the pause has passed
    /// since, and a pass comes again for it.
    fn ask<B>(&mut self, ag: &Agents<'_, B>, action: ActionId, target: SweepTarget)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if self.asked.contains(&action.0) {
            return;
        }
        if self.failed_sweeps.get(&action.0).is_some_and(|at| at.elapsed() < PASS_AGAIN) {
            self.held_back = true;
            return;
        }
        self.asked.insert(action.0.clone());
        ag.runtime.sweep(&action, &target);
    }

    /// Asks for the sweep before the spawn of `id`'s generation `g` (section 9; sidecar.md
    /// 6.4): every generation it may spawn, or that the runtime says was not started, has it,
    /// and its spawn comes at the `Swept` whose action names it.
    fn before<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        self.ask(ag, ActionId::launch(id, g), SweepTarget::Before { agent: id.clone(), generation: g });
    }

    /// "Rows changed" (runtime.md 12.1 item 4): the frames held are tried again; what this
    /// machine keeps arrives (delivery.md 4.1) and what was taken back ends (4.2); what the
    /// keeper's rows say is owed with no sidecar to take it ([`Consumer::dues`]); `agents`'
    /// reactions (a claim among them checks in its own unit that nothing is owed to the
    /// generation it leaves); then each agent's step.
    fn pass<B>(&mut self, ag: &Agents<'_, B>, changed: bool, out: &mut Handled, more: &mut More)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let waiting: Vec<AgentId> = self.agents.iter().filter(|(_, e)| !e.held.is_empty()).map(|(a, _)| a.clone()).collect();
        for id in waiting {
            let r = self.release(ag, &id, more);
            self.failed(ag, &id, r, out);
        }
        let failed_before = out.failures.len();
        self.walk(ag, changed, out, more);
        let ids = match ag.pass_agents() {
            Ok(ids) => ids,
            Err(e) => {
                tracing::warn!(error = %e, "the pass could not read its rows; it runs again after a pause");
                out.failures.push(format!("the pass's rows: {e}"));
                out.pass_again = true;
                return;
            }
        };
        let mut reactions: Vec<(&str, Result<(), Error>)> = vec![
            ("close a stopped team's agents", targets(ag.close_for_stopped(&ids), out, more)),
            ("recover", targets(ag.recover(), out, more)),
            ("start the managers", targets(ag.start_managers(), out, more)),
            ("stop the managers", targets(ag.stop_managers(false), out, more)),
        ];
        match ag.remind(crate::ids::now()) {
            Ok(r) => out.remind_at = r.next,
            Err(e) => reactions.push(("remind", Err(e))),
        }
        for (what, r) in reactions {
            if let Err(e) = r {
                tracing::warn!(pass = what, error = %e, "left for the next pass");
                out.failures.push(format!("{what}: {e}"));
            }
        }
        out.pass_again |= out.failures.len() > failed_before;
        // The rows again: a reaction may have claimed or closed.
        let ids = ag.pass_agents().unwrap_or(ids);
        for id in &ids {
            let r = self.step(ag, id, out);
            self.failed(ag, id, r, out);
        }
        let gone: Vec<AgentId> = self.agents.iter().filter(|(id, e)| e.idle() && !ids.contains(id)).map(|(id, _)| id.clone()).collect();
        for id in gone {
            self.forget(&id);
        }
        self.unsure.retain(|(a, _)| ids.contains(a));
    }

    /// The walk over what this machine keeps (runtime.md 12.1 item 4): each read of every side
    /// it keeps goes on from where it stands, a bounded number of pages a pass, until it reaches
    /// its end; each read says where the next page starts ([`delivery::Paged`]), and nothing
    /// infers an end from a count. A read that fails or waits for a stream ends for this walk
    /// (the failure asks for a pass after a pause; the stream's arrival is a change). A change that came while the walk was under way may be
    /// behind a read's cursor: once every read reached its end, one more whole walk follows.
    /// On rows that did not change, a walk that ended is not continued.
    fn walk<B>(&mut self, ag: &Agents<'_, B>, changed: bool, out: &mut Handled, more: &mut More)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        match &mut self.walk {
            Some(w) => w.changed |= changed,
            // A continuation of a walk that ended: nothing changed since.
            None if !changed => return,
            None => match Walk::new(ag) {
                Ok(w) => self.walk = Some(w),
                Err(e) => {
                    out.failures.push(format!("the walk's sides: {e}"));
                    return;
                }
            },
        }
        let Some(mut w) = self.walk.take() else { return };
        let mut left = Vec::new();
        for (side, reader, at) in std::mem::take(&mut w.left) {
            let at = match &reader {
                Reader::Arrival(source) => self.arrival(ag, &side, *source, at, out, more),
                Reader::TakeBacks => self.take_backs(ag, &side, at, out, more),
                Reader::Owing => self.owing(ag, &side, at, out, more),
                Reader::Roles => self.roles(ag, &side, at, out, more),
                Reader::DeadFiles => self.dead_files(ag, at, out, more),
            };
            if let Some(at) = at {
                left.push((side, reader, at));
            }
        }
        w.left = left;
        if !w.left.is_empty() {
            self.walk = Some(w);
            out.walk_on = true;
        } else if w.changed {
            // One more whole walk, from the start of every read.
            match Walk::new(ag) {
                Ok(w) => self.walk = Some(w),
                Err(e) => out.failures.push(format!("the walk's sides: {e}")),
            }
            out.walk_on = true;
        }
    }

    /// Arrival on `side` from `source` (delivery.md 4.1): one page from the durable bound,
    /// which moves over what arrives in a row and stops at a message that cannot arrive yet;
    /// while it waits at one, one page more from where this walk's fair progress stands, so a
    /// later message is tried however many before it wait. At its end when the bound's read
    /// reached the end with nothing waiting, or the fair read did.
    fn arrival<B>(&mut self, ag: &Agents<'_, B>, side: &Side, source: workriver_chat::Source, at: At, out: &mut Handled, more: &mut More) -> Option<At>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let bound = match ag.b.read(|view| ag.delivery.arrived_to(view, side, source)) {
            Ok(b) => b,
            Err(f) => {
                out.failures.push(format!("arrival: {f}"));
                return None;
            }
        };
        let (held, last, next) = self.arrive_from(ag, side, source, bound, true, out, more)?;
        if !held {
            return next.map(|_| At::Start);
        }
        let from = match (at, last) {
            (At::Mark(w), Some(l)) => Some(w.max(l)),
            (At::Mark(w), None) => Some(w),
            (_, l) => l,
        };
        self.arrive_from(ag, side, source, from, false, out, more)?.2.map(At::Mark)
    }

    /// One read of arrival on `side` in `source` after `from` (a page), each message in its
    /// own unit; the bound moves with each when `bound` and nothing before it in this read
    /// waits. Returns whether one waits, the mark of the last read, and where the next page
    /// starts (none: the read reached the end); none when the read failed.
    #[allow(clippy::too_many_arguments)]
    fn arrive_from<B>(&mut self, ag: &Agents<'_, B>, side: &Side, source: workriver_chat::Source, from: Option<i64>, bound: bool, out: &mut Handled, more: &mut More) -> Option<(bool, Option<i64>, Option<i64>)>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let page = match ag.b.read(|view| ag.delivery.to_arrive(view, side, source, from, self.page)) {
            Ok(l) => l,
            Err(delivery::Error::NotYet(what)) => {
                tracing::info!(what, "arrival waits for a stream");
                return None;
            }
            Err(delivery::Error::Fault(f)) => {
                out.failures.push(format!("arrival: {f}"));
                return None;
            }
        };
        let mut held = false;
        for t in &page.items {
            match ag.b.write(side, |unit| ag.delivery.arrive_message(unit, t, bound && !held)) {
                Ok(done) => self.effects(ag, done, more),
                Err(delivery::Error::NotYet(what)) => {
                    tracing::info!(message = %t.addressed.message, what, "a message's arrival waits for a stream");
                    held = true;
                }
                Err(delivery::Error::Fault(f)) => {
                    out.failures.push(format!("the arrival of {}: {f}", t.addressed.message));
                    held = true;
                }
            }
        }
        Some((held, page.items.last().map(|t| t.addressed.mark.0), page.next))
    }

    /// The take-backs on `side` (delivery.md 4.2): one page of what still waits with its
    /// take-back asked, after where this walk stands, each in its own unit.
    fn take_backs<B>(&mut self, ag: &Agents<'_, B>, side: &Side, at: At, out: &mut Handled, more: &mut More) -> Option<At>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let after = match at {
            At::Mark(m) => Some(m),
            _ => None,
        };
        let page = match ag.b.read(|view| ag.delivery.withdrawn(view, side, after, self.page)) {
            Ok(p) => p,
            Err(f) => {
                out.failures.push(format!("the take-backs: {f}"));
                return None;
            }
        };
        for thing in &page.items {
            match ag.b.write(side, |unit| ag.delivery.take_back(unit, thing)) {
                Ok((_, done)) => self.effects(ag, done, more),
                Err(delivery::Error::NotYet(what)) => tracing::info!(%thing, what, "a take-back waits for a stream"),
                Err(delivery::Error::Fault(f)) => out.failures.push(format!("the take-back of {thing}: {f}")),
            }
        }
        page.next.map(At::Mark)
    }

    /// What the keeper's rows on `side` say is owed and no bound sidecar will take (runtime.md
    /// 12.1 item 4, delivery.md B3 and B5), for each agent and generation with a delivery not
    /// ended, each in its own units ([`Consumer::owed`] reads whether its object is gone): at
    /// most [`DUE_PAGES`] pages a pass, from where this walk stands.
    fn owing<B>(&mut self, ag: &Agents<'_, B>, side: &Side, mut at: At, out: &mut Handled, more: &mut More) -> Option<At>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        for _ in 0..DUE_PAGES {
            let after = match &at {
                At::Owing(a, g) => Some((a, *g)),
                _ => None,
            };
            let page = match ag.b.read(|view| ag.delivery.owing(view, side, after, self.page)) {
                Ok(p) => p,
                Err(e) => {
                    out.failures.push(format!("what the rows owe: {e}"));
                    return None;
                }
            };
            for (id, g) in &page.items {
                let r = self.owed(ag, side, id, *g, more);
                self.failed(ag, id, r, out);
            }
            let (a, g) = page.next?;
            at = At::Owing(a, g);
        }
        Some(at)
    }

    /// Each role's `unclaimed` messages on `side` ([`Consumer::claim`]), channel by channel: at
    /// most [`DUE_PAGES`] pages of channels a pass, from where this walk stands.
    fn roles<B>(&mut self, ag: &Agents<'_, B>, side: &Side, mut at: At, out: &mut Handled, more: &mut More) -> Option<At>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        for _ in 0..DUE_PAGES {
            let after = match &at {
                At::Role(r) => Some(r.as_ref()),
                _ => None,
            };
            let page = match ag.b.read(|view| ag.delivery.roles_unclaimed(view, side, after, self.page)) {
                Ok(p) => p,
                Err(e) => {
                    out.failures.push(format!("the roles' unclaimed messages: {e}"));
                    return None;
                }
            };
            for (role, project, intent) in &page.items {
                self.claim(ag, side, role, project, intent.as_ref(), out, more);
            }
            at = At::Role(Box::new(page.next?));
        }
        Some(at)
    }

    /// The generations known dead whose file is not read to its end (`agent_unread`): each read
    /// on from its position ([`Consumer::dead`]), whether or not its sidecar is still bound (the
    /// positions keep what is applied once). What waits for a stream stays owed, and holds
    /// every claim of that agent ([`super::may_claim`]): the next walk reads it again. At most
    /// [`DUE_PAGES`] pages a pass, from where this walk stands.
    fn dead_files<B>(&mut self, ag: &Agents<'_, B>, mut at: At, out: &mut Handled, more: &mut More) -> Option<At>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        for _ in 0..DUE_PAGES {
            let after = match &at {
                At::Agent(a) => Some(a),
                _ => None,
            };
            let page = match ag.unread_files(after, self.page) {
                Ok(p) => p,
                Err(e) => {
                    out.failures.push(format!("the dead generations' files not read to their end: {e}"));
                    return None;
                }
            };
            for (id, g) in &page.items {
                let r = self.dead(ag, id, *g, more);
                self.failed(ag, id, r, out);
            }
            at = At::Agent(page.next?);
        }
        Some(at)
    }

    /// A role's `unclaimed` messages in one channel, each claimed by a holder that is there now
    /// or ended by row 9 in its own unit with its own notice ([`Deliveries::claim_one`]): one
    /// that cannot be yet holds only itself.
    #[allow(clippy::too_many_arguments)]
    fn claim<B>(&mut self, ag: &Agents<'_, B>, side: &Side, role: &workriver_chat::Recipient, project: &ProjectId, intent: Option<&IntentId>, out: &mut Handled, more: &mut More)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let mut after = None;
        loop {
            let things = match ag.b.read(|view| ag.delivery.unclaimed(view, side, role, project, intent, after, self.page)) {
                Ok(t) => t,
                Err(f) => {
                    out.failures.push(format!("the unclaimed messages of {role:?} in {project}: {f}"));
                    return;
                }
            };
            for d in &things.items {
                match ag.b.write(side, |unit| ag.delivery.claim_one(unit, &d.thing)) {
                    Ok(done) => self.effects(ag, done, more),
                    Err(delivery::Error::NotYet(what)) => tracing::info!(thing = %d.thing, what, "a role's message waits for a stream"),
                    Err(delivery::Error::Fault(f)) => out.failures.push(format!("the claim of {}: {f}", d.thing)),
                }
            }
            match things.next {
                Some(n) => after = Some(n),
                None => return,
            }
        }
    }

    /// What the rows on `side` owe `id`'s generation `g` (its present one when none: a message
    /// waits for the agent) whose object the agent's row shows gone (runtime.md 12.1 item 4,
    /// 12.6): when that generation's close is accounted for, the agent is closed, one event:
    /// its closes that have not ended take effect and what waits for it ends by row 9
    /// ([`Deliveries::closed`]), whether or not its sidecar is still bound. Then, with no
    /// sidecar of `g` bound and `g` known dead (the row has left it, or is `stopped` or
    /// `closed`): what is in progress handed to it is settled by its file (delivery.md 5.2),
    /// what waits of its answers and stops went with its harness, a close handed to it is its
    /// sweep in progress (started again only by a consumer that has not started it), and the
    /// daemon makes its attempt at a close that waits (row 18).
    fn owed<B>(&mut self, ag: &Agents<'_, B>, side: &Side, id: &AgentId, g: Option<u32>, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if &a.machine != ag.me() {
            return Ok(());
        }
        let g = g.unwrap_or(a.generation);
        if g == a.generation && a.accounted() {
            let done = ag.b.write(side, |unit| Ok::<_, Step>(ag.delivery.closed(unit, id, g)?))?;
            self.effects(ag, done, more);
        }
        if self.bound(id).is_some_and(|(_, b)| b == g) {
            return Ok(());
        }
        let dead = g < a.generation || matches!(a.state, AgentState::Stopped | AgentState::Closed);
        if !dead {
            return Ok(());
        }
        if ag.b.read(|view| ag.delivery.in_progress(view, side, id, g))? {
            self.dead(ag, id, g, more)?;
        } else if ag.b.read(|view| ag.delivery.waits_of(view, side, id, g))? {
            let done = ag.b.write(side, |unit| Ok::<_, Step>(ag.delivery.harness_gone(unit, id, g)?))?;
            self.effects(ag, done, more);
        }
        for s in ag.b.read(|view| ag.delivery.sweeps(view, side, id, g))? {
            self.sweep(ag, s);
        }
        let done = ag.b.write(side, |unit| Ok::<_, Step>(ag.delivery.daemon_take(unit, id, g)?))?;
        self.effects(ag, done, more);
        Ok(())
    }

    /// What the pass owes one agent: the spawn of a claim. A claim whose close arrived before
    /// it was spawned never ran: it is known dead at once (12.2), and what it owes is the
    /// rows' ([`Consumer::dues`]).
    fn step<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if &a.machine != ag.me() || self.bound(id).is_some_and(|(_, g)| g == a.generation) {
            return Ok(());
        }
        let g = a.generation;
        if a.state == AgentState::Starting && !a.accounted() && self.may_spawn(id, g) {
            if ag.closes_now(&a)?.closed() {
                ag.never_ran(id, g)?;
                ag.runtime.kill(id, g);
                return Ok(());
            }
            self.before(ag, id, g);
        }
        // Read after the ask, which makes the launch's record and its time (2.7).
        if a.state == AgentState::Starting {
            self.meet(ag, &a, out);
        }
        Ok(())
    }

    /// Whether the consumer may spawn that generation.
    fn may_spawn(&mut self, id: &AgentId, g: u32) -> bool {
        let unsure = self.unsure.contains(&(id.clone(), g));
        let e = self.entry(id);
        !unsure && e.spawned != Some(g) && e.child.is_none_or(|(_, c)| c != g) && e.failed_launch.as_ref().is_none_or(|f| f.generation != g)
    }

    /// With no sidecar bound (12.2): what the machine shows of the agent's generation, and
    /// what follows. A generation known dead has what it left settled first (delivery.md 5.2),
    /// before anything claims a new one.
    fn observe<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if self.bound(id).is_some() {
            return Ok(());
        }
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if &a.machine != ag.me() {
            return Ok(());
        }
        let g = a.generation;
        if a.state == AgentState::Starting && self.entry(id).child.is_some_and(|(_, c)| c == g) {
            // Its child runs: its `hello`, or its exit, comes as an event.
            return Ok(());
        }
        if a.state == AgentState::Starting && !a.accounted() && self.may_spawn(id, g) {
            // Claimed during this consumer's life: the pass spawns it.
            return self.step(ag, id, out);
        }
        // A row `stopped` or `closed` is known dead (12.4); else the machine says.
        let shows = if matches!(a.state, AgentState::Stopped | AgentState::Closed) { Observed::Dead } else { ag.runtime.observe(id, g) };
        match shows {
            Observed::NotStarted => {
                // Nothing of it runs and it is not dead (sidecar.md 2.6): the row is left as it
                // is, nothing is claimed over it, and its sweep before the spawn is asked for.
                if a.state == AgentState::Starting && !a.accounted() {
                    self.before(ag, id, g);
                    self.meet(ag, &a, out);
                }
                Ok(())
            }
            Observed::NotKnown => {
                // The runtime arranged the next look (sidecar.md 2.6): no timer here.
                if a.state.running() {
                    ag.lost(id, g)?;
                }
                Ok(())
            }
            Observed::Dead => {
                // S2's "known dead" is written, from any state but a launch of its own the
                // consumer settles below (runtime.md 12.2).
                ag.dead(id, g)?;
                if let Err(e) = self.dead(ag, id, g, more) {
                    if matches!(e, Step::NotYet(_)) {
                        // The file waits for a stream: observed again until it is read to its
                        // end, so a launch it holds is then claimed again (12.4).
                        out.deadlines.push(id.clone());
                    }
                    return Err(e);
                }
                if a.state != AgentState::Starting || ag.closes_now(&a)?.closed() {
                    return Ok(());
                }
                if self.entry(id).failed_launch.as_ref().is_some_and(|f| f.generation == g) {
                    // The child it spawned exited before its harness came up, or its spawn
                    // failed, and the generation is now known dead: the launch fails (X11).
                    return self.fail_launch(ag, id);
                }
                if self.unsure.contains(&(id.clone(), g)) {
                    // Found `starting` when it began, and known dead: a new generation, then
                    // its spawn, as for any claim (12.4).
                    if ag.reclaim(id, g)? {
                        return self.step(ag, id, out);
                    }
                    return Ok(());
                }
                // A spawn of its own known dead with no exit kept: the exit is on its way.
                out.deadlines.push(id.clone());
                Ok(())
            }
        }
    }

    /// Delivery.md 5.2 for `id`'s `g`, known dead: (1) the notices its file holds above the
    /// position in that file, applied as if its sidecar had sent them, while `g` is the row's
    /// generation (an earlier one's file was read to its end before the next was claimed);
    /// (2) the delivery module's `dead`, which reads the file for what is still in progress
    /// and ends the harness (3). Only when both are done is the generation's file read to its
    /// end (`agent_unread` goes): a notice that waits for a stream leaves it owed, and the
    /// pass reads on from the position when the store changes ([`Consumer::dead_files`]). The
    /// daemon's attempt at a close that waits is the pass's ([`Consumer::owed`]).
    fn dead<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let none = delivery::Carries::default();
        // The file the positions name, until a read says which file is there.
        let mut file = None::<String>;
        loop {
            let Some(a) = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))? else { return Ok(()) };
            if a.generation != g {
                break;
            }
            let named = match &file {
                Some(f) => f.clone(),
                None => ag.b.read(|view| Ok::<_, Error>(ag.b.position(O, view, id, &ag.mine())?))?.filter(|p| p.generation == g).map_or_else(String::new, |p| p.file),
            };
            let from = ag.b.read(|view| Ok::<_, Error>(lowest(ag, view, &a, g, &named)?))?;
            let page = match ag.runtime.notices(id, g, from, NOTICES) {
                Ok(p) => p,
                Err(why) => {
                    tracing::info!(agent = %id, generation = g, why, "a dead generation's notices cannot be read");
                    break;
                }
            };
            if page.file != named {
                if file.is_some() {
                    // The file changed between two reads of a dead generation: read again
                    // when the store changes.
                    return Err(Step::NotYet("the dead generation's file changed while it was read".into()));
                }
                // Another file than the positions name: read it from its own start.
                file = Some(page.file);
                continue;
            }
            file = Some(named.clone());
            for n in &page.notices {
                let after = self.apply(ag, id, g, &named, &none, &Decoded::Known(n.clone()), false)?;
                self.effects(ag, after.done, more);
            }
            let Some(last) = page.last.filter(|l| *l > from) else { break };
            // Rows of that generation that are no notices move each stream's position too,
            // while it is the row's generation.
            for stream in streams(ag, &a) {
                ag.b.write(&stream, |unit| {
                    if ag.row(B::view(unit), id)?.generation == g && last > at(ag, B::view(unit), id, &stream, g, &named)? {
                        ag.b.put_position(O, unit, id, &stream, &Position { generation: g, file: named.clone(), seq: last })?;
                    }
                    Ok::<_, Error>(())
                })?;
            }
        }
        let side = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?.map(|a| keeper(&a))))?;
        let Some(side) = side else { return Ok(()) };
        let evidence = |d: &Delivery| seam::file(ag.runtime.evidence(id, g, &d.action()));
        let done = ag.b.write(&side, |unit| Ok::<_, Step>(ag.delivery.dead(unit, id, g, &evidence)?))?;
        self.effects(ag, done, more);
        ag.b.write(&ag.mine(), |unit| Ok::<_, Error>(ag.b.read_to_end(O, unit, id, g)?))?;
        Ok(())
    }

    /// A dead generation's marker was swept for its close (row 18a): only while the close the
    /// sweep's action id names is still handed to that generation (B3: evidence names its
    /// delivery), read again in each writing unit, the close takes effect and the agent's row
    /// is closed with what the sweep found; one unit when the agent's deliveries are its
    /// machine's. For a manager the row first (M), then the close (P): a close the row shows
    /// carried out is the pass's to end if the second fails ([`Consumer::owed`]). An end that
    /// matches no such close changes nothing.
    fn swept<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, s: &Swept, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let side = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?.map(|a| keeper(&a))))?;
        let Some(side) = side else { return Ok(()) };
        let outcome = s.as_close();
        let action = &s.action.0;
        let account = |unit: &mut B::Unit<'_>| -> Result<(), Error> {
            let a = ag.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != g || !ag.delivery.sweeping(B::view(unit), &side, id, g, action)? {
                return Ok(());
            }
            ag.closed_in(unit, a, g, &outcome).map(drop)
        };
        let done = if side == ag.mine() {
            ag.b.write(&side, |unit| {
                account(unit)?;
                Ok::<_, Step>(ag.delivery.swept(unit, id, g, action)?)
            })?
        } else {
            ag.b.write(&ag.mine(), |unit| account(unit))?;
            ag.b.write(&side, |unit| Ok::<_, Step>(ag.delivery.swept(unit, id, g, action)?))?
        };
        self.effects(ag, done, more);
        Ok(())
    }

    /// The sweep before the spawn of `id`'s `g` came back (section 9): its spawn, in the unit
    /// that checks the row, a close and the team. One that was superseded kept nothing and
    /// starts nothing; for a row that has left `g`, a launch that failed or a close, the
    /// runtime is told (`kill`), and lets go the lock it keeps.
    fn launch_swept<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, s: &Swept) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if s.superseded {
            return Ok(());
        }
        let a = self.read(ag, id)?;
        let failed = self.agents.get(id).and_then(|e| e.failed_launch.as_ref()).is_some_and(|f| f.generation == g);
        let Some(a) = a.filter(|a| a.state == AgentState::Starting && a.generation == g && !a.accounted() && &a.machine == ag.me() && !failed) else {
            ag.runtime.kill(id, g);
            return Ok(());
        };
        // The runtime said nothing of it was started: it is this consumer's to spawn.
        self.unsure.remove(&(id.clone(), g));
        if !self.may_spawn(id, g) {
            return Ok(());
        }
        if ag.closes_now(&a)?.closed() {
            ag.never_ran(id, g)?;
            ag.runtime.kill(id, g);
            return Ok(());
        }
        self.spawn(ag, &a, &s.as_close())
    }

    /// X25: the spawn of a claimed launch, from the unit that issues the generation's tokens,
    /// the last before it (12.1 item 5); then the child, outside the unit. What the sweep
    /// before it found is the row's last outcome (sidecar.md 6.3, section 9).
    fn spawn<B>(&mut self, ag: &Agents<'_, B>, a: &Agent, before: &CloseOutcome) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let (id, g) = (&a.id, a.generation);
        let launch = ag.b.write(&ag.mine(), |unit| {
            let view = B::view(unit);
            let now = ag.row(view, id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != g || closes(ag.b, view, &now)?.closed() || ag.team_stopped(view, &now)? {
                return Ok(None);
            }
            let approvals = projects::approvals_for(ag.b, view, &now.project, ag.me())?;
            let harness_path = ag.b.harnesses(O, view, ag.me())?.into_iter().find(|h| h.harness == now.harness).and_then(|h| h.path);
            if !before.is_empty() {
                let mut found = now.clone();
                found.close_outcome = Some(before.json());
                ag.b.update_agent(O, unit, &found)?;
            }
            access::end(ag.b, unit, id, End::Reissued(g))?;
            let agent_token = access::issue(ag.b, unit, &access::Bound::Agent { agent: id.clone(), generation: g })?;
            let sidecar_token = access::issue(ag.b, unit, &access::Bound::Sidecar { agent: id.clone(), generation: g })?;
            Ok::<_, Error>(Some(Launch {
                agent: id.clone(),
                generation: g,
                role: now.role,
                project: now.project.clone(),
                intent: now.intent.clone(),
                name: now.name.clone(),
                harness: now.harness.clone(),
                harness_path,
                model: now.model.clone(),
                dir: now.dir.clone(),
                approvals,
                resume: now.session.clone(),
                agent_token: agent_token.expose().to_string(),
                sidecar_token: sidecar_token.expose().to_string(),
            }))
        })?;
        let Some(launch) = launch else {
            ag.runtime.kill(id, g);
            return Ok(());
        };
        self.entry(id).spawned = Some(g);
        match ag.runtime.spawn(&launch) {
            Ok(child) => {
                self.entry(id).child = Some((child, g));
                Ok(())
            }
            Err(f) => {
                self.entry(id).failed_launch = Some(FailedLaunch { generation: g, why: f.to_string(), missing: f == Fail::HarnessMissing });
                self.fail_launch(ag, id)
            }
        }
    }

    /// The first time in its life the consumer meets `a` `starting` at its generation with a
    /// time kept for its launch (read after the launch's ask, which makes it): it asks for that
    /// generation's launch timer (sidecar.md 2.7). A row with no time arms none; one whose time
    /// cannot be read is read again after the pause. Met only once a time was read.
    fn meet<B>(&mut self, ag: &Agents<'_, B>, a: &Agent, out: &mut Handled)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let key = (a.id.clone(), a.generation);
        if self.met.contains(&key) {
            return;
        }
        // Armed for what is left by the recorded clock (2.7): the consumer keeps no time.
        match ag.runtime.deadline(&a.id, a.generation) {
            Ok(None) => {}
            Ok(Some(left)) => {
                self.met.insert(key);
                out.launches.push((a.id.clone(), a.generation, left));
            }
            Err(why) => {
                tracing::warn!(agent = %a.id, generation = a.generation, why, "the launch's deadline cannot be read; asked again after the pause");
                out.launches_again.push((a.id.clone(), a.generation));
            }
        }
    }

    /// The launch timer of `g` ran out (sidecar.md 2.7): a row still `starting` at that
    /// generation has the sidecar child the runtime holds for it ended (`Runtime::kill`), whose
    /// exit and the observation then fail the launch. A runtime that holds none (a daemon's
    /// restart) does nothing: nothing of the daemon ends a sidecar it did not start (decision
    /// 88).
    fn launch_due<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, out: &mut Handled) -> Result<Due, Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(a) = self.read(ag, id)? else { return Ok(Due::Settled) };
        if a.state == AgentState::Starting && a.generation == g {
            // The timer is a prompt, not the deadline (2.7): the time is read again.
            let left = match ag.runtime.deadline(id, g) {
                Ok(Some(left)) => left,
                // No time kept: nothing of the daemon acts at a deadline it does not have.
                Ok(None) => return Ok(Due::Settled),
                Err(why) => {
                    tracing::warn!(agent = %id, generation = g, why, "the launch's deadline cannot be read; asked again after the pause");
                    return Ok(Due::Again);
                }
            };
            if !left.is_zero() {
                out.launches.push((id.clone(), g, left));
                return Ok(Due::Settled);
            }
            if self.bound(id).is_none() && ag.runtime.observe(id, g) == Observed::NotStarted {
                // No spawn made yet: the launch fails as a failed spawn does, and the runtime,
                // told, lets go the lock it keeps and answers `NotStarted` no longer.
                tracing::info!(agent = %id, generation = g, "the launch deadline passed before its spawn: the launch fails");
                ag.runtime.kill(id, g);
                self.entry(id).failed_launch = Some(FailedLaunch { generation: g, why: "the launch deadline passed before its sidecar was started".into(), missing: false });
                self.fail_launch(ag, id)?;
                return Ok(Due::Settled);
            }
            tracing::info!(agent = %id, generation = g, "the launch deadline: its sidecar child is ended");
            if let Killed::NotNow(why) = ag.runtime.kill(id, g) {
                // The child is held and could not be signalled now: the kill stays owed.
                tracing::warn!(agent = %id, generation = g, why, "the launch deadline's kill cannot be done now; asked again after the pause");
                return Ok(Due::Again);
            }
        }
        Ok(Due::Settled)
    }

    /// X11's failure the consumer keeps for `id`, written; let go once its unit commits.
    fn fail_launch<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(f) = self.entry(id).failed_launch.clone() else { return Ok(()) };
        ag.fail_launch(id, f.generation, &f.why, f.missing)?;
        self.entry(id).failed_launch = None;
        Ok(())
    }

    /// The child it spawned exited: before its harness was reported up the launch fails
    /// (X11), once the machine shows that generation dead; else what the machine shows is
    /// observed, unless a sidecar is still bound.
    fn exited<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, error: Option<String>, out: &mut Handled, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let a = self.read(ag, id)?;
        if let Some(a) = a
            && a.generation == generation
            && a.state == AgentState::Starting
            && !ag.closes_now(&a)?.closed()
        {
            let why = error.unwrap_or_else(|| "the sidecar exited before its harness came up".to_string());
            self.entry(id).failed_launch = Some(FailedLaunch { generation, why, missing: false });
        }
        self.observe(ag, id, out, more)
    }
}

/// A reaction's targets: each one's failure is reported; what each arrival asks to tell.
fn targets<K: std::fmt::Display, T: Telling>(r: Result<Each<K, T>, Error>, out: &mut Handled, more: &mut More) -> Result<(), Error> {
    for (k, r) in r? {
        match r {
            Ok(t) => t.tell(more),
            Err(e) => out.failures.push(format!("{k}: {e}")),
        }
    }
    Ok(())
}

/// What a reaction's target leaves to tell the sidecars.
trait Telling {
    fn tell(self, more: &mut More);
}

impl Telling for Option<More> {
    fn tell(self, more: &mut More) {
        more.extend(self.into_iter().flatten());
    }
}

impl Telling for bool {
    fn tell(self, _: &mut More) {}
}

impl Telling for () {
    fn tell(self, _: &mut More) {}
}

impl Telling for Option<AgentId> {
    fn tell(self, _: &mut More) {}
}

/// How long the loop waits before it runs a pass again whose rows it could not read.
pub const PASS_AGAIN: Duration = Duration::from_secs(1);

/// A process of it is believed to run, or its connection is gone and it is not known dead.
/// The protocol versions this daemon speaks (sidecar.md 3.2).
const SPEAKS: &[u32] = &[workriver_sidecar::protocol::PROTOCOL];

/// What a sidecar refused for its protocol does next: `close`, sidecar.md 3.2's recommended
/// value for OPEN 4 (its generation becomes known dead and is recovered on this version).
const REFUSED_THEN: &str = "close";

/// The streams a sidecar's frames write (sidecar.md 3.5): its agent's machine's; and P too
/// for a manager, whose deliveries are P's.
fn streams<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore>(ag: &Agents<'_, B>, a: &Agent) -> Vec<Side> {
    let k = keeper(a);
    if k == ag.mine() { vec![k] } else { vec![ag.mine(), k] }
}

/// `id`'s position on `stream` in `file` of `generation`: 0 when the row names another
/// generation or another file (that one's start; sidecar.md 3.5).
fn at<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore>(ag: &Agents<'_, B>, view: &B::View<'_>, id: &AgentId, stream: &Side, generation: u32, file: &str) -> Result<u64, Fault> {
    Ok(ag.b.position(O, view, id, stream)?.map_or(0, |p| p.in_file(generation, file)))
}

/// The lowest of `a`'s streams' positions in `file` of `generation`: where its replay starts.
fn lowest<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore>(ag: &Agents<'_, B>, view: &B::View<'_>, a: &Agent, generation: u32, file: &str) -> Result<u64, Fault> {
    let mut low = u64::MAX;
    for stream in streams(ag, a) {
        low = low.min(at(ag, view, &a.id, &stream, generation, file)?);
    }
    Ok(low)
}

fn running(a: &Agent) -> bool {
    a.state.running() || a.state == AgentState::Lost
}

impl<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> Agents<'_, B> {
    /// What a frame of `generation`'s sidecar says of the agent (runtime.md 12.3), in the
    /// caller's unit of the agent's machine, for a row of that generation whose close is not
    /// accounted for.
    /// Every arm is idempotent: a frame applied again changes nothing more.
    fn rule_in(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, f: &ToDaemon) -> Result<(), Error> {
        use AgentState as S;
        use workriver_sidecar::protocol::{Done as P, How};
        if !matches!(f, ToDaemon::State { .. } | ToDaemon::Stopped { .. } | ToDaemon::Quota { .. } | ToDaemon::Outcome { .. } | ToDaemon::TurnEnded { .. } | ToDaemon::Closed { .. }) {
            return Ok(());
        }
        {
            let mut a = self.row(B::view(unit), agent)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            // permissions.md 7.1, in the writing unit: its generation the present one, its
            // close not accounted for.
            if a.generation != generation || a.accounted() {
                return Ok(());
            }
            let owed = closes(self.b, B::view(unit), &a)?.owed();
            match f {
                // S2, the first report that the harness is up: X11 completes the launch, unless
                // a close is owed (a launch whose close arrived is never completed). Then S2 as
                // for any state.
                ToDaemon::State { state, turn, session, runs_model, runs_version, .. } => {
                    if a.state == S::Starting {
                        if owed {
                            return Ok(());
                        }
                        a.session = session.clone().or(a.session.take());
                        a.runs_model = runs_model.clone().or(a.runs_model.take());
                        a.runs_version = runs_version.clone().or(a.runs_version.take());
                        self.settle_launch(unit, a.clone(), Ok(()))?;
                        a = self.row(B::view(unit), &a.id)?;
                    }
                    if running(&a) && s2(&mut a, *state, *turn) {
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
                // S2 `stopped`: a row `starting` with no close owed fails its launch (X11); a
                // running one, or one starting whose close is owed, becomes `stopped`, told of
                // unless a close is owed (the close says what it found).
                ToDaemon::Stopped { reason, .. } => {
                    if a.state == S::Starting && !owed {
                        let why = reason.clone().unwrap_or_else(|| "the harness did not come up".to_string());
                        self.settle_launch(unit, a, Err(why))?;
                    } else if running(&a) || a.state == S::Starting {
                        self.died(unit, &mut a, true)?;
                        self.b.update_agent(O, unit, &a)?;
                        if !owed {
                            self.tell(unit, &a, &format!("Agent {} ({}) stopped: its harness exited.", a.name, a.id))?;
                        }
                    }
                }
                // S2 `quota`: a row idle, working or blocked becomes `waiting_quota` and one
                // message goes; a row already `waiting_quota` takes `quota_until` from the
                // later frame and posts nothing.
                ToDaemon::Quota { until, .. } => {
                    let entering = matches!(a.state, S::Idle | S::Working | S::Blocked);
                    if !entering && a.state != S::WaitingQuota {
                        return Ok(());
                    }
                    if entering {
                        a.state = S::WaitingQuota;
                        a.state_since = crate::ids::now();
                    }
                    if until.is_some() || entering {
                        a.quota_until = until.clone().or(a.quota_until.take());
                    }
                    self.b.update_agent(O, unit, &a)?;
                    if let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| h.harness == a.harness) {
                        self.b.put_harness(O, unit, &Harness { quota: Quota::Exhausted, quota_until: a.quota_until.clone(), quota_seen_at: Some(crate::ids::now()), ..h })?;
                    }
                    if entering {
                        let text = match &a.quota_until {
                            Some(t) => format!("Agent {} ({}) is waiting for quota until {t}.", a.name, a.id),
                            None => format!("Agent {} ({}) is waiting for quota.", a.name, a.id),
                        };
                        self.tell(unit, &a, &text)?;
                    }
                }
                // An echo: the row's `turn` and `working`, only when it names a turn above the
                // row's.
                ToDaemon::Outcome { how: How::Done(P::Prompted { turn }), .. } => {
                    if a.state.running() && *turn > a.turn {
                        a.turn = *turn;
                        a.state = S::Working;
                        a.state_since = crate::ids::now();
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
                // S6 `turn_ended`: `turn` upward only; `idle` only when that turn is not below
                // the row's and the row is working or blocked.
                ToDaemon::TurnEnded { turn, .. } => {
                    if running(&a) && *turn >= a.turn {
                        let was = (a.state, a.turn, a.ended_turn);
                        a.turn = *turn;
                        a.ended_turn = Some(*turn);
                        if matches!(a.state, S::Working | S::Blocked) {
                            a.state = S::Idle;
                            a.state_since = crate::ids::now();
                        }
                        if (a.state, a.turn, a.ended_turn) != was {
                            self.b.update_agent(O, unit, &a)?;
                        }
                    }
                }
                // S7 `closed`: recorded once per generation.
                ToDaemon::Closed { outcome, .. } => {
                    let g = a.generation;
                    self.closed_in(unit, a, g, &seam::close_outcome(outcome))?;
                }
                _ => {}
            }
            Ok(())
        }
    }

    /// X11 in the caller's unit, for a row `starting`: on success the agent is idle with what
    /// its harness reported (already in `a`); on failure `stopped`, with the error as it is,
    /// and its teamlead or manager is told. A teamlead's team follows (`work::launched`).
    fn settle_launch(&self, unit: &mut B::Unit<'_>, mut a: Agent, outcome: Result<(), String>) -> Result<(), Error> {
        let me = self.me();
        a.state_since = crate::ids::now();
        match &outcome {
            Ok(()) => {
                a.state = AgentState::Idle;
                a.start_error = None;
                self.b.update_agent(O, unit, &a)?;
            }
            Err(why) => {
                self.died(unit, &mut a, true)?;
                a.start_error = Some(why.clone());
                self.b.update_agent(O, unit, &a)?;
                self.tell(unit, &a, &format!("Agent {} ({}) could not start: {why}", a.name, a.id))?;
            }
        }
        if a.role == Role::Teamlead
            && let Some(i) = &a.intent
        {
            work::launched(self.b, unit, &Principal::workriver(), me, i, outcome.as_ref().map(|_| ()).map_err(String::as_str))?;
        }
        Ok(())
    }

    /// X11's failure, in its own unit, while the row is still `starting` for that generation
    /// with no close owed. A missing harness's row is updated with it.
    fn fail_launch(&self, id: &AgentId, generation: u32, why: &str, missing: bool) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::CompleteLaunch, &Target::agent(reference(&a)))?;
            if a.state != AgentState::Starting || a.generation != generation || closes(self.b, B::view(unit), &a)?.closed() {
                return Ok(());
            }
            if missing && let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| h.harness == a.harness) {
                self.b.put_harness(O, unit, &Harness { path: None, version: None, seen_at: crate::ids::now(), ..h })?;
            }
            self.settle_launch(unit, a, Err(why.to_string()))
        })
    }

    /// A `starting` generation observed dead with no close owed: a new generation is claimed,
    /// in a unit that finds the row still that claim (12.4). Whether it was claimed.
    fn reclaim(&self, id: &AgentId, generation: u32) -> Result<bool, Error> {
        self.b.write(&self.mine(), |unit| {
            let mut now = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != generation || closes(self.b, B::view(unit), &now)?.closed() {
                return Ok(false);
            }
            now.state = AgentState::Stopped;
            new_generation(self.b, unit, now)?;
            Ok::<_, Error>(true)
        })
    }

    /// Observed dead (12.2), recorded from any state ([`Agents::died`]): a running or lost row
    /// of that generation becomes `stopped`, and so does one `starting` whose close arrived
    /// (nothing of it will run); a launch with no close keeps `starting`, X11's to fail or
    /// 12.4's to claim again once its file is read. It is told of unless a close is owed (the
    /// close says what it found).
    fn dead(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation {
                return Ok(());
            }
            let closed = closes(self.b, B::view(unit), &a)?;
            let stop = !a.accounted() && (running(&a) || (a.state == AgentState::Starting && closed.closed()));
            self.died(unit, &mut a, stop)?;
            if !stop {
                return Ok(());
            }
            self.b.update_agent(O, unit, &a)?;
            if !closed.owed() {
                self.tell(unit, &a, &format!("Agent {} ({}) stopped: its process is gone.", a.name, a.id))?;
            }
            Ok::<_, Error>(())
        })
    }

    /// A claim whose close arrived before it was spawned: nothing of it ran, so it is known
    /// dead at once (12.2) and its row becomes `stopped`; the close says what it found.
    fn never_ran(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation || a.state != AgentState::Starting || !closes(self.b, B::view(unit), &a)?.closed() {
                return Ok(());
            }
            self.died(unit, &mut a, true)?;
            self.b.update_agent(O, unit, &a)?;
            Ok::<_, Error>(())
        })
    }

    /// The one record of a generation's death (runtime.md 12.2, 12.4), in the caller's unit,
    /// which writes the row: its file is owed a read to its end (once per generation: a death
    /// recorded again owes nothing more), and the row becomes `stopped` when `stop`. Every path
    /// that learns that a generation is dead goes through it (an observation from any state, a
    /// launch that failed, the sidecar's own `stopped`, a claim that never ran), so none
    /// records a death without the read it owes.
    fn died(&self, unit: &mut B::Unit<'_>, a: &mut Agent, stop: bool) -> Result<(), Error> {
        self.b.put_unread(O, unit, &a.id, a.generation)?;
        if stop && a.state != AgentState::Stopped {
            a.state = AgentState::Stopped;
            a.state_since = crate::ids::now();
        }
        Ok(())
    }

    /// The generations known dead whose file is not read to its end, by agent after `after`.
    pub fn unread_files(&self, after: Option<&AgentId>, limit: u32) -> Result<Paged<(AgentId, u32), AgentId>, Error> {
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let items = self.b.read(|view| Ok::<_, Error>(self.b.unread_page(O, view, after, limit + 1)?))?;
        Ok(Paged::of(items, limit, |(a, _)| a.clone()))
    }

    /// Observed "not known" (12.2): a running row of that generation becomes `lost`.
    fn lost(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation || !a.state.running() || a.accounted() {
                return Ok(());
            }
            a.state = AgentState::Lost;
            a.state_since = crate::ids::now();
            self.b.update_agent(O, unit, &a)?;
            Ok::<_, Error>(())
        })
    }

    /// S7 in the caller's unit: `closed`, the generation and its outcome, its tokens ended,
    /// once per generation. Who closed it is the close that arrived (none: workriver's, the
    /// sidecar's own `closed`).
    fn closed_in(&self, unit: &mut B::Unit<'_>, mut a: Agent, generation: u32, outcome: &CloseOutcome) -> Result<bool, Error> {
        if a.generation != generation || a.accounted() {
            return Ok(false);
        }
        a.closed_generation = Some(generation);
        if a.state != AgentState::Closed {
            a.state = AgentState::Closed;
            a.state_since = crate::ids::now();
        }
        a.close_outcome = Some(outcome.json());
        self.b.update_agent(O, unit, &a)?;
        access::end(self.b, unit, &a.id, End::Closed)?;
        let left = outcome.alive.iter().chain(&outcome.unverifiable).map(|p| p.pid.to_string()).collect::<Vec<_>>();
        let text = if left.is_empty() { format!("Agent {} ({}) was closed.", a.name, a.id) } else { format!("Agent {} ({}) was closed; still there: {}.", a.name, a.id, left.join(", ")) };
        self.tell(unit, &a, &text)?;
        Ok(true)
    }

    /// The closes of `a`'s present generation, read now.
    fn closes_now(&self, a: &Agent) -> Result<Closes, Error> {
        Ok(self.b.read(|view| closes(self.b, view, a))?)
    }

    /// The agents a pass goes over: this machine's agents whose close is not accounted for.
    fn pass_agents(&self) -> Result<Vec<AgentId>, Error> {
        self.b.read(|view| Ok::<_, Error>(self.b.open(O, view, self.me())?))
    }
}

/// S2's rule for a state of a running row (runtime.md 12.3): the frame's turn is not below
/// the row's; with the row's own turn, `working` or `blocked` only while the row does not say
/// that turn ended. Returns whether the row changed.
fn s2(a: &mut Agent, state: Live, turn: u32) -> bool {
    if turn < a.turn {
        return false;
    }
    let to = match state {
        Live::Idle => AgentState::Idle,
        Live::Working => AgentState::Working,
        Live::Blocked => AgentState::Blocked,
    };
    // Working or blocked only while the row does not say that turn has ended.
    if to != AgentState::Idle && a.ended_turn.is_some_and(|e| e >= turn) {
        return false;
    }
    let ended = if to == AgentState::Idle { Some(turn) } else { a.ended_turn };
    if (a.state, a.turn, a.ended_turn) == (to, turn, ended) {
        return false;
    }
    if a.state != to {
        a.state_since = crate::ids::now();
    }
    a.state = to;
    a.turn = turn;
    a.ended_turn = ended;
    true
}
