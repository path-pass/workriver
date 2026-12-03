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
        let list = |v: &[Process]| v.iter().map(Process::json).collect::<Vec<_>>();
        serde_json::json!({ "ended": list(&self.ended), "alive": list(&self.alive), "unverifiable": list(&self.unverifiable) }).to_string()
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

/// A sweep's completion (runtime.md 12.8), an event of the daemon's one queue. For a close it
/// names the agent and generation whose marker was swept; a user's sweep names none and
/// settles that order by its action id (`inputs`').
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swept {
    pub close: Option<(AgentId, u32)>,
    pub action: ActionId,
    pub outcome: Vec<(Process, ProcessOutcome)>,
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
/// reports a child's exit and a sweep's completion; `Changed`, `WalkOn` and `Deadline` are
/// the daemon's own. `Changed` names no agent: the consumer's pass reads the rows.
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
    /// The consumer's deadline for that agent: observe again.
    Deadline { agent: AgentId },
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
    /// Writes one frame to a connection and returns. `false`: that connection is gone.
    fn publish(&self, to: Conn, frame: FromDaemon) -> bool;
    /// Ends a connection (runtime.md 12.1 item 4, 12.3); its sidecar says `hello` again.
    fn hang_up(&self, conn: Conn);
    /// Ends every sidecar connection, those yet to bind included: a consumer that panicked
    /// is begun again as at the daemon's start (runtime.md 12.7).
    fn hang_up_all(&self);
    /// What this machine shows of a generation with no connection: a local observation.
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed;
    /// What the file of a generation known dead shows of one action (sidecar.md 4.2, its one
    /// reader of an action row).
    fn evidence(&self, agent: &AgentId, generation: u32, action: &str) -> Evidence;
    /// The notices of a generation known dead above `after`, read from its file through the
    /// bounded page (sidecar.md 4.2 step 1). `Err`: the file cannot be read.
    fn notices(&self, agent: &AgentId, generation: u32, after: u64, limit: usize) -> Result<Notices, String>;
    /// Starts a sweep on this machine, under `action` (the machine's record keeps it one
    /// effect). Its completion comes back as [`Event::Swept`].
    fn sweep(&self, action: &ActionId, target: &SweepTarget);
}

/// What this machine shows of a generation with no connection (runtime.md 12.2). `alive` is
/// not asked: it is the binding the consumer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Dead,
    NotKnown,
}
