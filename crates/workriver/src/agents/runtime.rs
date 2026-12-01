//! The agent runtime as `agents` sees it (runtime.md 12.8): requests are published to a
//! sidecar, and what the sidecar did comes back as events. No method waits for a sidecar and
//! none returns what a sidecar did. The sidecar keeps three durable states per action id
//! (`accepted`, `possibly_issued`, `done` with its outcome); an action id alone does not prove
//! an effect.
//!
//! N1 has one implementation, the stand-in of README 9.1 ([`super::stand_in`], for tests
//! only), which plays the sidecar; N2 brings the real sidecar behind the same trait. Code that
//! knows a harness is never here.

use std::fmt;

use workriver_chat::{DeliveryKey, Posts, Recipient};

use crate::access::Role;
use crate::ids::{AgentId, IntentId, MessageId, ProjectId};
use crate::projects::Approvals;

/// An action id (runtime.md 2): what a sidecar keeps its three states by. Its text is
/// `close:<agent>/<generation>` for a close (whoever asked, it is one close);
/// `prompt:<message>/<recipient>` for a delivery, its key (chat.md 3.2), the recipient as
/// `human`, `manager`, `teamlead` or `agent:<agent>`; and `order:<id>` for a stop, an answer
/// or a sweep, the order's id.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionId(String);

impl ActionId {
    /// The close of `agent`'s generation `generation`: whoever asked, it is one close.
    pub fn close(agent: &AgentId, generation: u32) -> ActionId {
        ActionId(format!("close:{agent}/{generation}"))
    }

    /// A delivery: its key, `(message, recipient)`.
    pub fn delivery(key: &DeliveryKey) -> ActionId {
        ActionId(format!("prompt:{}/{}", key.message, recipient_code(&key.recipient)))
    }

    /// An order on an agent or on processes: the user's `agent_order`'s id, or the one made
    /// for a teamlead's own command (inputs.md 2.4).
    pub fn order(id: &str) -> ActionId {
        ActionId(format!("order:{id}"))
    }

    /// The delivery this action is, if it is one.
    pub fn delivery_key(&self) -> Option<DeliveryKey> {
        let (message, recipient) = self.0.strip_prefix("prompt:")?.split_once('/')?;
        Some(DeliveryKey { message: MessageId::parse(message).ok()?, recipient: recipient_from_code(recipient)? })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ActionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A recipient as an action id writes it: `human`, `agent:<id>`, `manager`, `teamlead`, the
/// way chat stores it.
fn recipient_code(r: &Recipient) -> String {
    match r {
        Recipient::Human => "human".into(),
        Recipient::Agent(id) => format!("agent:{id}"),
        Recipient::Manager => "manager".into(),
        Recipient::Teamlead => "teamlead".into(),
    }
}

fn recipient_from_code(code: &str) -> Option<Recipient> {
    Some(match code {
        "human" => Recipient::Human,
        "manager" => Recipient::Manager,
        "teamlead" => Recipient::Teamlead,
        _ => Recipient::Agent(AgentId::parse(code.strip_prefix("agent:")?).ok()?),
    })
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
    /// This outcome, recorded first, joined with a later one: each process is named once, by
    /// its identity (pid and start). A process both name takes the later verdict; one only
    /// the earlier names (tied by the tree or the session, which no marker sweep finds) is
    /// kept as it was.
    pub fn joined(mut self, later: CloseOutcome) -> CloseOutcome {
        let named: Vec<(u32, String)> = later.ended.iter().chain(&later.alive).chain(&later.unverifiable).map(|p| (p.pid, p.start.clone())).collect();
        for list in [&mut self.ended, &mut self.alive, &mut self.unverifiable] {
            list.retain(|p| !named.iter().any(|(pid, start)| *pid == p.pid && *start == p.start));
        }
        self.ended.extend(later.ended);
        self.alive.extend(later.alive);
        self.unverifiable.extend(later.unverifiable);
        self
    }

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

/// What is asked of an agent (runtime.md 12.1 item 1), as its sidecar reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Prompt { text: String },
    /// A stop of that turn.
    Stop { turn: u32 },
    /// An answer to an open request of the harness: `inputs`' (its slice comes next).
    Answer { request: String, answer: String },
    Close,
}

/// What the dispatch writes to a bound connection (runtime.md 12.1 items 2 and 4): the whole
/// set owed, which replaces what the sidecar holds unwritten; or one more request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Publish {
    Owed(Vec<Request>),
    Ask(Request),
}

/// One request owed to an agent's sidecar: read from the rows, never from memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub action: ActionId,
    pub generation: u32,
    pub what: Asked,
}

/// A state the sidecar reports of a running agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    Idle,
    Working,
    /// An approval waits.
    Blocked,
}

/// What a sidecar says at each connect (runtime.md 2, `hello`; S1). Before its harness is up
/// (it starts it only after reading its first `owed`) `state` is none and it states no
/// session, model or version. The approvals' pending set is `inputs`' (X19).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub state: Option<Live>,
    pub turn: u32,
    pub session: Option<String>,
    pub runs_model: Option<String>,
    pub runs_version: Option<String>,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Finished,
    Interrupted,
    /// Not known: the sidecar restarted and cannot tell (runtime.md 2).
    Unknown,
}

