//! The agent runtime as `agents` sees it (runtime.md 12.8; sidecar.md 3): what a sidecar
//! says comes as its protocol's frames ([`workriver_sidecar::protocol`]), and what the daemon
//! says to it is published as those frames. No method waits for a sidecar and none returns
//! what a sidecar did. Code that knows a harness is never here.
//!
//! The tests' runtime drives the real sidecar core (`workriver_sidecar::testing`); N2's
//! daemon drives a real sidecar binary over its WebSocket.

use std::fmt;

use workriver_sidecar::file::{Evidence, Notices};
use workriver_sidecar::protocol::{Decoded, FromDaemon, Hello, ToDaemon};

use crate::access::Role;
use crate::ids::{AgentId, IntentId, ProjectId};
use crate::projects::Approvals;

/// An action id (sidecar.md 3.4): what a sidecar keeps its record by. Its text is the
/// delivery's ([`crate::delivery::Delivery::action`]) or, for a user's sweep, `order:<id>`;
/// the sidecar reads it as opaque.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionId(pub String);

impl ActionId {
    pub fn as_str(&self) -> &str {
        &self.0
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
pub struct ChildId(pub u64);

/// What a launch starts (runtime.md 9; data.md 6.2). Its tokens are secrets: `Debug` shows
/// none of them.
#[derive(Clone)]
pub struct Launch {
    pub agent: AgentId,
    pub generation: u32,
    pub role: Role,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub name: String,
    pub harness: String,
    /// The harness's executable on this machine (`machine_harness.path`), read in the unit that
    /// issues the tokens: the runtime reads no store (sidecar.md 12.1). None: not installed.
    pub harness_path: Option<String>,
    pub model: Option<String>,
    pub dir: String,
    pub approvals: Approvals,
    /// The harness's own session to resume, when the agent has one (runtime.md 7).
    pub resume: Option<String>,
    /// For the agent's environment (`WORKRIVER_TOKEN`).
    pub agent_token: String,
    /// For the sidecar's: its connection only.
    pub sidecar_token: String,
}

impl fmt::Debug for Launch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Launch")
            .field("agent", &self.agent)
            .field("generation", &self.generation)
            .field("role", &self.role)
            .field("harness", &self.harness)
            .field("harness_path", &self.harness_path)
            .field("model", &self.model)
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

/// Why the sidecar child could not be started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// The harness is not installed on this machine.
    HarnessMissing,
    /// The child did not start, with why.
    Failed(String),
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fail::HarnessMissing => f.write_str("the harness is not installed on this machine"),
            Fail::Failed(e) => f.write_str(e),
        }
    }
}

/// A process as the page lists it, and as a close's outcome names it, so that a sweep can
/// name it again (runtime.md 5; inputs.md 2.4: there is no "all").
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Process {
    pub pid: u32,
    pub start: String,
    pub marker: String,
}

impl Process {
    fn json(&self) -> serde_json::Value {
        serde_json::json!({ "pid": self.pid, "start": self.start, "marker": self.marker })
    }

    /// The process [`Process::json`] wrote; none for anything else.
    fn of_json(v: &serde_json::Value) -> Option<Process> {
        let o = v.as_object().filter(|o| o.len() == 3)?;
        Some(Process { pid: u32::try_from(o.get("pid")?.as_u64()?).ok()?, start: o.get("start")?.as_str()?.to_string(), marker: o.get("marker")?.as_str()?.to_string() })
    }
}

/// What a close found, in runtime.md 5's three kinds (data.md 6.2, `close_outcome`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloseOutcome {
    /// The processes it ended.
    pub ended: Vec<Process>,
    /// What it could not end.
    pub alive: Vec<Process>,
    /// What it could not tell: an environment it could not read. Never signalled.
    pub unverifiable: Vec<Process>,
}

impl CloseOutcome {
    /// As `agent.close_outcome` keeps it.
    pub fn json(&self) -> String {
        self.value().to_string()
    }

    /// As the API answers it: the same three lists.
    pub fn value(&self) -> serde_json::Value {
        let list = |v: &[Process]| v.iter().map(Process::json).collect::<Vec<_>>();
        serde_json::json!({ "ended": list(&self.ended), "alive": list(&self.alive), "unverifiable": list(&self.unverifiable) })
    }

    /// The outcome [`CloseOutcome::json`] kept; none for any other text (a damaged record),
    /// which a reader takes for a broken store, never for data.
    pub fn of_json(text: &str) -> Option<CloseOutcome> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let o = v.as_object().filter(|o| o.len() == 3)?;
        let list = |k: &str| o.get(k)?.as_array()?.iter().map(Process::of_json).collect::<Option<Vec<_>>>();
        Some(CloseOutcome { ended: list("ended")?, alive: list("alive")?, unverifiable: list("unverifiable")? })
    }
}

/// What a sweep did to one process (inputs.md 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessOutcome {
    Ended,
    Alive,
    Unverifiable,
}

/// What a sweep is to signal (runtime.md 12.8): the processes the user named, or what is left
/// with a dead generation's marker, for its close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SweepTarget {
    Processes(Vec<Process>),
    Marker { agent: AgentId, generation: u32 },
}

