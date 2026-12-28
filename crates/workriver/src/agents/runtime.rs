//! The agent runtime as `agents` sees it (runtime.md 12.8; sidecar.md 3): what a sidecar
//! says comes as its protocol's frames ([`workriver_sidecar::protocol`]), and what the daemon
//! says to it is published as those frames. No method waits for a sidecar and none returns
//! what a sidecar did. Code that knows a harness is never here.
//!
//! The tests' runtime drives the real sidecar core (`workriver_sidecar::testing`); N2's
//! daemon drives a real sidecar binary over its WebSocket.

use std::fmt;

use workriver_sidecar::protocol::{FromDaemon, Hello, ToDaemon};

use crate::access::{Role, Secret};
use crate::ids::{MachineId, AgentId, IntentId, ProjectId, ThingId};

/// An action id (sidecar.md 3.4): what a sidecar keeps its record by. Its text is the
/// delivery's ([`crate::delivery::Delivery::action`]) or, for a user's sweep, `order:<id>`;
/// the sidecar reads it as opaque.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ActionId(pub String);

impl ActionId {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The sweep before the spawn of `agent`'s `generation` (sidecar.md 6.4):
    /// `launch:<agent id>/<generation>`, kept in `machine.sqlite` only.
    pub fn launch(agent: &AgentId, generation: u32) -> ActionId {
        ActionId(format!("launch:{}/{generation}", agent.as_str()))
    }

    /// The agent and generation a launch's action id names; none for any other action.
    pub fn launch_of(&self) -> Option<(AgentId, u32)> {
        let (a, g) = self.0.strip_prefix("launch:")?.rsplit_once('/')?;
        Some((AgentId::parse(a).ok()?, g.parse().ok()?))
    }
}

impl fmt::Display for ActionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A connection a sidecar said `hello` on, as the entry numbers it. The daemon's memory, not
/// a record: a later `hello` of the same generation is on a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Conn(pub u64);

/// A sidecar child the daemon started, as the runtime numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct ChildId(pub u64);

/// What a launch starts (runtime.md 9; data.md 6.2). Its tokens are secrets: `Debug` shows
/// none of them.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Launch {
    pub agent: AgentId,
    pub generation: u32,
    pub role: Role,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub name: String,
    pub harness: String,
    /// The harness's executable on this machine (`machine_harness.path`), read in the unit that
    /// issues the tokens: the runtime reads no store (sidecar.md 12.1). None: not registered.
    pub harness_path: Option<String>,
    pub model: Option<String>,
    /// Empty for a worker without an explicit directory.
    pub dir: String,
    /// The harness's own session to resume, when the agent has one (runtime.md 7).
    pub resume: Option<String>,
    /// For the agent's environment (`WORKRIVER_TOKEN`).
    #[serde(with = "crate::link::wire::token")]
    pub agent_token: Secret,
    /// For the sidecar's: its connection only.
    #[serde(with = "crate::link::wire::token")]
    pub sidecar_token: Secret,
}

/// Why the sidecar child could not be started.
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Fail {
    /// No path was registered, or the one on this launch cannot be run.
    Harness(super::HarnessError),
    /// The child did not start, with why.
    Failed(String),
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fail::Harness(super::HarnessError::NotAdded) => f.write_str("has not been added"),
            Fail::Harness(super::HarnessError::CannotRun) => f.write_str("was not found or cannot be run"),
            Fail::Failed(e) => f.write_str(e),
        }
    }
}

/// A process as a close's or a sweep's outcome names it (runtime.md 5), as the sidecar's
/// outcome does: its pid, its start, how it was found (a marker read, as `name=value`; empty
/// for one tied without one) and, for one `unverifiable`, why (6.0, A1).
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
#[derive(serde::Deserialize)]
pub struct Process {
    pub pid: u32,
    pub start: String,
    pub marker: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub why: Option<String>,
}

impl Process {
    /// The process as its serialized form wrote it, or one written before `why` was kept; none for
    /// anything else.
    fn of_json(v: &serde_json::Value) -> Option<Process> {
        let o = v.as_object()?;
        let why = match o.get("why") {
            None => None,
            Some(w) => Some(w.as_str()?.to_string()),
        };
        if o.len() != 3 + usize::from(why.is_some()) {
            return None;
        }
        Some(Process { pid: u32::try_from(o.get("pid")?.as_u64()?).ok()?, start: o.get("start")?.as_str()?.to_string(), marker: o.get("marker")?.as_str()?.to_string(), why })
    }
}