/// What the harness confirmed of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// The prompt was given and started this turn.
    Prompted { turn: u32 },
    /// The interrupt of that turn was issued. Whether it stopped it is the turn's end.
    Interrupted { turn: u32 },
    /// The stop's turn was not running, or the sidecar had read a close first.
    AlreadyEnded,
    /// The harness took the answer.
    Answered,
}

/// Why a request was not written to the harness: known not given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unwritten {
    /// The sidecar had read a close of its generation.
    Closed,
    /// The harness is gone.
    HarnessGone,
    /// The request it answers has ended.
    RequestEnded,
}

/// A request's one outcome (runtime.md 12.1 item 3, 12.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Done(Done),
    NotWritten(Unwritten),
    /// Possibly issued, and not issued again under inputs.md 1.3; `gone` when the harness is
    /// gone with it (`agent_gone`), else it lives and nothing shows (`no_echo`).
    InDoubt { gone: bool },
}

/// What a sidecar tells the daemon of its agent (runtime.md 2, sidecar → daemon), as far as
/// N1 has it. What each may change is runtime.md 12.3's table, in the daemon's consumer. The
/// approvals' `pending` notices are `inputs`' (X19) and not here yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// S2: its state and its turn. The first one after its harness came up states the
    /// session, the model and the version it runs (X11).
    State { state: Live, turn: u32, session: Option<String>, runs_model: Option<String>, runs_version: Option<String> },
    /// S2: the harness died, or never came up, and the sidecar knows it: known dead.
    Stopped { reason: Option<String> },
    /// S2: the quota is exhausted, until when if it said.
    Quota { until: Option<String> },
    /// S5: the prompt with this action id waits behind a turn or a request; the sidecar
    /// keeps it. Not an outcome.
    Busy { action: ActionId },
    /// S5: the one outcome of a request (for a prompt, its echo).
    Outcome { action: ActionId, how: How },
    /// S6: a turn ended; the action that started it, if one did; for an interrupted turn,
    /// the stop that names it, if one does; whether every post of the turn was seen.
    TurnEnded { turn: u32, how: Ended, by_action: Option<ActionId>, stopped_by: Option<ActionId>, posts: Posts },
    /// S7: the generation was closed.
    Closed { outcome: CloseOutcome },
}

/// One action of a sidecar's record, as its file keeps it (runtime.md 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    Accepted,
    PossiblyIssued,
    Done(How),
    /// A close carried out: what it ended and what it left (its outcome is the `closed`
    /// notice, so its record keeps it whole).
    Closed(CloseOutcome),
}

/// What reading a dead generation's file found of one action (runtime.md 12.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordRead {
    Found(Recorded),
    /// The file was read, and the sidecar never received this id.
    Absent,
    /// The file or its directory cannot be read: it decides nothing.
    Unreadable,
}

/// What this machine shows of a generation with no connection (runtime.md 12.2). `alive` is
/// not asked: it is the binding the consumer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    Dead,
    NotKnown,
}

/// What goes into the daemon's one queue (runtime.md 12.1 item 4, 12.8). The entry makes
/// `Connected` and `Notice` from an authenticated frame ([`super::Agents::frame`]) and
/// `Disconnected`; the runtime reports a child's exit and a sweep's completion; `Changed` and
/// `Deadline` are the daemon's own. `Changed` names no agent: the consumer's pass reads the
/// rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A sidecar said `hello` on `conn`; its agent and generation are its token's, as the
    /// reader authenticated it, never the frame's word.
    Connected { conn: Conn, agent: AgentId, generation: u32, hello: Hello },
    /// A notice that came on `conn`. Whose it is, is the binding's.
    Notice { conn: Conn, notice: Notice },
    Disconnected { conn: Conn },
    /// A sidecar child this daemon spawned exited.
    ChildExited { agent: AgentId, child: ChildId, generation: u32, error: Option<String> },
    /// Rows that a reaction of `agents` reads were committed.
    Changed,
    /// The consumer's deadline for that agent: observe again.
    Deadline { agent: AgentId },
    Swept(Swept),
}

/// The agent runtime (runtime.md 12.8). The daemon's consumer calls it after its unit
/// returned, never inside it; no method waits for another process.
pub trait Runtime: Send + Sync {
    /// Starts the sidecar child of a claimed launch. Returns when the child is started or
    /// could not be; what the sidecar does, and the child's exit, come as events.
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail>;
    /// Writes to a bound connection and returns. `false`: that connection is gone.
    fn publish(&self, to: Conn, what: Publish) -> bool;
    /// Ends a connection (runtime.md 12.1 item 4, 12.3); its sidecar says `hello` again.
    fn hang_up(&self, conn: Conn);
    /// Ends every sidecar connection, those yet to bind included: a consumer that panicked
    /// is begun again as at the daemon's start (runtime.md 12.7).
    fn hang_up_all(&self);
    /// What this machine shows of a generation with no connection: a local observation.
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed;
    /// One action of a generation known dead, read from its file.
    fn recorded(&self, agent: &AgentId, generation: u32, action: &ActionId) -> RecordRead;
    /// Starts a sweep on this machine, under `action` (the machine's record keeps it one
    /// effect). Its completion comes back as [`Event::Swept`].
    fn sweep(&self, action: &ActionId, target: &SweepTarget);
}
