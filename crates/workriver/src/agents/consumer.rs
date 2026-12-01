//! The daemon's one consumer (runtime.md 12.1 item 4): it takes the events of the daemon's
//! one queue one at a time and handles each in units that read the agent's row and write by
//! runtime.md 12.3's table. It is the only writer of what a sidecar says is so, the only one
//! that binds a connection, publishes (the dispatch, its own step) and spawns.
//!
//! [`Consumer::handle`] is a plain function of one event; the daemon's thread
//! ([`super::Daemon`]) is a loop around it, and the tests are the queue: they choose the next
//! event and call it. Its memory (per agent: the binding and what was published on it, the
//! child held, a spawn made, an exit kept, a sweep under way; the connections' map; the
//! generations found `starting` when it began) is no record: a consumer begun again, at the
//! daemon's start or after a panic, reads the rows and observes first.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use workriver_chat::{Reason, Turn};

use super::*;

/// One agent's entry in the consumer's memory (runtime.md 12.1 item 4).
#[derive(Debug, Default)]
struct Entry {
    /// The connection bound by the last `hello` it took, and that sidecar's generation.
    bound: Option<(Conn, u32)>,
    /// The requests published on that binding, each with whether its outcome was applied.
    published: HashMap<ActionId, bool>,
    /// The sidecar child it holds, and its generation.
    child: Option<(ChildId, u32)>,
    /// The generation it spawned in its life, whether or not its child still runs.
    spawned: Option<u32>,
    /// How this generation's launch failed, known to the consumer and not yet written: the
    /// child it spawned exited before its harness was reported up (kept while the generation
    /// is not known dead, runtime.md 12.1 item 5), or the spawn could not start it (a missing
    /// harness among them). Kept until the failure's unit commits or the generation is
    /// superseded, so a failed write is tried again at the agent's deadline.
    failed_launch: Option<FailedLaunch>,
    /// The sweep of a dead generation's marker under way for its close: the generation and
    /// the close's action id (runtime.md 12.2).
    sweeping: Option<(u32, ActionId)>,
    /// The generation whose owed close it has observed once with no sidecar bound.
    looked_at_close: Option<u32>,
}

impl Entry {
    /// Nothing of it is left to track: no binding, no child, no launch failure to write, no
    /// sweep under way.
    fn idle(&self) -> bool {
        self.bound.is_none() && self.child.is_none() && self.failed_launch.is_none() && self.sweeping.is_none()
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
    /// The pass could not read its rows, or a reaction or an acceptance of its own failed: one
    /// more "rows changed" after a pause, coalesced with any already waiting.
    pub pass_again: bool,
    /// The walk of waiting inputs stopped at a page and goes on: one more "rows changed"
    /// behind the events now in the queue.
    pub walk_on: bool,
    /// The acceptances of X8 this handling's pass made, in the order they committed.
    pub accepted: Vec<(AgentId, DeliveryKey)>,
    /// When the next idle reminder is due (X14), if one is.
    pub remind_at: Option<SystemTime>,
    /// What failed in this handling (logged, and left for the next event): for the machine
    /// page and the tests.
    pub failures: Vec<String>,
}

/// What an in-progress delivery owed to the sidecar turned out to be when it was read.
enum Owed {
    Request(Request),
    /// Its message left P: chat ends it `input_lost` (chat.md 3.2).
    Lost(Side, DeliveryKey),
}

/// The daemon's one consumer.
#[derive(Debug)]
pub struct Consumer {
    agents: HashMap<AgentId, Entry>,
    /// Which agent and generation each bound connection is: only the consumer writes it.
    conns: HashMap<Conn, (AgentId, u32)>,
    /// The generations found `starting` when it began: an earlier consumer may have spawned
    /// them, so each is observed before any spawn (runtime.md 12.2).
    unsure: HashSet<(AgentId, u32)>,
    /// The agents whose row it could not read when it began: the generation it finds
    /// `starting` when it first reads the row is taken as found `starting` at its beginning.
    unread: HashSet<AgentId>,
    /// Where X8's walk of waiting inputs goes on in the next pass (runtime.md 12.1 item 4).
    walk: Option<workriver_chat::Ord>,
    /// How many waiting inputs one pass examines at most (chat.md 4, `waiting`'s `limit`).
    page: u32,
}

impl Default for Consumer {
    fn default() -> Consumer {
        Consumer { agents: HashMap::new(), conns: HashMap::new(), unsure: HashSet::new(), unread: HashSet::new(), walk: None, page: MOST_PER_PAGE }
    }
}

impl Consumer {
    /// A consumer begun as at the daemon's start (runtime.md 12.7): it reads the rows of the
    /// agents whose close is not accounted for, each on its own, takes every `starting`
    /// generation as one to observe before any spawn, observes each, and runs a pass. A failure
    /// to read which agents those are fails the beginning (the loop tries again after a
    /// pause); one agent's failure, its row's included, is that agent's (its deadline is set),
    /// and an old row, closed and accounted for, is not read.
    pub fn begin<B>(ag: &Agents<'_, B>) -> Result<(Consumer, Handled), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        Consumer::begin_paged(ag, MOST_PER_PAGE)
    }