/// What a close found, in runtime.md 5's three kinds (data.md 6.2, `close_outcome`), and what
/// it needed and could not read (6.0, A4: `incomplete`), by name; empty for one that looked
/// everywhere.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[derive(serde::Deserialize)]
#[ts(export_to = "wire.ts")]
pub struct CloseOutcome {
    /// The processes it ended.
    pub ended: Vec<Process>,
    /// What it could not end.
    pub alive: Vec<Process>,
    /// What it could not check again before a signal, each with why. Never signalled.
    pub unverifiable: Vec<Process>,
    pub incomplete: Vec<String>,
}

impl CloseOutcome {
    /// Nothing found and nothing missing.
    pub fn is_empty(&self) -> bool {
        self.ended.is_empty() && self.alive.is_empty() && self.unverifiable.is_empty() && self.incomplete.is_empty()
    }

    /// As `agent.close_outcome` keeps it: through a JSON value, so its keys are in order.
    pub fn json(&self) -> String {
        serde_json::to_value(self).expect("an outcome has only text and numbers").to_string()
    }

    /// The outcome [`CloseOutcome::json`] kept, or one kept before `incomplete` was (its
    /// three lists alone); none for any other text (a damaged record), which a reader takes
    /// for a broken store, never for data.
    pub fn of_json(text: &str) -> Option<CloseOutcome> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let o = v.as_object()?;
        let incomplete = match o.get("incomplete") {
            None => Vec::new(),
            Some(i) => i.as_array()?.iter().map(|w| w.as_str().map(str::to_string)).collect::<Option<Vec<_>>>()?,
        };
        if o.len() != 3 + usize::from(o.contains_key("incomplete")) {
            return None;
        }
        let list = |k: &str| o.get(k)?.as_array()?.iter().map(Process::of_json).collect::<Option<Vec<_>>>();
        Some(CloseOutcome { ended: list("ended")?, alive: list("alive")?, unverifiable: list("unverifiable")?, incomplete })
    }
}

/// How an entry of the list was found (sidecar.md 6.3): one field, two forms.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Found {
    /// Our marker read from its environment, as `name=value`.
    Marker(String),
    /// The record its maker wrote: `harness.json`, for the harness a dead sidecar left. It
    /// needs no marker, and none is made up for it.
    Record,
}

/// As what an entry is listed (sidecar.md 6.3): the page's grouping, never what a sweep does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum ListedAs {
    /// A process of the agent's present generation.
    Generation,
    /// A leftover by our exact marker: of an agent that is not there, a generation its row
    /// has left, or one that is `stopped` or whose close is accounted for.
    Leftover,
    /// The harness its sidecar left: the lock free, `harness.json` naming a live process of
    /// the generation `launch.json` names.
    HarnessLeft,
}

/// An entry of the list (sidecar.md 6.3; inputs.md 2.4): what a sweep will need of a process,
/// **read as one fact**. A sweep carries it whole.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub pid: u32,
    pub start: u64,
    pub boot: String,
    pub found: Found,
    pub agent: AgentId,
    /// The list marked it as the agent's sidecar: the lock's file names this identity, and
    /// this process holds a descriptor of that file (6.0, B1). At most one entry of an agent.
    pub sidecar: bool,
    /// The generation `launch.json` named when it was listed (6.0, B5); none when that could
    /// not be read (the list says why in its `incomplete`).
    pub fence: Option<u32>,
    /// Its command's name, from the read that listed it (6.3).
    pub command: String,
}

/// An entry as the list shows it: the entry, and the page's grouping of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub machine: MachineId,
    pub entry: Entry,
    pub listed: ListedAs,
}

/// An entry as the page shows it and a sweep's order carries it, whole (inputs.md 2.4): one
/// form for the request, the row and the answer. The agent is its id's text.
#[derive(Clone, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(rename = "Listed", export_to = "wire.ts")]
pub struct ListedForm {
    pid: u32,
    start: u64,
    boot: String,
    found: Found,
    agent: String,
    sidecar: bool,
    /// Named always, `null` when it could not be read: a missing one is not an entry whole
    /// (serde takes a missing `Option` for `None` unless it is read by a function of its own).
    #[serde(deserialize_with = "<Option<u32> as serde::Deserialize>::deserialize")]
    fence: Option<u32>,
    command: String,
    listed: ListedAs,
    machine: String,
}

