//! The daemon's one consumer (runtime.md 12.1 item 4): it takes the events of the daemon's
//! one queue one at a time. It is the only writer of what a sidecar says is so, the only one
//! that binds a connection, publishes and orders starts.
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
//! A frame is applied when it comes, in its connection's order. A report that
//! cannot be applied is a fault of ours: the failure is logged and ends its binding, the
//! position does not move, and nothing counts or skips it.
//!
//! [`Consumer::handle`] is a plain function of one event; the daemon's thread
//! ([`super::Daemon`]) is a loop around it, and the tests are the queue. Its memory is no
//! record (runtime.md 12.1, the same list): per agent, its binding (the connection, the
//! generation and the binding's file); the child it holds for the
//! row's generation or a spawn under way; a launch failure not yet written (a child's exit).
//! The connections' map. The generations it found `starting` when it began and the agents
//! whose row it could not read then. The action ids of the sweeps it asked. A consumer begun again reads the rows and observes first.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant, SystemTime};

use workriver_sidecar::protocol::{FromDaemon, Hello, Live, PROTOCOL};

use super::*;
use crate::work::Cause;

/// The connection bound for an agent, and its generation.
#[derive(Clone, Debug)]
struct Binding {
    conn: Conn,
    generation: u32,
    /// The identity of the file its sidecar writes: its `seq`s are positions in it.
    file: String,
    /// A hello with no state cannot receive even an empty give during a pause.
    waiting: bool,
}

/// One agent's entry in the consumer's memory (runtime.md 12.1 item 4).
#[derive(Debug, Default)]
struct Entry {
    bound: Option<Binding>,
    /// The sidecar child it holds, and its generation.
    child: Option<Child>,
    /// The generation it spawned in its life, whether or not its child still runs.
    spawned: Option<u32>,
    /// O2 is outstanding, or the machine signalled and we await the exit.
    ending: Option<u32>,
    /// Reads awaiting the machine's report on this connection (12.8).
    /// The generation and whether another look came before the report.
    looking: Option<(u32, bool)>,
    timing: Option<u32>,
    /// How this generation's launch failed, known to the consumer and not yet written.
    failed_launch: Option<FailedLaunch>,
}

impl Entry {
    /// Nothing of it is left to track.
    fn idle(&self) -> bool {
        self.bound.is_none() && self.child.is_none() && self.failed_launch.is_none()
    }
}

/// The exit can reach the queue before the spawn report. Only the one
/// outstanding spawn of this start can then be its parent.
#[derive(Clone, Copy, Debug)]
struct Child {
    generation: u32,
    id: Option<ChildId>,
}

/// A launch's failure the consumer knows of and has not written yet.
#[derive(Clone, Debug)]
struct FailedLaunch {
    generation: u32,
    why: Fail,
}

/// What a handling leaves for the daemon's loop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handled {
    /// The local machine's reports to put on the queue after this handling.
    pub reports: Vec<Event>,
    /// The agents whose deadline is (re)set: observe each again at [`OBSERVE_AGAIN`], for a
    /// step of the consumer's own that did not complete. Never after `NotKnown`: the runtime
    /// owes that look (sidecar.md 2.6).
    pub deadlines: Vec<AgentId>,
    /// The launch timers asked for, each with what is left by the time kept with the launch
    /// (sidecar.md 2.7: the time left reported by the machine): a generation met `starting` for
    /// the first time in this consumer's life, or one whose timer fired before its time. At
    /// each, [`Event::LaunchDue`].
    pub launches: Vec<(AgentId, u32, std::time::Duration)>,
    /// The launch deadlines whose handling failed: each comes again after the pause, until a
    /// read settles it (sidecar.md 2.7; an owed event is never dropped).
    pub launches_again: Vec<(AgentId, u32)>,
    /// The pass could not read its rows, or a reaction of its own failed: one more "rows
    /// changed" after a pause, coalesced with any already waiting.
    pub pass_again: bool,
    /// When the next idle reminder (X14), start again of a role (X10) or run of a schedule (X27)
    /// is due, if one is.
    pub remind_at: Option<SystemTime>,
    /// What failed in this handling (logged, and left for the next event).
    pub failures: Vec<String>,
    /// A look moved what an agent's line reads (page.md 5.3 rows 1 to 3, 8 and 9): the page is
    /// told (the kind `agents`).
    pub agents: bool,
    /// The looks asked of the queue's look timer, each after its wait: an agent whose lock is
    /// held, looked at again when its silence bound passes ([`looks::Saw::silent_in`]).
    pub looks: Vec<(AgentId, std::time::Duration)>,
}

/// The daemon's one consumer.
#[derive(Debug, Default)]
pub struct Consumer {
    /// The daemon sends reads to the machine. In a hand-driven test the
    /// local runtime puts the same reports on the test's queue.
    machine: Option<std::sync::mpsc::Sender<(MachineId, MachineOrder)>>,
    agents: HashMap<AgentId, Entry>,
    /// Which agent each bound connection is: only the consumer writes it.
    conns: HashMap<Conn, AgentId>,
    /// The generations found `starting` when it began: an earlier consumer may have spawned
    /// them, so each is observed before any spawn (runtime.md 12.2).
    unsure: HashSet<(AgentId, u32)>,
    /// Agents still to be read at this opening, including any whose first read failed.
    first_read: HashSet<AgentId>,
    /// Generations whose launch this consumer ordered or whose deadline
    /// reached it. A look lost with a link supplied no deadline.
    met: HashSet<(AgentId, u32)>,
    /// The sweeps asked whose `Swept` has not come back: not asked again meanwhile (its one
    /// end comes, sidecar.md 6.0 B7).
    asked: HashMap<String, MachineId>,
    /// The sweeps whose last `Swept` failed, and until when: each is asked again only once the
    /// pause ([`PASS_AGAIN`], sidecar.md 14.1.2 W5) has passed, whatever pass comes before it.
    failed_sweeps: HashMap<String, Instant>,
    /// A sweep was held back for its pause in this handling: a pass comes again.
    held_back: bool,
    // An opening stays due through a failed read. At a lift, bound
    // sidecars also need the deliveries withheld during the pause.
    openings: HashMap<MachineId, bool>,
    lifts: u64,
}

impl Consumer {
    /// A consumer begun as at the daemon's start (runtime.md 12.7): it reads the rows of the
    /// agents whose close is not accounted for, takes every `starting` generation as one to
    /// observe before any spawn, observes each, and runs a pass.
    pub fn begin<B>(ag: &Agents<'_, B>, now: Instant) -> Result<(Consumer, Handled), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        Self::begin_on(ag, now, None)
    }

    pub(super) fn begin_on<B>(ag: &Agents<'_, B>, now: Instant, machine: Option<std::sync::mpsc::Sender<(MachineId, MachineOrder)>>) -> Result<(Consumer, Handled), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let mut c = Consumer { machine, lifts: access::lifts(ag.b), ..Self::default() };
        let mut out = Handled::default();
        if access::older(ag.b).is_some() { return Ok((c, out)) }
        ag.resume_openings()?;
        for me in ag.connected_machines() {
            let here = projects::Here { me };
            let target = Agents { here: &here, ..*ag };
            c.opened(&target, target.pass_agents()?, now, &mut out);
        }
        c.pass(ag, now, &mut out);
        Ok((c, out))
    }

    /// At start-up or on a new link, a previous order may have been
    /// lost, acted on or still be running. Look before giving it again.
    fn opened<B>(&mut self, ag: &Agents<'_, B>, ids: Vec<AgentId>, now: Instant, out: &mut Handled)
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        self.met.retain(|(agent, _)| !ids.contains(agent));
        for id in ids {
            if self.bound(&id).is_some() { continue }
            let e = self.entry(&id);
            e.looking = None;
            e.timing = None;
            e.ending = None;
            e.child = None;
            e.spawned = None;
            self.first_read.insert(id.clone());
            let r = self.observe(ag, &id, now, out);
            self.failed(ag, &id, r, out);
        }
    }

    fn order<B: ChatStore>(&self, ag: &Agents<'_, B>, target: &MachineId, order: MachineOrder, out: &mut Handled) {
        if let Some(machine) = &self.machine {
            machine.send((target.clone(), order)).expect("the machine receives until the consumer ends");
        } else {
            ag.runtime.order(order, &mut out.reports);
        }
    }

    /// The connection bound now for `agent`, and its generation.
    pub fn bound(&self, agent: &AgentId) -> Option<(Conn, u32)> {
        self.agents.get(agent).and_then(|e| e.bound.as_ref()).filter(|b| !b.waiting).map(|b| (b.conn, b.generation))
    }

    /// The agent `conn` is bound to now.
    pub(super) fn agent_on(&self, conn: Conn) -> Option<AgentId> {
        self.conns.get(&conn).cloned()
    }

