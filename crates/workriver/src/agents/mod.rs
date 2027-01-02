//! `agents` (code.md 4.3): the agents' rows, the machine's harnesses, the idle reminders, the
//! agent runtime behind a trait, and the daemon's one consumer of what sidecars say.
//!
//! It owns `agent`, `machine_harness` and `reminder` (each a machine stream's; data.md 2 and
//! 6.2) and the local `agent_position`. Its commands are permissions.md T14-T17 (a worker's
//! start by its teamlead, a stop of a turn, a close, a resume); its reactions X10 (recover a
//! manager or teamlead), X11 (complete or fail a launch), X12 (managers), X13 (harnesses), X14
//! (idle reminders), X18 (a sidecar's frames) and X25
//! (spawn a claimed launch), X27 with W42 on a schedule there is ([`schedules`]), with `agents`' part of X2 (close a stopped team's agents) and X3
//! (close a finished team's teamlead); its read R12, and R3's harness rows. Its consumer's pass
//! runs `work`'s reactions too (X1, X2's first target, X17).
//!
//! Everything sent to an agent is a delivery (delivery.md): the delivery module is the only
//! writer of a delivery's state. `agents` answers what delivery asks of a thing that is not a
//! message ([`AgentThings`]: an answer's content, where an agent is) and is its consumer:
//! every frame of a bound sidecar is read into the event or the entry it is, and every
//! delivery given is written as the frame the sidecar reads, in one place ([`seam`]). A teamlead's stop or close
//! and workriver's own close arrive as deliveries in the unit that writes them (delivery.md
//! 4.1); that a close arrived is that delivery's row.
//!
//! - **One queue, one consumer** (runtime.md 12.1 item 4, [`Consumer`]): every sidecar's
//!   `hello` and frames, a connection's end, a child's exit, "rows changed", a deadline and a
//!   sweep's completion go into the daemon's one queue; the one consumer handles each. "Rows
//!   changed" names no agent: it starts a pass, which runs `work`'s and `agents`' reactions, the arrival of
//!   what this machine keeps, and for each agent the spawn of a claim (12.1 item 5) and what a
//!   dead generation leaves (delivery.md R8). [`Daemon`] is the thread and queue around it;
//!   the tests are the queue and call [`Consumer::handle`] one event at a time.
//! - **No command and no reaction writes what is so**: state, turn, session, model,
//!   version, the launch's error, whether its harness can be used and a close's outcome are
//!   the consumer's alone.
//! - **Liveness has three answers** (12.2): `alive` is the binding the consumer holds; `dead`
//!   and `not known` are what it observes when there is none.
//! - **One generation at a time** (12.4): a new one is claimed only when the present one is
//!   known dead with no close owed, or closed with its close accounted for ([`claimable`]).
//! - **No fence**: that a close of a generation arrived and was not withdrawn is its delivery
//!   row, read ([`Closes`]); the agent's row records only the close
//!   carried out (`closed_generation`, `close_outcome`).
//! - **A pass treats each target on its own** (code.md 2 rule 7): a fault for one is logged
//!   and returned with it, and the others are still done.
//!
//! What it needs of records it does not own it reads through their owners' functions
//! (`work`, `projects`, `access`, `inputs`, the chat crate, `delivery`).

#[cfg(feature = "dev")]
pub mod dev;
pub mod failing;
pub mod looks;
pub mod output;
pub mod question;
pub mod reads;
pub mod runtime;
mod schedules;
pub mod sidecars;
pub(crate) mod store;
mod consumer;
mod daemon;
mod notice;
pub mod seam;

use std::path::Path;
use std::time::{Duration, SystemTime};

pub use consumer::{Consumer, Handled, PASS_AGAIN};
#[cfg(feature = "stand-in")]
pub use daemon::MOST_PAUSE;
pub use notice::{AgentEvent, AgentNotice};
pub use daemon::{Daemon, Handle, Queue, SHARE, Timings};
pub use schedules::{MOST_SLEEP, order_schedule};
pub use runtime::{ActionId, ChildId, CloseOutcome, Conn, DirSeen, Entry, Event, Fail, Found, Killed, Launch, Local, ListedAs, Listed, ListedForm, Listing, MachineOrder, Observed, Process, ProcessOutcome, Report, Runtime, Seen, SeenBy, SweepTarget, Swept, Unknown};
pub use store::{Agent, AgentState, By, Harness, HarnessError, Position, Reminder, ReminderKind, RoleScope, Stage, Start};

use store::{Own, Port};
use workriver_chat::{Chat, ChatStore};
use workriver_sidecar::backoff::Backoff;
use workriver_sidecar::protocol::ToDaemon;
use workriver_unit::{Backend, Fault, FaultKind};

use crate::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient, Scope};
use crate::delivery::{self, Deliveries, DeliveryStore, New, Order, Origin, Sender, Things};
use crate::access::{self, AccessStore, Action, AgentRef, AgentRow, BlindTask, Caller, Each, End, Error, Principal, Role, Target, Who, authorize};
use crate::files::{self, FilesStore};
use crate::ids::{AgentId, ApprovalId, FindingId, Fresh, IntentId, MachineId, MessageId, ProjectId, TaskId, ThingId};
use crate::inputs::{self, InputsStore};
use crate::projects::{self, Here, Model, Project, ProjectState, ProjectsStore};
use crate::work::{self, AgentFacts, CloseArrived, Life, Task as WorkTask, TeamState, WorkStore};
pub use crate::work::NewWorker;
/// `agents`' storage port, as a bound: every backend that implements the port has it. Its
/// methods are not reachable through it (code.md 4.5 item 2): each takes a witness whose
/// constructor is visible only inside `agents`, so neither a sibling module nor another crate
/// can make one.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::agents::AgentsStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|_| {}));
/// }
/// ```
///
/// ```compile_fail
/// // Nor can code outside implement the port: the trait with its methods has no name there.
/// struct Elsewhere;
/// impl workriver::agents::store::Port for Elsewhere {}
/// ```
pub trait AgentsStore: Port {}

impl<B: Port> AgentsStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// The idle reminders' thresholds (runtime.md 6; two-way): the second counts from the end of the
/// turn that answered the first, about thirty minutes into the wait.
pub const FIRST_REMINDER: Duration = Duration::from_secs(10 * 60);
pub const SECOND_REMINDER: Duration = Duration::from_secs(20 * 60);

/// How long a harness has to have been up for its end not to count as one soon after its
/// start (X10, runtime.md 7).
pub const STEADY: Duration = Duration::from_secs(10 * 60);
/// A manager or a teamlead that ended this many times in a row soon after its start is not
/// started again: its start failed.
pub const MOST_SHORT_RUNS: u32 = 5;

/// How long X10 waits before it starts again what has ended so many times in a row soon after
/// its start: the one retry rule, from 1 s to 30 s.
fn wait_before_start(short_runs: u32) -> Duration {
    let mut backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(30));
    for _ in 1..short_runs {
        backoff.after(Duration::ZERO);
    }
    backoff.after(Duration::ZERO)
}

/// How long the consumer waits before it observes again a generation it found "not known"
/// (runtime.md 12.2; two-way: N2 sets it).
pub const OBSERVE_AGAIN: Duration = Duration::from_secs(30);

/// The agent waits on the user (runtime.md 6): an approval of it is pending or a question of it
/// waits (`inputs`), or a gate waits (`work`): any of its intent for a teamlead, one its held task
/// depends on for a worker.
pub(crate) fn waits_on_user<B: AgentsStore + InputsStore + WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<bool, Fault> {
    let gate = match &a.scope {
        RoleScope::Teamlead(intent) => work::gates_in(b, view, intent)?.waits,
        _ => work::waits_on_gate(b, view, &a.id)?,
    };
    Ok(gate || inputs::pending_of(b, view, &a.id)? || !inputs::question::waiting(b, view, Some(&a.id))?.is_empty())
}

/// What a reminder's message holds beside its text: how `delivery` knows it from something new.
pub(crate) const REMINDER_SAID: &str = r#"{"kind":"reminder"}"#;

/// Something new came to `agent` (runtime.md 6): what was said of its waiting, its own or on a task
/// it holds, may be said again.
pub(crate) fn news<B: AgentsStore + WorkStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId) -> Result<(), Fault> {
    let held = work::held_by(b, B::view(unit), agent)?;
    let subjects: Vec<String> = std::iter::once(agent.to_string()).chain(held.iter().map(|t| t.id.to_string())).collect();
    b.end_reminders(O, unit, &subjects)
}

/// What `work` asks of `agents` and chat (`work::Others`): `work` does not depend on `agents`,
/// so `node` hands it this. Its agents are claimed on the machine their intent is delegated to,
/// working under `data`.
pub struct WorkFacts<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub data: &'a Path,
    /// Seed construction and in-process fixtures have no machine links.
    pub runtime: Option<&'a dyn Runtime>,
}

// M6 verifies the active machine in this very unit. A complete command can
// outlive its link. Leave the position pending until the link comes back.
fn worker_link(runtime: Option<&dyn Runtime>, machine: &MachineId) -> Result<(), Fault> {
    if let Some(link) = runtime.and_then(Runtime::machines) && !link.connected().contains(machine) {
        return Err(Fault::unavailable(access::Why::new("machine.cut_off", "The machine is cut off.")));
    }
    Ok(())
}

impl<B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + DeliveryStore + ChatStore> work::Others<B> for WorkFacts<'_, B> {
    fn ready(&self, view: &B::View<'_>, m: &projects::Machine, harness: &str) -> Result<(), Error> {
        let Some(link) = self.runtime.and_then(Runtime::machines) else { return Ok(()) };
        if !link.connected().contains(&m.id) {
            return Err(if m.command_table.is_none() {
                reads::never(&m.id)
            } else { reads::away(&m.id) });
        }
        if !self.b.harnesses(O, view, &m.id)?.iter().any(|h| h.registered() && h.harness == harness) {
            return Err(Error::Invalid(access::Why::new("work.lead_missing",
                format!("Add {harness} on {} first.", m.name))
                .with("machine", &m.name).with("harness", &harness)));
        }
        Ok(())
    }

    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault> {
        facts(self.b, view, id)
    }

    fn agents_of(&self, view: &B::View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault> {
        facts_of(self.b, view, intent)
    }

    fn teamlead(&self, view: &B::View<'_>, project: &ProjectId, intent: &IntentId) -> Result<AgentFacts, Fault> {
        role_facts(self.b, view, project, Some(intent))
    }

    fn pending_approval(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        inputs::pending_of(self.b, view, agent)
    }

    fn waiting_question(&self, view: &B::View<'_>, agent: &AgentId) -> Result<Option<MessageId>, Fault> {
        Ok(inputs::question::waiting(self.b, view, Some(agent))?.into_iter().next().map(|q| q.card))
    }

    fn unanswered_approval(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        inputs::unanswered_of(self.b, view, agent)
    }

    fn texts(&self, view: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<(MessageId, (String, bool))>, Fault> {
        let mut out = Vec::new();
        for batch in messages.chunks(workriver_chat::MOST_PER_PAGE as usize) {
            match self.chat.beginnings(view, scope, batch) {
                // Short is what its beginning has whole: one bound for the page and `task show`.
                Ok(got) => out.extend(got.into_iter().map(|m| { let cut = workriver_chat::beginning(&m.text); let long = m.long || cut != m.text; (m.id, (cut, long)) })),
                Err(workriver_chat::Error::Refused(r)) => return Err(Fault::new(FaultKind::Refused, r.to_string())),
                Err(workriver_chat::Error::Fault(f)) => return Err(f),
            }
        }
        Ok(out)
    }

    fn news(&self, unit: &mut B::Unit<'_>, agent: &AgentId) -> Result<(), Fault> {
        news(self.b, unit, agent)
    }

    fn claim_teamlead(&self, unit: &mut B::Unit<'_>, project: &ProjectId, intent: &IntentId, lead: &Model) -> Result<AgentId, Fault> {
        let machine = delegated_to(self.b, unit, intent)?;
        let data = match self.runtime.and_then(Runtime::machines) {
            Some(link) => link.data(&machine).ok_or_else(|| Fault::unavailable(access::Why::new(
                "machine.cut_off", "The machine is cut off.")))?,
            None => self.data.to_owned(),
        };
        claim_teamlead(self.b, unit, &machine, &data, project, intent, lead)
    }

    fn make_teamlead(&self, unit: &mut B::Unit<'_>, project: &ProjectId, intent: &IntentId) -> Result<AgentId, Fault> {
        make_role(self.b, unit, project, NewRole::Teamlead(intent))
    }

    fn move_teamlead(&self, unit: &mut B::Unit<'_>, row: &access::Row, project: &ProjectId, intent: &IntentId, target: &MachineId) -> Result<(), Error> {
        let view = B::view(unit);
        let a = role_row(self.b, view, project, Some(intent))?;
        if !may_claim(self.b, view, &a)? {
            return Err(Error::Invalid(access::Why::new("work.teamlead_still_closing",
                format!("{row}: the teamlead has not closed yet. Change the machine after it closes.")).with("row", row.id)));
        }
        move_role(self.b, unit, &a, target)
    }

    fn claim_worker(&self, unit: &mut B::Unit<'_>, row: &access::Row, project: &ProjectId, intent: &IntentId, new: &NewWorker, by: &AgentId, blind: &TaskId) -> Result<AgentId, Error> {
        let machine = delegated_to(self.b, unit, intent)?;
        worker_link(self.runtime, &machine)?;
        claim_worker(self.b, unit, &machine, row, project, intent, new, by, Some(blind))
    }
}

/// The machine an intent's agents run on: the one it is delegated to (data.md 2), not the
/// machine of the daemon that claims them. Both callers establish the delegation in the same
/// unit before they claim an agent.
fn delegated_to<B: WorkStore>(b: &B, unit: &B::Unit<'_>, intent: &IntentId) -> Result<MachineId, Fault> {
    work::intent(b, B::view(unit), intent)?
        .and_then(|row| row.machine)
        .ok_or_else(|| Fault::new(FaultKind::Broken, format!("intent {intent}, whose agent is claimed, is delegated to no machine")))
}

/// The delivery module's seam over `agents`' rows and what `inputs` holds: an answer's
/// content and its request's card, where an agent is. It only reads.
pub struct AgentThings<'a, B: Backend> {
    pub b: &'a B,
}