impl Listed {
    /// The entry's form, as the page shows it.
    pub fn form(&self) -> ListedForm {
        let e = &self.entry;
        ListedForm { machine: self.machine.to_string(), pid: e.pid, start: e.start, boot: e.boot.clone(), found: e.found.clone(), agent: e.agent.as_str().to_string(), sidecar: e.sidecar, fence: e.fence, command: e.command.clone(), listed: self.listed }
    }

    /// The entry's form as a JSON value, as a sweep's row keeps it.
    pub fn value(&self) -> serde_json::Value {
        serde_json::to_value(self.form()).expect("an entry's form has only text, numbers and flags")
    }

    /// The entry [`Listed::value`] wrote; why not, for anything else.
    pub fn of_value(v: serde_json::Value) -> Result<Listed, String> {
        let f: ListedForm = serde_json::from_value(v).map_err(|e| e.to_string())?;
        if let Found::Marker(m) = &f.found && m.split_once('=').map(|(name, _)| name) != Some(workriver_sidecar::launch::MARKER) {
            return Err("invalid process marker".into());
        }
        let agent = AgentId::parse(&f.agent).map_err(|e| e.to_string())?;
        Ok(Listed { machine: MachineId::parse(&f.machine).map_err(|e| e.to_string())?, entry: Entry { pid: f.pid, start: f.start, boot: f.boot, found: f.found, agent, sidecar: f.sidecar, fence: f.fence, command: f.command }, listed: f.listed })
    }
}

/// The list (sidecar.md 6.3): its entries, and what it needed and could not read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<Listed>,
    pub incomplete_by_agent: std::collections::BTreeMap<AgentId, Vec<String>>,
    /// Failures shown with leftovers. Keep the owner for R19, even after a stop or close.
    pub incomplete: Vec<(Option<AgentId>, String)>,
}

/// What one read of the table showed of an instance directory, read with the processes as
/// one fact ([`Runtime::processes`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct DirSeen {
    pub agent: AgentId,
    /// The fence (6.0, B5): the generation `launch.json` names, 0 with none; why not, when it
    /// cannot be read.
    pub fence: Result<u32, String>,
    /// The sidecar its lock's file names and that holds it (2.6; 6.0, B1).
    pub sidecar: Option<workriver_sidecar::process::Identity>,
    /// With its lock free, the live harness `harness.json` names of the generation
    /// `launch.json` names (6.5's evidence), and its command's name.
    pub left: Option<(workriver_sidecar::process::Identity, String)>,
}

/// How a process of [`Seen`] was found: our marker with this data directory's tag, its
/// agent, its generation and its value. Nothing else finds a process (sidecar.md 6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SeenBy {
    pub agent: AgentId,
    pub generation: u32,
    pub value: String,
}

/// One read of this machine's processes, before the rows group it ([`Runtime::processes`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Seen {
    pub boot: String,
    /// Each process taken, how, and its command's name.
    pub procs: Vec<(workriver_sidecar::process::Identity, SeenBy, String)>,
    pub dirs: Vec<DirSeen>,
    /// Every failure, including those whose owners an older data service cannot read.
    pub incomplete: Vec<String>,
    /// One owner per line of `incomplete`, unknown for all if the lengths differ.
    #[serde(default)]
    pub owners: Vec<Option<AgentId>>,
    /// The machine's git, for its card alone ([`super::reads::Ask::Card`]). None: not asked, not
    /// known, or an older machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<crate::code::Git>,
}

/// What a sweep did to one process (inputs.md 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum ProcessOutcome {
    Ended,
    Alive,
    Unverifiable,
}

/// What a sweep is to signal (runtime.md 12.8): the entries the user named, as the list gave
/// them; what is left with a dead generation's marker, for its close; or what every
/// generation below one to be started left, before its spawn (sidecar.md 6.4, section 9).
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum SweepTarget {
    Processes(Vec<Entry>),
    Marker { agent: AgentId, generation: u32 },
    Before { agent: AgentId, generation: u32 },
}

/// A sweep's completion (runtime.md 12.8), an event of the daemon's one queue. `of`: the agent
/// and generation it was for (a close's marker sweep); a user's sweep names none and settles
/// that order by its action id (`inputs`'). A sweep that was started always ends in exactly
/// one `Swept` (sidecar.md 12.2): `failed` says why it did not run to its end, and then
/// `outcome` says nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Swept {
    pub of: Option<(AgentId, u32)>,
    pub action: ActionId,
    pub outcome: Vec<(Process, ProcessOutcome)>,
    /// What it needed and could not read (6.0, A4), by name.
    pub incomplete: Vec<String>,
    /// A start happened since its right was read (6.0, B5), or its launch was told off while
    /// it was put aside: nothing was sent, and it starts nothing.
    pub superseded: bool,
    pub failed: Option<String>,
}

