//! The daemon's one consumer (runtime.md 12.1 item 4): it takes the events of the daemon's
//! one queue one at a time. It is the only writer of what a sidecar says is so, the only one
//! that binds a connection, publishes and spawns.
//!
//! What a bound sidecar says goes two ways, both from one frame: what it says of the agent
//! (runtime.md 12.3's table, in a unit of the agent's machine, `Agents::rule`), and what it
//! says of a delivery, which is the delivery module's entry ([`seam::entry`]), applied in a
//! unit of the side that keeps the agent's deliveries together with the frame's event
//! position (sidecar.md 3.5): whole or not at all. The agent's part goes first and is
//! idempotent, so a frame whose delivery entry rolls back ("not yet", data.md 5.5) is applied
//! again whole. What the delivery module hands is published after its unit commits: the `ask`
//! of a `take`, `more` to the sidecars its `Done` names, the sweep of a dead generation.
//!
//! A frame whose entry cannot be applied yet is held, and the frames of its connection after
//! it are held behind it, in order: the next pass ("rows changed", which every commit of the
//! store's owners gives) tries them again. A connection with [`SHARE`] held is hung up: its
//! sidecar says `hello` again and sends from the position, which did not move.
//!
//! [`Consumer::handle`] is a plain function of one event; the daemon's thread
//! ([`super::Daemon`]) is a loop around it, and the tests are the queue. Its memory (per
//! agent: the binding, the frames held, the child held, a spawn made, an exit kept, the
//! generation whose leftovers it settled; the connections' map; the generations found
//! `starting` when it began) is no record: a consumer begun again reads the rows and observes
//! first.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, SystemTime};

use workriver_sidecar::protocol::{FromDaemon, Hello, Live};

use super::*;

/// How many notices of a dead generation's file one read takes (sidecar.md 4.2 step 1).
const NOTICES: usize = 64;

/// The connection bound for an agent, its generation, and what its sidecar carries.
#[derive(Clone, Debug)]
struct Binding {
    conn: Conn,
    generation: u32,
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
    /// The generation known dead whose leftovers (delivery.md 5.2) it settled.
    settled: Option<u32>,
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
    /// The agents whose deadline is (re)set: observe each again at [`OBSERVE_AGAIN`].
    pub deadlines: Vec<AgentId>,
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
    unread: HashSet<AgentId>,
    /// How many things one arrival of a pass takes at most.
    page: u32,
}