impl<B: AgentsStore + InputsStore + WorkStore + FilesStore> Things<B> for AgentThings<'_, B> {
    fn answer(&self, view: &B::View<'_>, thing: &ThingId) -> Result<delivery::Answer, Fault> {
        inputs::answer_of(self.b, view, thing)
    }

    fn card(&self, view: &B::View<'_>, thing: &ThingId) -> Result<MessageId, Fault> {
        inputs::card_of(self.b, view, thing)
    }

    fn said_with(&self, view: &B::View<'_>, message: &MessageId, to: &Recipient, record: &workriver_chat::RecordRef) -> Result<Option<String>, Fault> {
        match work::RecordKind::of(&record.kind) {
            Some(work::RecordKind::Delivered | work::RecordKind::GateAnswered) => {}
            Some(work::RecordKind::FindingNoted) => {
                let finding = FindingId::parse(&record.id).map_err(|_| Fault::new(FaultKind::Broken, format!("message {message} names no finding")))?;
                return work::noted_with(self.b, view, &finding);
            }
            _ => return Ok(None),
        }
        let task = TaskId::parse(&record.id).map_err(|_| Fault::new(FaultKind::Broken, format!("message {message} names no task")))?;
        if work::RecordKind::of(&record.kind) == Some(work::RecordKind::GateAnswered) {
            return work::answered_with(self.b, view, &task, message, matches!(to, Recipient::Agent(_))).map(Some);
        }
        work::delivered_with(self.b, view, &task, message)
    }

    fn files(&self, view: &B::View<'_>, message: &MessageId) -> Result<usize, Fault> {
        Ok(files::of_messages(self.b, view, std::slice::from_ref(message))?.values().map(Vec::len).sum())
    }

    fn place_for(&self, view: &B::View<'_>, agent: &AgentId) -> Result<Place, Fault> {
        let a = self.b.agent(O, view, agent)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("agent {agent}, which a delivery names, is not there")))?;
        Ok(place_for(self.b, view, &a)?.0)
    }
}

/// Where `a` is, and to whom what is said of it goes: a worker's or a teamlead's doing
/// task's thread, else its intent's channel, to its teamlead (a teamlead's: to the
/// manager); a manager's, the project's channel, to the user.
pub fn place_for<B: WorkStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<(Place, Recipient), Fault> {
    let (intent, to) = match &a.scope {
        RoleScope::Manager => return Ok((Place::main(Channel::Project(a.project.clone())), Recipient::Human)),
        RoleScope::Teamlead(i) => (i, Recipient::Manager),
        RoleScope::Worker(i) => (i, Recipient::Teamlead),
    };
    let channel = Channel::Intent(intent.clone());
    Ok(match work::doing_of(b, view, &a.id)?.into_iter().next() {
        Some(t) => (Place::thread(channel, t.thread_root), to),
        None => (Place::main(channel), to),
    })
}

/// A system message in `place` to `to` showing `record`, in the caller's unit; chat writes
/// its delivery. Returns its id.
fn post<B: AgentsStore + WorkStore + ChatStore>(b: &B, chat: &Chat<B>, unit: &mut B::Unit<'_>, place: &Place, to: Recipient, text: &str, record: workriver_chat::RecordRef) -> Result<MessageId, Error> {
    let view = B::view(unit);
    let by: Scope = access_chat::scope(&Principal::workriver())?;
    let team = match &place.channel {
        Channel::Intent(i) => work::team_of(b, view, i)?,
        Channel::Project(_) => None,
    };
    let named = match to.agent() {
        Some(id) => Some(reference(&b.agent(O, view, id)?.ok_or_else(|| broken(format!("agent {id} is not here")))?)),
        None => None,
    };
    let routed = access_chat::routing(&by, place, Some(&to), &PlaceFacts { team }, named.as_ref())?;
    Ok(routed.post(chat, unit, &by, place.clone(), text, Some(record), None)?)
}

/// X9 for a request of agent `agent` (S3): its card where the agent is (a blind
/// worker: its review's thread, whatever its task's state), showing the request `approval`,
/// in the caller's unit, which writes the request. Returns the card's id.
pub fn card<B: AgentsStore + WorkStore + ChatStore>(b: &B, chat: &Chat<B>, unit: &mut B::Unit<'_>, agent: &AgentId, approval: &ApprovalId, text: &str) -> Result<MessageId, Error> {
    let view = B::view(unit);
    let a = b.agent(O, view, agent)?.ok_or_else(|| broken(format!("agent {agent} is not here")))?;
    let place = notice_place(b, view, &a)?;
    let record = crate::work::RecordKind::Approval.record(approval);
    let by = access_chat::scope(&Principal::workriver())?;
    Ok(chat.post_quiet(unit, &by, place, text, workriver_chat::Quiet::Nobody, Some(record), None)?)
}

/// The record of a notice's agent, with the notice.
fn noticed(n: &AgentNotice) -> workriver_chat::RecordRef {
    workriver_chat::RecordRef { said: Some(n.stored()), ..crate::work::RecordKind::Agent.record(&n.agent) }
}

fn notice_place<B: WorkStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<Place, Fault> {
    Ok(match &a.blind {
        // Its review's thread, from the task its row names, as access reads it: whatever the
        // task's state, it is the one place a blind worker's things live.
        Some(task) => {
            let t = work::blind_task(b, view, task)?;
            Place::thread(Channel::Intent(t.intent), t.thread_root)
        }
        None => place_for(b, view, a)?.0,
    })
}

/// `agents` over one backend, with what `node` gives it.
pub struct Agents<'a, B: ChatStore> {
    pub b: &'a B,
    pub here: &'a Here,
    /// workriver's data directory: where agents work (runtime.md 7).
    pub data: &'a Path,
    pub runtime: &'static dyn Runtime,
    pub chat: &'a Chat<B>,
    /// The delivery module, over [`AgentThings`] of this machine.
    pub delivery: &'a Deliveries<'a, B>,
    /// What the machine last showed of each start with no binding, for the page.
    pub looks: &'a looks::Looks,
    /// What the consumer keeps failing at, for the page.
    pub failing: &'a failing::Failing,
    /// `work` on this machine: the consumer's pass runs its reactions (X1, X2, X17).
    pub work: &'a work::Work<'a, B>,
}

impl<B: ChatStore> Clone for Agents<'_, B> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<B: ChatStore> Copy for Agents<'_, B> {}


fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(access::Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", &id)))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if s.trim().is_empty() { Err(Error::Invalid(format!("{what} is empty").into())) } else { Ok(()) }
}

fn broken(why: String) -> Error {
    Error::Fault(Fault::new(FaultKind::Broken, why))
}

/// The number after `n`: a counter at its end is damage, never a panic.
fn after(n: u32, what: &str) -> Result<u32, Error> {
    n.checked_add(1).ok_or_else(|| broken(format!("{what} is at its end")))
}

/// The entries of one read, grouped by the rows read with it (sidecar.md 6.3): by our exact
/// marker, the agent's present generation while it is not known dead and its close is not
/// accounted for, else a leftover; the harness a dead
/// sidecar left as an entry of its own, found by its record. Each carries its directory's
/// fence and whether its lock's file names it as the sidecar.
fn listing(machine: &MachineId, rows: &[Agent], seen: Seen) -> Listing {
    let row = |id: &AgentId| rows.iter().find(|a| a.id == *id);
    let ended = |a: &Agent| a.state == AgentState::Stopped || a.accounted();
    let dir = |id: &AgentId| seen.dirs.iter().find(|d| d.agent == *id);
    let mut out = Listing::default();
    let mut report = |owner: Option<AgentId>, why| match owner {
        Some(agent) if row(&agent).is_some_and(|a| !ended(a)) => out.incomplete_by_agent.entry(agent).or_default().push(why),
        _ => out.incomplete.push((owner, why)),
    };
    if seen.owners.len() == seen.incomplete.len() {
        for (owner, why) in seen.owners.into_iter().zip(seen.incomplete) {
            report(owner, why);
        }
    } else {
        // An old machine sends no owners. A partial list cannot identify even the first line.
        for why in seen.incomplete {
            report(None, why);
        }
    }
    for d in &seen.dirs {
        if let Err(why) = &d.fence {
            report(Some(d.agent.clone()), format!("the fence of agent {} cannot be read: {why}", d.agent));
        }
    }
    let entry = |id: &workriver_sidecar::process::Identity, agent: &AgentId, found: Found, listed: ListedAs, command: &str| {
        let d = dir(agent);
        let entry = Entry {
            pid: id.pid,
            start: id.start,
            boot: id.boot.clone(),
            found,
            agent: agent.clone(),
            sidecar: d.and_then(|d| d.sidecar.as_ref()) == Some(id),
            fence: d.map_or(Ok(0), |d| d.fence.clone()).ok(),
            command: command.to_string(),
        };
        Listed { machine: machine.clone(), entry, listed }
    };
    for (id, SeenBy { agent, generation, value }, command) in &seen.procs {
        let listed = match row(agent) {
            Some(a) if a.generation == *generation && !ended(a) => ListedAs::Generation,
            _ => ListedAs::Leftover,
        };
        out.entries.push(entry(id, agent, Found::Marker(format!("{}={value}", workriver_sidecar::launch::MARKER)), listed, command));
    }
    for d in &seen.dirs {
        let Some((id, command)) = &d.left else { continue };
        // Whatever its environment shows: one entry, found by its maker's record.
        out.entries.retain(|e| !(e.entry.pid == id.pid && e.entry.start == id.start));
        out.entries.push(entry(id, &d.agent, Found::Record, ListedAs::HarnessLeft, command));
    }
    out
}

/// An agent as a target names it.
pub fn reference(a: &Agent) -> AgentRef {
    AgentRef { id: a.id.clone(), role: a.role(), project: a.project.clone(), intent: a.intent().cloned(), generation: a.generation, machine: a.machine.clone() }
}

/// An agent as `work` needs to know it: its state, the close that arrived for its present
/// generation (by whom, at which try) and whether that close is accounted for
/// (runtime.md 12.4), from its row and the closes read for it.
pub fn work_facts(a: &Agent, c: &Closes) -> AgentFacts {
    let life = match a.state {
        AgentState::Starting => Life::Starting,
        AgentState::Idle | AgentState::Working | AgentState::Blocked => Life::Running,
        AgentState::Stopped => Life::Stopped,
        AgentState::Lost => Life::Lost,
        AgentState::Closed => Life::Closed,
    };
    let close = c.closed().then(|| CloseArrived { by_human: c.by() == By::Human, accounted: c.accounted });
    let asked = a.start.as_ref().map(|s| Model { harness: s.harness.clone(), model: s.model.clone() });
    AgentFacts { agent: reference(a), life, close, asked, runs_model: a.runs_model.clone(), blind: a.blind.clone() }
}