    fn entry(&mut self, agent: &AgentId) -> &mut Entry {
        self.agents.entry(agent.clone()).or_default()
    }

    /// A start found on the first successful read may already have been ordered.
    fn read<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<Option<Agent>, Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let a = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))?;
        if let Some(a) = &a
            && self.first_read.remove(id)
            && a.state == AgentState::Starting
        {
            self.unsure.insert((id.clone(), a.generation));
        }
        Ok(a)
    }

    /// Handles one event of the daemon's one queue at `now`, the loop's time: the failed
    /// sweeps whose pause has passed by then may be asked again. A failure of a unit is that
    /// agent's: it is logged, the agent's binding is ended (runtime.md 12.3) and its deadline
    /// set.
    pub fn handle<B>(&mut self, ag: &Agents<'_, B>, event: Event, now: Instant) -> Handled
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        self.failed_sweeps.retain(|_, until| *until > now);
        let mut out = self.handle_one(ag, event, now);
        if std::mem::take(&mut self.held_back) {
            out.pass_again = true;
        }
        out
    }

    fn handle_one<B>(&mut self, ag: &Agents<'_, B>, event: Event, now: Instant) -> Handled
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let mut out = Handled::default();
        // The previous binding can no longer answer, even if the opening's
        // first database read fails and a later pass must give the order.
        if let Event::LinkOpened { machine } = &event {
            self.asked.retain(|_, m| m != machine);
            self.openings.insert(machine.clone(), false);
        }
        let pause = access::older(ag.b);
        if let Some(why) = &pause {
            // S1-S8 remain live. The next pass after removal looks again
            // and reads all the work owed, as at a link opening.
            match &event {
                Event::Connected { .. } | Event::OtherProtocol { .. } | Event::Frame { .. } | Event::Disconnected { .. } | Event::LinkLost { .. } => {}
                Event::Swept(_) | Event::Report { report: Report::Spawned(..) | Report::Killed(..), .. } => {
                    out.failures.push(why.to_string());
                    return out;
                }
                _ => return out,
            }
        } else if matches!(event, Event::Changed | Event::LinkOpened { .. }) && let Err(e) = ag.resume_openings() {
            tracing::warn!(error = %e, "a machine's restart put off by the pause was not taken up; it is tried again after a pause");
            out.failures.push(e.to_string());
            out.pass_again = true;
            return out;
        }
        match event {
            Event::Connected { conn, agent, generation, hello } => {
                let r = self.connected(ag, conn, &agent, generation, &hello, &mut out);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::OtherProtocol { conn, agent, generation, protocol } => {
                tracing::warn!(agent = %agent, generation, protocol, "a hello of another protocol is refused");
                let r = ag.other_protocol_said(&agent, generation, protocol);
                ag.runtime.publish(conn, FromDaemon::Refused { reason: "protocol".into() });
                ag.runtime.hang_up(conn);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Frame { conn, frame } => {
                let bound = self.conns.get(&conn).and_then(|a| Some((a.clone(), self.agents.get(a)?.bound.clone().filter(|b| b.conn == conn)?)));
                let Some((agent, b)) = bound else {
                    // Not the connection bound now: it changes nothing, and it is hung up.
                    tracing::info!(?conn, "a frame of a connection that is not bound now is dropped");
                    self.conns.remove(&conn);
                    ag.runtime.hang_up(conn);
                    return out;
                };
                let r = self.apply(ag, &agent, b.generation, &b.file, &frame).map(|up| {
                    // After the commit: the sidecar begins no message before it (3.4).
                    if let Some(seq) = up {
                        ag.runtime.publish(conn, FromDaemon::Recorded { seq });
                    }
                    if let ToDaemon::Head { background, .. } = frame {
                        out.agents |= ag.looks.background(&agent, b.generation, background);
                    }
                });
                self.failed(ag, &agent, r, &mut out);
            }
            Event::LinkOpened { .. } | Event::Changed => self.pass(ag, now, &mut out),
            Event::LinkLost { conn } | Event::Disconnected { conn } => {
                let lost = matches!(event, Event::LinkLost { .. });
                let Some(agent) = self.conns.remove(&conn) else { return out };
                if self.agents.get(&agent).and_then(|e| e.bound.as_ref()).is_none_or(|b| b.conn != conn) { return out }
                let bound = self.unbind(ag, &agent, &mut out).unwrap();
                let r = if lost || pause.is_some() { ag.lost(&agent, bound.generation) } else { self.observe(ag, &agent, now, &mut out) };
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            Event::ChildExited { agent, child, generation, error } => {
                let held = self.agents.get(&agent).and_then(|e| e.child);
                if held.is_some_and(|h| h.generation == generation && h.id.is_none_or(|id| id == child)) {
                    self.entry(&agent).child = None;
                    let r = self.exited(ag, &agent, generation, error, now, &mut out);
                    self.failed(ag, &agent, r, &mut out);
                } else if held.is_none() && self.bound(&agent).is_none() {
                    // A child it does not hold (spawned before a consumer's panic): observed
                    // when the generation is the row's and no sidecar is bound.
                    let r = match self.read(ag, &agent) {
                        Ok(Some(a)) if a.generation == generation && !a.accounted() => self.observe(ag, &agent, now, &mut out),
                        Ok(_) => Ok(()),
                        Err(e) => Err(e),
                    };
                    self.failed(ag, &agent, r, &mut out);
                }
                self.retire(ag, &agent);
            }
            Event::Look { agent } => {
                let r = self.observe(ag, &agent, now, &mut out);
                self.failed(ag, &agent, r, &mut out);
            }
            Event::LaunchDue { agent, generation } => {
                let r = self.read(ag, &agent).and_then(|row| {
                    if let Some(a) = row.filter(|a| a.generation == generation && a.state == AgentState::Starting)
                        && self.entry(&agent).timing.replace(generation) != Some(generation)
                    {
                        self.order(ag, a.on()?, MachineOrder::Deadline { agent: agent.clone(), generation }, &mut out);
                    }
                    Ok(())
                });
                if r.is_err() { out.launches_again.push((agent.clone(), generation)); }
                self.failed(ag, &agent, r, &mut out);
            }
            Event::Report { agent, generation, report } => {
                let timer = matches!(report, Report::Accepted { .. } | Report::KillDeferred { .. } | Report::Deadline { .. } | Report::Killed(..) | Report::Observed { left: Some(_), .. });
                let r = self.report(ag, &agent, generation, report, now, &mut out);
                if timer && r.is_err() { out.launches_again.push((agent.clone(), generation)); }
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            Event::Swept(s) => {
                // Its end came back: if it is not applied, the rows still say a sweep is owed
                // and the next pass asks for it again, as a close not ended is of a
                // start not accounted for (one execution per action id is the runtime's,
                // sidecar.md 6.0 B4).
                let machine = self.asked.remove(&s.action.0);
                if s.failed.is_some() {
                    self.failed_sweeps.insert(s.action.0.clone(), now + PASS_AGAIN);
                } else {
                    self.failed_sweeps.remove(&s.action.0);
                }
                if let Some(why) = &s.failed {
                    // A sweep that could not run to its end changes no row (sidecar.md 12.2):
                    // a pass again after the pause, which asks for it again while the rows owe
                    // it; the sweep before a spawn, the look again after the pause.
                    tracing::warn!(action = %s.action, why, "a sweep failed; the pass asks for it again after a pause");
                    out.pass_again = true;
                    if let Some((agent, g)) = s.action.launch_of() {
                        let entry = self.entry(&agent);
                        if entry.child.is_some_and(|c| c.generation == g && c.id.is_none()) {
                            entry.child = None;
                            entry.spawned = None;
                        }
                        out.deadlines.push(agent);
                    }
                    return out;
                }
                if s.action.launch_of().is_some() {
                    // Superseded on the machine. The current order owns its own result.
                    return out;
                }
                let Some((agent, generation)) = s.of.clone() else {
                    // A user's sweep (W30): its row confirmed with the machine's report.
                    let Some(machine) = machine else { return out };
                    let report = s.as_close();
                    if let Err(e) = ag.b.write(|unit| {
                        projects::registered(ag.b, B::view(unit), &machine)?;
                        Ok::<_, Error>(inputs::swept(ag.b, unit, &machine, &s.action, &report)?)
                    }) {
                        // The link retries the same result until this write commits.
                        if ag.runtime.machines().is_some() {
                            self.asked.insert(s.action.0.clone(), machine);
                        }
                        tracing::warn!(action = %s.action, error = %e, "a user's sweep's report was not recorded; the pass asks for it again");
                        out.failures.push(format!("a user's sweep {}: {e}", s.action));
                        out.pass_again = true;
                    }
                    return out;
                };
                let r = self.swept(ag, &agent, generation, &s);
                self.failed(ag, &agent, r, &mut out);
                self.retire(ag, &agent);
            }
            Event::Give { thing, agent } => self.give(ag, &thing, &agent, &mut out),
        }
        out
    }

    /// A committed unit wrote or voided the delivery of `thing` to `agent` (delivery.md R2):
    /// given to the agent's bound sidecar; with none bound, nothing (its next `hello` gives
    /// it). A failure ends the binding, so the `hello` that follows gives it.
    fn give<B>(&mut self, ag: &Agents<'_, B>, thing: &ThingId, agent: &AgentId, out: &mut Handled)
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some((conn, _)) = self.bound(agent) else { return };
        match ag.b.read(|view| Ok::<_, Error>(if ag.served(view, agent)? { ag.delivery.given_one(view, thing)? } else { None })) {
            Ok(Some(g)) => {
                ag.runtime.publish(conn, seam::give(&[g]));
            }
            Ok(None) => {}
            Err(e) => self.failed(ag, agent, Err(e), out),
        }
    }

    /// Lets go of what it keeps of `id` once there is nothing left to track and the agent's
    /// close is accounted for (or its row is gone).
    fn retire<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId)
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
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
        self.first_read.remove(id);
    }

    /// The binding of `agent` ends, and with it what its sidecar said runs in the background.
    fn unbind<B: ChatStore>(&mut self, ag: &Agents<'_, B>, agent: &AgentId, out: &mut Handled) -> Option<Binding> {
        let b = self.entry(agent).bound.take()?;
        out.agents |= ag.looks.background(agent, b.generation, None);
        Some(b)
    }

    /// A unit of `agent` failed: logged; its binding ended; its deadline set.
    fn failed<B>(&mut self, ag: &Agents<'_, B>, agent: &AgentId, r: Result<(), Error>, out: &mut Handled)
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Err(e) = r else { return };
        tracing::warn!(agent = %agent, error = %e, "an event of the agent failed; its binding is ended and it is observed again");
        out.failures.push(format!("{agent}: {e}"));
        if let Some(b) = self.unbind(ag, agent, out) {
            self.conns.remove(&b.conn);
            ag.runtime.hang_up(b.conn);
        }
        out.deadlines.push(agent.clone());
    }

    /// S1: a `hello` (of this daemon's protocol: another is an `OtherProtocol`, sidecar.md
    /// 3.2) binds its connection, in one unit with what it says of
    /// the agent (whether its harness can be used: what a `hello` states is what holds,
    /// sidecar.md 8.2); then one `give` of every delivery of the agent not ended (delivery.md
    /// R2) and `events` from the position in this file (0 when it names another). The first hello of
    /// a restart records that zero with the restart message. A later `hello` of the agent,
    /// once taken, ends the binding of an earlier connection, normally; one that fails before
    /// it is taken ends its own connection only (a failure in `out`, no binding's end).
    #[allow(clippy::too_many_arguments)]
    fn connected<B>(&mut self, ag: &Agents<'_, B>, conn: Conn, id: &AgentId, generation: u32, hello: &Hello, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let taken = access::reaching(ag.b, |unit| {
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
            let position = ag.b.position(O, B::view(unit), id)?;
            if position.as_ref().is_some_and(|p| hello.head < p.in_file(generation, &hello.file)) {
                return Ok(Ok(false));
            }
            // The first give must already contain this start's message. Even
            // before an event advances the position, its generation remembers it.
            if generation > 1 && position.is_none_or(|p| p.generation != generation) && access::older(ag.b).is_none() {
                ag.b.put_position(O, unit, id, &Position { generation, file: hello.file.clone(), seq: 0 })?;
                ag.restarted(unit, &a)?;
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
                    s2(&mut a, state, hello.turn, None);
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
            Ok::<_, Error>(Ok(true))
        });
        match taken {
            Ok(Ok(true)) => {}
            Ok(Ok(false)) => {
                tracing::warn!(agent = %id, generation, "this agent's file is older than what was stored from it");
                out.agents |= ag.looks.file_older(id, generation);
                ag.runtime.hang_up(conn);
                return Ok(());
            }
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
        if let Some(old) = self.entry(id).bound.take() {
            self.conns.remove(&old.conn);
            ag.runtime.hang_up(old.conn);
        }
        let binding = Binding { conn, generation, file: hello.file.clone(), waiting: hello.state.is_none() };
        self.entry(id).bound = Some(binding.clone());
        out.agents |= ag.looks.bound(id, generation, hello.background.clone());
        self.conns.insert(conn, id.clone());
        self.batch(ag, id, &binding, false, out)
    }

    /// S1 and the lift of a pause share the same check for a close owed
    /// before the first give. A running binding already has its cursor.
    fn batch<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, b: &Binding, lifting: bool, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let first = !lifting || b.waiting;
        let batch = access::reaching(ag.b, |unit| {
            let paused = access::older(ag.b).is_some();
            if paused && (lifting || b.waiting) || !ag.served(B::view(unit), id)? { return Ok(None) }
            if !paused { ag.close_if_stopped(unit, id)?; }
            let view = B::view(unit);
            let given = if paused { Vec::new() } else { ag.delivery.given(view, id)? };
            let after = first.then(|| at(ag, view, id, b.generation, &b.file)).transpose()?;
            let a = ag.row(view, id)?;
            let starting = lifting && a.state == AgentState::Starting;
            Ok::<_, Error>(Some((given, after, starting, ag.start_recorded(view, &a)?)))
        })?;
        let Some((given, after, starting, recorded)) = batch else { return Ok(()) };
        if first || !given.is_empty() {
            ag.runtime.publish(b.conn, seam::give(&given));
        }
        if let Some(after) = after {
            self.entry(id).bound.as_mut().unwrap().waiting = false;
            ag.runtime.publish(b.conn, FromDaemon::Events { after });
            // The one that followed the commit may be lost. The row and its closes say it, never
            // the position: that passes a `state` whose start a close owed left as it was.
            if recorded {
                ag.runtime.publish(b.conn, FromDaemon::Recorded { seq: after });
            }
        }
        if starting {
            // A timer or its answer can have arrived during the pause.
            // Ask for the time left on that same start.
            let e = self.entry(id);
            e.ending = None;
            e.timing = Some(b.generation);
            self.order(ag, ag.me(), MachineOrder::Deadline { agent: id.clone(), generation: b.generation }, out);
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
    /// other (R6).
    fn apply<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, file: &str, frame: &ToDaemon) -> Result<Option<u64>, Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        // sidecar.md 3.5: the position a frame that is an event row moves; none for `hello`,
        // `head` and `entry`.
        let seq = frame.seq();
        // The bound agent's row is there: one that is not is a fault, which ends the binding.
        let a = ag.b.read(|view| ag.row(view, id))?;
        let left = || Error::Invalid(format!("a frame of generation {generation} of agent {id}, which is not its present one").into());
        // permissions.md 7.1 and runtime.md 12.3: whether the row is still of this
        // generation, read where it is used. A frame of another fails.
        let present = |view: &B::View<'_>| -> Result<(), Error> {
            if ag.row(view, id)?.generation == generation { Ok(()) } else { Err(left()) }
        };
        let applied = |view: &B::View<'_>| -> Result<bool, Fault> {
            Ok(match seq {
                Some(s) => s <= at(ag, view, id, generation, file)?,
                None => false,
            })
        };
        let moved = |unit: &mut B::Unit<'_>| -> Result<(), Error> {
            present(B::view(unit))?;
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
        if ag.b.read(|view| Ok::<_, Error>(applied(view)?))? {
            return Ok(None);
        }
        let statement = seam::statement(frame);
        access::reaching(ag.b, |unit| {
            if applied(B::view(unit))? {
                return Ok(None);
            }
            present(B::view(unit))?;
            // Queued before its machine was removed: it writes nothing after.
            if !ag.served(B::view(unit), id)? {
                return Ok(None);
            }
            // A missing resume target (sidecar.md 5B.2) leaves the launch in progress.
            // Record this start's position while the row still names it, then claim
            // the fresh start in the same unit, without failing the team or notifying.
            if let ToDaemon::Stopped { no_session: true, .. } = frame
                && let Some((mut current, false)) = ag.live(unit, id, generation)?
                && current.state == AgentState::Starting
            {
                moved(unit)?;
                stopped(&mut current);
                current.session = None;
                // Like X10, this automatic start keeps the short-run count.
                let short_runs = current.short_runs;
                let mut claimed = new_generation(ag.b, unit, current)?;
                claimed.short_runs = short_runs;
                ag.b.update_agent(O, unit, &claimed)?;
                return Ok(None);
            }
            // What it says of the agent is evidence only before that generation's close is
            // accounted for (permissions.md 7.1: rule_in's arms ask `live`); an `entry` is
            // taken whatever start made it, and R6 alone answers it.
            ag.rule_in(unit, id, generation, frame)?;
            if let Some(st) = &statement && ag.delivery.stated(unit, id, st)?.is_some() {
                let machine = a.machine.as_ref().ok_or_else(|| broken(format!("agent {id} has no machine")))?;
                let m = projects::machine(ag.b, B::view(unit), machine)?.ok_or_else(|| broken(format!("no machine {machine}")))?;
                access::ahead(ag.b, unit, &m, "older.delivery", format!("an agent on {} holds a message this data does not have", m.name));
            }
            moved(unit)?;
            // The first `state` is the one with the session.
            Ok::<_, Error>(match frame {
                ToDaemon::State { seq, session: Some(_), .. } if ag.start_recorded(B::view(unit), &ag.row(B::view(unit), id)?)? => Some(*seq),
                _ => None,
            })
        })
    }

    /// The one place the consumer asks for a sweep: one asked whose `Swept` has not come is not
    /// asked again; one whose last `Swept` failed is held back until the pause has passed
    /// since, and a pass comes again for it.
    fn ask<B>(&mut self, ag: &Agents<'_, B>, machine: &MachineId, action: ActionId, target: SweepTarget, out: &mut Handled)
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if self.asked.contains_key(&action.0) {
            return;
        }
        if self.failed_sweeps.contains_key(&action.0) {
            self.held_back = true;
            return;
        }
        self.asked.insert(action.0.clone(), machine.clone());
        self.order(ag, machine, MachineOrder::Sweep(action, target, machine.to_string()), out);
    }

    fn user_sweeps<B>(&mut self, ag: &Agents<'_, B>, machine: &MachineId, out: &mut Handled)
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        match ag.b.read(|view| if projects::active(ag.b, view, machine)? { inputs::owed(ag.b, view, machine) } else { Ok(Vec::new()) }) {
            Ok(owed) => owed.into_iter().for_each(|(order, entries)| self.ask(ag, machine, order, SweepTarget::Processes(entries), out)),
            Err(e) => {
                tracing::warn!(%machine, error = %e, "the user's sweeps left for the next pass");
                out.failures.push(format!("the user's sweeps: {e}"));
                out.pass_again = true;
            }
        }
    }

    /// "Rows changed" (runtime.md 12.1 item 4), and once at the daemon's start: every reaction
    /// of permissions.md 7.3 that is the pass's, in inventory order (X1, X2, X3, X10, X12,
    /// X17, X14), once per connected machine, and X27 once, each target in a unit
    /// of its own (a claim among them checks its conditions in its own unit, `may_claim`);
    /// then each agent's step, which orders the starts they claimed. The match over the reactions
    /// has no wildcard: a reaction added to the table does not compile until it is placed, in
    /// the pass or among those that run elsewhere.
    fn pass<B>(&mut self, ag: &Agents<'_, B>, now: Instant, out: &mut Handled)
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let machines = ag.connected_machines();
        let lifts = access::lifts(ag.b);
        if self.lifts != lifts {
            self.lifts = lifts;
            self.asked.clear();
            self.openings.extend(machines.iter().cloned().map(|id| (id, true)));
        }
        let mut open = HashSet::new();
        let mut complete = true;
        for me in machines {
            let here = projects::Here { me };
            let target = Agents { here: &here, ..*ag };
            if let Some(&lifting) = self.openings.get(target.me()) {
                let Some(ids) = pass_agents(&target, out) else {
                    complete = false;
                    continue;
                };
                self.openings.remove(target.me());
                if lifting {
                    for id in &ids {
                        if let Some(b) = self.entry(id).bound.clone() {
                            let r = self.batch(&target, id, &b, true, out);
                            self.failed(&target, id, r, out);
                        }
                    }
                }
                self.opened(&target, ids, now, out);
            }
            if let Some(ids) = self.pass_on(&target, out) { open.extend(ids) } else { complete = false }
        }
        // X27 is no machine's: once a pass, also with none connected.
        let failed_before = out.failures.len();
        let sent = ag.send_runs().map(|(each, next)| {
            out.remind_at = out.remind_at.into_iter().chain(next).min();
            each
        });
        report(access::Reaction::SendRun.name(), sent, out);
        out.pass_again |= out.failures.len() > failed_before;
        if complete {
            let gone: Vec<_> = self.agents.iter().filter(|(id, e)| e.idle() && !open.contains(*id)).map(|(id, _)| id.clone()).collect();
            for id in gone { self.forget(&id); }
            self.unsure.retain(|(a, _)| open.contains(a));
        }
    }

    fn pass_on<B>(&mut self, ag: &Agents<'_, B>, out: &mut Handled) -> Option<Vec<AgentId>>
    where B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let failed_before = out.failures.len();
        let ids = pass_agents(ag, out)?;
        let me = ag.me();
        for reaction in access::reactions() {
            use access::Reaction::*;
            let name = reaction.name();
            match reaction {
                StartTeam => report(name, ag.work.start_teams(me), out),
                StopTeam => {
                    report(name, ag.work.stop_teams(me), out);
                    report(name, ag.close_for_stopped(&ids), out);
                }
                CloseFinishedTeamlead => report(name, ag.close_finished_teamleads(&ids), out),
                RecoverAgent => {
                    let r = ag.recover().map(|(each, next)| {
                        out.remind_at = out.remind_at.into_iter().chain(next).min();
                        each
                    });
                    report(name, r, out);
                }
                StartStopManagers => {
                    report(name, ag.start_managers(), out);
                    report(name, ag.stop_managers(), out);
                }
                MakeGateWait => report(name, ag.work.make_gates_wait(me), out),
                SendReminder => {
                    let r = ag.remind(crate::ids::now()).map(|r| {
                        out.remind_at = out.remind_at.into_iter().chain(r.next).min();
                        r.each
                    });
                    report(name, r, out);
                }
                // Not the pass's. In the unit that writes their record: X5, X9, X16, X19, X23.
                // At a frame or an event of this consumer: X6, X7, X11, X18; X25 at an agent's
                // step below. At a machine service's report: X13, X22, X26. Once a pass, by `pass`: X27.
                AcceptInput | Dispatch | Reconcile | PostForRecord | PutQuestion | CompleteLaunch | DetectHarnesses | MarkRequestsGone | ReopenQuestion | RecordSidecarNotice | OpenSettleApproval | RecordCheck | CarryOutTeamleadOrder | SpawnLaunch | TellOfMerge | SendRun => {}
            }
        }
        self.user_sweeps(ag, ag.me(), out);
        out.pass_again |= out.failures.len() > failed_before;
        // The rows again: a reaction may have claimed or closed.
        let ids = pass_agents(ag, out)?;
        for id in &ids {
            let r = self.step(ag, id, out);
            self.failed(ag, id, r, out);
        }
        Some(ids)
    }

    /// What the pass owes one agent: the order for a claim; for a start known dead with no
    /// sidecar bound, each close of the agent not ended asked of the machine service as a
    /// sweep under the close's id (delivery.md R8). Only a claim closed before X25 never ran.
    fn step<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if self.bound(id).is_some_and(|(_, g)| g == a.generation) {
            return Ok(());
        }
        let g = a.generation;
        if a.state == AgentState::Starting && !a.accounted() && self.may_spawn(id, g) {
            let action = ActionId::launch(id, g);
            if self.failed_sweeps.contains_key(&action.0) {
                self.held_back = true;
                return Ok(());
            }
            self.start(ag, &a, out)?;
        }
        if matches!(a.state, AgentState::Stopped | AgentState::Closed) {
            for c in ag.b.read(|view| Ok::<_, Error>(delivery::closes_open(ag.b, view, id)?))? {
                let generation = c.generation.ok_or_else(|| Error::Fault(Fault::new(FaultKind::Broken, format!("the close {} names no start", c.thing))))?;
                self.ask(ag, a.on()?, ActionId(delivery::close_id(&c.thing)), SweepTarget::Marker { agent: id.clone(), generation }, out);
            }
        }
        Ok(())
    }

    /// Whether the consumer may spawn that generation.
    fn may_spawn(&mut self, id: &AgentId, g: u32) -> bool {
        let unsure = self.unsure.contains(&(id.clone(), g));
        let e = self.entry(id);
        !unsure && e.spawned != Some(g) && e.child.is_none_or(|c| c.generation != g) && e.failed_launch.as_ref().is_none_or(|f| f.generation != g)
    }

    /// With no sidecar bound (12.2): what the machine shows of the agent's generation, and
    /// what follows. A death writes nothing of a delivery (runtime.md 12.4).
    fn observe<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, now: Instant, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        if self.bound(id).is_some() {
            return Ok(());
        }
        let Some(a) = self.read(ag, id)? else { return Ok(()) };
        if !ag.handles(&a) { return Ok(()) }
        let g = a.generation;
        if a.state == AgentState::Starting && self.entry(id).child.is_some_and(|c| c.generation == g) {
            // Its child runs: its `hello`, or its exit, comes as an event.
            return Ok(());
        }
        if a.state == AgentState::Starting && !a.accounted() && self.may_spawn(id, g) {
            // Claimed during this consumer's life: the pass orders its start.
            return self.step(ag, id, out);
        }
        if matches!(a.state, AgentState::Stopped | AgentState::Closed) {
            return self.observed(ag, &a, Observed::Dead, now, out);
        }
        let entry = self.entry(id);
        if let Some((generation, again)) = &mut entry.looking && *generation == g {
            *again = true;
            return Ok(());
        }
        entry.looking = Some((g, false));
        let starting = a.state == AgentState::Starting && !self.met.contains(&(id.clone(), g));
        self.order(ag, a.on()?, MachineOrder::Observe { agent: id.clone(), generation: g, starting }, out);
        Ok(())
    }

    fn observed<B>(&mut self, ag: &Agents<'_, B>, a: &Agent, shows: Observed, now: Instant, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let (id, g) = (&a.id, a.generation);
        match shows {
            Observed::NotStarted => {
                // Nothing of it runs and it is not dead (sidecar.md 2.6): the row is left as it
                // is, nothing is claimed over it, and the same start is ordered.
                if a.state == AgentState::Starting && !a.accounted() {
                    self.unsure.remove(&(id.clone(), g));
                    self.step(ag, id, out)?;
                }
                Ok(())
            }
            Observed::NotKnown(u) => {
                let saw = ag.looks.saw(id, g, u, now);
                out.agents |= saw.moved;
                out.looks.extend(saw.silent_in.map(|wait| (id.clone(), wait)));
                // The runtime arranged the next look (sidecar.md 2.6): no timer here.
                if a.state.running() {
                    ag.lost(id, g)?;
                }
                Ok(())
            }
            Observed::Dead => {
                out.agents |= ag.looks.forget(id);
                // S2's "known dead" is written, from any state but a launch of its own the
                // consumer settles below (runtime.md 12.2).
                ag.dead(id, g)?;
                if a.state != AgentState::Starting || ag.closes_now(&a)?.closed() {
                    return Ok(());
                }
                // A different machine start has already settled its
                // predecessor's launches at M1. This one died on this start.
                if self.unsure.contains(&(id.clone(), g)) {
                    self.entry(id).failed_launch.get_or_insert(FailedLaunch {
                        generation: g, why: Fail::Failed(Cause::SidecarExited.stored()),
                    });
                }
                if self.entry(id).failed_launch.as_ref().is_some_and(|f| f.generation == g) {
                    // The child it spawned exited before its harness came up, or its spawn
                    // failed, and the generation is now known dead: the launch fails (X11).
                    return self.fail_launch(ag, id);
                }
                // A spawn of its own known dead with no exit kept: the exit is on its way.
                out.deadlines.push(id.clone());
                Ok(())
            }
        }
    }

    /// A dead start's marker was swept for a close (R8): in one unit, when the close the
    /// sweep's action id names is still open, that start is accounted for (`closed_in`): the
    /// agent's row closed with what the sweep found, and every close of that start, the named
    /// one among them, ended `effect`. A sweep for a close already ended changes nothing.
    fn swept<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, s: &Swept) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(thing) = delivery::thing_of(&s.action.0) else { return Ok(()) };
        if ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, id)?))?.is_none() {
            return Ok(());
        }
        let outcome = s.as_close();
        ag.b.write(|unit| {
            if ag.delivery.swept(B::view(unit), id, g, &thing)? {
                let a = ag.row(B::view(unit), id)?;
                if a.generation == g && a.state == AgentState::Stopped {
                    ag.closed_in(unit, a, g, Some(&outcome))?;
                }
            }
            Ok::<_, Error>(())
        })
    }

    /// X25. Once the pair exists this is the same O1, even if a close
    /// arrived while the machine was doing Before. It goes in the first give.
    fn start<B>(&mut self, ag: &Agents<'_, B>, a: &Agent, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let (id, g) = (&a.id, a.generation);
        let launch = ag.b.write(|unit| {
            let view = B::view(unit);
            let now = ag.row(view, id)?;
            if now.state != AgentState::Starting || now.generation != g || now.machine != a.machine {
                return Ok(None);
            }
            let pair = access::launch_tokens(ag.b, view, id, g)?;
            if pair.is_none() {
                if closes(ag.b, view, &now)?.closed() {
                    let mut closed = now;
                    stopped(&mut closed);
                    ag.b.update_agent(O, unit, &closed)?;
                    return Ok(None);
                }
                if ag.team_stopped(view, &now)? {
                    return Ok(None);
                }
            }
            let start = now.start.clone().expect("a starting row was claimed: only a row at generation 0 has no start (checked at its read)");
            let harness_path = ag.b.harnesses(O, view, now.on()?)?.into_iter().find(|h| h.harness == start.harness).and_then(|h| h.path);
            let (agent_token, sidecar_token) = match pair {
                Some(pair) => pair,
                None => (
                    access::issue(ag.b, unit, &access::Bound::Agent { agent: id.clone(), generation: g })?,
                    access::issue(ag.b, unit, &access::Bound::Sidecar { agent: id.clone(), generation: g })?,
                ),
            };
            Ok::<_, Error>(Some(Launch {
                agent: id.clone(),
                generation: g,
                role: now.role(),
                project: now.project.clone(),
                intent: now.intent().cloned(),
                name: now.name.clone(),
                harness: start.harness,
                harness_path,
                model: start.model,
                dir: start.dir,
                resume: now.session.clone(),
                agent_token,
                sidecar_token,
            }))
        })?;
        let Some(launch) = launch else { return Ok(()) };
        let entry = self.entry(id);
        entry.spawned = Some(g);
        entry.child = Some(Child { generation: g, id: None });
        self.met.insert((id.clone(), g));
        self.order(ag, a.on()?, MachineOrder::Start(launch), out);
        Ok(())
    }

    /// An order and the handling of its report are distinct turns of the
    /// queue. A hello, an exit, a close or another start may have come first.
    fn report<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, g: u32, report: Report, now: Instant, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let current = |c: &mut Self| -> Result<Option<Agent>, Error> {
            Ok(c.read(ag, id)?.filter(|a| a.generation == g && !a.accounted() && ag.handles(a)))
        };
        let due = matches!(report, Report::Deadline { .. });
        let deferred = matches!(report, Report::KillDeferred { .. });
        let left = match report {
            Report::Spawned(result, before) => {
                // The original O1 is the authorized row, not a child
                // handle in this consumer. Its result may follow ready.
                let Some(a) = current(self)? else { return Ok(()) };
                if a.state == AgentState::Stopped { return Ok(()) }
                if a.state == AgentState::Starting && ag.b.read(|v| access::launch_tokens(ag.b, v, id, g))?.is_none() {
                    return Ok(());
                }
                if !before.is_empty() && a.close_outcome != Some(before.json()) {
                    ag.b.write(|unit| {
                        let mut row = ag.row(B::view(unit), id)?;
                        if row.generation == g && !row.accounted() {
                            row.close_outcome = Some(before.json());
                            ag.b.update_agent(O, unit, &row)?;
                        }
                        Ok::<_, Error>(())
                    })?;
                }
                let entry = self.entry(id);
                match result {
                    Ok(child) => {
                        if let Some(held) = entry.child.as_mut().filter(|c| c.generation == g && c.id.is_none()) {
                            held.id = Some(child);
                        }
                    }
                    Err(f) if a.state == AgentState::Starting => {
                        entry.child = None;
                        entry.failed_launch = Some(FailedLaunch { generation: g, why: f });
                        self.fail_launch(ag, id)?;
                        self.observe(ag, id, now, out)?;
                    }
                    Err(_) => {}
                }
                return Ok(());
            }
            Report::Killed(Killed::NoChild, false) | Report::Killed(Killed::Signalled, _) => {
                return Ok(()); // Only an exit or a look can show death.
            }
            Report::Killed(result, _) => {
                self.entry(id).ending.take_if(|n| *n == g);
                if !current(self)?.is_some_and(|a| a.state == AgentState::Starting) {
                    return Ok(());
                }
                if let Killed::NotNow(why) = result {
                    out.agents |= ag.looks.cannot_end(id, g);
                    Err(why)
                } else {
                    self.entry(id).child = None;
                    self.entry(id).failed_launch = Some(FailedLaunch { generation: g, why: Fail::Failed(Cause::TooLate.stored()) });
                    self.fail_launch(ag, id)?;
                    return self.observe(ag, id, now, out);
                }
            }
            Report::Observed { shows, left } => {
                let again = self.entry(id).looking.take_if(|(n, _)| *n == g).is_some_and(|(_, again)| again);
                let Some(a) = current(self)? else { return Ok(()) };
                if self.bound(id).is_none() && !matches!(a.state, AgentState::Stopped | AgentState::Closed) {
                    self.observed(ag, &a, shows, now, out)?;
                    // A lock's one wake may have preceded this answer.
                    if again && matches!(shows, Observed::NotKnown(_)) {
                        self.observe(ag, id, now, out)?;
                    }
                }
                let Some(left) = left.filter(|_| a.state == AgentState::Starting) else { return Ok(()) };
                self.met.insert((id.clone(), g));
                left
            }
            Report::Accepted { left } | Report::Deadline { left } | Report::KillDeferred { left } => {
                if due {
                    self.entry(id).timing.take_if(|n| *n == g);
                } else if deferred {
                    self.entry(id).ending.take_if(|n| *n == g);
                }
                if !current(self)?.is_some_and(|a| a.state == AgentState::Starting) {
                    return Ok(());
                }
                left
            }
        };
        match left {
            Ok(Some(left)) if due && left.is_zero() => {
                if let Some(a) = current(self)?.filter(|a| a.state == AgentState::Starting)
                    && self.entry(id).ending.replace(g) != Some(g) {
                    self.order(ag, a.on()?, MachineOrder::Kill(id.clone(), g), out);
                }
            }
            Ok(Some(left)) => out.launches.push((id.clone(), g, left)),
            Ok(None) => { self.met.remove(&(id.clone(), g)); }
            Err(why) => {
                tracing::warn!(agent = %id, generation = g, why, "the deadline is asked again after the pause");
                out.launches_again.push((id.clone(), g));
            }
        }
        Ok(())
    }

    /// X11's failure the consumer keeps for `id`, written; let go once its unit commits.
    fn fail_launch<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let Some(f) = self.entry(id).failed_launch.clone() else { return Ok(()) };
        ag.fail_launch(id, f.generation, &f.why)?;
        self.entry(id).failed_launch = None;
        Ok(())
    }

    /// The child it spawned exited: before its harness was reported up the launch fails
    /// (X11), once the machine shows that generation dead; else what the machine shows is
    /// observed, unless a sidecar is still bound.
    fn exited<B>(&mut self, ag: &Agents<'_, B>, id: &AgentId, generation: u32, error: Option<String>, now: Instant, out: &mut Handled) -> Result<(), Error>
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
    {
        let a = self.read(ag, id)?;
        if let Some(a) = a
            && a.generation == generation
            && a.state == AgentState::Starting
            && !ag.closes_now(&a)?.closed()
        {
            let why = error.unwrap_or_else(|| Cause::SidecarExited.stored());
            self.entry(id).failed_launch = Some(FailedLaunch { generation, why: Fail::Failed(why) });
        }
        self.observe(ag, id, now, out)
    }
}