impl Default for Consumer {
    fn default() -> Consumer {
        Consumer { agents: HashMap::new(), conns: HashMap::new(), unsure: HashSet::new(), unread: HashSet::new(), page: MOST_PER_PAGE }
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
                    }
                    read.push(id);
                }
                Ok(None) => {}
                Err(e) => {
                    c.unread.insert(id.clone());
                    c.failed(ag, &id, Err(Step::Failed(e)), &mut out);
                }
            }
        }
        let mut more = More::new();
        for id in &read {
            let r = c.observe(ag, id, &mut out, &mut more);
            c.failed(ag, id, r, &mut out);
        }
        c.pass(ag, &mut out, &mut more);
        c.tell_more(ag, &more);
        Ok((c, out))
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
            && self.unread.remove(id)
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
        let mut out = Handled::default();
        let mut more = More::new();
        match event {
            Event::Connected { conn, agent, generation, hello } => {
                let r = self.connected(ag, conn, &agent, generation, &hello, &mut more);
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
            Event::Changed => self.pass(ag, &mut out, &mut more),
            Event::Deadline { agent } => {
                let r = if self.bound(&agent).is_some() { self.release(ag, &agent, &mut more) } else { self.observe(ag, &agent, &mut out, &mut more) };
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Swept(s) => {
                let Some((agent, generation)) = s.close.clone() else {
                    // A user's sweep: `inputs`' to settle by its action id (its slice).
                    tracing::info!(action = %s.action, "a user's sweep completed");
                    return out;
                };
                let r = self.swept(ag, &agent, generation, &s, &mut more);
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            Event::More { agents } => more.extend(agents),
        }
        self.known_dead(ag, &more, &mut out);
        self.tell_more(ag, &more);
        out
    }

    /// Something arrived for an agent with no sidecar bound whose generation is known dead:
    /// only the daemon can touch what that generation left (delivery.md 9, row 18), so its
    /// leftovers are settled again (5.2), which hands a close that waits.
    fn known_dead<B>(&mut self, ag: &Agents<'_, B>, more: &More, out: &mut Handled)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let named: Vec<AgentId> = more.iter().filter(|a| self.bound(a).is_none()).cloned().collect();
        let mut again = More::new();
        for id in named {
            let r = match self.read(ag, &id) {
                Ok(Some(a)) if &a.machine == ag.me() && !a.accounted() && matches!(a.state, AgentState::Stopped | AgentState::Closed) => self.dead(ag, &id, a.generation, &mut again),
                Ok(_) => Ok(()),
                Err(e) => Err(Step::Failed(e)),
            };
            self.failed(ag, &id, r, out);
        }
        self.tell_more(ag, &again);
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
        self.unsure.retain(|(a, _)| a != id);
        self.unread.remove(id);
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
        entry.held.clear();
        if let Some(b) = entry.bound.take() {
            self.conns.remove(&b.conn);
            ag.runtime.hang_up(b.conn);
        }
        out.deadlines.push(agent.clone());
    }

    /// S1: a `hello` binds its connection, in one unit of the agent's machine with what it
    /// says of the agent; then, in one unit of the side that keeps its deliveries, a close that
    /// waits is handed (delivery.md 7: in the unit that binds, first in `owed`) and the event
    /// position is set back to the sidecar's `head` when its file is behind it; then `owed`
    /// (row 12) and `events` from the position. A later `hello` of the agent takes the binding
    /// from an earlier connection, which is ended.
    fn connected<B>(&mut self, ag: &Agents<'_, B>, conn: Conn, id: &AgentId, generation: u32, hello: &Hello, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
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
            if running(&a)
                && let Some(state) = hello.state
            {
                s2(&mut a, state, hello.turn);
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
                ag.runtime.hang_up(conn);
                return Err(e.into());
            }
        };
        let carries = seam::carries(&hello.carries);
        let side = keeper(&a);
        let bound = ag
            .b
            .write(&side, |unit| {
                let (_, done) = ag.delivery.take(unit, id, generation, &seam::binding(), &carries)?;
                let at = match ag.b.position(O, B::view(unit), id)? {
                    Some((g, seq)) if g == generation => seq,
                    _ => 0,
                };
                if hello.head < at {
                    ag.b.put_position(O, unit, id, generation, hello.head)?;
                }
                Ok::<_, Step>((done, at.min(hello.head)))
            })
            .and_then(|(done, after)| Ok((done, after, ag.b.read(|view| ag.delivery.owed(view, &side, id, generation).map_err(Step::from))?)));
        let (done, after, owed) = match bound {
            Ok(x) => x,
            Err(e) => {
                ag.runtime.hang_up(conn);
                return Err(e);
            }
        };
        let e = self.entry(id);
        e.held.clear();
        if let Some(old) = e.bound.replace(Binding { conn, generation, carries }) {
            self.conns.remove(&old.conn);
            ag.runtime.hang_up(old.conn);
        }
        self.conns.insert(conn, id.clone());
        ag.runtime.publish(conn, FromDaemon::Owed { requests: owed.iter().map(seam::request).collect() });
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
            return Err(Step::Failed(Error::Invalid(format!("{SHARE} frames held behind one that waits for a stream"))));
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
            let after = self.apply(ag, id, b.generation, &b.carries, &frame)?;
            self.entry(id).held.pop_front();
            if let Some(ask) = after.ask {
                ag.runtime.publish(b.conn, FromDaemon::Ask { request: seam::request(&ask) });
            }
            self.effects(ag, after.done, more);
        }
        Ok(())
    }

    /// One frame of `id`'s `generation`, a live one or one read from its file: what it says of
    /// the agent (12.3), then its delivery entry with its position, in one unit of the side
    /// that keeps the agent's deliveries. A frame at or below the position was applied: it
    /// changes nothing. An outcome given again from the record is applied and neither checked
    /// against the position nor moves it.
    fn apply<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, carries: &delivery::Carries, frame: &Decoded<ToDaemon>) -> Result<After, Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let seq = seam::position(frame);
        let applied = |view: &B::View<'_>| -> Result<bool, Fault> {
            Ok(match seq {
                Some(s) => ag.b.position(O, view, id)?.is_some_and(|(g, at)| g == generation && s <= at),
                None => false,
            })
        };
        if ag.b.read(|view| applied(view))? {
            return Ok(After::default());
        }
        let entry = match frame {
            Decoded::Known(f) => {
                ag.rule(id, generation, f)?;
                seam::entry(f)
            }
            Decoded::Unknown { method, .. } => {
                tracing::info!(agent = %id, method, "a frame the daemon cannot read moves the position only");
                seam::Entry::Nothing
            }
        };
        let side = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?.map(|a| keeper(&a))))?;
        let Some(side) = side else { return Ok(After::default()) };
        ag.b.write(&side, |unit| {
            if applied(B::view(unit))? {
                return Ok(After::default());
            }
            let (ask, done) = seam::apply(ag.delivery, unit, id, generation, carries, &entry)?;
            if let Some(s) = seq {
                ag.b.put_position(O, unit, id, generation, s)?;
            }
            Ok::<_, Step>(After { ask, done })
        })
    }

    /// What a delivery entry's `Done` asks after its unit committed: `more` to the sidecars it
    /// names, and the sweep of each dead generation the daemon handed a close to (row 18).
    fn effects<B>(&self, ag: &Agents<'_, B>, done: delivery::Done, more: &mut More)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        more.extend(done.more);
        for (agent, g) in done.sweep {
            ag.runtime.sweep(&sweep_action(&agent, g), &SweepTarget::Marker { agent, generation: g });
        }
    }

    /// "Rows changed" (runtime.md 12.1 item 4): the frames held are tried again; what this
    /// machine keeps arrives (delivery.md 4.1) and what was taken back ends (4.2); what each
    /// agent's dead generation left is settled (5.2) before `agents`' reactions may claim a new
    /// one; the reactions; then each agent's step.
    fn pass<B>(&mut self, ag: &Agents<'_, B>, out: &mut Handled, more: &mut More)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let waiting: Vec<AgentId> = self.agents.iter().filter(|(_, e)| !e.held.is_empty()).map(|(a, _)| a.clone()).collect();
        for id in waiting {
            let r = self.release(ag, &id, more);
            self.failed(ag, &id, r, out);
        }
        let failed_before = out.failures.len();
        match self.arrive(ag, out, more) {
            Ok(()) | Err(Step::NotYet(_)) => {}
            Err(Step::Failed(e)) => {
                tracing::warn!(error = %e, "the arrival is left for the next pass");
                out.failures.push(format!("arrival: {e}"));
            }
        }
        let ids = match ag.pass_agents() {
            Ok(ids) => ids,
            Err(e) => {
                tracing::warn!(error = %e, "the pass could not read its rows; it runs again after a pause");
                out.failures.push(format!("the pass's rows: {e}"));
                out.pass_again = true;
                return;
            }
        };
        for id in &ids {
            let r = self.settle(ag, id, out, more);
            self.failed(ag, id, r, out);
        }
        let mut reactions: Vec<(&str, Result<(), Error>)> = vec![
            ("close a stopped team's agents", targets(ag.close_for_stopped(&ids), out, more)),
            ("recover", targets(ag.recover(), out, more)),
            ("remember a manager's close", targets(ag.remember_manager_closes(), out, more)),
            ("start the managers", targets(ag.start_managers(), out, more)),
            ("stop the managers", targets(ag.stop_managers(false), out, more)),
        ];
        match ag.remind(SystemTime::now()) {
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
            let r = self.step(ag, id, out, more);
            self.failed(ag, id, r, out);
        }
        let gone: Vec<AgentId> = self.agents.iter().filter(|(id, e)| e.idle() && !ids.contains(id)).map(|(id, _)| id.clone()).collect();
        for id in gone {
            self.forget(&id);
        }
        self.unsure.retain(|(a, _)| ids.contains(a));
    }

    /// The arrival of what this machine keeps, each side in its own unit, at most a page of
    /// each. Every arrival commits rows, whose notice runs the next pass: what is left arrives
    /// there.
    fn arrive<B>(&mut self, ag: &Agents<'_, B>, out: &mut Handled, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let (sides, current) = ag.b.read(|view| Ok::<_, Error>((ag.sides(view)?, ag.others.current(view)?)))?;
        for side in sides {
            let page = self.page;
            let done = ag.b.write(&side, |unit| {
                let mut done = ag.delivery.arrive_messages(unit, current, page)?;
                let back = ag.delivery.take_backs(unit, page)?;
                done.more.extend(back.more);
                Ok::<_, Step>(done)
            })?;
            out.walk_on |= !done.more.is_empty();
            self.effects(ag, done, more);
        }
        Ok(())
    }

    /// What a dead generation of `id` left, settled once it is known dead and no sidecar of it
    /// is bound (delivery.md 5.2).
    fn settle<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if self.bound(id).is_some() {
            return Ok(());
        }
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if &a.machine != ag.me() || !matches!(a.state, AgentState::Stopped | AgentState::Closed) || self.entry(id).settled == Some(a.generation) {
            return Ok(());
        }
        self.observe(ag, id, out, more)
    }

    /// What the pass owes one agent: the spawn of a claim; a generation to observe.
    fn step<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if &a.machine != ag.me() || self.bound(id).is_some_and(|(_, g)| g == a.generation) {
            return Ok(());
        }
        let g = a.generation;
        if a.state == AgentState::Starting && !a.accounted() && self.may_spawn(id, g) {
            if a.fenced() {
                // Claimed during this consumer's life and never spawned: nothing of it ran, so
                // it is known dead at once (12.2), and its close is the daemon's (row 18).
                self.entry(id).spawned = Some(g);
                self.dead(ag, id, g, more)?;
                return Ok(());
            }
            return self.spawn(ag, &a);
        }
        self.settle(ag, id, out, more)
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
            return self.step(ag, id, out, more);
        }
        if self.entry(id).settled == Some(g) {
            return Ok(());
        }
        match ag.runtime.observe(id, g) {
            Observed::NotKnown => {
                if a.state.running() {
                    ag.lost(id, g)?;
                }
                out.deadlines.push(id.clone());
                Ok(())
            }
            Observed::Dead => {
                if running(&a) {
                    ag.dead(id, g)?;
                }
                self.dead(ag, id, g, more)?;
                if a.state != AgentState::Starting || a.fenced() {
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
                        return self.step(ag, id, out, more);
                    }
                    return Ok(());
                }
                // A spawn of its own known dead with no exit kept: the exit is on its way.
                self.entry(id).settled = None;
                out.deadlines.push(id.clone());
                Ok(())
            }
        }
    }

    /// Delivery.md 5.2 for `id`'s `g`, known dead: (1) the notices its file holds above the
    /// position, applied as if its sidecar had sent them; (2) the delivery module's `dead`,
    /// which reads the file for what is still in progress, ends the harness (3) and hands a
    /// close that waits to the daemon (row 18), whose sweep starts after the unit.
    fn dead<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let none = delivery::Carries::default();
        let position = |view: &B::View<'_>| -> Result<u64, Fault> { Ok(ag.b.position(O, view, id)?.filter(|(pg, _)| *pg == g).map_or(0, |(_, s)| s)) };
        loop {
            let at = ag.b.read(|view| Ok::<_, Error>(position(view)?))?;
            let page = match ag.runtime.notices(id, g, at, NOTICES) {
                Ok(p) => p,
                Err(why) => {
                    tracing::info!(agent = %id, generation = g, why, "a dead generation's notices cannot be read");
                    break;
                }
            };
            for n in &page.notices {
                let after = self.apply(ag, id, g, &none, &Decoded::Known(n.clone()))?;
                self.effects(ag, after.done, more);
            }
            let Some(last) = page.last.filter(|l| *l > at) else { break };
            // Rows of that generation that are no notices move the position too.
            let side = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?.map(|a| keeper(&a))))?;
            let Some(side) = side else { break };
            ag.b.write(&side, |unit| {
                if last > position(B::view(unit))? {
                    ag.b.put_position(O, unit, id, g, last)?;
                }
                Ok::<_, Error>(())
            })?;
        }
        let side = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?.map(|a| keeper(&a))))?;
        let Some(side) = side else { return Ok(()) };
        let file = |d: &Delivery| seam::file(ag.runtime.evidence(id, g, &d.action()));
        let done = ag.b.write(&side, |unit| Ok::<_, Step>(ag.delivery.dead(unit, id, g, &file)?))?;
        self.entry(id).settled = Some(g);
        self.effects(ag, done, more);
        Ok(())
    }

    /// A dead generation's marker was swept for its close (row 18a): the close takes effect,
    /// and the agent's row is closed with what the sweep found, only if that generation still
    /// owes that close (read again in the writing unit).
    fn swept<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, s: &Swept, more: &mut More) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let side = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?.map(|a| keeper(&a))))?;
        let Some(side) = side else { return Ok(()) };
        let done = ag.b.write(&side, |unit| Ok::<_, Step>(ag.delivery.swept(unit, id, g)?))?;
        let outcome = s.as_close();
        ag.b.write(&ag.mine(), |unit| {
            let a = ag.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if !(a.close_owed() && a.generation == g) {
                return Ok(());
            }
            ag.closed_in(unit, a, g, &outcome).map(drop)
        })?;
        self.effects(ag, done, more);
        Ok(())
    }

    /// X25: the spawn of a claimed launch, from the unit that issues the generation's tokens,
    /// the last before it (12.1 item 5); then the child, outside the unit.
    fn spawn<B>(&mut self, ag: &Agents<'_, B>, a: &Agent) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let (id, g) = (&a.id, a.generation);
        let launch = ag.b.write(&ag.mine(), |unit| {
            let view = B::view(unit);
            let now = ag.row(view, id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != g || now.fenced() || ag.team_stopped(view, &now)? {
                return Ok(None);
            }
            let approvals = projects::approvals_for(ag.b, view, &now.project, ag.me())?;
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
                model: now.model.clone(),
                dir: now.dir.clone(),
                approvals,
                resume: now.session.clone(),
                agent_token: agent_token.expose().to_string(),
                sidecar_token: sidecar_token.expose().to_string(),
            }))
        })?;
        let Some(launch) = launch else { return Ok(()) };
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
            && !a.fenced()
        {
            let why = error.unwrap_or_else(|| "the sidecar exited before its harness came up".to_string());
            self.entry(id).failed_launch = Some(FailedLaunch { generation, why, missing: false });
        }
        self.observe(ag, id, out, more)
    }
}