impl Swept {
    /// The outcome in a close's three kinds.
    pub fn as_close(&self) -> CloseOutcome {
        let mut out = CloseOutcome { incomplete: self.incomplete.clone(), ..CloseOutcome::default() };
        for (p, how) in &self.outcome {
            match how {
                ProcessOutcome::Ended => out.ended.push(p.clone()),
                ProcessOutcome::Alive => out.alive.push(p.clone()),
                ProcessOutcome::Unverifiable => out.unverifiable.push(p.clone()),
            }
        }
        out
    }
}

/// What the consumer gives a machine. Start includes Before and the spawn.
/// At the timer the machine checks how much time remains (sidecar.md 2.7).
#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum MachineOrder {
    Start(Launch),
    Kill(AgentId, u32),
    Observe { agent: AgentId, generation: u32, starting: bool },
    Deadline { agent: AgentId, generation: u32 },
    Sweep(ActionId, SweepTarget, String),
}

/// A local result travels through the same queue as an exit or a Swept.
/// A launch is ready only when the sidecar says so, never by Spawned.
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Report {
    Spawned(Result<ChildId, Fail>, CloseOutcome),
    Killed(Killed, bool),
    Observed { shows: Observed, left: Option<Result<Option<std::time::Duration>, String>> },
    Accepted { left: Result<Option<std::time::Duration>, String> },
    KillDeferred { left: Result<Option<std::time::Duration>, String> },
    Deadline { left: Result<Option<std::time::Duration>, String> },
}

/// What goes into the daemon's one queue (runtime.md 12.1 item 4, 12.8). The entry makes
/// `Connected` and `Frame` from an authenticated connection, and `Disconnected`; the runtime
/// sends a child's exit, a sweep's completion and `Look`; `Changed`, `Give` and `LaunchDue`
/// are the daemon's own, and so is `Look` from the shell's timer. `Changed` names no agent: the consumer's pass reads the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A sidecar said `hello` on `conn`; its agent and generation are its token's, as the
    /// entry authenticated it, never the frame's word.
    Connected { conn: Conn, agent: AgentId, generation: u32, hello: Box<Hello> },
    /// A frame that came on `conn` after its `hello`. Whose it is, is the binding's.
    Frame { conn: Conn, frame: ToDaemon },
    /// The first frame on `conn` was a `hello` of another protocol (sidecar.md 3.2): its number
    /// alone was read. Its agent and generation are its token's.
    OtherProtocol { conn: Conn, agent: AgentId, generation: u32, protocol: u32 },
    Disconnected { conn: Conn },
    /// Only this link ended. No observation of a process was made.
    LinkLost { conn: Conn },
    LinkOpened { machine: crate::ids::MachineId },
    /// A sidecar child this daemon spawned exited.
    ChildExited { agent: AgentId, child: ChildId, generation: u32, error: Option<String> },
    /// Rows were committed: the store's change notice.
    Changed,
    /// Look at this agent again: the shell's timer after a step of the consumer's own that did
    /// not complete, or the runtime's word after `NotKnown` (sidecar.md 2.6: whatever answered
    /// `NotKnown` owes the next look).
    Look { agent: AgentId },
    /// The launch timer of that generation ran out (sidecar.md 2.7).
    LaunchDue { agent: AgentId, generation: u32 },
    Swept(Swept),
    Report { agent: AgentId, generation: u32, report: Report },
    /// A committed unit wrote or voided the delivery of this thing to this agent
    /// (`tell_on_commits`): it is given to the agent's bound sidecar (delivery.md R2).
    Give { thing: ThingId, agent: AgentId },
}

