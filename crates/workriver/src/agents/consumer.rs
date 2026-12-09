//! The daemon's one consumer (runtime.md 12.1 item 4): it takes the events of the daemon's
//! one queue one at a time. It is the only writer of what a sidecar says is so, the only one
//! that binds a connection, publishes and spawns.
//!
//! What a bound sidecar says goes two ways: what it says of the agent (runtime.md 12.3's
//! table, `Agents::rule_in`) and what it states of a delivery, an `entry`, which the
//! delivery module records ([`seam::statement`], `Deliveries::stated`; delivery.md R6). A
//! frame that is an event row is one unit with the agent's event position (sidecar.md 3.5),
//! a position in one file of one generation (the file's identity is in every `hello`),
//! written in that unit and applied only above it; an `entry` is no event row and moves no
//! position. A position that names another file is at this file's start; nothing resets a
//! position. A live frame of a generation the row has left ends its binding, before any
//! other exit and in every unit that moves a position; one after that generation's close is
//! accounted for only moves the position.
//!
//! What is given to a sidecar (delivery.md R2): at its `hello`, every delivery of the agent
//! not ended, in one `give`; after a commit that wrote or voided a delivery
//! ([`Event::Give`]), that one, to the agent's bound sidecar. A close of a start known dead
//! with no sidecar bound is asked of the machine service as a sweep under the close's id,
//! and its report records the close `effect` (R8).
//!
//! A frame that cannot be applied yet is held, and the frames of its connection after it
//! are held behind it, in order: the next pass ("rows changed", which every commit of the
//! store's owners gives) tries them again. A connection with [`SHARE`] held is hung up: its
//! sidecar says `hello` again and sends from the positions, which did not move. Every binding
//! ends once, under its cause: normally (its connection's end, or a new `hello` that replaced
//! it), or on a report, by a failure or a panic; one that ends on the same report of the same
//! file three times in a row has that report passed over (`agent_stuck`, a row the daemon's
//! start keeps).
//!
//! [`Consumer::handle`] is a plain function of one event; the daemon's thread
//! ([`super::Daemon`]) is a loop around it, and the tests are the queue. Its memory is no
//! record (runtime.md 12.1, the same list): per agent, its binding (the connection, the
//! generation and the binding's file) and the frames held for it; the child it holds for the
//! row's generation or a spawn under way; a launch failure not yet written (a child's exit).
//! The connections' map. The generations it found `starting` when it began and the agents
//! whose row it could not read then. The action ids of the sweeps it asked. The report it is
//! applying. A consumer begun again reads the rows and observes first.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, SystemTime};

use workriver_sidecar::protocol::{FromDaemon, Hello, Live};

use super::*;

/// The connection bound for an agent, and its generation.
#[derive(Clone, Debug)]
struct Binding {
    conn: Conn,
    generation: u32,
    /// The identity of the file its sidecar writes: its `seq`s are positions in it.
    file: String,
}