/// A worker's row, `starting` at its first start on `machine`.
fn new_worker(machine: &MachineId, project: &ProjectId, intent: &IntentId, name: &str, start: Start) -> Agent {
    Agent {
        id: AgentId::new(),
        machine: Some(machine.clone()),
        project: project.clone(),
        scope: RoleScope::Worker(intent.clone()),
        name: name.to_string(),
        start: Some(start),
        runs_model: None,
        runs_version: None,
        session: None,
        generation: 1,
        turn: 0,
        ended_turn: None,
        state: AgentState::Starting,
        state_since: crate::ids::now(),
        unusable_reason: None,
        unusable_since: None,
        closed_generation: None,
        close_outcome: None,
        start_error: None,
        harness_error: None,
        launch_try: None,
        blind: None,
        up_since: None,
        short_runs: 0,
    }
}

/// Claims a new generation of `a` in the caller's unit (runtime.md 12.4): only when the
/// present one is known dead with no close owed, or closed with its close accounted for; the
/// row `starting` at turn 0, what the earlier generation's harness said emptied, its session
/// kept for the resume unless `a` now names another harness, and the earlier generations' tokens
/// ended. The spawn is X25's.
fn new_generation<B: AgentsStore + InputsStore + AccessStore + DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, mut a: Agent) -> Result<Agent, Error> {
    if !may_claim(b, B::view(unit), &a)? {
        return Err(Error::Fault(Fault::new(FaultKind::Refused, format!("agent {} generation {} may still run: no new generation beside it", a.id, a.generation))));
    }
    // X16: the requests of the start it leaves are gone with it.
    inputs::gone(b, unit, &a.id, a.generation)?;
    let harness = |a: &Agent| a.start.as_ref().map(|s| s.harness.clone());
    if b.agent(O, B::view(unit), &a.id)?.is_some_and(|before| harness(&before) != harness(&a)) {
        a.session = None;
    }
    a.generation = after(a.generation, "the agent's generation")?;
    a.turn = 0;
    a.ended_turn = None;
    a.state = AgentState::Starting;
    a.state_since = crate::ids::now();
    a.start_error = None;
    a.harness_error = None;
    a.runs_model = None;
    a.runs_version = None;
    a.unusable_reason = None;
    a.unusable_since = None;
    a.up_since = None;
    a.short_runs = 0;
    b.update_agent(O, unit, &a)?;
    access::end(b, unit, &a.id, End::NewGeneration(a.generation))?;
    Ok(a)
}

/// The user's close of start `generation` of `agent` (W29), in the caller's unit: its
/// delivery written with the user as its sender, the thing `thing` being the input that asks
/// it, and for the present start the mark taken up to the request in the same unit
/// (`user_closes`). The one writer of a user's close: W29's handler calls this, and nothing
/// else writes the two apart. A close of an older start is over at its write: it is ended
/// `effect` in the same unit, what it asks being so (delivery.md R8); one of the present
/// start is ended by the unit that accounts for it. The caller has refused a close of a start
/// whose close is accounted for (`already_closed`) in the same unit, and T16 refuses a close
/// of an older generation where this writes and ends it: the user's is only a race with the
/// page (the manager, 2026-12-09).
/// Returns the close's row as the unit leaves it.
pub fn close_by_user<B: AgentsStore + WorkStore + ProjectsStore + DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, thing: ThingId, agent: &AgentId, generation: u32) -> Result<delivery::Delivery, Error> {
    let d = delivery::write(b, unit, &New { order: Order::Close, thing, origin: Origin::Local, by: Sender::User, agent: agent.clone(), generation })?;
    let thing = d.thing;
    let a = b.agent(O, B::view(unit), agent)?.ok_or_else(|| broken(format!("agent {agent} is not here")))?;
    if generation < a.generation {
        delivery::start_over(b, unit, agent, generation)?;
    }
    // The mark belongs to closing the present start: a close of an older one is R8's alone,
    // and the start request a newer start has not taken up stays its.
    if generation == a.generation {
        user_closes(b, unit, agent)?;
    }
    delivery::of_thing(b, B::view(unit), &thing)?.ok_or_else(|| broken(format!("the close {thing} just written is not here")))
}

/// The user's close of `a`'s present start, in the unit that writes it, takes the mark up to the request
/// (data.md 6.1, "Closed by the user, and the start requests"): a manager's `launch_try` to
/// its project's `start_try`, a teamlead's team's `tried` to its intent's `start_try`. So
/// what the user closed is started again only by a request newer than the close, which
/// after it only the user may make (W6, W13). Only [`close_by_user`] calls it; nothing else
/// writes the mark but a claim.
fn user_closes<B: AgentsStore + WorkStore + ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId) -> Result<(), Error> {
    let view = B::view(unit);
    let a = b.agent(O, view, agent)?.ok_or_else(|| broken(format!("agent {agent} is not here")))?;
    match &a.scope {
        RoleScope::Manager => {
            let pr = projects::project(b, view, &a.project)?.ok_or_else(|| broken(format!("the project of manager {} is not here", a.id)))?;
            b.update_agent(O, unit, &Agent { launch_try: Some(pr.start_try), ..a })?;
        }
        RoleScope::Teamlead(intent) => work::take_tried_up(b, unit, intent)?,
        // No request starts a worker (its teamlead does, T14): its close takes no mark.
        RoleScope::Worker(_) => {}
    }
    Ok(())
}

/// What arrived of closes for one generation of an agent, read from its delivery rows (runtime.md 12.4: there is no fence), beside what the agent's row records of the
/// close carried out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Closes {
    /// A close of that generation arrived and was not withdrawn: who sent it (the user's when
    /// one of them is the user's, else the first to arrive).
    pub arrived: Option<By>,
    /// The close of that generation is accounted for (`Agent::accounted`).
    pub accounted: bool,
}

impl Closes {
    /// That generation is closed: a close of it arrived, or one was carried out (the sidecar's
    /// own `closed`, which nobody sent).
    pub fn closed(&self) -> bool {
        self.arrived.is_some() || self.accounted
    }

    /// A close of it arrived and is not accounted for yet.
    pub fn owed(&self) -> bool {
        self.arrived.is_some() && !self.accounted
    }

    /// Who closed it: the close that arrived; workriver for a `closed` nobody sent.
    pub fn by(&self) -> By {
        self.arrived.clone().unwrap_or(By::Workriver)
    }
}

/// Who sent a close, as `agents` names who closed an agent.
fn by_of(s: &Sender) -> By {
    match s {
        Sender::User => By::Human,
        Sender::Agent(a) => By::Agent { agent: a.clone() },
        Sender::System => By::Workriver,
    }
}

fn close_sender(d: &delivery::Delivery) -> Result<By, Fault> {
    Ok(by_of(d.by.as_ref().ok_or_else(|| Fault::new(FaultKind::Broken, format!("the close {} names nobody who asked", d.thing)))?))
}

/// The closes of `a`'s present generation.
pub fn closes<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<Closes, Fault> {
    closes_of(b, view, a, a.generation)
}

/// The closes of `generation` of `a`, read from its deliveries.
pub fn closes_of<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, a: &Agent, generation: u32) -> Result<Closes, Fault> {
    // The close that governs: the user's, else the first written (`closes_of`'s order; a
    // close is never taken back, and ends no other way than `effect`).
    let arrived = delivery::closes_of(b, view, &a.id, generation)?.first().map(close_sender).transpose()?;
    Ok(Closes { arrived, accounted: a.closed_generation == Some(generation) })
}

/// The present generation is known dead with no close owed, or closed with its close
/// accounted for; a role's row never started (`closed`, start 0) has no close and is claimed
/// as one closed (runtime.md 12.4).
pub fn claimable(a: &Agent, c: &Closes) -> bool {
    (a.state == AgentState::Stopped && !c.owed()) || (a.state == AgentState::Closed && (c.accounted || a.generation == 0))
}

/// A new generation of `a` may be claimed: its present one is [`claimable`], read over its
/// closes in the claiming unit (runtime.md 12.4). A start accounted for has no close left
/// that is not ended: the unit that accounts for it ends them all (delivery.md R8). What waits
/// for the agent is no bar: it goes on to the next start (delivery.md R7).
pub fn may_claim<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<bool, Fault> {
    Ok(claimable(a, &closes(b, view, a)?))
}

/// X10 and X12 honour the same pending request after W2a. A removal can
/// also have consumed a request of an already closed manager.
pub(crate) fn automatic(m: &Agent, c: &Closes, project: &Project) -> bool {
    let requested = Some(project.start_try) > m.launch_try;
    match m.state {
        AgentState::Stopped => !c.closed() && (m.start_error.is_none() || requested),
        AgentState::Closed => requested || (!m.machine_removed() && c.by() != By::Human && m.start_error.is_none()),
        _ => false,
    }
}

/// The first move after this claim names its owner, even if several
/// moves intervened before the next claim. No claim means no owner.
pub(crate) fn start_machine<B: AgentsStore>(b: &B, view: &B::View<'_>, a: &Agent, generation: u32) -> Result<Option<MachineId>, Fault> {
    if generation == 0 || generation > a.generation { return Ok(None) }
    if let Some(old) = b.before_move(O, view, &a.id, generation)? {
        return Ok(Some(old))
    }
    Ok(a.machine.clone())
}

/// W2a, and W13 on another machine: a role that may be claimed has its next start on `target`.
/// The move keeps the machine of the starts before it ([`start_machine`]); their conversation
/// does not move.
fn move_role<B: AgentsStore + AccessStore>(b: &B, unit: &mut B::Unit<'_>, a: &Agent, target: &MachineId) -> Result<(), Error> {
    b.move_role(O, unit, &a.id, after(a.generation, "the agent's generation")?, a.on()?, target)?;
    access::end(b, unit, &a.id, End::Moved)?;
    Ok(())
}

// --- facts for other modules, in their own unit or view ---

/// An agent's row, for a module that authorizes its own row.
pub fn agent<B: AgentsStore>(b: &B, view: &B::View<'_>, id: &AgentId) -> Result<Option<Agent>, Fault> {
    b.agent(O, view, id)
}

/// The row of a role: a project's manager (`intent` none) or an intent's teamlead.
pub fn role<B: AgentsStore>(b: &B, view: &B::View<'_>, project: &ProjectId, intent: Option<&IntentId>) -> Result<Option<Agent>, Fault> {
    b.role(O, view, project, intent)
}

/// `work`'s `Others::agent`: the agent's row as `work` needs it, if it is here.
pub fn facts<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault> {
    b.agent(O, view, id)?.map(|a| Ok(work_facts(&a, &closes(b, view, &a)?))).transpose()
}

/// `work`'s `Others::teamlead`: the row of a role as `work` needs it, made with its project or
/// intent (data.md 6.1); a fault when it is not there.
pub fn role_facts<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, project: &ProjectId, intent: Option<&IntentId>) -> Result<AgentFacts, Fault> {
    let a = role_row(b, view, project, intent)?;
    Ok(work_facts(&a, &closes(b, view, &a)?))
}

/// `work`'s `Others::agents_of`: every agent of an intent whose row is here.
pub fn facts_of<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault> {
    b.agents_of(O, view, intent)?.iter().map(|a| Ok(work_facts(a, &closes(b, view, a)?))).collect()
}