/// One run of `reaction` over its targets, reported: the run's own failure (its targets could
/// not be listed), or each target's, logged and left for the next pass.
fn report<K: std::fmt::Display>(reaction: &str, r: Result<Each<K>, Error>, out: &mut Handled) {
    let failed: Vec<String> = match r {
        Ok(each) => each.into_iter().filter_map(|(k, r)| r.err().map(|e| format!("{k}: {e}"))).collect(),
        Err(e) => vec![e.to_string()],
    };
    for f in failed {
        tracing::warn!(reaction, failure = %f, "left for the next pass");
        out.failures.push(format!("{reaction}: {f}"));
    }
}

/// How long the loop waits before it runs a pass again whose rows it could not read.
pub const PASS_AGAIN: Duration = Duration::from_secs(1);

/// `id`'s position in `file` of `generation`: 0 when the row names another generation or
/// another file (that one's start; sidecar.md 3.5).
fn at<B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore>(ag: &Agents<'_, B>, view: &B::View<'_>, id: &AgentId, generation: u32, file: &str) -> Result<u64, Fault> {
    Ok(ag.b.position(O, view, id)?.map_or(0, |p| p.in_file(generation, file)))
}

/// What a harness said of its end; else what is seen of it.
fn cause(said: Option<&str>, seen: Cause) -> Cause {
    said.map_or(seen, |text| Cause::Reported { text: text.to_string() })
}

