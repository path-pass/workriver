//! The agent runtime as `agents` sees it, in the terms of runtime.md sections 2 and 12:
//! commands go down, each with an action id and its exact target; events come up. The sidecar
//! keeps three durable states per action id (`accepted`, `possibly_issued`, `done` with its
//! outcome) and answers `asked` with them. An action id alone does not prove an effect.
//!
//! N1 has one implementation, the stand-in of README 9.1 ([`super::stand_in`], for tests
//! only); N2 brings the sidecar behind the same trait. Code that knows a harness is never here.

use std::fmt;

use workriver_chat::{DeliveryKey, Posts, Recipient};

use crate::access::Role;
use crate::ids::{AgentId, IntentId, MessageId, ProjectId};
use crate::projects::Approvals;

/// An action id (runtime.md 2): what a sidecar keeps its three states by. A delivery's is
/// its key (chat.md 3.2); a launch's and a close's name their agent and generation; an
/// order's is the order's id. It is always asked of one agent and generation
/// ([`Runtime::asked`]), or, for a sweep, of the machine ([`Runtime::asked_sweep`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionId(String);

impl ActionId {
    /// The launch of `agent`'s generation `generation`.
    pub fn spawn(agent: &AgentId, generation: u32) -> ActionId {
        ActionId(format!("spawn:{agent}/{generation}"))
    }

    /// The close of `agent`'s generation `generation`.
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

/// What a sidecar has of an action id (runtime.md 2; inputs.md 1.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionState {
    /// It never received the id.
    Unknown,
    /// Received; nothing was written to the harness.
    Accepted,
    /// It was about to write to the harness, or did: the effect may have happened.
    PossiblyIssued,
    /// The harness's own confirmation is in.
    Done(Done),
}

/// An action's outcome, as the sidecar recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Spawned(Spawned),
    /// The prompt was given and started this turn.
    Prompted { turn: u32 },
    /// The stop was written to that turn. Whether it stopped it is the turn's end.
    Interrupted { turn: u32 },
    Closed(CloseOutcome),
    Swept(Vec<(Process, ProcessOutcome)>),
    /// The harness refused it; its error, as it said it.
    Failed(String),
}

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
    /// For the sidecar's: `/api/sidecar` only.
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

/// What a launch that came up reports of itself: what its `hello` carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spawned {
    pub runs_model: Option<String>,
    pub runs_version: Option<String>,
    pub session: Option<String>,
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

/// Why a command did not come back with its outcome. Three things are kept apart: nothing
/// was done; something may have been done; the harness refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// Not reached: the sidecar does not answer and nothing was done.
    Unreachable,
    /// No answer: the command went out and nothing came back; it may have taken effect. Ask.
    Lost,
    /// No confirmation: written to the harness, or it may have been (a repeat of an id
    /// `possibly_issued` that is not issued again), and the harness did not confirm it.
    NoConfirmation,
    /// The harness is not installed on this machine.
    HarnessMissing,
    /// The harness refused, with its own error as it said it.
    Harness(String),
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fail::Unreachable => f.write_str("the sidecar does not answer"),
            Fail::Lost => f.write_str("no answer came"),
            Fail::NoConfirmation => f.write_str("the harness did not confirm"),
            Fail::HarnessMissing => f.write_str("the harness is not installed on this machine"),
            Fail::Harness(e) => f.write_str(e),
        }
    }
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Finished,
    Interrupted,
    /// Not known: the sidecar restarted and cannot tell (runtime.md 2).
    Unknown,
}

/// A state the sidecar reports of a running agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    Idle,
    Working,
    /// An approval waits.
    Blocked,
}

/// What a sidecar says at each connect (runtime.md 2, `hello`; S1): its agent's state and
/// turn, and what its harness reports it runs. The approvals' pending set is `inputs`' (X19).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub state: Live,
    pub turn: u32,
    pub session: Option<String>,
    pub runs_model: Option<String>,
    pub runs_version: Option<String>,
}