/// One agent's entry in the consumer's memory (runtime.md 12.1 item 4).
#[derive(Debug, Default)]
struct Entry {
    bound: Option<Binding>,
    /// Frames of the bound connection whose entry waits for a record that is not there (the
    /// first) and those that came after it, in order.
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
    /// A record the entry needs is not there ([`delivery::Error::NotYet`], which names it):
    /// its unit rolled back; it is tried again when the store changes.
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

/// The daemon's one consumer.
#[derive(Debug, Default)]
pub struct Consumer {
    agents: HashMap<AgentId, Entry>,
    /// Which agent each bound connection is: only the consumer writes it.
    conns: HashMap<Conn, AgentId>,
    /// The generations found `starting` when it began: an earlier consumer may have spawned
    /// them, so each is observed before any spawn (runtime.md 12.2).
    unsure: HashSet<(AgentId, u32)>,
    /// The agents whose row it could not read when it began.
    unreadable: HashSet<AgentId>,
    /// The report of a bound sidecar it is applying now: the agent, its generation, its file
    /// and the report's `seq`. A panic of its handling is counted on it
    /// ([`Consumer::panicked`]).
    applying: Option<(AgentId, u32, String, u64)>,
    /// The generations met `starting` in this consumer's life, whose launch timer it asked for
    /// (sidecar.md 2.7: once per generation, when first met).
    met: HashSet<(AgentId, u32)>,
    /// The sweeps asked whose `Swept` has not come back: not asked again meanwhile (its one
    /// end comes, sidecar.md 6.0 B7).
    asked: HashSet<String>,
    /// The sweeps whose last `Swept` failed, and when: each is asked again only after the
    /// pause ([`PASS_AGAIN`], sidecar.md 14.1.2 W5), whatever pass comes before it.
    failed_sweeps: HashMap<String, std::time::Instant>,
    /// A sweep was held back for its pause in this handling: a pass comes again.
    held_back: bool,
}

impl Consumer {
    /// A consumer begun as at the daemon's start (runtime.md 12.7): it reads the rows of the
    /// agents whose close is not accounted for, takes every `starting` generation as one to
    /// observe before any spawn, observes each, and runs a pass.
    pub fn begin<B>(ag: &Agents<'_, B>) -> Result<(Consumer, Handled), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let ids = ag.b.read(|view| Ok::<_, Error>(ag.b.open(O, view, ag.me())?))?;
        let mut c = Consumer::default();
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
        for id in &read {
            let r = c.observe(ag, id, &mut out);
            c.failed(ag, id, r, &mut out);
        }
        c.pass(ag, &mut out);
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
        match event {
            Event::Connected { conn, agent, generation, hello } => {
                let r = self.connected(ag, conn, &agent, generation, &hello, &mut out);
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
                let r = self.frame(ag, &agent, frame);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Disconnected { conn } => {
                let Some(agent) = self.conns.remove(&conn) else { return out };
                let Some(e) = self.agents.get_mut(&agent).filter(|e| e.bound.as_ref().map(|b| b.conn) == Some(conn)) else { return out };
                e.bound = None;
                e.held.clear();
                self.ended_normally(ag, &agent);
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
                    // A child it does not hold (spawned before a consumer's panic): observed
                    // when the generation is the row's and no sidecar is bound.
                    let r = match self.read(ag, &agent) {
                        Ok(Some(a)) if a.generation == generation && !a.accounted() => self.observe(ag, &agent, &mut out),
                        Ok(_) => Ok(()),
                        Err(e) => Err(Step::Failed(e)),
                    };
                    self.failed(ag, &agent, r, &mut out);
                }
                self.retire(ag, &agent);
            }
            Event::Changed => self.pass(ag, &mut out),
            Event::Look { agent } => {
                let r = if self.bound(&agent).is_some() { self.release(ag, &agent) } else { self.observe(ag, &agent, &mut out) };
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
                // and the next pass asks for it again, as a close not ended is of a
                // start not accounted for (one execution per action id is the runtime's,
                // sidecar.md 6.0 B4).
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
                    return out;
                }
                let Some((agent, generation)) = s.of.clone() else {
                    // A user's sweep: `inputs`' to settle by its action id (its slice).
                    tracing::info!(action = %s.action, "a user's sweep completed");
                    return out;
                };
                let r = self.swept(ag, &agent, generation, &s);
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            Event::Give { thing } => self.give(ag, &thing, &mut out),
        }
        out
    }