/// The action id a dead generation's marker sweep is started under (delivery.md 9: the sweep
/// is idempotent under it).
fn sweep_action(agent: &AgentId, generation: u32) -> ActionId {
    ActionId(format!("sweep:{agent}/{generation}"))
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
fn running(a: &Agent) -> bool {
    a.state.running() || a.state == AgentState::Lost
}

impl<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> Agents<'_, B> {
    /// What a frame of `generation`'s sidecar says of the agent (runtime.md 12.3), in one unit
    /// of the agent's machine, for a row of that generation whose close is not accounted for.
    /// Every arm is idempotent: a frame applied again changes nothing more.
    fn rule(&self, agent: &AgentId, generation: u32, f: &ToDaemon) -> Result<(), Error> {
        use AgentState as S;
        use workriver_sidecar::protocol::{Done as P, How};
        if !matches!(f, ToDaemon::State { .. } | ToDaemon::Stopped { .. } | ToDaemon::Quota { .. } | ToDaemon::Outcome { .. } | ToDaemon::TurnEnded { .. } | ToDaemon::Closed { .. }) {
            return Ok(());
        }
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), agent)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            // permissions.md 7.1, in the writing unit: its generation the present one, its
            // close not accounted for.
            if a.generation != generation || a.accounted() {
                return Ok(());
            }
            match f {
                // S2, the first report that the harness is up: X11 completes the launch, unless
                // a close is owed (a fenced launch is never completed). Then S2 as for any state.
                ToDaemon::State { state, turn, session, runs_model, runs_version, .. } => {
                    if a.state == S::Starting {
                        if a.close_owed() {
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
                    if a.state == S::Starting && !a.close_owed() {
                        let why = reason.clone().unwrap_or_else(|| "the harness did not come up".to_string());
                        self.settle_launch(unit, a, Err(why))?;
                    } else if running(&a) || a.state == S::Starting {
                        a.state = S::Stopped;
                        a.state_since = SystemTime::now();
                        self.b.update_agent(O, unit, &a)?;
                        if !a.close_owed() {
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
                        a.state_since = SystemTime::now();
                    }
                    if until.is_some() || entering {
                        a.quota_until = until.clone().or(a.quota_until.take());
                    }
                    self.b.update_agent(O, unit, &a)?;
                    if let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| h.harness == a.harness) {
                        self.b.put_harness(O, unit, &Harness { quota: Quota::Exhausted, quota_until: a.quota_until.clone(), quota_seen_at: Some(SystemTime::now()), ..h })?;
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
                        a.state_since = SystemTime::now();
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
                // S6 `turn_ended`: `turn` upward only; `idle` only when that turn is not below
                // the row's and the row is working or blocked.
                ToDaemon::TurnEnded { turn, .. } => {
                    if running(&a) && *turn >= a.turn {
                        let was = (a.state, a.turn);
                        a.turn = *turn;
                        if matches!(a.state, S::Working | S::Blocked) {
                            a.state = S::Idle;
                            a.state_since = SystemTime::now();
                        }
                        if (a.state, a.turn) != was {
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
            Ok::<_, Error>(())
        })
    }

    /// X11 in the caller's unit, for a row `starting`: on success the agent is idle with what
    /// its harness reported (already in `a`); on failure `stopped`, with the error as it is,
    /// and its teamlead or manager is told. A teamlead's team follows (`work::launched`).
    fn settle_launch(&self, unit: &mut B::Unit<'_>, mut a: Agent, outcome: Result<(), String>) -> Result<(), Error> {
        let me = self.me();
        a.state_since = SystemTime::now();
        match &outcome {
            Ok(()) => {
                a.state = AgentState::Idle;
                a.start_error = None;
                self.b.update_agent(O, unit, &a)?;
            }
            Err(why) => {
                a.state = AgentState::Stopped;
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
            if a.state != AgentState::Starting || a.generation != generation || a.fenced() {
                return Ok(());
            }
            if missing && let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| h.harness == a.harness) {
                self.b.put_harness(O, unit, &Harness { path: None, version: None, seen_at: SystemTime::now(), ..h })?;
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
            if now.state != AgentState::Starting || now.generation != generation || now.fenced() {
                return Ok(false);
            }
            now.state = AgentState::Stopped;
            new_generation(self.b, unit, now)?;
            Ok::<_, Error>(true)
        })
    }

    /// Observed dead (12.2): a running or lost row of that generation becomes `stopped`; it is
    /// told of unless a close is owed (the close says what it found).
    fn dead(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation || !running(&a) || a.accounted() {
                return Ok(());
            }
            a.state = AgentState::Stopped;
            a.state_since = SystemTime::now();
            self.b.update_agent(O, unit, &a)?;
            if !a.close_owed() {
                self.tell(unit, &a, &format!("Agent {} ({}) stopped: its process is gone.", a.name, a.id))?;
            }
            Ok::<_, Error>(())
        })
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
            a.state_since = SystemTime::now();
            self.b.update_agent(O, unit, &a)?;
            Ok::<_, Error>(())
        })
    }

    /// S7 in the caller's unit: `closed`, its outcome, its tokens ended, once per generation.
    /// A close nobody sent (the sidecar's own `closed`) is written as workriver's, its fence
    /// with it.
    fn closed_in(&self, unit: &mut B::Unit<'_>, mut a: Agent, generation: u32, outcome: &CloseOutcome) -> Result<bool, Error> {
        if a.generation != generation || a.accounted() {
            return Ok(false);
        }
        if !a.fenced() {
            a.closed_try = start_try(self.b, B::view(unit), &a)?;
            a.closed_by = Some(By::Workriver);
            a.closed_generation = Some(generation);
        }
        if a.state != AgentState::Closed {
            a.state = AgentState::Closed;
            a.state_since = SystemTime::now();
        }
        a.close_outcome = Some(outcome.json());
        self.b.update_agent(O, unit, &a)?;
        access::end(self.b, unit, &a.id, End::Closed)?;
        let left = outcome.alive.iter().chain(&outcome.unverifiable).map(|p| p.pid.to_string()).collect::<Vec<_>>();
        let text = if left.is_empty() { format!("Agent {} ({}) was closed.", a.name, a.id) } else { format!("Agent {} ({}) was closed; still there: {}.", a.name, a.id, left.join(", ")) };
        self.tell(unit, &a, &text)?;
        Ok(true)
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
    if turn == a.turn && to != AgentState::Idle && a.state == AgentState::Idle {
        return false;
    }
    if (a.state, a.turn) == (to, turn) {
        return false;
    }
    if a.state != to {
        a.state_since = SystemTime::now();
    }
    a.state = to;
    a.turn = turn;
    true
}