/// Liveness has three answers (runtime.md 12.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Liveness {
    /// A sidecar of that generation is connected, bound by its `hello`, which it carries.
    Alive(Hello),
    /// Known dead: the sidecar said so, or the machine shows it. Never a missing connection.
    Dead,
    /// Everything else. Nothing irreversible follows from it.
    NotKnown,
}

/// What a prompt came to at the sidecar (runtime.md 12.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompted {
    /// Given; it started this turn (or, repeated, the turn it started then).
    Turn(u32),
    /// Not written: a turn runs, a request is open, or another prompt may be in the harness.
    /// The id stays `accepted`.
    Busy,
}

/// What a sidecar tells the daemon of its agent (runtime.md 2, sidecar → daemon), as far as
/// N1 has it. What each may change is runtime.md 12.3's table, in `agents`' `rule`. The
/// approvals' `pending` notices are `inputs`' (X19) and not here yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// S1, at each connect.
    Hello(Hello),
    /// S2: its state and its turn.
    State { state: Live, turn: u32 },
    /// S2: the harness died and the sidecar knows it: known dead.
    Stopped,
    /// S2: the quota is exhausted, until when if it said.
    Quota { until: Option<String> },
    /// S5: the prompt with this action id was taken and started `turn`.
    Echo { action: ActionId, turn: u32 },
    /// S6: a turn ended; the action that started it, if one did; for an interrupted turn,
    /// the stop that names it, if one does; whether every post of the turn was seen.
    TurnEnded { turn: u32, how: How, started_by: Option<ActionId>, stopped_by: Option<ActionId>, posts: Posts },
    /// S7: the generation was closed.
    Closed { outcome: CloseOutcome },
}

/// The agent runtime: one implementation in N1, the stand-in. Every method is synchronous
/// and is called outside any unit of work (code.md checklist row 7: accept, act, record),
/// by the step that holds that agent's turn (runtime.md 12.1 item 3).
///
/// **Every call returns within a bound** (N2 sets the numbers) and ends one of three ways:
/// with its outcome; [`Fail::Unreachable`] (nothing was done); [`Fail::Lost`] or
/// [`Fail::NoConfirmation`] (something may have been done: ask). After the last two no row
/// changes, so `agents` keeps a deadline and asks again (runtime.md 12.1).
pub trait Runtime: Send + Sync {
    /// Starts the launch's sidecar and harness for that generation. A launch of a generation
    /// is never made beside a lower one of the same agent: `agents` claims a new generation
    /// only when the present one is known dead or its close is accounted for.
    fn spawn(&self, action: &ActionId, launch: &Launch) -> Result<Spawned, Fail>;
    /// Gives the prompt to that generation, under the sidecar's checks of runtime.md 12.5:
    /// its record first, then `busy`.
    fn prompt(&self, action: &ActionId, agent: &AgentId, generation: u32, text: &str) -> Result<Prompted, Fail>;
    /// Stops that turn of that generation.
    fn interrupt(&self, action: &ActionId, agent: &AgentId, generation: u32, turn: u32) -> Result<(), Fail>;
    /// Closes that generation, and only it.
    fn close(&self, action: &ActionId, agent: &AgentId, generation: u32) -> Result<CloseOutcome, Fail>;
    /// Signals the named processes that still match (pid, start, marker), and only those.
    fn sweep(&self, action: &ActionId, processes: &[Process]) -> Result<Vec<(Process, ProcessOutcome)>, Fail>;
    /// Which of the three states an action of that agent and generation is in, with its
    /// outcome (`asked`): through its sidecar, or from its file when none is connected, where
    /// only `done` is final while the generation is not known dead.
    fn asked(&self, agent: &AgentId, generation: u32, action: &ActionId) -> Result<ActionState, Fail>;
    /// The same for a sweep, whose record the machine's daemon keeps (it names no agent).
    fn asked_sweep(&self, action: &ActionId) -> Result<ActionState, Fail>;
    /// Whether that generation is alive, known dead, or not known (runtime.md 12.2).
    fn live(&self, agent: &AgentId, generation: u32) -> Liveness;
}

/// A recipient as an action id writes it: `human`, `agent:<id>`, `manager`, `teamlead`, the
/// way chat stores it.
pub(crate) fn recipient_code(r: &Recipient) -> String {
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