    /// As [`Consumer::begin`], examining at most `page` waiting inputs in one pass (clamped to
    /// 1..=[`MOST_PER_PAGE`]; [`Timings::page`]).
    pub fn begin_paged<B>(ag: &Agents<'_, B>, page: u32) -> Result<(Consumer, Handled), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let ids = ag.b.read(|view| Ok::<_, Error>(ag.b.open(O, view, ag.me())?))?;
        let mut c = Consumer { page, ..Consumer::default() };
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
                    c.failed(ag, &id, Err(e), &mut out);
                }
            }
        }
        for id in &read {
            let r = c.observe(ag, id, &mut out);
            c.failed(ag, id, r, &mut out);
        }
        c.pass(ag, &mut out);
        Ok((c, out))
    }

    /// The connection bound now for `agent`, and its generation.
    pub fn bound(&self, agent: &AgentId) -> Option<(Conn, u32)> {
        self.agents.get(agent).and_then(|e| e.bound)
    }

    /// Whether it holds a sweep under way for that agent's close.
    pub fn sweeping(&self, agent: &AgentId) -> bool {
        self.agents.get(agent).is_some_and(|e| e.sweeping.is_some())
    }

    fn entry(&mut self, agent: &AgentId) -> &mut Entry {
        self.agents.entry(agent.clone()).or_default()
    }

    /// The agent's row as read now, and what it tells of an agent whose row it could not
    /// read when it began.
    fn read<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<Option<Agent>, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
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
    /// is logged, the agent's binding is ended (runtime.md 12.3) and its deadline set; the
    /// consumer goes on with the next event (runtime.md 12.1 item 4).
    pub fn handle<B>(&mut self, ag: &Agents<'_, B>, event: Event) -> Handled
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let mut out = Handled::default();
        match event {
            Event::Connected { conn, agent, generation, hello } => {
                let r = self.connected(ag, conn, &agent, generation, &hello);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Notice { conn, notice } => {
                let Some((agent, generation)) = self.conns.get(&conn).cloned().filter(|(a, g)| self.bound(a) == Some((conn, *g))) else {
                    // Not the connection bound now: dropped, and that connection is hung up
                    // (its sidecar says `hello` again).
                    tracing::info!(?conn, "a notice of a connection that is not bound now is dropped");
                    self.conns.remove(&conn);
                    ag.runtime.hang_up(conn);
                    return out;
                };
                let r = self.notice(ag, &agent, generation, &notice);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Disconnected { conn } => {
                let Some((agent, _)) = self.conns.remove(&conn) else { return out };
                let Some(e) = self.agents.get_mut(&agent).filter(|e| e.bound.map(|(c, _)| c) == Some(conn)) else { return out };
                e.bound = None;
                e.published.clear();
                let r = self.observe(ag, &agent, &mut out);
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            Event::ChildExited { agent, child, generation, error } => {
                let held = self.agents.get(&agent).and_then(|e| e.child);
                if held == Some((child, generation)) {
                    self.entry(&agent).child = None;
                    let r = self.exited(ag, &agent, generation, error, &mut out);
                    self.failed(ag, &agent, r, &mut out);
                } else if held.is_none() && self.bound(&agent).is_none() {
                    // A child it does not hold (spawned before a consumer's panic): its exit
                    // is observed when the generation is the row's and no sidecar is bound,
                    // since no other event may come for it. An observation changes nothing by
                    // itself. The exit of a superseded child changes nothing.
                    let r = match self.read(ag, &agent) {
                        Ok(Some(a)) if a.generation == generation && !a.accounted() => self.observe(ag, &agent, &mut out),
                        Ok(_) => Ok(()),
                        Err(e) => Err(e),
                    };
                    self.failed(ag, &agent, r, &mut out);
                }
                self.retire(ag, &agent);
            }
            Event::Changed => self.pass(ag, &mut out),
            Event::Deadline { agent } => {
                let r = if self.bound(&agent).is_some() { self.dispatch(ag, &agent, false) } else { self.observe(ag, &agent, &mut out) };
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Swept(s) => {
                let Some((agent, generation)) = s.close.clone() else {
                    // A user's sweep: `inputs`' to settle by its action id (its slice).
                    tracing::info!(action = %s.action, "a user's sweep completed");
                    return out;
                };
                let r = self.swept(ag, &agent, generation, &s);
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
        }
        out
    }

    /// Lets go of what it keeps of `id` once there is nothing left to track: no binding, no
    /// child, no launch failure to write, no sweep under way, and the agent's close is
    /// accounted for (or its row is gone). A late event of it creates nothing again.
    fn retire<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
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

    /// A unit of `agent` failed: logged; its binding ended; its deadline set.
    fn failed<B>(&mut self, ag: &Agents<'_, B>, agent: &AgentId, r: Result<(), Error>, out: &mut Handled)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let Err(e) = r else { return };
        tracing::warn!(agent = %agent, error = %e, "an event of the agent failed; its binding is ended and it is observed again");
        out.failures.push(format!("{agent}: {e}"));
        let entry = self.entry(agent);
        entry.published.clear();
        if let Some((conn, _)) = entry.bound.take() {
            self.conns.remove(&conn);
            ag.runtime.hang_up(conn);
        }
        out.deadlines.push(agent.clone());
    }

    /// S1: a `hello` binds its connection, in one unit with what it carries; then `owed`.
    /// A later `hello` of the agent takes the binding from an earlier connection, which is
    /// ended.
    fn connected<B>(&mut self, ag: &Agents<'_, B>, conn: Conn, id: &AgentId, generation: u32, hello: &Hello) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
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
            // harness is up, after `owed` (12.1 item 5).
            if running(&a)
                && let Some(state) = hello.state
            {
                s2(&mut a, state, hello.turn);
            }
            if a != was {
                ag.b.update_agent(O, unit, &a)?;
            }
            Ok::<_, Error>(Ok(()))
        });
        match taken {
            Ok(Ok(())) => {
                let e = self.entry(id);
                if let Some((old, _)) = e.bound.replace((conn, generation)) {
                    self.conns.remove(&old);
                    ag.runtime.hang_up(old);
                }
                self.entry(id).published.clear();
                self.conns.insert(conn, (id.clone(), generation));
                self.dispatch(ag, id, true)
            }
            Ok(Err(why)) => {
                tracing::info!(agent = %id, generation, why, "a hello is refused");
                ag.runtime.hang_up(conn);
                Ok(())
            }
            Err(e) => {
                ag.runtime.hang_up(conn);
                Err(e)
            }
        }
    }

    /// A notice of the bound connection, applied by runtime.md 12.3; a close owed of a
    /// generation the notice says is dead starts its marker sweep.
    fn notice<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, notice: &Notice) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let dead_close = ag.apply(id, generation, notice)?;
        let e = self.entry(id);
        match notice {
            Notice::Outcome { action, .. } => {
                if let Some(seen) = e.published.get_mut(action) {
                    *seen = true;
                }
            }
            Notice::Closed { .. } => e.published.clear(),
            _ => {}
        }
        if dead_close {
            self.sweep(ag, id, generation);
        }
        Ok(())
    }

    /// The dispatch (runtime.md 12.1 item 4): what is owed to `id`'s present generation, read
    /// in a unit, written after it to that agent's bound connection and no other. On a new
    /// binding the whole set (`owed`); after that each request not yet published on this
    /// binding (`ask`), and a fresh `owed` when one it published is owed no more with no
    /// outcome applied (it was withdrawn). A close first whenever it is owed.
    fn dispatch<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, first: bool) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let Some((conn, generation)) = self.bound(id) else { return Ok(()) };
        let mut owed = Vec::new();
        for o in ag.owed(id, generation)? {
            match o {
                Owed::Request(r) => owed.push(r),
                Owed::Lost(side, key) => ag.b.write(&side, |unit| Ok::<_, Error>(ag.chat.reconciling(unit, key.clone())?))?,
            }
        }
        let e = self.entry(id);
        let now: HashSet<&ActionId> = owed.iter().map(|r| &r.action).collect();
        let withdrawn = e.published.iter().any(|(a, seen)| !seen && !now.contains(a));
        e.published.retain(|a, _| now.contains(a));
        let sent = if first || withdrawn {
            e.published = owed.iter().map(|r| (r.action.clone(), false)).collect();
            ag.runtime.publish(conn, Publish::Owed(owed))
        } else {
            let mut ok = true;
            for r in owed {
                if e.published.contains_key(&r.action) {
                    continue;
                }
                e.published.insert(r.action.clone(), false);
                ok = ag.runtime.publish(conn, Publish::Ask(r));
                if !ok {
                    break;
                }
            }
            ok
        };
        if !sent {
            // The connection is gone: its end comes as an event and is observed then.
            tracing::info!(agent = %id, ?conn, "what is owed could not be published");
        }
        Ok(())
    }

    /// "Rows changed" (runtime.md 12.1 item 4): `agents`' reactions, then, for each agent of
    /// this machine whose close is not accounted for or that has a receipt in progress, in
    /// that agent's own unit, whatever is owed: the spawn of a claim, the dispatch, the close
    /// owed with no sidecar, what a dead generation leaves. One target's fault is that
    /// target's (code.md 2 rule 7).
    fn pass<B>(&mut self, ag: &Agents<'_, B>, out: &mut Handled)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let ids = match ag.pass_agents() {
            Ok(ids) => ids,
            Err(e) => {
                tracing::warn!(error = %e, "the pass could not read its rows; it runs again after a pause");
                out.failures.push(format!("the pass's rows: {e}"));
                out.pass_again = true;
                return;
            }
        };
        // `agents`' reactions over many agents, each target in its own unit (X2's part,
        // X10, X12, X24, X8, X14). What fails is left for the next pass, which comes after a
        // pause.
        let failed_before = out.failures.len();
        let mut reactions: Vec<(&str, Result<(), Error>)> = vec![
            ("close a stopped team's agents", targets(ag.close_for_stopped(&ids), out)),
            ("recover", targets(ag.recover(), out)),
            ("remember a manager's close", targets(ag.remember_manager_closes(), out)),
            ("start the managers", targets(ag.start_managers(), out)),
            ("stop the managers", targets(ag.stop_managers(false), out)),
        ];
        match ag.walk(self.walk, self.page) {
            Ok(w) => {
                self.walk = w.next;
                out.walk_on |= w.next.is_some();
                out.accepted.extend(w.accepted);
                out.failures.extend(w.failures.into_iter().map(|f| format!("hand over {f}")));
            }
            Err(e) => reactions.push(("hand over", Err(e))),
        }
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
        // The rows again: a reaction may have claimed or fenced.
        let ids = ag.pass_agents().unwrap_or(ids);
        for id in &ids {
            let r = self.step(ag, id, out);
            self.failed(ag, id, r, out);
        }
        // An agent the pass does not go over has its close accounted for and nothing in
        // progress: what it keeps of one with nothing left to track goes.
        let gone: Vec<AgentId> = self.agents.iter().filter(|(id, e)| e.idle() && !ids.contains(id)).map(|(id, _)| id.clone()).collect();
        for id in gone {
            self.forget(&id);
        }
        self.unsure.retain(|(a, _)| ids.contains(a));
    }

    /// What the pass owes one agent, in its own units.
    fn step<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if &a.machine != ag.me() {
            return Ok(());
        }
        let g = a.generation;
        if self.bound(id).is_some_and(|(_, bg)| bg == g) {
            // What an earlier generation, known dead, left is settled from its file too.
            self.dispatch(ag, id, false)?;
            return self.settle_gone(ag, id);
        }
        if a.state == AgentState::Starting && !a.accounted() && self.may_spawn(id, g) {
            if a.fenced() {
                // Claimed during this consumer's life and never spawned: nothing of it ran.
                ag.account(id, g, &CloseOutcome::default())?;
            } else {
                self.spawn(ag, &a)?;
            }
            return Ok(());
        }
        // A close owed with no sidecar: observed once when first seen, then by 12.2.
        if a.close_owed() && self.entry(id).looked_at_close != Some(g) {
            self.entry(id).looked_at_close = Some(g);
            return self.observe(ag, id, out);
        }
        self.settle_gone(ag, id)
    }

    /// Whether the consumer may spawn that generation: it spawned none for it in its life
    /// (no child held, no exit kept, no spawn made) and did not find it `starting` when it
    /// began.
    fn may_spawn(&mut self, id: &AgentId, g: u32) -> bool {
        let unsure = self.unsure.contains(&(id.clone(), g));
        let e = self.entry(id);
        !unsure && e.spawned != Some(g) && e.child.is_none_or(|(_, c)| c != g) && e.failed_launch.as_ref().is_none_or(|f| f.generation != g)
    }

    /// With no sidecar bound (12.2): what the machine shows of the agent's generation, and
    /// what follows; then what a dead generation leaves is settled from its file.
    fn observe<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        if self.bound(id).is_some() {
            return Ok(());
        }
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if &a.machine != ag.me() || a.accounted() {
            return self.settle_gone(ag, id);
        }
        let g = a.generation;
        match a.state {
            AgentState::Starting => {
                if self.entry(id).child.is_some_and(|(_, c)| c == g) {
                    // Its child runs: its `hello`, or its exit, comes as an event.
                    return Ok(());
                }
                if self.may_spawn(id, g) {
                    // Claimed during this consumer's life: the pass spawns it.
                    return self.step(ag, id, out);
                }
                match ag.runtime.observe(id, g) {
                    Observed::NotKnown => out.deadlines.push(id.clone()),
                    Observed::Dead if a.close_owed() => self.sweep(ag, id, g),
                    // The child it spawned exited before its harness came up, or its spawn
                    // failed, and the generation is now known dead: the launch fails with that
                    // (X11).
                    Observed::Dead if self.entry(id).failed_launch.as_ref().is_some_and(|f| f.generation == g) => self.fail_launch(ag, id)?,
                    // Found `starting` when it began, and known dead: a new generation, then its
                    // spawn, as for any claim (12.4).
                    Observed::Dead if self.unsure.contains(&(id.clone(), g)) => {
                        if ag.reclaim(id, g)? {
                            return self.step(ag, id, out);
                        }
                    }
                    // A spawn of its own known dead with no exit kept: the exit is on its way.
                    Observed::Dead => out.deadlines.push(id.clone()),
                }
            }
            AgentState::Idle | AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota | AgentState::Lost => match ag.runtime.observe(id, g) {
                Observed::Dead => {
                    if ag.dead(id, g)? {
                        self.sweep(ag, id, g);
                    }
                }
                Observed::NotKnown => {
                    ag.lost(id, g)?;
                    out.deadlines.push(id.clone());
                }
            },
            // Known dead: a close owed finds it dead and sweeps its marker.
            AgentState::Stopped if a.close_owed() => self.sweep(ag, id, g),
            AgentState::Stopped | AgentState::Closed => {}
        }
        self.settle_gone(ag, id)
    }

    /// Starts the sweep of a dead generation's marker for its close, once (12.2): the close
    /// stays owed until its `Swept`.
    fn sweep<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let action = ActionId::close(id, g);
        let e = self.entry(id);
        if e.sweeping.as_ref().is_some_and(|(sg, _)| *sg == g) {
            return;
        }
        e.sweeping = Some((g, action.clone()));
        ag.runtime.sweep(&action, &SweepTarget::Marker { agent: id.clone(), generation: g });
    }

    /// A dead generation's marker was swept for its close: `closed`, with what the sidecar
    /// recorded of its close before it died joined with what the sweep found (each process
    /// once, the sweep's verdict the later), only if that generation still owes that close
    /// (read again in the writing unit).
    fn swept<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, s: &Swept) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let Some(e) = self.agents.get_mut(id).filter(|e| e.sweeping.as_ref() == Some(&(g, s.action.clone()))) else { return Ok(()) };
        e.sweeping = None;
        let recorded = match ag.runtime.recorded(id, g, &s.action) {
            RecordRead::Found(Recorded::Closed(o)) => o,
            _ => CloseOutcome::default(),
        };
        // What the sidecar recorded is kept; for a process the sweep names too, the sweep's
        // later verdict replaces it.
        let outcome = recorded.joined(s.as_close());
        ag.b.write(&ag.mine(), |unit| {
            let a = ag.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if !(a.close_owed() && a.generation == g) {
                return Ok(());
            }
            ag.closed_in(unit, a, g, &outcome).map(drop)
        })?;
        self.settle_gone(ag, id)
    }

    /// X25: the spawn of a claimed launch, from the unit that issues the generation's tokens,
    /// the last before it (12.1 item 5); then the child, outside the unit.
    fn spawn<B>(&mut self, ag: &Agents<'_, B>, a: &Agent) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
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
            // One live pair per generation: issuing ends any earlier pair of it.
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

    /// X11's failure the consumer keeps for `id`, written; it is let go once its unit
    /// commits, and kept when it fails (the agent's deadline tries again).
    fn fail_launch<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let Some(f) = self.entry(id).failed_launch.clone() else { return Ok(()) };
        ag.fail_launch(id, f.generation, &f.why, f.missing)?;
        self.entry(id).failed_launch = None;
        Ok(())
    }

    /// The child it spawned exited: before its harness was reported up the launch fails
    /// (X11), once the machine shows that generation dead; the exit and its error are kept
    /// until it does, and the launch then fails with them, never claiming a new generation in
    /// its place (runtime.md 12.1 item 5). Else what the machine shows is observed, unless a
    /// sidecar is still bound.
    fn exited<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, error: Option<String>, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let a = self.read(ag, id)?;
        if let Some(a) = a
            && a.generation == generation
            && a.state == AgentState::Starting
            && !a.fenced()
        {
            let why = error.unwrap_or_else(|| "the sidecar exited before its harness came up".to_string());
            self.entry(id).failed_launch = Some(FailedLaunch { generation, why, missing: false });
            if ag.runtime.observe(id, generation) == Observed::NotKnown {
                out.deadlines.push(id.clone());
                return Ok(());
            }
            return self.fail_launch(ag, id);
        }
        self.observe(ag, id, out)
    }

    /// Deliveries of a generation known dead, still in progress, are settled from its file by
    /// the "gone" branch of inputs.md 1.4 (12.2): never while its sidecar is bound, and an
    /// unreadable file decides nothing.
    fn settle_gone<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let bound = self.bound(id).map(|(_, g)| g);
        let gone = ag.b.read(|view| {
            let Some(a) = ag.b.agent(O, view, id)? else { return Ok(Vec::new()) };
            let dead = |g: u32| g < a.generation || (g == a.generation && (a.state == AgentState::Stopped || a.accounted()));
            let mut out = Vec::new();
            for side in ag.sides(view)? {
                for d in ag.chat.in_progress(view, &side)? {
                    if let Some((who, g)) = &d.receipt.target
                        && who == id
                        && dead(*g)
                        && bound != Some(*g)
                    {
                        out.push((side.clone(), d.key.clone(), *g));
                    }
                }
            }
            Ok::<_, Error>(out)
        })?;
        for (side, key, g) in gone {
            let t = Turn { agent: id.clone(), generation: g, n: 0 };
            match ag.runtime.recorded(id, g, &ActionId::delivery(&key)) {
                RecordRead::Unreadable => {}
                RecordRead::Found(Recorded::Done(How::Done(Done::Prompted { turn }))) => {
                    let t = Turn { n: turn, ..t };
                    ag.b.write(&side, |unit| ag.confirmed(ag.chat.confirm(unit, key.clone(), t.clone(), workriver_chat::Confirm::Handed)))?;
                }
                RecordRead::Found(Recorded::PossiblyIssued | Recorded::Done(How::InDoubt { .. })) => ag.end_delivery(&side, &key, Reason::AgentGone)?,
                RecordRead::Found(Recorded::Accepted | Recorded::Done(_) | Recorded::Closed(_)) | RecordRead::Absent => ag.end_delivery(&side, &key, Reason::NotIssued)?,
            }
        }
        Ok(())
    }
}