/// The one record of a generation's death (runtime.md 12.2, 12.4) on its row: `stopped`.
/// Whatever ended it, one that was up for long ends the count of those that ended soon.
fn stopped(a: &mut Agent) {
    if a.state != AgentState::Stopped {
        a.state = AgentState::Stopped;
        a.state_since = crate::ids::now();
        if a.was_steady() { a.short_runs = 0 }
    }
}

fn running(a: &Agent) -> bool {
    a.state.running() || a.state == AgentState::Lost
}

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

impl<B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> Agents<'_, B> {
    /// What a frame of `generation`'s sidecar says of the agent (runtime.md 12.3), in the
    /// caller's unit of the agent's machine, for a row of that generation whose close is not
    /// accounted for. Every frame is named: one that says nothing of the agent's row has its
    /// arm that does nothing.
    /// Every arm is idempotent: a frame applied again changes nothing more.
    fn rule_in(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, f: &ToDaemon) -> Result<(), Error> {
        use AgentState as S;
        match f {
            // S2, the first report that the harness is up: X11 completes the launch, unless
            // a close is owed (a launch whose close arrived is never completed). Then S2 as
            // for any state.
            ToDaemon::State { state, turn, session, runs_model, runs_version, .. } => {
                let Some((mut a, owed)) = self.live(unit, agent, generation)? else { return Ok(()) };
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
                if running(&a) && s2(&mut a, *state, *turn, runs_model.as_deref()) {
                    self.b.update_agent(O, unit, &a)?;
                }
            }
            // S2 `stopped`: a row `starting` with no close owed fails its launch (X11); a
            // running one, or one starting whose close is owed, becomes `stopped`, told of
            // unless a close is owed (the close says what it found).
            ToDaemon::Stopped { reason, .. } => {
                let Some((mut a, owed)) = self.live(unit, agent, generation)? else { return Ok(()) };
                if a.state == S::Starting && !owed {
                    self.settle_launch(unit, a, Err(cause(reason.as_deref(), Cause::HarnessNotUp).stored()))?;
                } else if running(&a) || a.state == S::Starting {
                    stopped(&mut a);
                    if owed {
                        self.b.update_agent(O, unit, &a)?;
                    } else {
                        self.ended(unit, a, Cause::HarnessExited, reason.as_deref())?;
                    }
                }
            }
            // S2 `unusable` and `usable`, on a row idle, working or blocked: the fact beside
            // the state is set or emptied; the state is not touched.
            ToDaemon::Unusable { reason, .. } => {
                let Some((mut a, _)) = self.live(unit, agent, generation)? else { return Ok(()) };
                if a.state.running() {
                    let was = a.clone();
                    self.unusable(unit, &mut a, reason)?;
                    if a != was {
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
            }
            ToDaemon::Usable { .. } => {
                let Some((mut a, _)) = self.live(unit, agent, generation)? else { return Ok(()) };
                if a.state.running() {
                    let was = a.clone();
                    usable(&mut a);
                    if a != was {
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
            }
            // S6 `turn_ended`: `turn` upward only; `idle` only when that turn is not below
            // the row's and the row is working or blocked.
            ToDaemon::TurnEnded { turn, .. } => {
                let Some((mut a, _)) = self.live(unit, agent, generation)? else { return Ok(()) };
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
                let Some((a, _)) = self.live(unit, agent, generation)? else { return Ok(()) };
                let g = a.generation;
                self.closed_in(unit, a, g, Some(&seam::close_outcome(outcome)))?;
            }
            // S3: X19 opens the request, with its card (X9). A request of a turn that ran
            // on after its team ended is a request too (inputs.md 2.3).
            ToDaemon::PendingAdded(x) => {
                let Some((a, _)) = self.live(unit, agent, generation)? else { return Ok(()) };
                inputs::raise(self.b, unit, &a.id, a.generation, seam::request(&x.pending), |unit, id, text| card(self.b, self.chat, unit, &a.id, id, text))?;
            }
            // S4: X19 settles it.
            ToDaemon::PendingSettled { request, how, .. } => {
                let Some((a, _)) = self.live(unit, agent, generation)? else { return Ok(()) };
                inputs::settle(self.b, unit, &a.id, a.generation, *request, seam::settled(*how))?;
            }
            // Nothing of the agent's row: a notice, a compaction and the output's head are
            // the output's; an entry is a delivery's (delivery.md R6, beside this rule).
            ToDaemon::Notice { .. } | ToDaemon::Compacted { .. } | ToDaemon::Head { .. } | ToDaemon::Entry(_) => {}
            // A `hello` is the connection's `Connected` event, never a frame applied here.
            ToDaemon::Hello(_) => unreachable!("a hello is made a Connected event where frames are read, never a Frame"),
        }
        Ok(())
    }

    /// What `recorded` says (sidecar.md 3.4): `a` runs by its present start and no close of it
    /// is owed. A close can be owed that a `give` cannot bring yet, during a pause of work.
    fn start_recorded(&self, view: &B::View<'_>, a: &Agent) -> Result<bool, Fault> {
        Ok(running(a) && !closes(self.b, view, a)?.owed())
    }

    /// Agent `agent`'s row and whether a close of it is owed, when the row is of `generation`
    /// and its close is not accounted for (permissions.md 7.1), in the writing unit; none
    /// otherwise.
    fn live(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Option<(Agent, bool)>, Error> {
        let a = self.row(B::view(unit), agent)?;
        if a.generation != generation || a.accounted() {
            return Ok(None);
        }
        let owed = closes(self.b, B::view(unit), &a)?.owed();
        Ok(Some((a, owed)))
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
            let h = self.b.harnesses(O, B::view(unit), a.on()?)?.into_iter().find(|h| a.start.as_ref().map(|s| &s.harness) == Some(&h.harness));
            let h = h.ok_or_else(|| Error::Fault(Fault::new(FaultKind::Broken, format!("agent {} reports its harness {:?} out of quota, and this machine has no row of it", a.id, a.start.as_ref().map(|s| &s.harness)))))?;
            self.b.put_harness(O, unit, &Harness { quota_seen_at: Some(crate::ids::now()), ..h })?;
            self.tell(unit, a, AgentEvent::OutOfQuota, Vec::new())?;
        }
        Ok(())
    }

    /// X11 in the caller's unit, for a row `starting`: on success the agent is idle with what
    /// its harness reported (already in `a`); on failure `stopped`, with the error as it is,
    /// and its teamlead or manager is told. A teamlead's team follows (`work::launched`).
    fn settle_launch(&self, unit: &mut B::Unit<'_>, mut a: Agent, outcome: Result<(), String>) -> Result<(), Error> {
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
                access::end(self.b, unit, &a.id, End::LaunchFailed(a.generation))?;
                self.b.update_agent(O, unit, &a)?;
                if a.short_runs < MOST_SHORT_RUNS {
                    let answers = self.not_given(B::view(unit), &a)?;
                    self.tell(unit, &a, AgentEvent::DidNotStart, answers)?;
                } else {
                    let what = AgentEvent::KeepsStopping { times: MOST_SHORT_RUNS };
                    // The user has a row of the manager in "needs you", and no message beside it.
                    if a.role() == Role::Manager { self.note(unit, &a, what)? } else { self.tell(unit, &a, what, Vec::new())? }
                }
            }
        }
        match &a.scope {
            RoleScope::Teamlead(i) => work::launched(self.b, unit, a.on()?, i, outcome.as_ref().map(|_| ()).map_err(String::as_str))?,
            // A manager's launch has no team; a worker's team is its teamlead's, not its own.
            RoleScope::Manager | RoleScope::Worker(_) => {}
        }
        Ok(())
    }

    /// X11's failure, in its own unit, while the row is still `starting` for that generation
    /// with no close owed. A failed start never changes a registration.
    fn fail_launch(&self, id: &AgentId, generation: u32, why: &Fail) -> Result<(), Error> {
        self.b.write(|unit| self.fail_launch_in(unit, id, generation, why))
    }

    fn fail_launch_in(&self, unit: &mut B::Unit<'_>, id: &AgentId, generation: u32, why: &Fail) -> Result<(), Error> {
        let mut a = self.row(B::view(unit), id)?;
        if a.state != AgentState::Starting || a.generation != generation || closes(self.b, B::view(unit), &a)?.closed() {
            return Ok(());
        }
        let reason = match why {
            Fail::Failed(text) => text.clone(),
            Fail::Harness(error) => {
                a.harness_error = Some(*error);
                let harness = a.start.as_ref().expect("a starting row has its start").harness.clone();
                let (agent, machine) = (a.name.clone(), self.machine_name(B::view(unit), &a)?);
                match error {
                    HarnessError::NotAdded => Cause::HarnessNotAdded { agent, machine, harness },
                    HarnessError::CannotRun => Cause::HarnessCannotRun { agent, machine, harness },
                }.stored()
            }
        };
        self.settle_launch(unit, a, Err(reason))
    }

    fn machine_name(&self, view: &B::View<'_>, a: &Agent) -> Result<String, Error> {
        let on = a.on()?;
        Ok(projects::machine(self.b, view, on)?.ok_or_else(|| broken(format!("no machine {on}")))?.name)
    }

    /// A `hello` of another protocol came from this start (sidecar.md 3.2). Its machine and the
    /// data service are of different builds: the agent keeps which one to update. A start still
    /// `starting` fails with it; a running one shows it once its sidecar has ended. It is seen
    /// of a sidecar as its reports are, so it is recorded through a pause as they are: at the
    /// lift nothing would tell the number.
    fn other_protocol_said(&self, id: &AgentId, generation: u32, protocol: u32) -> Result<(), Error> {
        access::reaching(self.b, |unit| {
            let mut a = self.row(B::view(unit), id)?;
            if a.generation != generation {
                return Ok(());
            }
            let machine = self.machine_name(B::view(unit), &a)?;
            let why = if protocol < PROTOCOL { Cause::MachineOlder { machine } } else { Cause::MachineNewer { machine } }.stored();
            if running(&a) {
                a.start_error = Some(why);
                return Ok(self.b.update_agent(O, unit, &a)?);
            }
            self.fail_launch_in(unit, id, generation, &Fail::Failed(why))
        })
    }

    /// A same-process control has no M1. Apply the same proof of death
    /// as a change of machine start, in the same unit as the new claim.
    #[cfg(feature = "stand-in")]
    pub fn previous_start_dead(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(|unit| {
            let a = self.row(B::view(unit), id)?;
            assert_eq!(a.generation, generation);
            self.dead_in(unit, a, true)
        })
    }

    /// Observed dead (12.2), recorded from any state: a running or lost row
    /// of that generation becomes `stopped`, and so does one `starting` whose close arrived
    /// (nothing of it will run). A launch with no close keeps `starting`, X11's to fail.
    /// It is told of unless a close is owed (the close says what it found).
    fn dead(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(|unit| {
            let a = self.row(B::view(unit), id)?;
            if a.generation == generation { self.dead_in(unit, a, false)?; }
            Ok(())
        })
    }

    /// A disconnect cannot consume the machine start whose deaths and
    /// worker claims were deferred. Finish them before ordinary recovery.
    fn resume_openings(&self) -> Result<(), Error> {
        if access::pending_restarts(self.b).is_empty() { return Ok(()) }
        self.b.write(|unit| {
            for (id, r) in access::pending_restarts(self.b) {
                projects::resume_machine(self.b, unit, &id, r.start)?;
                self.machine_opened(unit, &id, &r.remaining, None)?;
                access::restart(self.b, unit, &id, None);
            }
            Ok(())
        })
    }

    /// M1, only when the recorded machine start changed. During a pause
    /// keep just the exceptions that belong to this machine's live rows.
    pub(crate) fn machine_opened(&self, unit: &mut B::Unit<'_>, machine: &MachineId,
        remaining: &[(String, Option<u32>)], pending: Option<&mut access::Restart>) -> Result<(), Error> {
        use AgentState::*;
        let rows = self.b.in_states(O, B::view(unit), machine, &[Starting, Idle, Working, Blocked, Lost])?;
        let mut kept = HashMap::new();
        if !remaining.is_empty() {
            let starts: HashMap<_, _> = rows.iter().map(|a| (a.id.as_str(), a.generation)).collect();
            for (id, n) in remaining {
                if starts.get(id.as_str()).is_some_and(|&g| n.is_none_or(|n| g == n)) {
                    kept.insert(id.clone(), *n);
                }
            }
        }
        for mut a in rows {
            if kept.contains_key(a.id.as_str()) {
                access::end(self.b, unit, &a.id, End::MachineRestarted(a.generation))?;
                if a.state != Lost {
                    a.state = Lost;
                    a.state_since = crate::ids::now();
                    self.b.update_agent(O, unit, &a)?;
                }
            } else if pending.is_none() {
                self.dead_in(unit, a, true)?;
            }
        }
        let count = remaining.len();
        tracing::info!(%machine, count, ignored = count - kept.len(), "previous sidecars reported at opening");
        if let Some(r) = pending { r.remaining = kept.into_iter().collect(); }
        Ok(())
    }

    fn dead_in(&self, unit: &mut B::Unit<'_>, mut a: Agent, restarted: bool) -> Result<(), Error> {
        let view = B::view(unit);
        let closed = closes(self.b, view, &a)?;
        let starting = a.state == AgentState::Starting;
        if a.accounted() || !(running(&a) || (starting && (closed.closed() || restarted))) {
            return Ok(());
        }
        stopped(&mut a);
        if restarted && !closed.closed()
            && projects::project(self.b, view, &a.project)?.is_some_and(|p| p.state == ProjectState::Open)
        {
            // X10 never picks up a stopped worker. A team's first launch
            // still in progress also has no working team for X10 yet.
            let claim = match &a.scope {
                RoleScope::Worker(i) => work::team(self.b, view, i, a.on()?)?.is_some_and(|t| t.state == TeamState::Working),
                RoleScope::Teamlead(i) if starting => work::team(self.b, view, i, a.on()?)?
                    .is_some_and(|t| t.state == TeamState::Starting && t.fail_reason.is_none()),
                _ => false,
            };
            if claim {
                new_generation(self.b, unit, a)?;
                return Ok(());
            }
        }
        if restarted { a.up_since = None }
        if closed.owed() { return Ok(self.b.update_agent(O, unit, &a)?) }
        self.ended(unit, a, Cause::ProcessGone, None)
    }

    /// `a`, just `stopped` with no close owed, in the caller's unit. One that ended by itself
    /// and that X10 starts again is told of to nobody: its end is counted when it came soon
    /// after its start, and at the last of [`MOST_SHORT_RUNS`] in a row its start has failed,
    /// with the last `reason`, and the user starts it. Its requests are gone at once (X16):
    /// nobody could take an answer. Any other is told of.
    fn ended(&self, unit: &mut B::Unit<'_>, mut a: Agent, said: Cause, reason: Option<&str>) -> Result<(), Error> {
        if a.up_since.is_none() || self.recovers(B::view(unit), &a)?.is_none() {
            self.b.update_agent(O, unit, &a)?;
            return self.tell_stopped(unit, &a, &said);
        }
        inputs::gone(self.b, unit, &a.id, a.generation)?;
        if !a.was_steady() { a.short_runs += 1 }
        if a.short_runs < MOST_SHORT_RUNS {
            return Ok(self.b.update_agent(O, unit, &a)?);
        }
        self.settle_launch(unit, a, Err(cause(reason, said).stored()))
    }

    /// Only stop notices are skipped while their recipient's close is accounted for
    /// (chat.md 7). The next start can read the current state of every worker.
    fn tell_stopped(&self, unit: &mut B::Unit<'_>, a: &Agent, why: &Cause) -> Result<(), Error> {
        let view = B::view(unit);
        let (place, to) = place_for(self.b, view, a)?;
        let closed = match to {
            Recipient::Teamlead => role_row(self.b, view, &a.project, a.intent())?.accounted(),
            Recipient::Manager => role_row(self.b, view, &a.project, None)?.accounted(),
            _ => false,
        };
        let answers = self.not_given(view, a)?;
        // The next start's brief shows every worker's state, and nothing of an answer.
        let event = (!closed).then(|| AgentEvent::Stopped { why: why.clone() });
        if event.is_none() && answers.is_empty() { return Ok(()) }
        self.say(unit, &place, to, &AgentNotice { agent: a.id.to_string(), event, answers })
    }

    /// The user's answers that wait in the queue of a worker that ended, for its teamlead.
    fn not_given(&self, view: &B::View<'_>, a: &Agent) -> Result<Vec<work::NotGiven>, Error> {
        if a.role() != Role::Worker {
            return Ok(Vec::new());
        }
        let sent = delivery::waiting(self.b, view, &a.id)?.into_iter().filter(|t| t.row.kind == delivery::Kind::Message);
        let sent = sent.map(|t| MessageId::parse(t.row.thing.as_str()).map_err(|_| broken(format!("the message delivery {} names no message", t.row.thing)))).collect::<Result<Vec<_>, _>>()?;
        Ok(work::not_given(self.b, view, &sent)?)
    }

    /// Observed "not known" (12.2): a running row of that generation becomes `lost`.
    fn lost(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        access::reaching(self.b, |unit| {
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
    pub(super) fn closed_in(&self, unit: &mut B::Unit<'_>, mut a: Agent, generation: u32, outcome: Option<&CloseOutcome>) -> Result<(), Error> {
        if a.generation != generation || a.accounted() {
            return Ok(());
        }
        a.closed_generation = Some(generation);
        if a.state != AgentState::Closed {
            a.state = AgentState::Closed;
            a.state_since = crate::ids::now();
        }
        a.close_outcome = outcome.map(CloseOutcome::json);
        self.b.update_agent(O, unit, &a)?;
        self.delivery.start_over(unit, &a.id, generation)?;
        // X16: the requests of the start that closed are gone with it.
        inputs::gone(self.b, unit, &a.id, generation)?;
        access::end(self.b, unit, &a.id, End::Closed)?;
        let left = outcome.into_iter().flat_map(|o| o.alive.iter().chain(&o.unverifiable)).map(|p| p.pid).collect();
        let answers = self.not_given(B::view(unit), &a)?;
        self.tell(unit, &a, AgentEvent::Closed { left }, answers)?;
        self.team_closed(unit, &a)
    }

    /// The notice of a finished team closed (agents-cli.md 5.2), in the unit that accounts
    /// its teamlead's close (S7, [`Agents::closed_in`]): a teamlead of a team of this machine
    /// that is `finished` (X3's close, or the user's) tells the manager in the intent's
    /// channel that the intent can be done only if it is still delegated here. A generation's close is
    /// accounted once. An intent opened again since has no finished team, and nobody is told.
    fn team_closed(&self, unit: &mut B::Unit<'_>, a: &Agent) -> Result<(), Error> {
        let Some(intent) = a.intent().filter(|_| a.role() == Role::Teamlead) else { return Ok(()) };
        let view = B::view(unit);
        if !work::team(self.b, view, intent, a.on()?)?.is_some_and(|t| t.state == TeamState::Finished) {
            return Ok(());
        }
        if !work::intent(self.b, view, intent)?.is_some_and(|i| i.state == work::IntentState::Delegated && i.machine == a.machine) {
            return Ok(());
        }
        let channel = Place::main(Channel::Intent(intent.clone()));
        post(self.b, self.chat, unit, &channel, Recipient::Manager, "The team is closed: the intent can be done.", work::RecordKind::Intent.record(intent))?;
        Ok(())
    }

    /// Whether the machine `id` runs on still counts: read in the unit that writes what it
    /// reported, and in the read that works out what to give it.
    fn served(&self, view: &B::View<'_>, id: &AgentId) -> Result<bool, Error> {
        let machine = self.row(view, id)?.machine.ok_or_else(|| broken(format!("agent {id} has no machine")))?;
        Ok(projects::active(self.b, view, &machine)?)
    }

    /// The closes of `a`'s present generation, read now.
    fn closes_now(&self, a: &Agent) -> Result<Closes, Error> {
        Ok(self.b.read(|view| closes(self.b, view, a))?)
    }

    // A link checks the machine before admitting a report. The
    // single-machine runtime can only report its own starts.
    fn handles(&self, a: &Agent) -> bool {
        self.runtime.machines().is_some() || a.machine.as_ref() == Some(self.me())
    }

    fn connected_machines(&self) -> Vec<MachineId> {
        self.runtime.machines().map(|links| links.connected()).unwrap_or_else(|| vec![self.me().clone()])
    }

    /// The agents a pass goes over: this machine's agents whose close is not accounted for.
    fn pass_agents(&self) -> Result<Vec<AgentId>, Error> {
        self.b.read(|view| Ok::<_, Error>(self.b.open(O, view, self.me())?))
    }
}

/// The pass's rows ([`Agents::pass_agents`]); none when they cannot be read, which is logged
/// and runs the pass again after a pause.
fn pass_agents<B>(ag: &Agents<'_, B>, out: &mut Handled) -> Option<Vec<AgentId>>
where
    B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
{
    ag.pass_agents()
        .inspect_err(|e| {
            tracing::warn!(error = %e, "the pass could not read its rows; it runs again after a pause");
            out.failures.push(format!("the pass's rows: {e}"));
            out.pass_again = true;
        })
        .ok()
}

/// S2's rule for a state of a running row (runtime.md 12.3): the frame's turn is not below
/// the row's; with the row's own turn, `working` or `blocked` only while the row does not say
/// that turn ended. Returns whether the row changed.
fn s2(a: &mut Agent, state: Live, turn: u32, model: Option<&str>) -> bool {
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
    // A harness can first report its model during a turn, with no state change.
    if let Some(model) = model && a.runs_model.as_deref() != Some(model) {
        a.runs_model = Some(model.to_owned());
    } else if a.up_since.is_some() && (a.state, a.turn, a.ended_turn) == (to, turn, ended) {
        return false;
    }
    if a.state != to {
        a.state_since = crate::ids::now();
    }
    a.state = to;
    a.turn = turn;
    a.ended_turn = ended;
    a.up_since.get_or_insert_with(crate::ids::now);
    true
}