    /// A committed unit wrote or voided the delivery of `thing` (delivery.md R2): given to its
    /// agent's bound sidecar; with none bound, nothing (its next `hello` gives it). A failure
    /// ends the binding, so the `hello` that follows gives it.
    fn give<B>(&mut self, ag: &Agents<'_, B>, thing: &ThingId, out: &mut Handled)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let agent = match ag.b.read(|view| ag.delivery.delivery(view, thing)) {
            Ok(Some(d)) => d.agent,
            Ok(None) => return,
            Err(e) => {
                tracing::warn!(%thing, error = %e, "a delivery to give could not be read");
                out.failures.push(format!("the give of {thing}: {e}"));
                return;
            }
        };
        let Some((conn, _)) = self.bound(&agent) else { return };
        match ag.b.read(|view| ag.delivery.given_one(view, thing)) {
            Ok(Some((_, g))) => {
                ag.runtime.publish(conn, seam::give(&[g]));
            }
            Ok(None) => {}
            Err(e) => self.failed(ag, &agent, Err(e.into()), out),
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
                tracing::info!(agent = %agent, what, "an entry waits for a record that is not there");
                return;
            }
            Err(Step::Failed(e)) => e,
        };
        tracing::warn!(agent = %agent, error = %e, "an event of the agent failed; its binding is ended and it is observed again");
        out.failures.push(format!("{agent}: {e}"));
        let entry = self.entry(agent);
        let ended_on = entry.bound.as_ref().zip(entry.held.front()).and_then(|(b, f)| Some((b.generation, b.file.clone(), seam::position(f)?)));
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
        let r = ag.b.write(|unit| {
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
        let r = ag.b.write(|unit| {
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
    /// `refused`, the connection closed, nothing bound, nothing given, the row left as the
    /// observation says). Otherwise it binds its connection, in one unit with what it says of
    /// the agent (whether its harness can be used: what a `hello` states is what holds,
    /// sidecar.md 8.2); then one `give` of every delivery of the agent not ended (delivery.md
    /// R2) and `events` from the position in this file (0 when it names another: no position
    /// is written here). A later `hello` of the agent,
    /// once taken, ends the binding of an earlier connection, normally; one that fails before
    /// it is taken ends its own connection only (a failure in `out`, no binding's end).
    #[allow(clippy::too_many_arguments)]
    fn connected<B>(&mut self, ag: &Agents<'_, B>, conn: Conn, id: &AgentId, generation: u32, hello: &Hello, out: &mut Handled) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if !SPEAKS.contains(&hello.protocol) {
            tracing::info!(agent = %id, generation, protocol = hello.protocol, "a hello of a protocol this daemon does not speak is refused");
            ag.runtime.publish(conn, FromDaemon::Refused { reason: "protocol".into() });
            ag.runtime.hang_up(conn);
            return Ok(());
        }
        let taken = ag.b.write(|unit| {
            let Some(mut a) = ag.b.agent(O, B::view(unit), id)? else { return Ok(Err(format!("no agent {id} here"))) };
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
                // sidecar.md 8.2: what a `hello` states of the note is what holds (decision
                // 182). Stated: the fact is set as `unusable` sets it, kept when already set,
                // so a lost connection tells nobody twice. Not stated: it is emptied.
                match &hello.unusable {
                    Some(reason) => ag.unusable(unit, &mut a, reason)?,
                    None => usable(&mut a),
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
        let given = ag.b.read(|view| Ok::<_, Step>((ag.delivery.given(view, id)?, at(ag, view, &a.id, generation, &hello.file)?)));
        let (given, after) = match given {
            Ok(x) => x,
            Err(e) => {
                ag.runtime.hang_up(conn);
                return Err(e);
            }
        };
        self.entry(id).bound = Some(Binding { conn, generation, file: hello.file.clone() });
        self.conns.insert(conn, id.clone());
        ag.runtime.publish(conn, seam::give(&given));
        // sidecar.md 3.5: the cursor is always given, from its position; a report three bindings ended on is passed over when it comes
        // ([`Consumer::apply`]), so a close is taken and its outcome applied all the same.
        ag.runtime.publish(conn, FromDaemon::Events { after });
        Ok(())
    }

    /// One frame of `id`'s bound connection, in order behind any held.
    fn frame<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, frame: Decoded<ToDaemon>) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let e = self.entry(id);
        let waiting = !e.held.is_empty();
        if e.held.len() >= SHARE {
            return Err(Step::Failed(Error::Invalid(format!("{SHARE} frames held behind one that waits for a record that is not there").into())));
        }
        e.held.push_back(frame);
        if waiting {
            return Ok(());
        }
        self.release(ag, id)
    }

    /// Applies the held frames of `id`'s bound connection, in order, until one waits.
    fn release<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        while let Some(frame) = self.entry(id).held.front().cloned() {
            let Some(b) = self.agents.get(id).and_then(|e| e.bound.clone()) else { return Ok(()) };
            self.applying = seam::position(&frame).map(|s| (id.clone(), b.generation, b.file.clone(), s));
            let applied = self.apply(ag, id, b.generation, &b.file, &frame);
            self.applying = None;
            applied?;
            self.entry(id).held.pop_front();
        }
        Ok(())
    }

    /// One frame of `id`'s `generation` in `file`, from its bound sidecar: what it says of
    /// the agent (12.3), what it states of a delivery (an `entry`, delivery.md R6) and its
    /// position, in one unit. A frame is applied only above the position (sidecar.md 3.5): a
    /// position that names another file is at this one's start; an `entry` has none and moves
    /// none. A frame of a generation the row has left is refused and the binding ends, before
    /// any other exit and in the unit that writes; one after the close is accounted for is
    /// evidence of nothing of the agent, and what it states of a delivery is taken as any
    /// other (R6). The report three bindings in a row ended on is passed over: not applied,
    /// the position moved past it.
    fn apply<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, file: &str, frame: &Decoded<ToDaemon>) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let seq = seam::position(frame);
        let Some(a) = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))? else { return Ok(()) };
        let left = || Step::Failed(Error::Invalid(format!("a frame of generation {generation} of agent {id}, which is not its present one").into()));
        // permissions.md 7.1 and runtime.md 12.3: whether the row is still of this
        // generation, read where it is used. A frame of another fails.
        let present = |view: &B::View<'_>| -> Result<bool, Step> {
            if ag.row(view, id)?.generation == generation { Ok(true) } else { Err(left()) }
        };
        let applied = |view: &B::View<'_>| -> Result<bool, Fault> {
            Ok(match seq {
                Some(s) => s <= at(ag, view, id, generation, file)?,
                None => false,
            })
        };
        let moved = |unit: &mut B::Unit<'_>| -> Result<(), Step> {
            if !present(B::view(unit))? {
                return Ok(());
            }
            match seq {
                Some(s) if at(ag, B::view(unit), id, generation, file)? < s => {
                    Ok(ag.b.put_position(O, unit, id, &Position { generation, file: file.to_string(), seq: s })?)
                }
                _ => Ok(()),
            }
        };
        if a.generation != generation {
            return Err(left());
        }
        if let Some(s) = seq
            && ag.b.read(|view| Ok::<_, Error>(ag.b.stuck(O, view, id)?))?.is_some_and(|st| st.holds(file, generation, s))
        {
            tracing::warn!(agent = %id, generation, seq = s, "a report of the agent's sidecar is passed over: three bindings ended on it");
            ag.b.write(|unit| moved(unit))?;
            return Ok(());
        }
        if ag.b.read(|view| Ok::<_, Error>(applied(view)?))? {
            return Ok(());
        }
        let known = match frame {
            Decoded::Known(f) => Some(f),
            Decoded::Unknown { method, .. } => {
                tracing::info!(agent = %id, method, "a frame the daemon cannot read moves the position only");
                None
            }
        };
        let statement = known.and_then(seam::statement);
        ag.b.write(|unit| {
            if applied(B::view(unit))? {
                return Ok(());
            }
            present(B::view(unit))?;
            // What it says of the agent is evidence only before that generation's close is
            // accounted for (permissions.md 7.1); an `entry` is taken whatever start made it,
            // and R6 alone answers it.
            if let Some(f) = known
                && !ag.row(B::view(unit), id)?.accounted()
            {
                ag.rule_in(unit, id, generation, f)?;
            }
            if let Some(st) = &statement {
                ag.delivery.stated(unit, id, st)?;
            }
            moved(unit)?;
            Ok::<_, Step>(())
        })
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

    /// "Rows changed" (runtime.md 12.1 item 4): the frames held are tried again; `agents`'
    /// reactions (a claim among them checks its conditions in its own unit, `may_claim`); then
    /// each agent's step.
    fn pass<B>(&mut self, ag: &Agents<'_, B>, out: &mut Handled)
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let waiting: Vec<AgentId> = self.agents.iter().filter(|(_, e)| !e.held.is_empty()).map(|(a, _)| a.clone()).collect();
        for id in waiting {
            let r = self.release(ag, &id);
            self.failed(ag, &id, r, out);
        }
        let failed_before = out.failures.len();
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
            ("close a stopped team's agents", targets(ag.close_for_stopped(&ids), out)),
            ("recover", targets(ag.recover(), out)),
            ("start the managers", targets(ag.start_managers(), out)),
            ("stop the managers", targets(ag.stop_managers(false), out)),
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

    /// What the pass owes one agent: the spawn of a claim; for a start known dead with no
    /// sidecar bound, each close of the agent not ended asked of the machine service as a
    /// sweep under the close's id (delivery.md R8). A claim whose close arrived before it was
    /// spawned never ran: it is known dead at once (12.2).
    fn step<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if a.machine.as_ref() != Some(ag.me()) || self.bound(id).is_some_and(|(_, g)| g == a.generation) {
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
        if matches!(a.state, AgentState::Stopped | AgentState::Closed) {
            for c in ag.b.read(|view| Ok::<_, Error>(delivery::closes_open(ag.b, view, id)?))? {
                let generation = c.generation.ok_or_else(|| Error::Fault(Fault::new(FaultKind::Broken, format!("the close {} names no start", c.thing))))?;
                self.ask(ag, ActionId(delivery::close_id(&c.thing)), SweepTarget::Marker { agent: id.clone(), generation });
            }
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
    /// what follows. A death writes nothing of a delivery (runtime.md 12.4).
    fn observe<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if self.bound(id).is_some() {
            return Ok(());
        }
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if a.machine.as_ref() != Some(ag.me()) {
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

    /// A dead start's marker was swept for a close (R8): in one unit, the close the sweep's
    /// action id names takes `effect` if it was not ended, and then, if that start is the
    /// row's, the agent's row is closed with what the sweep found and every other close of
    /// that start ends `effect` with it. A sweep that ends no close changes nothing.
    fn swept<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, s: &Swept) -> Result<(), Step>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(thing) = delivery::thing_of(&s.action.0) else { return Ok(()) };
        if ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))?.is_none() {
            return Ok(());
        }
        let outcome = s.as_close();
        ag.b.write(|unit| {
            if ag.delivery.swept(unit, id, &thing)? {
                let a = ag.row(B::view(unit), id)?;
                ag.closed_in(unit, a, g, &outcome)?;
            }
            Ok::<_, Step>(())
        })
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
        let Some(a) = a.filter(|a| a.state == AgentState::Starting && a.generation == g && !a.accounted() && a.machine.as_ref() == Some(ag.me()) && !failed) else {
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
        let launch = ag.b.write(|unit| {
            let view = B::view(unit);
            let now = ag.row(view, id)?;
            if now.state != AgentState::Starting || now.generation != g || closes(ag.b, view, &now)?.closed() || ag.team_stopped(view, &now)? {
                return Ok(None);
            }
            let start = now.start.clone().expect("a starting row was claimed: only a row at generation 0 has no start (checked at its read)");
            let harness_path = ag.b.harnesses(O, view, ag.me())?.into_iter().find(|h| h.harness == start.harness).and_then(|h| h.path);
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
                harness: start.harness,
                harness_path,
                model: start.model,
                dir: start.dir,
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
    fn exited<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, error: Option<String>, out: &mut Handled) -> Result<(), Step>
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
        self.observe(ag, id, out)
    }
}

/// A reaction's targets: each one's failure is reported.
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
/// The protocol versions this daemon speaks (sidecar.md 3.2).
const SPEAKS: &[u32] = &[workriver_sidecar::protocol::PROTOCOL];

/// `id`'s position in `file` of `generation`: 0 when the row names another generation or
/// another file (that one's start; sidecar.md 3.5).
fn at<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore>(ag: &Agents<'_, B>, view: &B::View<'_>, id: &AgentId, generation: u32, file: &str) -> Result<u64, Fault> {
    Ok(ag.b.position(O, view, id)?.map_or(0, |p| p.in_file(generation, file)))
}

/// The one record of a generation's death (runtime.md 12.2, 12.4) on its row: `stopped`.
fn stopped(a: &mut Agent) {
    if a.state != AgentState::Stopped {
        a.state = AgentState::Stopped;
        a.state_since = crate::ids::now();
    }
}

fn running(a: &Agent) -> bool {
    a.state.running() || a.state == AgentState::Lost
}

/// The reason `unusable` gives when the harness is out of quota (sidecar.md 8.2).
const QUOTA: &str = "quota";

/// S2 `usable`, and a `hello` that does not state the fact (runtime.md 6): emptied. An idle
/// agent's idle period counts from here, so its reminders count from when its harness can be
/// used again.
fn usable(a: &mut Agent) {
    if a.unusable_reason.take().is_some() {
        a.unusable_since = None;
        if a.state == AgentState::Idle {
            a.state_since = crate::ids::now();
        }
    }
}

impl<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> Agents<'_, B> {
    /// What a frame of `generation`'s sidecar says of the agent (runtime.md 12.3), in the
    /// caller's unit of the agent's machine, for a row of that generation whose close is not
    /// accounted for.
    /// Every arm is idempotent: a frame applied again changes nothing more.
    fn rule_in(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, f: &ToDaemon) -> Result<(), Error> {
        use AgentState as S;
        if !matches!(f, ToDaemon::State { .. } | ToDaemon::Stopped { .. } | ToDaemon::Unusable { .. } | ToDaemon::Usable { .. } | ToDaemon::TurnEnded { .. } | ToDaemon::Closed { .. }) {
            return Ok(());
        }
        {
            let mut a = self.row(B::view(unit), agent)?;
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
                        stopped(&mut a);
                        self.b.update_agent(O, unit, &a)?;
                        if !owed {
                            self.tell(unit, &a, &format!("Agent {} ({}) stopped: its harness exited.", a.name, a.id))?;
                        }
                    }
                }
                // S2 `unusable` and `usable`, on a row idle, working or blocked: the fact beside
                // the state is set or emptied; the state is not touched.
                ToDaemon::Unusable { reason, .. } if a.state.running() => {
                    let was = a.clone();
                    self.unusable(unit, &mut a, reason)?;
                    if a != was {
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
                ToDaemon::Usable { .. } if a.state.running() => {
                    let was = a.clone();
                    usable(&mut a);
                    if a != was {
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

    /// S2 `unusable`, and a `hello` that states it (runtime.md 6): its harness cannot be used
    /// now, for `reason`; kept, not moved, when already set with that reason. For `quota`, the
    /// harness row's `quota_seen_at`, and one message when the quota's fact is set (X9). The
    /// caller writes the row.
    fn unusable(&self, unit: &mut B::Unit<'_>, a: &mut Agent, reason: &str) -> Result<(), Error> {
        let was = a.unusable_reason.replace(reason.to_string());
        if was.as_deref() == Some(reason) {
            return Ok(());
        }
        a.unusable_since = Some(crate::ids::now());
        if reason == QUOTA {
            // Its launch read the harness's path from this machine's row of it, and rows are
            // never removed: a running agent with no harness, or a harness with no row here, is
            // a store that is not what this code holds it to be.
            let h = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| a.start.as_ref().map(|s| &s.harness) == Some(&h.harness));
            let h = h.ok_or_else(|| Error::Fault(Fault::new(FaultKind::Broken, format!("agent {} reports its harness {:?} out of quota, and this machine has no row of it", a.id, a.start.as_ref().map(|s| &s.harness)))))?;
            self.b.put_harness(O, unit, &Harness { quota_seen_at: Some(crate::ids::now()), ..h })?;
            self.tell(unit, a, &format!("Agent {} ({}) cannot be used now: its harness is out of quota.", a.name, a.id))?;
        }
        Ok(())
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
                stopped(&mut a);
                a.start_error = Some(why.clone());
                self.b.update_agent(O, unit, &a)?;
                self.tell(unit, &a, &format!("Agent {} ({}) could not start: {why}", a.name, a.id))?;
            }
        }
        if a.role == Role::Teamlead
            && let Some(i) = &a.intent
        {
            work::launched(self.b, unit, me, i, outcome.as_ref().map(|_| ()).map_err(String::as_str))?;
        }
        Ok(())
    }

    /// X11's failure, in its own unit, while the row is still `starting` for that generation
    /// with no close owed. A missing harness's row is updated with it. Returns the agents to
    /// tell `more`.
    fn fail_launch(&self, id: &AgentId, generation: u32, why: &str, missing: bool) -> Result<(), Error> {
        self.b.write(|unit| {
            let a = self.row(B::view(unit), id)?;
            if a.state != AgentState::Starting || a.generation != generation || closes(self.b, B::view(unit), &a)?.closed() {
                return Ok(());
            }
            if missing && let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| a.start.as_ref().map(|s| &s.harness) == Some(&h.harness)) {
                self.b.put_harness(O, unit, &Harness { path: None, version: None, seen_at: crate::ids::now(), ..h })?;
            }
            self.settle_launch(unit, a, Err(why.to_string()))
        })
    }

    /// A `starting` generation observed dead with no close owed: a new generation is claimed,
    /// in a unit that finds the row still that claim (12.4). Whether it was claimed.
    fn reclaim(&self, id: &AgentId, generation: u32) -> Result<bool, Error> {
        self.b.write(|unit| {
            let mut now = self.row(B::view(unit), id)?;
            if now.state != AgentState::Starting || now.generation != generation || closes(self.b, B::view(unit), &now)?.closed() {
                return Ok(false);
            }
            now.state = AgentState::Stopped;
            new_generation(self.b, unit, now)?;
            Ok::<_, Error>(true)
        })
    }

    /// Observed dead (12.2), recorded from any state: a running or lost row
    /// of that generation becomes `stopped`, and so does one `starting` whose close arrived
    /// (nothing of it will run); a launch with no close keeps `starting`, X11's to fail or
    /// 12.4's to claim again. It is told of unless a close is owed (the
    /// close says what it found).
    fn dead(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(|unit| {
            let mut a = self.row(B::view(unit), id)?;
            if a.generation != generation {
                return Ok(());
            }
            let closed = closes(self.b, B::view(unit), &a)?;
            let stop = !a.accounted() && (running(&a) || (a.state == AgentState::Starting && closed.closed()));
            if !stop {
                return Ok(());
            }
            stopped(&mut a);
            self.b.update_agent(O, unit, &a)?;
            if closed.owed() {
                return Ok(());
            }
            self.tell(unit, &a, &format!("Agent {} ({}) stopped: its process is gone.", a.name, a.id))
        })
    }

    /// A claim whose close arrived before it was spawned: nothing of it ran, so it is known
    /// dead at once (12.2) and its row becomes `stopped`; the close says what it found.
    fn never_ran(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(|unit| {
            let mut a = self.row(B::view(unit), id)?;
            if a.generation != generation || a.state != AgentState::Starting || !closes(self.b, B::view(unit), &a)?.closed() {
                return Ok(());
            }
            stopped(&mut a);
            self.b.update_agent(O, unit, &a)?;
            Ok::<_, Error>(())
        })
    }

    /// Observed "not known" (12.2): a running row of that generation becomes `lost`.
    fn lost(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(|unit| {
            let mut a = self.row(B::view(unit), id)?;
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
    /// once per generation, and every close of that start not ended `effect` (delivery.md
    /// R8). Who closed it is the close that arrived (none: workriver's, the sidecar's own
    /// `closed`).
    fn closed_in(&self, unit: &mut B::Unit<'_>, mut a: Agent, generation: u32, outcome: &CloseOutcome) -> Result<(), Error> {
        if a.generation != generation || a.accounted() {
            return Ok(());
        }
        a.closed_generation = Some(generation);
        if a.state != AgentState::Closed {
            a.state = AgentState::Closed;
            a.state_since = crate::ids::now();
        }
        a.close_outcome = Some(outcome.json());
        self.b.update_agent(O, unit, &a)?;
        self.delivery.start_over(unit, &a.id, generation)?;
        access::end(self.b, unit, &a.id, End::Closed)?;
        let left = outcome.alive.iter().chain(&outcome.unverifiable).map(|p| p.pid.to_string()).collect::<Vec<_>>();
        let text = if left.is_empty() { format!("Agent {} ({}) was closed.", a.name, a.id) } else { format!("Agent {} ({}) was closed; still there: {}.", a.name, a.id, left.join(", ")) };
        self.tell(unit, &a, &text)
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