/// A role, as its row is made: a project's manager, on the machine that runs it, or an
/// intent's teamlead, whose machine is its intent's and is written by its first start.
#[derive(Clone, Copy, Debug)]
pub enum NewRole<'a> {
    Manager(&'a MachineId),
    Teamlead(&'a IntentId),
}

/// The row of a role, made in the unit that makes its project (the manager) or its intent
/// (the teamlead), through `agents`' own function (data.md 6.1): `closed`, start 0, with no
/// start (harness, directory, starter) and no session. Its id.
pub fn make_role<B: AgentsStore>(b: &B, unit: &mut B::Unit<'_>, project: &ProjectId, role: NewRole<'_>) -> Result<AgentId, Fault> {
    let (scope, name, machine) = match role {
        NewRole::Manager(m) => (RoleScope::Manager, "manager", Some(m.clone())),
        NewRole::Teamlead(i) => (RoleScope::Teamlead(i.clone()), "teamlead", None),
    };
    let a = Agent {
        id: AgentId::new(),
        machine,
        project: project.clone(),
        scope,
        name: name.to_string(),
        start: None,
        runs_model: None,
        runs_version: None,
        session: None,
        generation: 0,
        turn: 0,
        ended_turn: None,
        state: AgentState::Closed,
        state_since: crate::ids::now(),
        unusable_reason: None,
        unusable_since: None,
        closed_generation: None,
        close_outcome: None,
        start_error: None,
        harness_error: None,
        launch_try: None,
        blind: None,
        up_since: None,
        short_runs: 0,
    };
    b.insert_agent(O, unit, &a)?;
    Ok(a.id)
}

/// `projects`' port to the rows of `agents`: a project's manager's row, made in the unit
/// that makes the project.
pub struct RoleRows<'a, B>(pub &'a B);

impl<B: AgentsStore> projects::Roles<B> for RoleRows<'_, B> {
    fn project_made(&self, unit: &mut B::Unit<'_>, project: &ProjectId, machine: &MachineId) -> Result<(), Fault> {
        make_role(self.0, unit, project, NewRole::Manager(machine)).map(drop)
    }
}

/// The name of `a`'s machine when its removal is what closed `a`.
pub(crate) fn closed_by_removal<B: ProjectsStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<Option<String>, Fault> {
    match a.machine.as_ref().filter(|_| a.machine_removed()) {
        Some(m) => projects::removed_name(b, view, m),
        None => Ok(None),
    }
}

/// The work that waits for `machine` (page.md 7.2): its agents not closed whose present start
/// ran there, and each start it has yet to take whose agent is not among them. Only of open
/// projects and intents under way: what is left of an abandoned one needs nobody.
pub(crate) fn waiting_on<B: AgentsStore + DeliveryStore + WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<u32, Error> {
    let project = |id: &ProjectId| projects::project(b, view, id)?.ok_or_else(|| broken(format!("project {id} is not here")));
    let mut waiting = std::collections::BTreeSet::new();
    let mut add = |project: &Project, agent: AgentId| {
        if project.state == ProjectState::Open { waiting.insert(agent); }
    };
    let open: Vec<AgentState> = AgentState::ALL.into_iter().filter(|s| *s != AgentState::Closed).collect();
    for a in b.in_states(O, view, machine, &open)? {
        let under_way = match a.intent() {
            Some(i) => work::intents_in(b, view, std::slice::from_ref(i))?.iter().any(|i| i.state.phase() == work::Phase::UnderWay),
            None => true,
        };
        // A manager moved here after it stopped has nothing here but a start that waits, below.
        if under_way && start_machine(b, view, &a, a.generation)?.as_ref() == Some(machine) { add(&project(&a.project)?, a.id); }
    }
    for i in work::starts_due(b, view, machine)? {
        let of = work::intent_project(b, view, &i)?.ok_or_else(|| broken(format!("intent {i} is not here")))?;
        add(&project(&of)?, role_row(b, view, &of, Some(&i))?.id);
    }
    for m in b.managers(O, view, machine)? {
        let p = project(&m.project)?;
        // Only one that will start by itself (X12): that it may be moved is no work waiting.
        let c = closes(b, view, &m)?;
        if claimable(&m, &c) && automatic(&m, &c, &p) { add(&p, m.id); }
    }
    Ok(waiting.len() as u32)
}

/// W7 `machine remove` over what the machine ran, in the one unit that marks it removed
/// (services.md 6.5). Its agents are closed as they stand: no close is written, since a close
/// ends deliveries, and no outcome, since nobody can say what ended there.
pub fn remove_machine<B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore>(b: &B, caller: &Caller<'_, B>, me: &MachineId, id: &MachineId) -> Result<(), Error> {
    projects::remove_machine(b, caller, me, id, |unit| {
        for agent in b.open(O, B::view(unit), id)? {
            let view = B::view(unit);
            let mut a = b.agent(O, view, &agent)?.ok_or_else(|| broken(format!("agent {agent} is not here")))?;
            if a.state == AgentState::Starting {
                a.start_error = Some(work::Cause::MachineRemoved.stored());
            }
            if a.state != AgentState::Closed {
                a.state = AgentState::Closed;
                a.state_since = crate::ids::now();
            }
            a.closed_generation = Some(a.generation);
            a.close_outcome = None;
            b.update_agent(O, unit, &a)?;
            inputs::gone(b, unit, &agent, a.generation)?;
            access::end(b, unit, &agent, End::Closed)?;
        }
        // A start asked for and not taken up, whether its manager was closed just now or before.
        for mut a in b.managers(O, B::view(unit), id)? {
            let p = projects::project(b, B::view(unit), &a.project)?.ok_or_else(|| broken(format!("project {} is not here", a.project)))?;
            if a.launch_try < Some(p.start_try) {
                a.launch_try = Some(p.start_try);
                a.start_error = Some(work::Cause::MachineRemoved.stored());
                b.update_agent(O, unit, &a)?;
            }
        }
        work::machine_removed(b, unit, id)
    })
}

/// W6 uses the manager's own state on every machine.
pub(crate) fn manager_ended(manager: &Agent) -> bool {
    matches!(manager.state, AgentState::Closed | AgentState::Stopped)
}

/// Whether W6 may start the project's manager again: it has stopped or closed, and its machine was not
/// removed. It has no way out but another machine.
pub fn manager_startable<B: AgentsStore + ProjectsStore>(b: &B, view: &B::View<'_>, project: &ProjectId) -> Result<bool, Error> {
    let a = role_row(b, view, project, None)?;
    if !manager_ended(&a) {
        return Ok(false);
    }
    match a.machine.as_ref().map(|m| projects::removed_name(b, view, m)).transpose()?.flatten() {
        Some(name) => Err(Error::Invalid(access::Why::new("projects.manager_machine_removed",
            format!("{name} was removed. Choose another machine in project settings, then start the manager again. Work that hasn’t been pushed stays on {name}.")).with("machine", &name))),
        None => Ok(true),
    }
}

/// R12 a project's manager: its role's row, made with the project (data.md 6.1), whether it
/// runs or is closed: the project's reads carry its line (page.md 14.1).
pub fn manager_of<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId) -> Result<Agent, Error> {
    let p = c.principal(view)?;
    let a = role_row(b, view, project, None)?;
    authorize(&p, Action::ReadAgent, &Target::agent(reference(&a)))?;
    Ok(a)
}

/// The row of a role, made with its project or intent: a fault when it is not there.
fn role_row<B: AgentsStore>(b: &B, view: &B::View<'_>, project: &ProjectId, intent: Option<&IntentId>) -> Result<Agent, Fault> {
    b.role(O, view, project, intent)?.ok_or_else(|| match intent {
        None => Fault::new(FaultKind::Broken, format!("project {project} has no manager's row")),
        Some(i) => Fault::new(FaultKind::Broken, format!("intent {i} has no teamlead's row")),
    })
}

/// `work`'s `Others::claim_teamlead` (X1): the launch's claim of an intent's teamlead, in
/// the caller's unit, opened for this machine `me`: a new generation of the row made with the
/// intent, only when it may be claimed (runtime.md 12.4), with what it is started with.
/// Spawns nothing: X25 finds the claim. Returns its id.
pub fn claim_teamlead<B: AgentsStore + InputsStore + AccessStore + DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, data: &Path, project: &ProjectId, intent: &IntentId, lead: &Model) -> Result<AgentId, Fault> {
    let mut a = role_row(b, B::view(unit), project, Some(intent))?;
    // It runs on the machine that claims it, its intent's (data.md 2), and works where that
    // machine's data puts the project.
    a.machine = Some(me.clone());
    a.start = Some(Start { harness: lead.harness.clone(), model: lead.model.clone(), dir: role_dir(data, &a), started_by: By::Workriver });
    Ok(new_generation(b, unit, a).map_err(fault_of)?.id)
}

/// The most characters of a worker's name.
const NAME: usize = 40;
/// What the page, in its three languages (`i18n/next`), and the agents call somebody else: no
/// worker's name, whatever its case.
const NOT_A_WORKER: &[&str] = &["workriver", "user", "you", "human", "manager", "teamlead", "你", "あなた", "マネージャー", "チームリード"];

/// Whether `name` may be a new worker's (the page says "NAME asks" in its own sentences). One that
/// is there stays as it is.
fn may_be_named(name: &str) -> bool {
    let words: Vec<&str> = name.split_whitespace().collect();
    workriver_chat::one_line(name, NAME) && workriver_chat::clean(name) == name && words.join(" ") == name && !NOT_A_WORKER.contains(&name.to_lowercase().as_str())
}

/// The claim of a worker in the caller's unit, opened for this machine `me`, after the caller
/// authorized it and found the team working: `agent start` (T14), and `task assign --new`
/// (T6a) through `work`, which names the blind task `blind` the worker is made for (written
/// with the row, never changed after). The harness registered on this machine (else refused
/// with the list of what is); the name one it may have, and free in the intent. Its row `starting`, started by
/// `by`; X25 spawns it. The model is passed to the harness as it is.
#[allow(clippy::too_many_arguments)]
pub fn claim_worker<B: AgentsStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, row: &access::Row, project: &ProjectId, intent: &IntentId, new: &NewWorker, by: &AgentId, blind: Option<&TaskId>) -> Result<AgentId, Error> {
    let view = B::view(unit);
    if !may_be_named(&new.name) {
        let (last, others) = NOT_A_WORKER.split_last().expect("there are some");
        return Err(Error::Invalid(format!("A worker's name is one line of 1 to {NAME} characters with something to read in it: words with a single space between them, none of the signs workriver takes out of a message (zero-width spaces, direction marks), and not {} or {last}.", others.join(", ")).into()));
    }
    nonempty("the harness", &new.harness)?;
    let registered: Vec<String> = b.harnesses(O, view, me)?.into_iter().filter(Harness::registered).map(|h| h.harness).collect();
    if !registered.contains(&new.harness) {
        let list = if registered.is_empty() { "none".to_string() } else { registered.join(", ") };
        return Err(Error::Invalid(format!("{row}: Cannot start {} on machine {me}. Harness {:?} has not been added on this machine. Harnesses available: {list}", new.name, new.harness).into()));
    }
    if b.name_taken(O, view, intent, &new.name)? {
        return Err(Error::Invalid(format!("{row}: the name {} is taken in intent {intent}", new.name).into()));
    }
    // An empty stored directory means the target machine's project directory.
    if let Some(dir) = &new.dir { nonempty("the directory", dir)? }
    let dir = new.dir.clone().unwrap_or_default();
    let start = Start { harness: new.harness.clone(), model: new.model.clone(), dir, started_by: By::Agent { agent: by.clone() } };
    let mut a = new_worker(me, project, intent, &new.name, start);
    a.blind = blind.cloned();
    b.insert_agent(O, unit, &a)?;
    Ok(a.id)
}

impl Agent {
    fn on(&self) -> Result<&MachineId, Error> {
        self.machine.as_ref().ok_or_else(|| broken(format!("agent {} has no machine", self.id)))
    }
}

/// Where a role works on the machine whose data directory is `data` (runtime.md 7): derived
/// there at each claim from the project, never carried from a start on another machine. A
/// worker's is its teamlead's word, written with its row.
fn role_dir(data: &Path, a: &Agent) -> String {
    let dir = match a.scope {
        RoleScope::Manager => projects::manager_dir(data, &a.project),
        RoleScope::Teamlead(_) => projects::project_dir(data, &a.project),
        RoleScope::Worker(_) => unreachable!("a worker's directory is its teamlead's word, never derived: no claim of a role is a worker's"),
    };
    dir.display().to_string()
}

/// An `Error` where the caller's signature has only a `Fault`.
fn fault_of(e: Error) -> Fault {
    match e {
        Error::Fault(f) => f,
        other => Fault::new(FaultKind::Refused, other.to_string()),
    }
}