/// The agent runtime (runtime.md 12.8). The daemon's consumer calls it after its unit
/// returned, never inside it; no method waits for another process.
pub trait Runtime: Send + Sync {
    /// Reports go back through the queue, even when already known.
    fn order(&'static self, order: MachineOrder, pending: &mut Vec<Event>);
    /// Writes one frame to a connection and returns. `false`: that connection is gone.
    fn publish(&self, to: Conn, frame: FromDaemon) -> bool;
    /// Ends a connection (runtime.md 12.1 item 4, 12.3); its sidecar says `hello` again.
    fn hang_up(&self, conn: Conn);
    /// Ends every sidecar connection, those yet to bind included: a consumer that panicked
    /// is begun again as at the daemon's start (runtime.md 12.7).
    fn hang_up_all(&self);
    /// One read of this machine's processes, made when asked, never polled (sidecar.md 6.3):
    /// every process whose marker has this data directory's tag; with each instance
    /// directory's fence, the sidecar its lock's file names, and the harness a dead
    /// sidecar left, read with the processes as one fact. `Err`: the boot or the table as a
    /// whole cannot be read (nothing is listed then).
    fn processes(&self) -> Result<Seen, String>;

    /// Only the data service reads over a link. The stand-in has a local runtime.
    fn machines(&self) -> Option<&dyn super::reads::Machines> { None }
}

/// Only the machine has these operations. The consumer has a Runtime.
pub trait Local: Send + Sync {
    /// Local adapter (runtime.md 12.8). Only enqueue reports, even when
    /// the machine knows the answer before the order returns. A sweep
    /// already queues its own Swept on completion.
    fn run_order(&'static self, order: MachineOrder, pending: &mut Vec<Event>) {
        let (agent, generation, report) = match order {
            MachineOrder::Start(l) => {
                let (agent, generation) = (l.agent.clone(), l.generation);
                self.start(l, pending);
                // Acceptance sets the time. The timer must cover Before too.
                let left = self.deadline(&agent, generation);
                (agent, generation, Report::Accepted { left })
            }
            MachineOrder::Kill(a, g) => {
                // O2 checks the machine clock at execution, too.
                let report = match self.deadline(&a, g) {
                    Ok(Some(left)) if left.is_zero() => {
                        let not_started = self.observe(&a, g) == Observed::NotStarted;
                        Report::Killed(self.kill(&a, g), not_started)
                    }
                    left => Report::KillDeferred { left },
                };
                (a, g, report)
            }
            MachineOrder::Observe { agent, generation, starting } => {
                let mut shows = self.observe(&agent, generation);
                let left = starting.then(|| self.deadline(&agent, generation));
                // No launch record and nothing running: O1 never arrived.
                if shows == Observed::Dead && matches!(left, Some(Ok(None))) {
                    shows = Observed::NotStarted;
                }
                (agent, generation, Report::Observed { shows, left })
            }
            MachineOrder::Deadline { agent, generation } => {
                let left = self.deadline(&agent, generation);
                (agent, generation, Report::Deadline { left })
            }
            MachineOrder::Sweep(action, target, _) => return self.sweep(&action, &target),
        };
        pending.push(Event::Report { agent, generation, report });
    }

    /// One O1. The hand-driven machine has no leftovers to sweep.
    fn start(&'static self, l: Launch, pending: &mut Vec<Event>) {
        let report = Report::Spawned(self.spawn(&l), CloseOutcome::default());
        pending.push(Event::Report { agent: l.agent, generation: l.generation, report });
    }

    /// Starts the sidecar child of a claimed launch. Returns when the child is started or
    /// could not be; what the sidecar does, and the child's exit, come as events.
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail>;
    /// Ends the sidecar child this runtime holds for that generation, by its handle (KILL), and
    /// returns without waiting; the exit comes as [`Event::ChildExited`]. It holds none (after a
    /// daemon's restart): nothing (sidecar.md 12.1; decision 88). Says what it did.
    fn kill(&self, agent: &AgentId, generation: u32) -> Killed;
    /// What this machine shows of a generation with no connection: a local observation, never a
    /// wait. With `NotKnown` it has arranged the event that brings the next look (sidecar.md
    /// 2.6): the child's exit, the lock's thread, or its own timer, as [`Event::Look`].
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed;
    /// What is left of the launch deadline of `agent`'s `generation`, by the time kept with
    /// the launch (sidecar.md 2.7, 6.0 B8): zero once it has passed; none when no time is kept
    /// (only the launch's ask makes its record: read it after the ask). Only reads. `Err`: it
    /// cannot be read now.
    fn deadline(&self, agent: &AgentId, generation: u32) -> Result<Option<std::time::Duration>, String>;
    /// Starts a sweep on this machine, under `action` (the machine's record keeps it one
    /// effect). It always ends in exactly one [`Event::Swept`], its failure included (sidecar.md
    /// 12.2).
    fn sweep(&self, action: &ActionId, target: &SweepTarget);
}

/// What [`Local::kill`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Killed {
    /// It holds no child of that generation that has not exited: nothing was sent.
    NoChild,
    /// The signal was sent to its child; the exit comes as an event.
    Signalled,
    /// It holds such a child but cannot show now that it is still its own, or the signal
    /// failed: nothing was sent, and the kill is owed again (sidecar.md 2.7).
    NotNow(String),
}