/// A sweep's completion (runtime.md 12.8), an event of the daemon's one queue. `of`: the agent
/// and generation it was for (a close's marker sweep); a user's sweep names none and settles
/// that order by its action id (`inputs`'). A sweep that was started always ends in exactly
/// one `Swept` (sidecar.md 12.2): `failed` says why it did not run to its end, and then
/// `outcome` says nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swept {
    pub of: Option<(AgentId, u32)>,
    pub action: ActionId,
    pub outcome: Vec<(Process, ProcessOutcome)>,
    pub failed: Option<String>,
}

impl Swept {
    /// The outcome in a close's three kinds.
    pub fn as_close(&self) -> CloseOutcome {
        let mut out = CloseOutcome::default();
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

/// What goes into the daemon's one queue (runtime.md 12.1 item 4, 12.8). The entry makes
/// `Connected` and `Frame` from an authenticated connection, and `Disconnected`; the runtime
/// sends a child's exit, a sweep's completion and `Look`; `Changed`, `WalkOn` and `LaunchDue`
/// are the daemon's own, and so is `Look` from the shell's timer. `Changed` names no agent: the consumer's pass reads the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A sidecar said `hello` on `conn`; its agent and generation are its token's, as the
    /// entry authenticated it, never the frame's word.
    Connected { conn: Conn, agent: AgentId, generation: u32, hello: Box<Hello> },
    /// A frame that came on `conn` after its `hello`, as the daemon decodes it (sidecar.md
    /// 3.2). Whose it is, is the binding's.
    Frame { conn: Conn, frame: Decoded<ToDaemon> },
    Disconnected { conn: Conn },
    /// A sidecar child this daemon spawned exited.
    ChildExited { agent: AgentId, child: ChildId, generation: u32, error: Option<String> },
    /// Rows were committed: the store's change notice.
    Changed,
    /// The consumer's walk over what this machine keeps is not at its end: it goes on from
    /// where it stands (no rows need have changed).
    WalkOn,
    /// Look at this agent again: the shell's timer after a step of the consumer's own that did
    /// not complete, or the runtime's word after `NotKnown` (sidecar.md 2.6: whatever answered
    /// `NotKnown` owes the next look).
    Look { agent: AgentId },
    /// The launch timer of that generation ran out (sidecar.md 2.7).
    LaunchDue { agent: AgentId, generation: u32 },
    Swept(Swept),
    /// Things arrived for these agents outside the consumer (a command's stop or close): their
    /// bound sidecars are told `more`.
    More { agents: Vec<AgentId> },
}

/// The agent runtime (runtime.md 12.8). The daemon's consumer calls it after its unit
/// returned, never inside it; no method waits for another process.
pub trait Runtime: Send + Sync {
    /// Starts the sidecar child of a claimed launch. Returns when the child is started or
    /// could not be; what the sidecar does, and the child's exit, come as events.
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail>;
    /// Ends the sidecar child this runtime holds for that generation, by its handle (KILL), and
    /// returns without waiting; the exit comes as [`Event::ChildExited`]. It holds none (after a
    /// daemon's restart): nothing (sidecar.md 12.1; decision 88). Says what it did.
    fn kill(&self, agent: &AgentId, generation: u32) -> Killed;
    /// Writes one frame to a connection and returns. `false`: that connection is gone.
    fn publish(&self, to: Conn, frame: FromDaemon) -> bool;
    /// Ends a connection (runtime.md 12.1 item 4, 12.3); its sidecar says `hello` again.
    fn hang_up(&self, conn: Conn);
    /// Ends every sidecar connection, those yet to bind included: a consumer that panicked
    /// is begun again as at the daemon's start (runtime.md 12.7).
    fn hang_up_all(&self);
    /// What this machine shows of a generation with no connection: a local observation, never a
    /// wait. With `NotKnown` it has arranged the event that brings the next look (sidecar.md
    /// 2.6): the child's exit, the lock's thread, or its own timer, as [`Event::Look`].
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed;
    /// What the file of a generation known dead shows of one action (sidecar.md 4.2, its one
    /// reader of an action row).
    fn evidence(&self, agent: &AgentId, generation: u32, action: &str) -> Evidence;
    /// The notices of a generation known dead above `after`, read from its file through the
    /// bounded page (sidecar.md 4.2 step 1). `Err`: the file cannot be read.
    fn notices(&self, agent: &AgentId, generation: u32, after: u64, limit: usize) -> Result<Notices, String>;
    /// Starts a sweep on this machine, under `action` (the machine's record keeps it one
    /// effect). It always ends in exactly one [`Event::Swept`], its failure included (sidecar.md
    /// 12.2).
    fn sweep(&self, action: &ActionId, target: &SweepTarget);
}

/// What [`Runtime::kill`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Killed {
    /// It holds no child of that generation that has not exited: nothing was sent.
    NoChild,
    /// The signal was sent to its child; the exit comes as an event.
    Signalled,
    /// It holds such a child but cannot show now that it is still its own, or the signal
    /// failed: nothing was sent, and the kill is owed again (sidecar.md 2.7).
    NotNow(String),
}

/// What this machine shows of a generation with no connection (runtime.md 12.2). `alive` is
/// not asked: it is the binding the consumer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Dead,
    NotKnown,
}