/// A reaction's targets: each one's failure is reported (each was logged where it failed).
fn targets<K: std::fmt::Display, T>(r: Result<Each<K, T>, Error>, out: &mut Handled) -> Result<(), Error> {
    for (k, r) in r? {
        if let Err(e) = r {
            out.failures.push(format!("{k}: {e}"));
        }
    }
    Ok(())
}

/// How long the loop waits before it runs a pass again whose rows it could not read.
pub const PASS_AGAIN: Duration = Duration::from_secs(1);

/// A process of it is believed to run, or its connection is gone and it is not known dead.
fn running(a: &Agent) -> bool {
    a.state.running() || a.state == AgentState::Lost
}

impl<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore> Agents<'_, B> {
    /// What is owed to `agent`'s sidecar of `generation`, read from the rows in one view:
    /// the close first, then its deliveries in progress, then `inputs`' stops and answers.
    fn owed(&self, agent: &AgentId, generation: u32) -> Result<Vec<Owed>, Error> {
        self.b.read(|view| {
            let Some(a) = self.b.agent(O, view, agent)? else { return Ok(Vec::new()) };
            if a.generation != generation || a.accounted() {
                return Ok(Vec::new());
            }
            let mut out = Vec::new();
            if a.close_owed() {
                out.push(Owed::Request(Request { action: ActionId::close(agent, generation), generation, what: Asked::Close }));
            }
            // The recipient's scope was asked once, when the delivery was accepted (chat.md 3.2
            // and 5): publication does not ask it again, and reads the message as workriver.
            let scope = access_chat::scope(self.b, view, &Principal::workriver())?;
            for side in self.sides(view)? {
                for d in self.chat.in_progress(view, &side)? {
                    if d.receipt.target.as_ref() != Some(&(agent.clone(), generation)) {
                        continue;
                    }
                    if !d.message_here {
                        out.push(Owed::Lost(side.clone(), d.key));
                        continue;
                    }
                    let m = self.chat.full(view, &scope, d.key.message.clone())?;
                    let role = match &m.author {
                        workriver_chat::Author::Agent(by) => self.b.agent(O, view, by)?.map(|r| r.role),
                        _ => None,
                    };
                    out.push(Owed::Request(Request { action: ActionId::delivery(&d.key), generation, what: Asked::Prompt { text: m.form(role) } }));
                }
            }
            out.extend(self.others.owed(view, agent, generation)?.into_iter().map(Owed::Request));
            Ok(out)
        })
    }

    /// Applies one notice of `generation`'s bound sidecar: runtime.md 12.3's table in one
    /// unit of the agent's machine, then the delivery it settles in that delivery's side.
    /// Whether it said a generation that owes a close is dead: that close's marker sweep is
    /// then the consumer's to start (12.2).
    fn apply(&self, agent: &AgentId, generation: u32, notice: &Notice) -> Result<bool, Error> {
        let applied = self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), agent)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            // permissions.md 7.1, in the writing unit: its generation the present one, its
            // close not accounted for.
            if a.generation != generation || a.accounted() {
                return Ok(None);
            }
            let dead_close = matches!(notice, Notice::Stopped { .. }) && a.close_owed();
            self.rule(unit, a, notice)?;
            Ok::<_, Error>(Some(dead_close))
        })?;
        let Some(dead_close) = applied else {
            tracing::info!(agent = %agent, generation, "a notice of a generation left, or closed, is dropped");
            return Ok(false);
        };
        match notice {
            Notice::Outcome { action, how } => {
                let Some(key) = action.delivery_key() else { return Ok(dead_close) };
                let side = self.delivery_side(agent, &key)?;
                // The receipt must name this agent and generation.
                if !self.receipt_targets(&side, &key, agent, generation)? {
                    tracing::info!(agent = %agent, %action, "an outcome settles no receipt of this agent's");
                    return Ok(dead_close);
                }
                match how {
                    How::Done(Done::Prompted { turn }) => {
                        let t = Turn { agent: agent.clone(), generation, n: *turn };
                        self.b.write(&side, |unit| self.confirmed(self.chat.confirm(unit, key.clone(), t.clone(), workriver_chat::Confirm::Handed)))?;
                    }
                    How::Done(other) => tracing::warn!(agent = %agent, %action, ?other, "a delivery's outcome that is not a prompt's"),
                    How::NotWritten(_) => self.end_delivery(&side, &key, Reason::NotIssued)?,
                    How::InDoubt { gone } => self.end_delivery(&side, &key, if *gone { Reason::AgentGone } else { Reason::NoEcho })?,
                }
            }
            Notice::TurnEnded { turn, by_action, posts, .. } => {
                if let Some(key) = by_action.as_ref().and_then(ActionId::delivery_key) {
                    let side = self.delivery_side(agent, &key)?;
                    let t = Turn { agent: agent.clone(), generation, n: *turn };
                    self.b.write(&side, |unit| Ok::<_, Error>(self.chat.turn_ended(unit, t.clone(), Some(key.clone()), *posts)?))?;
                }
            }
            _ => {}
        }
        Ok(dead_close)
    }

    /// runtime.md 12.3's table, in the notice's writing unit, for a row of the notice's
    /// generation whose close is not accounted for.
    fn rule(&self, unit: &mut B::Unit<'_>, mut a: Agent, notice: &Notice) -> Result<(), Error> {
        use AgentState as S;
        match notice {
            // S2, the first report that the harness is up: X11 completes the launch, unless a
            // close is owed (a fenced launch is never completed). Then S2 as for any state.
            Notice::State { state, turn, session, runs_model, runs_version } => {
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
            // S2 `stopped`: with a close owed the row is known dead and the close follows
            // 12.2's sweep (`Swept` records it); a row `starting`: X11 fails the launch; a
            // running row becomes `stopped`.
            Notice::Stopped { reason } => {
                if a.close_owed() {
                    if a.state != S::Stopped {
                        a.state = S::Stopped;
                        a.state_since = SystemTime::now();
                        self.b.update_agent(O, unit, &a)?;
                    }
                } else if a.state == S::Starting {
                    let why = reason.clone().unwrap_or_else(|| "the harness did not come up".to_string());
                    self.settle_launch(unit, a, Err(why))?;
                } else if running(&a) {
                    a.state = S::Stopped;
                    a.state_since = SystemTime::now();
                    self.b.update_agent(O, unit, &a)?;
                    self.tell(unit, &a, &format!("Agent {} ({}) stopped: its harness exited.", a.name, a.id))?;
                }
            }
            // S2 `quota`: a row idle, working or blocked becomes `waiting_quota` and one
            // message goes; a row already `waiting_quota` takes `quota_until` and the harness
            // columns from the later notice and posts nothing.
            Notice::Quota { until } => {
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
            // S5 `busy`: nothing; the sidecar keeps the prompt.
            Notice::Busy { .. } => {}
            // S5 `outcome`: the row's `turn` and `working`, only when a prompt's outcome names
            // a turn above the row's; the receipt is X7's (after this unit). Another action's
            // outcome is `inputs`' evidence.
            Notice::Outcome { action, how } => {
                if action.delivery_key().is_none() {
                    let g = a.generation;
                    self.others.evidence(unit, &a.id, g, notice)?;
                }
                if let How::Done(Done::Prompted { turn }) = how
                    && a.state.running()
                    && *turn > a.turn
                {
                    a.turn = *turn;
                    a.state = S::Working;
                    a.state_since = SystemTime::now();
                    self.b.update_agent(O, unit, &a)?;
                }
            }
            // S6 `turn_ended`: `turn` upward only; `idle` only when that turn is not below the
            // row's and the row is working or blocked. Its evidence goes on whatever the row.
            Notice::TurnEnded { turn, .. } => {
                let g = a.generation;
                self.others.evidence(unit, &a.id, g, notice)?;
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
            Notice::Closed { outcome } => {
                let g = a.generation;
                self.closed_in(unit, a, g, outcome)?;
            }
        }
        Ok(())
    }

    /// Whether the receipt of `key` on `side` names this agent and generation.
    fn receipt_targets(&self, side: &Side, key: &DeliveryKey, agent: &AgentId, generation: u32) -> Result<bool, Error> {
        self.b.read(|view| Ok::<_, Error>(self.chat.in_progress(view, side)?.into_iter().find(|d| &d.key == key).is_none_or(|d| d.receipt.target == Some((agent.clone(), generation)))))
    }

    /// A confirmation chat refused (the receipt is another turn's, or final) is logged: it is
    /// evidence the receipt does not take. A fault of the store is a fault.
    fn confirmed(&self, r: Result<(), workriver_chat::Error>) -> Result<(), Error> {
        match r {
            Ok(()) => Ok(()),
            Err(workriver_chat::Error::Refused(why)) => {
                tracing::info!(%why, "an echo confirms nothing");
                Ok(())
            }
            Err(workriver_chat::Error::Fault(f)) => Err(f.into()),
        }
    }

    /// A delivery in progress ends without a confirmation, in its side's unit.
    fn end_delivery(&self, side: &Side, key: &DeliveryKey, reason: Reason) -> Result<(), Error> {
        self.b.write(side, |unit| {
            if matches!(reason, Reason::NoEcho | Reason::AgentGone) {
                self.chat.reconciling(unit, key.clone())?;
            }
            Ok::<_, Error>(self.chat.end_unconfirmed(unit, key.clone(), reason)?)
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
    /// with no close owed: a spawn that could not start, or a child that exited first. A
    /// missing harness's row is updated with it.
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
            // Known dead: claimable as a stopped row is.
            now.state = AgentState::Stopped;
            new_generation(self.b, unit, now)?;
            Ok::<_, Error>(true)
        })
    }

    /// Observed dead (12.2): a running or lost row of that generation becomes `stopped`.
    /// Whether a close of it is owed: the consumer then starts its marker sweep, and `Swept`
    /// records the close (nobody is told it stopped: the close says what it found).
    fn dead(&self, id: &AgentId, generation: u32) -> Result<bool, Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation || !running(&a) || a.accounted() {
                return Ok(false);
            }
            a.state = AgentState::Stopped;
            a.state_since = SystemTime::now();
            self.b.update_agent(O, unit, &a)?;
            if a.close_owed() {
                return Ok(true);
            }
            self.tell(unit, &a, &format!("Agent {} ({}) stopped: its process is gone.", a.name, a.id))?;
            Ok::<_, Error>(false)
        })
    }

    /// Observed "not known" (12.2): a running row of that generation becomes `lost`; a row
    /// already `lost` stays. Never `idle` or `working`.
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

    /// A close of `generation` known done (the generation never ran, or it is known dead):
    /// `closed` with its outcome, in its own unit.
    fn account(&self, id: &AgentId, generation: u32, outcome: &CloseOutcome) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            self.closed_in(unit, a, generation, outcome).map(drop)
        })
    }

    /// S7 in the caller's unit: `closed`, its outcome, its tokens ended, once per generation
    /// (an earlier generation's outcome in the row does not count). A close nobody accepted
    /// (the sidecar's own `closed`) is written as workriver's, its fence with it (N2 confirms a
    /// close by hand).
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

    /// The agents a pass goes over (runtime.md 12.1 item 4): this machine's agents whose
    /// close is not accounted for, and every agent with a delivery in progress on a side this
    /// machine answers for, even after its close was accounted for, in one view. Only their
    /// ids are read: each row is read in that agent's own step, which leaves an agent of
    /// another machine alone, so one row that cannot be read is that agent's failure.
    fn pass_agents(&self) -> Result<Vec<AgentId>, Error> {
        self.b.read(|view| {
            let mut ids = self.b.open(O, view, self.me())?;
            for side in self.sides(view)? {
                for d in self.chat.in_progress(view, &side)? {
                    if let Some((who, _)) = d.receipt.target
                        && !ids.contains(&who)
                    {
                        ids.push(who);
                    }
                }
            }
            Ok::<_, Error>(ids)
        })
    }
}