/// What a close is confirmed with (inputs.md 2.4): the outcome of the close of `generation`,
/// once it is accounted for, also after a later generation was claimed (the row keeps the last
/// close's record until the next close); none while it is not, or when that generation was not
/// the last closed.
pub fn close_outcome<B: AgentsStore>(b: &B, view: &B::View<'_>, agent: &AgentId, generation: u32) -> Result<Option<String>, Fault> {
    Ok(b.agent(O, view, agent)?.filter(|a| a.closed_generation == Some(generation)).and_then(|a| a.close_outcome))
}

/// `access`' facts of an agent's binding, from `agents`' rows (and `work`'s blind task and
/// `projects`' machines): `node` hands it to every caller. An agent is closed for its tokens
/// once its close is accounted for (permissions.md 7.1): the sidecar of a generation whose
/// close arrived may still bind and report the close.
pub struct AccessFacts<'a, B> {
    pub b: &'a B,
}

impl<B: AgentsStore + WorkStore + ProjectsStore + AccessStore> access::Facts<B> for AccessFacts<'_, B> {
    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentRow>, Fault> {
        Ok(self.b.agent(O, view, id)?.map(|a| AgentRow { agent: reference(&a), closed: a.accounted(), blind: a.blind }))
    }

    /// The blind task an agent's row names, as `work` holds it: a task that is not there is
    /// a fault, never an ordinary agent's.
    fn blind(&self, view: &B::View<'_>, task: &TaskId) -> Result<BlindTask, Fault> {
        work::blind_task(self.b, view, task)
    }

    fn live_token(&self, view: &B::View<'_>, secret: &str) -> Result<bool, Fault> {
        access::live_token::<B>(view, secret)
    }
}

// --- harnesses (X13; R3's harness rows) ---

/// A harness the user chose on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detected {
    pub harness: String,
    pub path: String,
    pub version: Option<String>,
    /// JSON: the models it offers, when it says.
    pub models: Option<String>,
}

/// X13 writes only the harnesses the user confirmed. Keep quota and behaviour results.
pub fn record_harnesses<B: AgentsStore>(b: &B, me: &MachineId, detected: &[Detected]) -> Result<(), Error> {
    b.write(|unit| record_harnesses_in(b, unit, me, detected))
}

pub(crate) fn record_harnesses_in<B: AgentsStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, detected: &[Detected]) -> Result<(), Error> {
    let now = crate::ids::now();
    let known = b.harnesses(O, B::view(unit), me)?;
    for d in detected {
        nonempty("a harness's name", &d.harness)?;
        let h = match known.iter().find(|h| h.harness == d.harness) {
            Some(h) => Harness { path: Some(d.path.clone()), version: d.version.clone(), models: d.models.clone(), seen_at: now, ..h.clone() },
            None => Harness {
                machine: me.clone(),
                harness: d.harness.clone(),
                path: Some(d.path.clone()),
                version: d.version.clone(),
                models: d.models.clone(),
                seen_at: now,
                passed_version: None,
                check_result: None,
                check_summary: None,
                checked_at: None,
                quota_seen_at: None,
            },
        };
        b.put_harness(O, unit, &h)?;
    }
    Ok(())
}

/// W33a. Only the user can withdraw a path. Launches already handed to the
/// machine have their own copy. A running agent may still report quota.
pub fn remove_harness<B: AgentsStore + ProjectsStore>(b: &B, caller: &Caller<'_, B>, machine: &MachineId, name: &str) -> Result<(), Error> {
    b.write(|unit| {
        let view = B::view(unit);
        authorize(&caller.principal(view)?, Action::HarnessRemove, &Target::none())?;
        projects::on_card(b, view, machine)?;
        let mut h = b.harnesses(O, view, machine)?.into_iter()
            .find(|h| h.harness == name && h.registered())
            .ok_or_else(|| Error::Invalid(access::Why::new("agents.harness_not_added", "This harness has not been added on this machine.")))?;
        h.path = None;
        b.put_harness(O, unit, &h)?;
        Ok(())
    })
}

/// R3, the registered harnesses of `machine`: the user; a manager, teamlead or worker (a blind
/// worker is refused).
pub fn harnesses<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, machine: &MachineId) -> Result<Vec<Harness>, Error> {
    authorize(&c.principal(view)?, Action::ReadMachines, &Target::none())?;
    Ok(b.harnesses(O, view, machine)?.into_iter().filter(Harness::registered).collect())
}

// --- reads (R12) ---

/// R12 an agent's state (`agent status`): the user; a manager in its project; a teamlead or
/// worker in its intent.
pub fn show_agent<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &AgentId) -> Result<Agent, Error> {
    let p = c.principal(view)?;
    let a = found("agent", id, b.agent(O, view, id)?)?;
    authorize(&p, Action::ReadAgent, &Target::agent(reference(&a)))?;
    Ok(a)
}

/// The agents of these ids the caller may read (R12); the others are left out, as those
/// that are not here (page.md 3.4: an id carries no right).
pub fn named_agents<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, ids: &[AgentId]) -> Result<Vec<Agent>, Error> {
    let p = c.principal(view)?;
    let mut out = Vec::new();
    for a in b.agents_in(O, view, ids)? {
        match authorize(&p, Action::ReadAgent, &Target::agent(reference(&a))) {
            Ok(_) => out.push(a),
            Err(Error::NotAllowed(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// The reason of an agent's harness that cannot be used now because its sign-in expired, as
/// its sidecar states it (data.md 6.1, `unusable_reason`).
pub const SIGN_IN: &str = "sign_in";

/// The same, when its harness is out of quota.
pub const QUOTA: &str = "quota";

/// The agents of every machine that are not closed and whose harness cannot be used now for
/// `reason`, in the order they were made, in one read: "needs you"'s rows of machines, the
/// machines' list and the footer (page.md 7.2, 6.2, 4), for a caller `views` authorized.
pub fn unusable_for<B: AgentsStore>(b: &B, view: &B::View<'_>, reason: &str) -> Result<Vec<Agent>, Fault> {
    b.unusable_for(O, view, reason)
}

/// The agents of `machine` that are not closed and whose harness cannot be used now, in the
/// order they were made: a machine's receipt (W7), for a caller `views` authorized.
pub fn unusable_on<B: AgentsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<Vec<Agent>, Fault> {
    let open: Vec<AgentState> = AgentState::ALL.into_iter().filter(|s| *s != AgentState::Closed).collect();
    Ok(b.in_states(O, view, machine, &open)?.into_iter().filter(|a| a.unusable_reason.is_some()).collect())
}

/// The agents of these ids, without a caller: what `views` reads beside a delivery, for a
/// caller it authorized (R24, the user's).
pub fn agents_in<B: AgentsStore>(b: &B, view: &B::View<'_>, ids: &[AgentId]) -> Result<Vec<Agent>, Fault> {
    b.agents_in(O, view, ids)
}

/// Of the agents of these ids, those that do nothing: idle, stopped or lost, and not being
/// closed; for a caller `views` authorized.
pub(crate) fn halted_of<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, ids: &[AgentId]) -> Result<Vec<Agent>, Fault> {
    let still = b.agents_in(O, view, ids)?.into_iter().filter(|a| matches!(a.state, AgentState::Idle | AgentState::Stopped | AgentState::Lost)).collect();
    not_closing(b, view, still)
}

/// The agents of these machines whose process ended or cannot be seen, and that are not being
/// closed; for a caller `views` authorized.
pub(crate) fn gone_on<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, machines: &[MachineId]) -> Result<Vec<Agent>, Fault> {
    let gone = b.on_machines(O, view, machines, &[AgentState::Stopped, AgentState::Lost])?;
    not_closing(b, view, gone)
}

fn not_closing<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, agents: Vec<Agent>) -> Result<Vec<Agent>, Fault> {
    Ok(with_closes(b, view, agents)?.into_iter().filter(|(_, c)| !c.closed()).map(|(a, _)| a).collect())
}

/// Of these tasks, those X14 told the teamlead of, with nothing new for their agent since.
pub(crate) fn escalated<B: AgentsStore>(b: &B, view: &B::View<'_>, tasks: &[TaskId]) -> Result<Vec<TaskId>, Fault> {
    b.escalated(O, view, tasks)
}

/// The managers of these projects, read together.
pub(crate) fn managers_of<B: AgentsStore>(b: &B, view: &B::View<'_>, projects: &[ProjectId]) -> Result<Vec<Agent>, Fault> {
    b.managers_of(O, view, projects)
}

/// The current starts and closes of a sidebar's teamleads, read together.
pub(crate) fn teamleads_of<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, ids: &[IntentId]) -> Result<Vec<(Agent, Closes)>, Fault> {
    let leads = b.teamleads_of(O, view, ids)?;
    with_closes(b, view, leads)
}

/// These agents, each with what closes its present start, read together.
fn with_closes<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, leads: Vec<Agent>) -> Result<Vec<(Agent, Closes)>, Fault> {
    let starts: Vec<_> = leads.iter().map(|a| (a.id.clone(), a.generation)).collect();
    let mut first = std::collections::HashMap::new();
    for d in delivery::closes_in(b, view, &starts)? {
        first.entry(d.agent.clone()).or_insert(d);
    }
    leads.into_iter().map(|a| {
        let arrived = first.get(&a.id).map(close_sender).transpose()?;
        let closes = Closes { arrived, accounted: a.accounted() };
        Ok((a, closes))
    }).collect()
}

/// R12 `agent list`: a project's agents (`intent` none) or an intent's, the live ones or the
/// closed ones (`closed`, page.md 14.1: they are read apart), in the order they were made.
pub fn list_agents<B: AgentsStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, intent: Option<&IntentId>, closed: bool) -> Result<Vec<Agent>, Error> {
    let p = c.principal(view)?;
    let target = match intent {
        Some(i) => {
            let at = found("intent", i, work::intent(b, view, i)?)?;
            if &at.project != project {
                return Err(Error::Invalid(access::Why::new("agents.intent_of_another_project", format!("intent {i} is of another project")).with("intent", &i)));
            }
            Target::intent(project, i)
        }
        None => Target::project(project),
    };
    authorize(&p, Action::ReadAgent, &target)?;
    Ok(b.agents(O, view, project, intent, closed)?)
}

/// Calls `f` after every committed change to `agents`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: AgentsStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    Port::watch(b, O, f)
}

/// Connects to `put` (the daemon's queue) the deliveries a committed unit wrote or voided,
/// each as [`Event::Give`]: the dispatch gives it to its agent's sidecar (delivery.md R2).
/// `node` calls it once when it assembles, and so does the tests' world.
pub fn tell_on_commits<B: DeliveryStore + ChatStore + AgentsStore>(deliveries: &Deliveries<'_, B>, put: std::sync::Arc<dyn Fn(Event) + Send + Sync>) {
    deliveries.on_given(Box::new(move |things| things.into_iter().for_each(|(thing, agent)| put(Event::Give { thing, agent }))));
}

/// Connects to `wake` (the daemon's [`Daemon::changed`]) the commit notice of every owner
/// whose records a pass reads or an entry waits for (runtime.md 12.1 item 4, "rows changed";
/// code.md 2): `agents`' own, chat's messages, `delivery`'s rows, `work`'s, `projects`' and
/// `inputs`' (a pending request holds a reminder back; a sweep written is asked by the pass). `node` calls it once when it
/// assembles. The event position is a table no module registers, whose writes notify nobody.
pub fn wake_on_commits<B>(b: &B, deliveries: &Deliveries<'_, B>, wake: std::sync::Arc<dyn Fn() + Send + Sync>)
where
    B: AgentsStore + InputsStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
{
    let w = std::sync::Arc::clone(&wake);
    watch(b, Box::new(move || w()));
    let w = std::sync::Arc::clone(&wake);
    workriver_chat::watch(b, Box::new(move |c| if c.messages { w() }));
    let w = std::sync::Arc::clone(&wake);
    deliveries.watch(Box::new(move || w()));
    let w = std::sync::Arc::clone(&wake);
    work::watch(b, Box::new(move || w()));
    let w = std::sync::Arc::clone(&wake);
    inputs::watch(b, Box::new(move || w()));
    projects::watch(b, Box::new(move || wake()));
}


// --- what the commands and reactions answer ---

/// What a close came to at its arrival (delivery.md section 4); on the wire, its name.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum CloseAccepted {
    /// It waits: the close is written; the sidecar, or the machine service for a start known
    /// dead, carries it out.
    Waits,
    /// That generation is already closed, its close accounted for.
    AlreadyClosed,
    /// The user's close of a start that is over: `effect` at its write (R8).
    Over,
}