/// What a look that cannot say a start is dead saw (sidecar.md 2.6), for the page (page.md
/// 5.3 rows 1, 2, 8 and 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Unknown {
    /// The instance lock is held (by its sidecar, or by nothing identified).
    Held,
    /// The lock is free and a process of that start still runs: the harness its sidecar
    /// recorded, or, when it recorded none, a process that shows the start's marker.
    Runs,
    /// Nothing that says which: an execution of this runtime has the agent's turn, a record
    /// too young to say, or what it looked at could not be read. Looked at again.
    Unsure,
}

/// What this machine shows of a generation with no connection (runtime.md 12.2). `alive` is
/// not asked: it is the binding the consumer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Observed {
    Dead,
    NotKnown(Unknown),
    /// The sweep before that generation's spawn was asked, and neither the spawn was made nor
    /// the launch failed (sidecar.md 2.2, 2.6): nothing of it runs, and it is not dead.
    NotStarted,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listing_uses_owners_only_when_every_line_has_a_slot() {
        use crate::ids::Fresh;
        use serde_json::json;
        let agent = AgentId::new();
        let mut frame = json!({"boot": "b", "procs": [], "dirs": [], "incomplete": ["lock held", "unknown"]});
        let read = |frame| crate::agents::listing(&MachineId::parse(&workriver_unit::new_id()).unwrap(), &[], serde_json::from_value(frame).unwrap()).incomplete;
        let unknown = vec![(None, "lock held".to_string()), (None, "unknown".to_string())];
        assert_eq!(read(frame.clone()), unknown, "old machine");
        for owners in [json!([agent]), json!([agent, null, agent])] {
            frame["owners"] = owners;
            assert_eq!(read(frame.clone()), unknown, "{frame}");
        }
        frame["owners"] = json!([agent, null]);
        assert_eq!(read(frame), [(Some(agent), "lock held".into()), (None, "unknown".into())]);
    }

    fn p(pid: u32, why: Option<&str>) -> Process {
        Process { pid, start: "7".into(), marker: String::new(), why: why.map(str::to_string) }
    }

    /// The outcome as `agent.close_outcome` keeps it carries `incomplete` and each process's
    /// why, read back whole (sidecar.md 14.1.2, row 6's first item).
    #[test]
    fn an_outcome_keeps_its_incomplete_and_each_why() {
        let o = CloseOutcome { ended: vec![p(1, None)], alive: vec![], unverifiable: vec![p(2, Some("its marker no longer shows"))], incomplete: vec!["the daemon's identity: gone".into()] };
        assert_eq!(CloseOutcome::of_json(&o.json()), Some(o));
    }

    /// One kept before `incomplete` and `why` were (its three lists alone) is read as it was;
    /// anything else is damage, never an empty outcome.
    #[test]
    fn an_outcome_kept_before_is_read_and_damage_is_not() {
        let old = r#"{"ended":[{"pid":1,"start":"7","marker":""}],"alive":[],"unverifiable":[]}"#;
        assert_eq!(CloseOutcome::of_json(old), Some(CloseOutcome { ended: vec![p(1, None)], ..CloseOutcome::default() }));
        for bad in [
            r#"{"ended":[],"alive":[]}"#,
            r#"{"ended":[],"alive":[],"unverifiable":[],"incomplete":"x"}"#,
            r#"{"ended":[],"alive":[],"unverifiable":[],"incomplete":[],"more":1}"#,
            r#"{"ended":[{"pid":1,"start":"7","marker":"","why":3}],"alive":[],"unverifiable":[]}"#,
            r#"{"ended":[{"pid":1,"start":"7"}],"alive":[],"unverifiable":[]}"#,
        ] {
            assert_eq!(CloseOutcome::of_json(bad), None, "{bad}");
        }
    }

    /// A sweep's outcome as a close's carries what the sweep could not read.
    #[test]
    fn a_swept_carries_its_incomplete_into_the_close() {
        let s = Swept { of: None, action: ActionId("order:1".into()), outcome: vec![(p(3, Some("gone")), ProcessOutcome::Unverifiable)], incomplete: vec!["its record could not be read".into()], superseded: false, failed: None };
        let o = s.as_close();
        assert_eq!((o.unverifiable, o.incomplete), (vec![p(3, Some("gone"))], vec!["its record could not be read".to_string()]));
    }
}