/// What a run of X14 came to for each idle agent, and when it is to run again: the deadline of
/// the earliest reminder not due yet (a timer that something owns, not a poll).
#[derive(Debug, Default)]
pub(crate) struct Reminding {
    pub each: Each<AgentId>,
    pub next: Option<SystemTime>,
}

/// A reminder runtime.md 6's table gives for an idle agent now.
struct Due {
    subject: String,
    kind: ReminderKind,
    wait: Duration,
    place: Place,
    to: Recipient,
}

impl<B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> Agents<'_, B> {
    pub fn me(&self) -> &MachineId {
        &self.here.me
    }

    fn row(&self, view: &B::View<'_>, id: &AgentId) -> Result<Agent, Error> {
        found("agent", id, self.b.agent(O, view, id)?)
    }

    fn team_stopped(&self, view: &B::View<'_>, a: &Agent) -> Result<bool, Error> {
        Ok(match a.intent() {
            Some(i) => work::team(self.b, view, i, a.on()?)?.is_some_and(|t| t.state == TeamState::Stopped),
            None => false,
        })
    }

    // --- T14-T17 ---

    /// T14 `agent start NAME --harness H [--model M] [--dir D]`: the teamlead, in its intent;
    /// the team working; the harness registered on this machine (else refused with the list of
    /// what is); the name free in the intent. The model is passed to the harness as it is.
    /// Writes the worker's row `starting`, the launch's claim; X25 spawns it. Assigns no task.
    pub fn start_worker(&self, c: &Caller<'_, B>, intent: &IntentId, new: &NewWorker) -> Result<AgentId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let i = found("intent", intent, work::intent(self.b, view, intent)?)?;
            let row = authorize(&p, Action::AgentStartWorker, &Target::intent(&i.project, intent))?;
            let me = i.target_machine()?;
            work::require_on_machine(&p, me, row)?;
            work::require_working(self.b, view, me, row, intent)?;
            worker_link(Some(self.runtime), me)?;
            let by = p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            claim_worker(self.b, unit, me, row, &i.project, intent, new, &by, None)
        })
    }

    /// T17 `agent resume`: the teamlead, a worker of its intent; the team working; the agent
    /// `stopped` (known dead, never `lost`) and no close accepted for it. A new generation
    /// `starting`, resuming its session; the earlier generation's tokens end. Returns the new
    /// generation.
    pub fn resume(&self, c: &Caller<'_, B>, id: &AgentId) -> Result<u32, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let row = authorize(&p, Action::AgentResume, &Target::agent(reference(&a)))?;
            let me = a.on()?;
            work::require_on_machine(&p, me, row)?;
            let intent = a.intent().ok_or_else(|| broken(format!("{row} allowed agent {id}, a manager")))?;
            work::require_working(self.b, view, me, row, intent)?;
            worker_link(Some(self.runtime), me)?;
            if a.state == AgentState::Closed || closes(self.b, view, &a)?.closed() {
                return Err(Error::Invalid(format!("{row}: agent {id} is closed").into()));
            }
            if a.state != AgentState::Stopped {
                return Err(Error::Invalid(format!("{row}: agent {id} is {:?}, not stopped", a.state).into()));
            }
            Ok(new_generation(self.b, unit, a)?.generation)
        })
    }


    /// T15 `agent stop --generation G --turn N`: the teamlead, a worker of its intent; no team
    /// state; a start the agent has reached, as a close's (W28 the same). The stop arrives as a
    /// delivery written in the command's unit (delivery.md section 4) and waits, under the id it
    /// returns. Whether that turn runs is the sidecar's to say (delivery.md 7).
    pub fn stop_turn(&self, c: &Caller<'_, B>, id: &AgentId, generation: u32, turn: u32) -> Result<ActionId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let target = Target::agent(reference(&a));
            let (row, by) = match p.who() {
                // W28: the user stops any agent's turn, wherever it runs (inputs.md 2.4).
                Who::User => (authorize(&p, Action::AgentOrderStop, &target)?, Sender::User),
                Who::Manager | Who::Teamlead | Who::Worker | Who::BlindWorker | Who::Sidecar | Who::Workriver => {
                    let row = authorize(&p, Action::AgentStop, &target)?;
                    work::require_on_machine(&p, a.on()?, row)?;
                    (row, Sender::Agent(p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?))
                }
            };
            if generation > a.generation {
                return Err(Error::Invalid(format!("{row}: agent {id} has no generation {generation} on this machine").into()));
            }
            let d = self.write_local(unit, &a, generation, Order::Stop { turn }, by)?;
            Ok(ActionId(delivery::order_id(&d.thing)))
        })
    }

    /// T16 `agent close --generation G`: the teamlead, a worker of its intent; that
    /// generation, or already closed (an older one is refused: the teamlead never saw the
    /// newer); also while it is `starting` (the user's decision 86). The close arrives as a
    /// delivery written, and its arrival is all there is of it (delivery.md section 4).
    pub fn close(&self, c: &Caller<'_, B>, id: &AgentId, generation: u32) -> Result<CloseAccepted, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let target = Target::agent(reference(&a));
            let row = match p.who() {
                Who::User => authorize(&p, Action::AgentOrderClose, &target)?,
                Who::Manager | Who::Teamlead | Who::Worker | Who::BlindWorker | Who::Sidecar | Who::Workriver => {
                    let row = authorize(&p, Action::AgentClose, &target)?;
                    work::require_on_machine(&p, a.on()?, row)?;
                    row
                }
            };
            if a.closed_generation == Some(generation) {
                return Ok(CloseAccepted::AlreadyClosed);
            }
            if generation > a.generation {
                return Err(Error::Invalid(format!("{row}: agent {id} has no generation {generation} on this machine").into()));
            }
            // W29: the user closes the present start, or an older one, whose close is R8's
            // alone: `effect` at its write, the newer start untouched (the manager, 2026-12-09:
            // the page follows changes, so it is only a race).
            if p.who() == Who::User {
                let d = close_by_user(self.b, unit, ThingId::new(), id, generation)?;
                // `close_by_user` wrote the mark on the row: `closed_in` writes the whole row back.
                let a = self.row(B::view(unit), id)?;
                let over = d.state.ended() || self.close_after_move(unit, a)?;
                return Ok(if over { CloseAccepted::Over } else { CloseAccepted::Waits });
            }
            let by = p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            if generation < a.generation {
                return Err(Error::Invalid(format!("{row}: agent {id} has moved to generation {}; look at it as it is now", a.generation).into()));
            }
            self.write_local(unit, &a, generation, Order::Close, Sender::Agent(by))?;
            Ok(CloseAccepted::Waits)
        })
    }

    /// A stop or a close of `a` written with its delivery alone (`local`: a teamlead's stop or
    /// close of a worker; workriver's own close), in the caller's unit. Returns its row.
    fn write_local(&self, unit: &mut B::Unit<'_>, a: &Agent, generation: u32, order: Order, by: Sender) -> Result<delivery::Delivery, Error> {
        let t = New { order, thing: ThingId::new(), origin: Origin::Local, by, agent: a.id.clone(), generation };
        Ok(self.delivery.write(unit, &t)?)
    }

    // --- closes and managers ---

    /// W29, archive and X2: the last start is already dead elsewhere. There
    /// is no local marker to sweep and no outcome to claim on its behalf.
    fn close_after_move(&self, unit: &mut B::Unit<'_>, a: Agent) -> Result<bool, Error> {
        let g = a.generation;
        if a.state != AgentState::Stopped
            || start_machine(self.b, B::view(unit), &a, g)? == a.machine {
            return Ok(false);
        }
        self.closed_in(unit, a, g, None)?;
        Ok(true)
    }

    /// X2's second target: each agent among `ids` (this machine's rows the pass read) of a
    /// `stopped` team gets workriver's own close. Run again, it closes none twice.
    #[deny(dead_code)]
    pub(crate) fn close_for_stopped(&self, ids: &[AgentId]) -> Result<Each<AgentId>, Error> {
        let one = |id: &AgentId| self.b.write(|unit| self.close_if_stopped(unit, id));
        Ok(ids.iter().map(|id| (id.clone(), one(id))).collect())
    }

    /// X2 also runs in the unit that reads the first give. A team stop
    /// can have committed even when its closes have not.
    fn close_if_stopped(&self, unit: &mut B::Unit<'_>, id: &AgentId) -> Result<(), Error> {
        let view = B::view(unit);
        let a = self.row(view, id)?;
        if a.state != AgentState::Closed && self.team_stopped(view, &a)? && !closes(self.b, view, &a)?.closed() {
            self.write_local(unit, &a, a.generation, Order::Close, Sender::System)?;
            self.close_after_move(unit, a)?;
        }
        Ok(())
    }

    /// X3: each teamlead among `ids` of a `finished` team of this machine is closed by workriver
    /// once it is idle, none of its requests is pending, no question of its own waits for the user
    /// and no delivery to it is waiting or in progress (permissions.md 7.3; README 5.2), all read
    /// in its own unit. What waits for it keeps it open: X3 runs again when that is settled. The
    /// manager is told when the close is accounted, not here ([`Agents::team_closed`]). Run again,
    /// it closes none twice.
    #[deny(dead_code)]
    pub(crate) fn close_finished_teamleads(&self, ids: &[AgentId]) -> Result<Each<AgentId>, Error> {
        let one = |id: &AgentId| {
            self.b.write(|unit| {
                let view = B::view(unit);
                let a = self.row(view, id)?;
                let Some(intent) = a.intent().filter(|_| a.role() == Role::Teamlead) else { return Ok(()) };
                if a.state != AgentState::Idle || a.machine.as_ref() != Some(self.me()) || closes(self.b, view, &a)?.closed() {
                    return Ok(());
                }
                if !work::team(self.b, view, intent, self.me())?.is_some_and(|t| t.state == TeamState::Finished) {
                    return Ok(());
                }
                if inputs::pending_of(self.b, view, id)? || !inputs::question::waiting(self.b, view, Some(id))?.is_empty() || !delivery::waiting(self.b, view, id)?.is_empty() {
                    return Ok(());
                }
                let g = a.generation;
                self.write_local(unit, &a, g, Order::Close, Sender::System)?;
                Ok::<_, Error>(())
            })
        };
        Ok(ids.iter().map(|id| (id.clone(), one(id))).collect())
    }

    /// W2a sets the next destination. Neither a claim nor a request for one.
    pub fn move_manager(&self, caller: &Caller<'_, B>, project: &ProjectId, target: &MachineId) -> Result<(), Error> {
        use access::Why;
        let b = self.b;
        b.write(|unit| {
            let view = B::view(unit);
            let principal = caller.principal(view)?;
            let m = role_row(b, view, project, None)?;
            authorize(&principal, Action::AgentMachine, &Target::agent(reference(&m)))?;
            let pr = found("project", project, projects::project(b, view, project)?)?;
            if pr.state != ProjectState::Open {
                return Err(Error::Invalid(Why::new("projects.archived", format!("project {project} is archived")).with("project", project)));
            }
            if m.on()? == target {
                return Err(Error::Invalid(Why::new("projects.manager_same_machine", "The manager is already on this machine.")));
            }
            if m.state == AgentState::Lost {
                return Err(Error::Invalid(Why::new("projects.manager_lost", "The manager cannot be reached.")));
            }
            if !may_claim(b, view, &m)? {
                return Err(Error::Invalid(if closes(b, view, &m)?.owed() || manager_ended(&m) {
                    Why::new("projects.manager_closing", "Wait for the manager to finish closing.")
                } else {
                    Why::new("projects.manager_not_ended", "Close the manager or wait for it to stop before changing machines.")
                }));
            }
            if projects::removed_name(b, view, target)?.is_some() { return Err(projects::removed(target)) }
            let machine = projects::registered(b, view, target)?;
            if machine.command_table.is_none() {
                return Err(reads::never(target));
            }
            if !self.runtime.machines().is_some_and(|link| link.connected().contains(target)) {
                return Err(reads::away(target));
            }
            let harness = &pr.manager.harness;
            if !b.harnesses(O, view, target)?.iter().any(|h| h.registered() && h.harness == *harness) {
                return Err(Error::Invalid(Why::new("projects.manager_missing", format!("Add {harness} on {} before moving the manager.", machine.name))
                    .with("machine", &machine.name).with("harness", harness)));
            }
            move_role(b, unit, &m, target)
        })
    }

    fn manager_start(&self, view: &B::View<'_>, m: &Agent, pr: &Project) -> Result<Start, Error> {
        let data = match self.runtime.machines() {
            Some(link) if !projects::registered(self.b, view, self.me())?.local =>
                link.data(self.me()).ok_or_else(|| reads::away(self.me()))?,
            _ => self.data.to_owned(),
        };
        Ok(Start { harness: pr.manager.harness.clone(), model: pr.manager.model.clone(),
            dir: role_dir(&data, m), started_by: By::Workriver })
    }

    // --- X10, X12 ---

    /// The project of a `stopped` agent that X10 starts again; none for one it leaves: no
    /// close is accepted and its last launch did not fail (that one waits for the user's start:
    /// X1, X12), its project is open, and a teamlead's team is `working`. A worker is not
    /// recovered: its teamlead decides (T17).
    fn recovers(&self, view: &B::View<'_>, a: &Agent) -> Result<Option<Project>, Error> {
        let on = a.on()?;
        if a.role() == Role::Worker || a.start_error.is_some() || !projects::active(self.b, view, on)? || !may_claim(self.b, view, a)? || closes(self.b, view, a)?.closed() {
            return Ok(None);
        }
        if let Some(i) = a.intent() && !work::team(self.b, view, i, on)?.is_some_and(|t| t.state == TeamState::Working && t.fail_reason.is_none()) {
            return Ok(None);
        }
        Ok(projects::project(self.b, view, &a.project)?.filter(|p| p.state == ProjectState::Open))
    }

    /// The user asked for a start of `a` that no claim has taken up. X1 makes it for a teamlead
    /// and X12 for a manager, never X10: so X10's claim alone keeps the count of [`Agent::short_runs`].
    fn asked(&self, view: &B::View<'_>, a: &Agent, project: &Project) -> Result<bool, Error> {
        Ok(match a.intent() {
            Some(i) => work::start_due(self.b, view, a.on()?, i)?,
            None => a.launch_try.is_some_and(|t| project.start_try > t),
        })
    }

    /// X10: recovers each manager or teamlead of this machine (its row's `machine_id`) whose
    /// process died (`stopped`, never `lost`) and that [`Agents::recovers`] names: a new
    /// generation, to be spawned by X25, working where this machine's data puts it, a teamlead with
    /// its intent's lead as it is now. One that
    /// ended by itself waits first ([`wait_before_start`]); one the user asked to start is left
    /// to that request ([`Agents::asked`]). For each, whether it was recovered; and when the
    /// first of those that wait is due.
    #[deny(dead_code)]
    pub(crate) fn recover(&self) -> Result<(Each<AgentId>, Option<SystemTime>), Error> {
        let dead = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Stopped])?))?;
        let one = |id: &AgentId| {
            self.b.write(|unit| {
                let view = B::view(unit);
                let a = self.row(view, id)?;
                if a.machine.as_ref() != Some(self.me()) || a.state != AgentState::Stopped {
                    return Ok(None);
                }
                let Some(project) = self.recovers(view, &a)? else { return Ok(None) };
                if self.asked(view, &a, &project)? { return Ok(None) }
                let (by_itself, short_runs) = (a.up_since.is_some(), a.short_runs);
                let due = a.state_since + wait_before_start(short_runs);
                if by_itself && due > crate::ids::now() {
                    return Ok(Some(due));
                }
                let start = a.start.clone().expect("a stopped row was started: only a row at generation 0 has no start (checked at its read)");
                let start = match &a.scope {
                    RoleScope::Manager if self.b.before_move(O, view, id, a.generation)?.is_some() => self.manager_start(view, &a, &project)?,
                    RoleScope::Manager => Start { dir: self.manager_start(view, &a, &project)?.dir, ..start },
                    // The lead may have been changed since it stopped (W10).
                    RoleScope::Teamlead(i) => {
                        let lead = work::intent(self.b, view, i)?.ok_or_else(|| broken(format!("the intent of teamlead {id} is not here")))?.lead;
                        Start { harness: lead.harness, model: lead.model, ..start }
                    }
                    RoleScope::Worker(_) => start,
                };
                let mut claimed = new_generation(self.b, unit, Agent { start: Some(start), ..a })?;
                claimed.short_runs = short_runs;
                if claimed.role() == Role::Manager {
                    claimed.launch_try = Some(project.start_try);
                }
                self.b.update_agent(O, unit, &claimed)?;
                let what = AgentEvent::StartedAgain { generation: claimed.generation };
                if by_itself { self.note(unit, &claimed, what)? } else { self.tell(unit, &claimed, what, Vec::new())? }
                Ok::<_, Error>(None)
            })
        };
        let mut next = None;
        let each = dead.into_iter().filter(|a| a.role() != Role::Worker).map(|a| (a.id.clone(), one(&a.id).map(|due| next = next.into_iter().chain(due).min()))).collect();
        Ok((each, next))
    }

    /// X12, the start: each manager whose row names this machine (its `machine_id`, which
    /// the user moves, W2a; data.md 2), of an open project, is
    /// claimed unless the user closed it and has not started it again (a close of the user's
    /// of its present start, and no request newer than it: [`automatic`]): a new
    /// generation of the row made with the project, working where this machine's data puts
    /// it, when it was never started or is closed with its close accounted for, or of one whose
    /// launch failed or that died, once `project start-again` raised the try past that launch's.
    /// One that runs, starts, is lost, owes a close or died is left to itself and to X10.
    #[deny(dead_code)]
    pub(crate) fn start_managers(&self) -> Result<Each<ProjectId>, Error> {
        let me = self.me();
        let here = self.b.read(|view| Ok::<_, Error>(self.b.managers(O, view, me)?))?;
        let one = |project: &ProjectId| {
            self.b.write(|unit| -> Result<Option<AgentId>, Error> {
                let view = B::view(unit);
                // The row made with the project (data.md 6.1), found by the project alone, and
                // read again in this unit: only on the machine it names (X12).
                let m = role_row(self.b, view, project, None)?;
                let pr = projects::project(self.b, view, project)?.ok_or_else(|| broken(format!("the project of manager {} is not here", m.id)))?;
                if m.machine.as_ref() != Some(me) || pr.state != ProjectState::Open || !projects::active(self.b, view, me)? {
                    return Ok(None);
                }
                let c = closes(self.b, view, &m)?;
                if !claimable(&m, &c) || !automatic(&m, &c, &pr) || (m.state == AgentState::Stopped && m.start_error.is_none() && !self.asked(view, &m, &pr)?) {
                    return Ok(None);
                }
                let start = self.manager_start(view, &m, &pr)?;
                let mut claimed = new_generation(self.b, unit, Agent { start: Some(start), ..m })?;
                claimed.launch_try = Some(pr.start_try);
                self.b.update_agent(O, unit, &claimed)?;
                Ok(Some(claimed.id))
            })
        };
        Ok(here.into_iter().map(|m| (m.project.clone(), one(&m.project).map(drop))).collect())
    }

    /// X12, the stop: the managers of this machine of a project that is no longer open are
    /// closed by workriver, each close arriving in a unit of its own. (A restart of the
    /// service stops no agent: sidecar.md 3.)
    #[deny(dead_code)]
    pub(crate) fn stop_managers(&self) -> Result<Each<AgentId>, Error> {
        let live = self.b.read(|view| {
            let mut out = Vec::new();
            for a in self.b.managers(O, view, self.me())? {
                if a.state != AgentState::Closed && !closes(self.b, view, &a)?.closed() {
                    out.push(a);
                }
            }
            Ok::<_, Error>(out)
        })?;
        let one = |m: &Agent| {
            self.b.write(|unit| {
                let view = B::view(unit);
                let a = self.row(view, &m.id)?;
                let open = projects::project(self.b, view, &a.project)?.is_some_and(|pr| pr.state == ProjectState::Open);
                if a.state == AgentState::Closed || closes(self.b, view, &a)?.closed() || open {
                    return Ok(());
                }
                let g = a.generation;
                self.write_local(unit, &a, g, Order::Close, Sender::System)?;
                self.close_after_move(unit, a)?;
                Ok::<_, Error>(())
            })
        };
        Ok(live.iter().map(|m| (m.id.clone(), one(m))).collect())
    }

    // --- the entry's part (X18) ---

    /// What the entry does with a sidecar's frame on `conn` (runtime.md 12.1 item 4): it
    /// authenticates it, the sidecar's token bound to its agent and generation on the
    /// connection that sent `hello` (permissions.md 7.1, the entry's half), and returns the
    /// event for the daemon's queue: a `Connected` names the token's agent and generation. It
    /// applies nothing: the consumer does, in the order the frames arrived. A frame that does
    /// not authenticate is refused, with why.
    pub fn frame(&self, c: &Caller<'_, B>, conn: Conn, frame: ToDaemon) -> Result<(AgentId, Event), Error> {
        let action = match &frame {
            ToDaemon::Hello(_) => Action::SidecarHello,
            ToDaemon::Entry(_) => Action::SidecarEntry,
            ToDaemon::TurnEnded { .. } => Action::SidecarTurnEnded,
            ToDaemon::Closed { .. } => Action::SidecarClosed,
            ToDaemon::State { .. }
            | ToDaemon::Stopped { .. }
            | ToDaemon::Unusable { .. }
            | ToDaemon::Usable { .. }
            | ToDaemon::PendingAdded(_)
            | ToDaemon::PendingSettled { .. }
            | ToDaemon::Notice { .. }
            | ToDaemon::Compacted { .. }
            | ToDaemon::Head { .. } => Action::SidecarState,
        };
        let (agent, generation) = self.sidecar_of(c, action)?;
        let event = match frame {
            ToDaemon::Hello(hello) => Event::Connected { conn, agent: agent.clone(), generation, hello: Box::new(hello) },
            // Whose a frame is, is the binding's: the consumer's map of connections.
            frame => Event::Frame { conn, frame },
        };
        Ok((agent, event))
    }

    /// What the entry does with a `hello` of another protocol: the token's agent and start, as
    /// for any `hello`, and the number, the one thing read of it (sidecar.md 3.2).
    pub fn other_protocol(&self, c: &Caller<'_, B>, conn: Conn, protocol: u32) -> Result<(AgentId, Event), Error> {
        let (agent, generation) = self.sidecar_of(c, Action::SidecarHello)?;
        Ok((agent.clone(), Event::OtherProtocol { conn, agent, generation, protocol }))
    }

    /// The agent and start of a sidecar's token, which may do `action`.
    fn sidecar_of(&self, c: &Caller<'_, B>, action: Action) -> Result<(AgentId, u32), Error> {
        self.b.read(|view| {
            let p = c.principal(view)?;
            let (agent, generation) = p.sidecar().map(|(a, g)| (a.clone(), g)).ok_or_else(|| Error::NotAllowed("not a sidecar".into()))?;
            let a = self.row(view, &agent)?;
            authorize(&p, action, &Target::agent(reference(&a)))?;
            Ok::<_, Error>((agent, generation))
        })
    }

    fn restarted(&self, unit: &mut B::Unit<'_>, a: &Agent) -> Result<(), Error> {
        let view = B::view(unit);
        let place = match &a.scope {
            RoleScope::Teamlead(i) => Place::main(Channel::Intent(i.clone())),
            RoleScope::Worker(i) if a.blind.is_none() => {
                let channel = Channel::Intent(i.clone());
                match work::held_by(self.b, view, &a.id)?.into_iter().min_by_key(|t| t.state != work::TaskState::Doing) {
                    Some(t) => Place::thread(channel, t.thread_root),
                    None => Place::main(channel),
                }
            }
            _ => notice_place(self.b, view, a)?,
        };
        self.post(unit, &place, Recipient::Agent(a.id.clone()),
            "You were restarted: run `workriver brief`. workriver tried to end what your previous start left running: check what is still running and start again what you need.", a)
    }

    /// A kept refusal goes to the sender itself, even after a close.
    pub(crate) fn refused_command(&self, unit: &mut B::Unit<'_>, a: &Agent, machine: &MachineId, seq: i64) -> Result<(), Error> {
        let place = notice_place(self.b, B::view(unit), a)?;
        let check = if a.machine.as_ref() == Some(machine) {
            format!("See workriver kept {seq}.")
        } else {
            let origin = projects::registered(self.b, B::view(unit), machine)?;
            format!("Check command {seq} on {}.", origin.name)
        };
        self.post(unit, &place, Recipient::Agent(a.id.clone()), &format!("Command {seq} was refused. {check}"), a)
    }

    /// A system message about `a` to the one who decides (chat.md 7: an agent stopped,
    /// closed, recovered, its harness out of quota): in its doing task's thread, else its intent's
    /// channel, to its teamlead (a teamlead's: to the manager, in the same place); a
    /// manager's, in the project's channel to the user. In the caller's unit, which writes the
    /// record, with the message's delivery row.
    fn tell(&self, unit: &mut B::Unit<'_>, a: &Agent, event: AgentEvent, answers: Vec<work::NotGiven>) -> Result<(), Error> {
        let (place, to) = place_for(self.b, B::view(unit), a)?;
        self.say(unit, &place, to, &AgentNotice { agent: a.id.to_string(), event: Some(event), answers })
    }

    /// `notice` in `place` to `to`: its text, and its kind and values beside it.
    fn say(&self, unit: &mut B::Unit<'_>, place: &Place, to: Recipient, notice: &AgentNotice) -> Result<(), Error> {
        post(self.b, self.chat, unit, place, to, &notice.to_string(), noticed(notice)).map(drop)
    }

    /// The same to nobody: what happened is on record where the agent is, not unread for the
    /// user and given to no agent.
    fn note(&self, unit: &mut B::Unit<'_>, a: &Agent, event: AgentEvent) -> Result<(), Error> {
        let (place, _) = place_for(self.b, B::view(unit), a)?;
        let notice = AgentNotice { agent: a.id.to_string(), event: Some(event), answers: Vec::new() };
        let by = access_chat::scope(&Principal::workriver())?;
        self.chat.post_quiet(unit, &by, place, &notice.to_string(), workriver_chat::Quiet::Nobody, Some(noticed(&notice)), None)?;
        Ok(())
    }

    /// A system message about `a` in `place` to `to`, in the caller's unit; chat writes its
    /// delivery.
    fn post(&self, unit: &mut B::Unit<'_>, place: &Place, to: Recipient, text: &str, a: &Agent) -> Result<(), Error> {
        let record = crate::work::RecordKind::Agent.record(&a.id);
        post(self.b, self.chat, unit, place, to, text, record).map(drop)
    }

    // --- the list (sidecar.md 6.3) ---

    pub(crate) fn ask(&self, machine: &MachineId, ask: reads::Ask, load: Option<&crate::metrics::Load>) -> Result<reads::Answer, Error> {
        if let Some(link) = self.runtime.machines() {
            // Nothing is asked of a removed machine, and what it answers after the removal, or
            // the end of its link, is not the read's answer.
            let here = || match self.b.read(|v| projects::removed_name(self.b, v, machine))? {
                Some(_) => Err(projects::removed(machine)),
                None => Ok(()),
            };
            here()?;
            let answer = link.ask(machine, ask);
            here()?;
            if answer.is_err() && self.b.read(|v| projects::never_connected(self.b, v, machine))? {
                return Err(reads::never(machine));
            }
            return answer
        }
        if machine != self.me() { return Err(reads::away(machine)) }
        ask.run(self.runtime, self.data, load)
    }

    /// The machine page's list of processes (sidecar.md 6.3), made when asked: the runtime's
    /// one read of the table ([`Runtime::processes`]): the processes that carry workriver's
    /// own marker for this data directory, grouped by this machine's agents' rows. **An entry
    /// is one fact**:
    /// the rows are read before and after the runtime's read (which reads the fences before and
    /// after its own), and the whole is read again while what the grouping uses of them
    /// changed, so no entry pairs what one start showed with the fence of the next.
    pub fn processes(&self) -> Result<Listing, Error> {
        self.on_machine(self.me(), false).map(|(list, _, _)| list)
    }

    pub(crate) fn on_machine(&self, machine: &MachineId, files: bool) -> Result<(Listing, reads::Files, Option<crate::code::Git>), Error> {
        use reads::{Answer, Ask};
        /// What the grouping reads of a row.
        fn key(a: &Agent) -> (AgentId, u32, bool) {
            (a.id.clone(), a.generation, a.state == AgentState::Stopped || a.accounted())
        }
        const TRIES: usize = 5;
        let rows = || self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, machine, &AgentState::ALL)?));
        for _ in 0..TRIES {
            let before = rows()?;
            let ask = if files { Ask::Card } else { Ask::Processes };
            let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.ask(machine, ask, None)))
                .map_err(|_| reads::failed())??;
            let (mut seen, sizes) = match reply {
                Answer::Processes(seen) if !files => (seen, Vec::new()),
                Answer::Card { seen, files: sizes } if files => (seen, sizes),
                _ => return Err(reads::failed()),
            };
            let after = rows()?;
            if before.iter().map(key).eq(after.iter().map(key)) {
                let git = seen.git.take();
                return Ok((listing(machine, &before, seen), sizes, git));
            }
        }
        Err(Error::Fault(Fault::new(FaultKind::Unavailable, format!("the agents changed under {TRIES} reads of the processes in a row"))))
    }

    // --- X14: idle reminders ---

    /// X14 (runtime.md 6): for each idle agent of this machine, the reminders due at `now`, each
    /// one ordinary message with its one recipient and a `reminder` row, an agent's in one unit
    /// that reads everything again. Returns what failed and the deadline of the next one.
    #[deny(dead_code)]
    pub(crate) fn remind(&self, now: SystemTime) -> Result<Reminding, Error> {
        let idle = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Idle])?))?;
        let mut out = Reminding::default();
        for a in idle {
            let sent = self.b.read(|view| self.to_say(view, &a)).and_then(|(from, plan)| {
                out.next = out.next.into_iter().chain(plan.iter().map(|d| from + d.wait).filter(|due| *due > now)).min();
                if plan.iter().all(|d| from + d.wait > now) {
                    return Ok(());
                }
                self.b.write(|unit| {
                    let row = self.row(B::view(unit), &a.id)?;
                    if row.state != AgentState::Idle {
                        return Ok(());
                    }
                    let (from, plan) = self.to_say(B::view(unit), &row)?;
                    for d in plan.into_iter().filter(|d| from + d.wait <= now) {
                        self.b.put_reminder(O, unit, &Reminder { subject: d.subject, kind: d.kind, idle_since: row.state_since })?;
                        let record = workriver_chat::RecordRef { said: Some(REMINDER_SAID.into()), ..crate::work::RecordKind::Agent.record(&row.id) };
                        post(self.b, self.chat, unit, &d.place, d.to, &reminder_text(d.kind, &row), record)?;
                    }
                    Ok::<_, Error>(())
                })
            });
            if let Err(e) = sent {
                out.each.push((a.id, Err(e)));
            }
        }
        Ok(out)
    }

    /// What is still to be said of `a`'s waiting, for each subject its first reminder that does not
    /// stand, and from when its threshold counts: the time it waited on the user for a gate is not
    /// idle time.
    fn to_say(&self, view: &B::View<'_>, a: &Agent) -> Result<(SystemTime, Vec<Due>), Error> {
        let mut left: Vec<Due> = Vec::new();
        for d in self.plan(view, a)? {
            if left.last().is_none_or(|n| n.subject != d.subject) && !self.b.reminded(O, view, &d.subject, d.kind)? {
                left.push(d);
            }
        }
        let ended = match &a.scope {
            RoleScope::Teamlead(intent) => work::gates_in(self.b, view, intent)?.ended,
            _ => work::gate_ended(self.b, view, &a.id)?,
        };
        Ok((ended.map_or(a.state_since, |end| end.max(a.state_since)), left))
    }

    /// The reminders runtime.md 6's table gives for `a` now. None while its harness cannot be
    /// used (`unusable_reason`), a message waits for it, it waits on the user, a close is accepted
    /// for it, or its team is stopped. A task that names it, `todo` (assigned, not started) or
    /// `doing`: one for each such task, to it in the task's thread, then to its teamlead there (the
    /// teamlead's own task: in the intent channel to the manager). A teamlead of a working team with
    /// none: to it, then to the manager. A worker holding none: to its teamlead, to close it, but
    /// not while a gate asks the user about a design or research it delivered.
    /// Read again in the unit that sends one, so all of it is checked there too.
    fn plan(&self, view: &B::View<'_>, a: &Agent) -> Result<Vec<Due>, Error> {
        let written_to = !delivery::message_waits(self.b, view, std::slice::from_ref(&a.id))?.is_empty();
        if a.unusable_reason.is_some() || written_to || closes(self.b, view, a)?.closed() || waits_on_user(self.b, view, a)? || self.team_stopped(view, a)? {
            return Ok(Vec::new());
        }
        let Some(intent) = a.intent() else { return Ok(Vec::new()) };
        let channel = Channel::Intent(intent.clone());
        let me = Recipient::Agent(a.id.clone());
        let held: Vec<WorkTask> = work::held_by(self.b, view, &a.id)?;
        let mut out = Vec::new();
        for t in &held {
            let thread = Place::thread(channel.clone(), t.thread_root.clone());
            out.push(Due { subject: t.id.to_string(), kind: ReminderKind::Task(Stage::First), wait: FIRST_REMINDER, place: thread.clone(), to: me.clone() });
            let (place, to) = if a.role() == Role::Teamlead { (Place::main(channel.clone()), Recipient::Manager) } else { (thread, Recipient::Teamlead) };
            out.push(Due { subject: t.id.to_string(), kind: ReminderKind::Task(Stage::Second), wait: SECOND_REMINDER, place, to });
        }
        if !held.is_empty() {
            return Ok(out);
        }
        match &a.scope {
            RoleScope::Teamlead(_) if work::team(self.b, view, intent, self.me())?.is_some_and(|t| t.state == TeamState::Working) => {
                out.push(Due { subject: a.id.to_string(), kind: ReminderKind::Lead(Stage::First), wait: FIRST_REMINDER, place: Place::main(channel.clone()), to: me });
                out.push(Due { subject: a.id.to_string(), kind: ReminderKind::Lead(Stage::Second), wait: SECOND_REMINDER, place: Place::main(channel), to: Recipient::Manager });
            }
            // A teamlead whose team is not working is reminded of nothing.
            RoleScope::Teamlead(_) => {}
            // Kept while the user may still discuss what it handed in.
            RoleScope::Worker(_) if work::awaited(self.b, view, &a.id)? => {}
            RoleScope::Worker(_) => {
                out.push(Due { subject: a.id.to_string(), kind: ReminderKind::Free, wait: FIRST_REMINDER, place: Place::main(channel), to: Recipient::Teamlead });
            }
            // A manager serves no intent: its plan ended above.
            RoleScope::Manager => {}
        }
        Ok(out)
    }
}

/// The words of a reminder. Messages to agents are content, not UI text.
fn reminder_text(kind: ReminderKind, a: &Agent) -> String {
    match kind {
        ReminderKind::Task(Stage::First) => "Your task is still open and you have been idle for 10 minutes. If you are waiting for something, say what; else go on or deliver.".into(),
        ReminderKind::Task(Stage::Second) => format!("Agent {} has been idle for 30 minutes on a task that is still open.", a.id),
        ReminderKind::Lead(Stage::First) => "Your team is working and you have been idle for 10 minutes. If you are waiting for something, say what.".into(),
        ReminderKind::Lead(Stage::Second) => format!("Teamlead {} has been idle for 30 minutes while its team is working.", a.id),
        ReminderKind::Free => format!("Worker {} has been idle for 10 minutes with no task. Close it if it is not needed: idle agents hold memory.", a.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bound itself, by the two times on the row: no clock is read.
    #[test]
    fn a_start_was_steady_from_ten_minutes_up_to_its_end() {
        let up = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let ended = |up_since, lived| {
            let start = Start { harness: "codex".into(), model: None, dir: "/".into(), started_by: By::Workriver };
            let a = new_worker(&MachineId::parse("0193a000-0000-7000-8000-00000000000a").unwrap(), &ProjectId::new(), &IntentId::new(), "a", start);
            Agent { up_since, state_since: up + lived, ..a }.was_steady()
        };
        let short = Duration::from_millis(1);
        assert_eq!([STEADY - short, STEADY, STEADY + short].map(|lived| ended(Some(up), lived)), [false, true, true]);
        assert!(!ended(None, STEADY), "never up");
        assert!(!ended(Some(up + short), Duration::ZERO), "a clock set back");
    }
}
