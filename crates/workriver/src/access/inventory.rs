//! The permission inventory (permissions.md) as one fixed table, and the one `authorize`.
//!
//! Every way in is a row: its action, the principals it allows, and each one's scope. What
//! is not a row is refused, for everyone (rule 1). A row's state is not here: the module
//! that owns the target checks it after `authorize`, in the same transaction (rule 3), and
//! says so in its refusal (rule 6). The one state every row of section 3 shares, "page
//! machine, serving", is marked on the row ([`Row::needs_page_machine`]) for the owner to
//! check.
//!
//! Containing gives no right (rule 5): a scope compares the target's facts with the
//! principal's binding; nothing is inherited from a parent.

use std::fmt;

use super::chat::{self, Channel, Place};
use super::{Error, Principal, Role, Who, Why};
use crate::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId, TaskId};

/// One action of the inventory, as `<object>.<verb>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    // Section 3: writes on the page machine.
    ProjectMake,
    ProjectEdit,
    ProjectRepository,
    ProjectMachineApprovals,
    ProjectArchive,
    ProjectStartManager,
    MachineRegister,
    IntentMake,
    IntentEdit,
    IntentLeadModel,
    IntentRank,
    IntentDelegate,
    IntentStartTeam,
    IntentAbandon,
    IntentSupersede,
    IntentSplit,
    IntentDone,
    TodoWrite,
    TodoStart,
    MergeQueue,
    MergeTurn,
    MergeReturn,
    ChatPost,
    ChatMarkRead,
    InputVoid,
    GateAnswer,
    ApprovalAnswer,
    AgentOrderStop,
    AgentOrderClose,
    ProcessOrderSweep,
    ChatResend,
    AttachmentAdd,
    HarnessDetect,
    HarnessCheck,
    SyncRepair,
    // Section 4: the user's local entries.
    RouteSet,
    HubServe,
    HubEmergency,
    HubKeep,
    HarnessDetectHere,
    HarnessCheckHere,
    // Section 5: writes on a team's machine.
    TeamFinish,
    LineWrite,
    LineEnd,
    LineReopen,
    TaskWrite,
    TaskAssign,
    TaskAssignNew,
    TaskDrop,
    TaskStart,
    TaskDeliver,
    TaskAnnotate,
    FindingDecide,
    MergeRequest,
    MergeWithdraw,
    MergeResult,
    AgentStartWorker,
    AgentStop,
    AgentClose,
    AgentResume,
    // Section 6: reads.
    ReadSidebar,
    ReadProject,
    ReadRepositories,
    ReadMachines,
    ReadIntent,
    ReadTeam,
    ReadLines,
    ReadTasks,
    ReadMerges,
    ReadApproval,
    ReadApprovalRequest,
    ReadAgent,
    ReadOutput,
    ReadChat,
    ReadUnread,
    ReadAttachment,
    ReadDiff,
    ReadBrief,
    ReadLeftovers,
    ReadLoad,
    ReadTodos,
    ReadChanges,
    ReadGuide,
    ReadReceipt,
    // Section 7.1: sidecar notices.
    SidecarHello,
    SidecarState,
    SidecarPendingAdded,
    SidecarPendingSettled,
    SidecarOutcome,
    SidecarTurnEnded,
    SidecarClosed,
    SidecarNotice,
    // Section 7.2: peer calls.
    PeerPing,
    PeerHello,
    PeerPullOwn,
    PeerPushProject,
    PeerPushOther,
    PeerChanged,
    PeerStoppedSource,
    PeerFetchAttachment,
    PeerFetchOutput,
    PeerDetect,
    PeerCheck,
    PeerDiff,
    PeerLoad,
    // Section 7.3: reactions.
    StartTeam,
    StopTeam,
    CloseFinishedTeamlead,
    OrderArrived,
    AcceptInput,
    Dispatch,
    Reconcile,
    HandMessage,
    PostForRecord,
    RecoverAgent,
    CompleteLaunch,
    StartStopManagers,
    DetectHarnesses,
    SendReminder,
    ApplyStream,
    MarkRequestsGone,
    MakeGateWait,
    RecordSidecarNotice,
    OpenSettleApproval,
    RememberPageMachine,
    CarryOutRepair,
    RecordCheck,
    CarryOutTeamleadOrder,
    SpawnLaunch,
}

impl Action {
    /// The action's name as permissions.md writes it, or the reaction's.
    pub fn name(self) -> &'static str {
        use Action::*;
        match self {
            ProjectMake => "project.make",
            ProjectEdit => "project.edit",
            ProjectRepository => "project.repository",
            ProjectMachineApprovals => "project.machine_approvals",
            ProjectArchive => "project.archive",
            ProjectStartManager => "project.start_manager",
            MachineRegister => "machine.register",
            IntentMake => "intent.make",
            IntentEdit => "intent.edit",
            IntentLeadModel => "intent.lead_model",
            IntentRank => "intent.rank",
            IntentDelegate => "intent.delegate",
            IntentStartTeam => "intent.start_team",
            IntentAbandon => "intent.abandon",
            IntentSupersede => "intent.supersede",
            IntentSplit => "intent.make with split_from",
            IntentDone => "intent.done",
            TodoWrite => "todo.write",
            TodoStart => "todo.start",
            MergeQueue => "merge.queue",
            MergeTurn => "merge.turn",
            MergeReturn => "merge.return",
            ChatPost => "chat.post",
            ChatMarkRead => "chat.mark_read",
            InputVoid => "input.void",
            GateAnswer => "gate.answer",
            ApprovalAnswer => "approval.answer",
            AgentOrderStop => "agent.order_stop",
            AgentOrderClose => "agent.order_close",
            ProcessOrderSweep => "process.order_sweep",
            ChatResend => "chat.resend",
            AttachmentAdd => "attachment.add",
            HarnessDetect => "harness.detect",
            HarnessCheck => "harness.check",
            SyncRepair => "sync.repair",
            RouteSet => "route.set",
            HubServe => "hub.serve",
            HubEmergency => "hub.emergency",
            HubKeep => "hub.keep",
            HarnessDetectHere => "harness.detect here",
            HarnessCheckHere => "harness.check here",
            TeamFinish => "team.finish",
            LineWrite => "line.write",
            LineEnd => "line.end",
            LineReopen => "line.reopen",
            TaskWrite => "task.write",
            TaskAssign => "task.assign",
            TaskAssignNew => "task.assign_new",
            TaskDrop => "task.drop",
            TaskStart => "task.start",
            TaskDeliver => "task.deliver",
            TaskAnnotate => "task.annotate",
            FindingDecide => "finding.decide",
            MergeRequest => "merge.request",
            MergeWithdraw => "merge.withdraw",
            MergeResult => "merge.result",
            AgentStartWorker => "agent.start_worker",
            AgentStop => "agent.stop",
            AgentClose => "agent.close",
            AgentResume => "agent.resume",
            ReadSidebar => "read the sidebar",
            ReadProject => "read a project",
            ReadRepositories => "read a project's repositories",
            ReadMachines => "read machines, harnesses and quota",
            ReadIntent => "read an intent",
            ReadTeam => "read a team",
            ReadLines => "read lines",
            ReadTasks => "read tasks",
            ReadMerges => "read merge requests",
            ReadApproval => "read an approval's summary",
            ReadApprovalRequest => "read an approval's full request",
            ReadAgent => "read an agent's state",
            ReadOutput => "read an agent's output",
            ReadChat => "read a channel or thread",
            ReadUnread => "read unread counts",
            ReadAttachment => "read an attachment",
            ReadDiff => "read a code diff",
            ReadBrief => "read its brief",
            ReadLeftovers => "read leftover processes",
            ReadLoad => "read machine load",
            ReadTodos => "read to-dos",
            ReadChanges => "read the change stream",
            ReadGuide => "read the guides",
            ReadReceipt => "read a receipt",
            SidecarHello => "sidecar hello",
            SidecarState => "sidecar state",
            SidecarPendingAdded => "sidecar pending added",
            SidecarPendingSettled => "sidecar pending settled",
            SidecarOutcome => "sidecar outcome",
            SidecarTurnEnded => "sidecar turn_ended",
            SidecarClosed => "sidecar closed",
            SidecarNotice => "sidecar notice",
            PeerPing => "peer ping",
            PeerHello => "peer hello",
            PeerPullOwn => "peer pull",
            PeerPushProject => "peer push of P",
            PeerPushOther => "peer push of another stream",
            PeerChanged => "peer changed",
            PeerStoppedSource => "peer stopped-source status",
            PeerFetchAttachment => "peer fetch an attachment",
            PeerFetchOutput => "peer fetch output or a request",
            PeerDetect => "peer detect harnesses",
            PeerCheck => "peer behaviour test",
            PeerDiff => "peer run git for a diff",
            PeerLoad => "peer fetch machine load",
            StartTeam => "start a team",
            StopTeam => "stop a team",
            CloseFinishedTeamlead => "close a finished team's teamlead",
            OrderArrived => "order arrived messages",
            AcceptInput => "accept an input",
            Dispatch => "dispatch an accepted action",
            Reconcile => "record or reconcile",
            HandMessage => "hand a message to an idle agent",
            PostForRecord => "post a message for a record",
            RecoverAgent => "recover an agent",
            CompleteLaunch => "complete or fail a launch",
            StartStopManagers => "start and stop managers",
            DetectHarnesses => "detect harnesses",
            SendReminder => "send an idle reminder",
            ApplyStream => "apply a packet or a whole content",
            MarkRequestsGone => "mark requests gone",
            MakeGateWait => "make a gate wait",
            RecordSidecarNotice => "record a sidecar's notice",
            OpenSettleApproval => "open or settle an approval",
            RememberPageMachine => "remember a higher page machine",
            CarryOutRepair => "carry out a repair",
            RecordCheck => "record a behaviour test",
            CarryOutTeamleadOrder => "carry out a teamlead's stop or close",
            SpawnLaunch => "spawn a claimed launch",
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The section of permissions.md a row is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// 3: writes on the page machine; all require "page machine, serving".
    PageMachine,
    /// 4: the user's local entries, on any machine.
    Local,
    /// 5: writes on a team's machine.
    TeamMachine,
    /// 6: reads.
    Read,
    /// 7.1: sidecar notices.
    Sidecar,
    /// 7.2: peer calls.
    Peer,
    /// 7.3: reactions.
    Reaction,
}

/// How a target must stand to a principal for a row to allow it. Each compares the
/// target's facts, as the owning module resolved them, with the principal's binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// "—": no scope.
    Any,
    /// "its project": the target's project is the agent's.
    OwnProject,
    /// "its intent".
    OwnIntent,
    /// "its task": a task of its intent whose agent it is.
    OwnTask,
    /// T8, a teamlead: any task of its intent that is its own or unassigned.
    OwnOrUnassignedTask,
    /// T6: the task and the agent both in its intent.
    TaskAndAgentInIntent,
    /// "a worker of its intent".
    WorkerOfIntent,
    /// R10, a manager: an agent of its project.
    AgentOfProject,
    /// R10, R19, a teamlead: an agent of its intent.
    AgentOfIntent,
    /// R10: the agent that raised it.
    RaisedIt,
    /// R4, a teamlead: the intent it supersedes or was split from.
    SourceOfOwnIntent,
    /// "its blind task".
    BlindTask,
    /// chat.md section 5, to read: the places the caller's chat scope reads (a blind
    /// worker's: its thread, and its root read whole).
    ChatRead,
    /// chat.md section 5, to post: the places the caller's chat scope posts in (a blind
    /// worker's: its thread only).
    ChatPost,
    /// "itself": the agent the target names is the caller.
    Itself,
    /// 7.1: "its agent", that generation.
    SidecarAgent,
    /// 7.2: any paired machine (a peer principal is one).
    PeerPaired,
    /// 7.2: the page machine, as the answerer remembers it.
    PeerIsPageMachine,
    /// 7.2: any paired machine, to the page machine (the answerer is it).
    PeerToPageMachine,
    /// 7.2 P6: a machine running `workriver serve`, to the page machine it has on record.
    PeerServeToPageMachine,
    /// 7.2 P7: a team's machine, for one of its agents.
    PeerForItsAgent,
}

/// One row of the inventory.
#[derive(Debug)]
pub struct Row {
    /// Its number in permissions.md (`W1`, `T13a`, `X24`).
    pub id: &'static str,
    pub section: Section,
    pub actions: &'static [Action],
    /// Who may, each with the scopes any one of which allows it.
    pub allowed: &'static [(Who, &'static [Scope])],
    /// For a row that relates two objects (T2: a line and its repository; W15, W16: two
    /// intents): the scope the second object, [`Target::second`], must be in too. It must
    /// be named, also for a principal whose scope is "—".
    pub second: Option<Scope>,
}

impl Row {
    /// Section 3's shared state: the write is made only on the page machine while its
    /// service runs. The owning module checks it with the rest of the row's state.
    pub fn needs_page_machine(&self) -> bool {
        self.section == Section::PageMachine
    }
}

impl fmt::Display for Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id)
    }
}

/// A task as a target names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRef {
    pub id: TaskId,
    pub agent: Option<AgentId>,
}

/// An agent as a target names it, from its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRef {
    pub id: AgentId,
    pub role: Role,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub generation: u32,
    /// The machine it runs on.
    pub machine: MachineId,
}

/// What the answerer of a peer call knows of the caller and itself. That the caller is a
/// registered machine is its binding (a peer principal is one).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerFacts {
    /// The page machine the answerer remembers as the highest.
    pub page_machine: Option<MachineId>,
    /// The answerer is that page machine.
    pub answerer_is_page_machine: bool,
    /// For a fetch on behalf of an agent: the machine that agent runs on.
    pub agent_machine: Option<MachineId>,
    /// The session was opened by `workriver serve` on the caller, as its `hello` said, and
    /// the answerer is the page machine that caller has on record.
    pub for_serve: bool,
}

/// The canonical target, resolved by the owning module inside the operation's transaction
/// from the id it was given. Only the facts its row's scope compares need be set; a fact a
/// scope needs and does not find refuses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub project: Option<ProjectId>,
    pub intent: Option<IntentId>,
    pub task: Option<TaskRef>,
    pub agent: Option<AgentRef>,
    pub place: Option<Place>,
    /// One message, read whole.
    pub message: Option<MessageId>,
    /// The second object of a row that relates two ([`Row::second`]): its own facts, so
    /// that one object's project never stands for the other's.
    pub second: Option<Box<Target>>,
    /// The intents that supersede this one or were split from it.
    pub followed_by: Vec<IntentId>,
    pub peer: Option<PeerFacts>,
}

impl Target {
    /// A target with no scope: a new project, a machine, this machine, a global read.
    pub fn none() -> Target {
        Target::default()
    }

    pub fn project(project: &ProjectId) -> Target {
        Target { project: Some(project.clone()), ..Target::default() }
    }

    pub fn intent(project: &ProjectId, intent: &IntentId) -> Target {
        Target { project: Some(project.clone()), intent: Some(intent.clone()), ..Target::default() }
    }

    pub fn task(project: &ProjectId, intent: &IntentId, task: TaskRef) -> Target {
        Target { task: Some(task), ..Target::intent(project, intent) }
    }

    pub fn agent(agent: AgentRef) -> Target {
        Target { project: Some(agent.project.clone()), intent: agent.intent.clone(), agent: Some(agent), ..Target::default() }
    }

    /// A chat place, with its project: a project channel's own, an intent channel's as
    /// `work`'s `team_of` says.
    pub fn place(project: &ProjectId, place: Place) -> Target {
        let intent = match &place.channel {
            Channel::Intent(i) => Some(i.clone()),
            Channel::Project(_) => None,
        };
        Target { project: Some(project.clone()), intent, place: Some(place), ..Target::default() }
    }

    pub fn peer(facts: PeerFacts) -> Target {
        Target { peer: Some(facts), ..Target::default() }
    }

    /// This target, with `second` as the second object of a row that relates two.
    pub fn and(self, second: Target) -> Target {
        Target { second: Some(Box::new(second)), ..self }
    }
}

/// Default deny: finds the row of `action` that allows `p`, then checks its scope against
/// `target`. Returns that row, whose state the caller checks next.
pub fn authorize(p: &Principal<'_>, action: Action, target: &Target) -> Result<&'static Row, Error> {
    let who = p.who();
    let Some((row, scopes)) = INVENTORY.iter().filter(|r| r.actions.contains(&action)).find_map(|r| r.allowed.iter().find(|(w, _)| *w == who).map(|(_, s)| (r, *s)))
    else {
        // The rows of the action, none of which allows this principal: the refusal names them.
        let rows: Vec<&str> = INVENTORY.iter().filter(|r| r.actions.contains(&action)).map(|r| r.id).collect();
        return Err(Error::NotAllowed(Why::new("access.no_row", format!("no row allows a {who} to {action}")).with("row", &rows.join(",")).with("action", &action)));
    };
    if !scopes.iter().any(|s| within(p, *s, target)) {
        return Err(Error::NotAllowed(Why::new("access.outside_scope", format!("{row}: {action} is outside the {who}'s scope")).with("row", row.id).with("action", &action)));
    }
    if let Some(scope) = row.second {
        let Some(second) = &target.second else {
            return Err(Error::NotAllowed(Why::new("access.second_not_named", format!("{row}: {action} relates two objects and the second is not named")).with("row", row.id).with("action", &action)));
        };
        if *scopes != [Scope::Any] && !within(p, scope, second) {
            return Err(Error::NotAllowed(Why::new("access.second_outside_scope", format!("{row}: {action}'s second object is outside the {who}'s scope")).with("row", row.id).with("action", &action)));
        }
    }
    Ok(row)
}

/// The whole inventory, in the order of permissions.md.
pub fn rows() -> &'static [Row] {
    INVENTORY
}

fn within(p: &Principal<'_>, scope: Scope, t: &Target) -> bool {
    use Scope::*;
    let same = |a: Option<&IntentId>, b: Option<&IntentId>| a.is_some() && a == b;
    match scope {
        Any => true,
        OwnProject => t.project.is_some() && t.project.as_ref() == p.project(),
        OwnIntent => same(t.intent.as_ref(), p.intent()),
        OwnTask => same(t.intent.as_ref(), p.intent()) && t.task.as_ref().is_some_and(|k| k.agent.as_ref() == p.agent_id()),
        OwnOrUnassignedTask => same(t.intent.as_ref(), p.intent()) && t.task.as_ref().is_some_and(|k| k.agent.is_none() || k.agent.as_ref() == p.agent_id()),
        TaskAndAgentInIntent => same(t.intent.as_ref(), p.intent()) && t.task.is_some() && t.agent.as_ref().is_some_and(|a| same(a.intent.as_ref(), p.intent())),
        WorkerOfIntent => t.agent.as_ref().is_some_and(|a| a.role == Role::Worker && same(a.intent.as_ref(), p.intent())),
        AgentOfProject => t.agent.as_ref().is_some_and(|a| Some(&a.project) == p.project()),
        AgentOfIntent => t.agent.as_ref().is_some_and(|a| same(a.intent.as_ref(), p.intent())),
        RaisedIt => t.agent.as_ref().is_some_and(|a| Some(&a.id) == p.agent_id()),
        SourceOfOwnIntent => p.intent().is_some_and(|own| t.intent.is_some() && t.followed_by.contains(own)),
        BlindTask => p.blind().is_some_and(|b| t.task.as_ref().is_some_and(|k| k.id == b.task)),
        ChatRead => t.place.as_ref().is_some_and(|place| chat::places(p).is_ok_and(|(_, s)| chat::holds(&s, t.project.as_ref(), place, t.message.as_ref()))),
        // A post goes to a place; a message named beside it opens nothing.
        ChatPost => t.place.as_ref().is_some_and(|place| chat::places(p).is_ok_and(|(_, s)| chat::holds(&s, t.project.as_ref(), place, None))),
        Itself => p.agent_id().is_some() && t.agent.as_ref().map(|a| &a.id) == p.agent_id(),
        SidecarAgent => p.sidecar().is_some_and(|(agent, generation)| t.agent.as_ref().is_some_and(|a| &a.id == agent && a.generation == generation)),
        PeerPaired => p.peer_machine().is_some() && t.peer.is_some(),
        PeerIsPageMachine => t.peer.as_ref().is_some_and(|f| f.page_machine.is_some() && f.page_machine.as_ref() == p.peer_machine()),
        PeerToPageMachine => t.peer.as_ref().is_some_and(|f| f.answerer_is_page_machine),
        PeerServeToPageMachine => t.peer.as_ref().is_some_and(|f| f.answerer_is_page_machine && f.for_serve),
        PeerForItsAgent => t.peer.as_ref().is_some_and(|f| f.agent_machine.is_some() && f.agent_machine.as_ref() == p.peer_machine()),
    }
}

use Action as A;
use Scope as S;
use Section::*;
use Who::*;

const ANY: &[Scope] = &[S::Any];
const PROJECT: &[Scope] = &[S::OwnProject];
const INTENT: &[Scope] = &[S::OwnIntent];
const READS: &[Scope] = &[S::ChatRead];
const POSTS: &[Scope] = &[S::ChatPost];
const USER: &[(Who, &[Scope])] = &[(User, ANY)];
const USER_MANAGER: &[(Who, &[Scope])] = &[(User, ANY), (Manager, PROJECT)];
const SIDECAR: &[(Who, &[Scope])] = &[(Who::Sidecar, &[S::SidecarAgent])];
const PAGE_MACHINE: &[(Who, &[Scope])] = &[(Who::Peer, &[S::PeerIsPageMachine])];
const WORKRIVER: &[(Who, &[Scope])] = &[(Workriver, ANY)];
const TEAMLEAD: &[(Who, &[Scope])] = &[(Teamlead, INTENT)];
const TEAMLEAD_WORKERS: &[(Who, &[Scope])] = &[(Teamlead, &[S::WorkerOfIntent])];
/// R4-R7, R9: the user; a manager in its project; a teamlead or a worker in its intent.
const INTENT_READ: &[(Who, &[Scope])] = &[(User, ANY), (Manager, PROJECT), (Teamlead, INTENT), (Worker, INTENT)];
/// R14, R16: chat.md section 5.
const CHAT_READ: &[(Who, &[Scope])] = &[(User, ANY), (Manager, READS), (Teamlead, READS), (Worker, READS), (BlindWorker, READS)];

const fn row(id: &'static str, section: Section, actions: &'static [Action], allowed: &'static [(Who, &'static [Scope])]) -> Row {
    Row { id, section, actions, allowed, second: None }
}

/// A row that relates two objects: the second's scope is `second`.
const fn pair(id: &'static str, section: Section, actions: &'static [Action], allowed: &'static [(Who, &'static [Scope])], second: Scope) -> Row {
    Row { id, section, actions, allowed, second: Some(second) }
}

static INVENTORY: &[Row] = &[
    // Section 3: writes on the page machine (project stream).
    row("W1", PageMachine, &[A::ProjectMake], USER),
    row("W2", PageMachine, &[A::ProjectEdit], USER),
    row("W3", PageMachine, &[A::ProjectRepository], USER),
    row("W4", PageMachine, &[A::ProjectMachineApprovals], USER),
    row("W5", PageMachine, &[A::ProjectArchive], USER),
    row("W6", PageMachine, &[A::ProjectStartManager], USER),
    row("W7", PageMachine, &[A::MachineRegister], USER),
    row("W8", PageMachine, &[A::IntentMake], USER_MANAGER),
    row("W9", PageMachine, &[A::IntentEdit], USER_MANAGER),
    row("W10", PageMachine, &[A::IntentLeadModel], USER_MANAGER),
    row("W11", PageMachine, &[A::IntentRank], USER_MANAGER),
    row("W12", PageMachine, &[A::IntentDelegate], USER_MANAGER),
    row("W13", PageMachine, &[A::IntentStartTeam], USER_MANAGER),
    row("W14", PageMachine, &[A::IntentAbandon], USER_MANAGER),
    pair("W15", PageMachine, &[A::IntentSupersede], USER_MANAGER, S::OwnProject),
    pair("W16", PageMachine, &[A::IntentSplit], USER_MANAGER, S::OwnProject),
    row("W17", PageMachine, &[A::IntentDone], USER_MANAGER),
    row("W18", PageMachine, &[A::TodoWrite], USER_MANAGER),
    row("W18a", PageMachine, &[A::TodoStart], USER_MANAGER),
    row("W19", PageMachine, &[A::MergeQueue], USER_MANAGER),
    row("W20", PageMachine, &[A::MergeTurn], USER_MANAGER),
    row("W21", PageMachine, &[A::MergeReturn], USER_MANAGER),
    row("W22", PageMachine, &[A::ChatPost], USER),
    row("W23", PageMachine, &[A::ChatPost], &[(Manager, POSTS)]),
    row("W24", PageMachine, &[A::ChatMarkRead], USER),
    row("W25", PageMachine, &[A::InputVoid], USER),
    row("W26", PageMachine, &[A::GateAnswer], USER),
    row("W27", PageMachine, &[A::ApprovalAnswer], USER),
    row("W28", PageMachine, &[A::AgentOrderStop], USER),
    row("W29", PageMachine, &[A::AgentOrderClose], USER),
    row("W30", PageMachine, &[A::ProcessOrderSweep], USER),
    row("W31", PageMachine, &[A::ChatResend], USER),
    row("W32", PageMachine, &[A::AttachmentAdd], &[(User, ANY), (Manager, POSTS)]),
    row("W33", PageMachine, &[A::HarnessDetect], USER),
    row("W34", PageMachine, &[A::HarnessCheck], USER),
    row("W35", PageMachine, &[A::SyncRepair], USER),
    // Section 4: local entries of the user, on any machine. L6 is R23 and R18.
    row("L1", Local, &[A::RouteSet], USER),
    row("L2", Local, &[A::HubServe], USER),
    row("L3", Local, &[A::HubEmergency], USER),
    row("L4", Local, &[A::HubKeep], USER),
    row("L5", Local, &[A::HarnessDetectHere, A::HarnessCheckHere], USER),
    // Section 5: writes on a team's machine (that machine's stream).
    row("T1", TeamMachine, &[A::TeamFinish], TEAMLEAD),
    pair("T2", TeamMachine, &[A::LineWrite], TEAMLEAD, S::OwnProject),
    row("T3", TeamMachine, &[A::LineEnd], TEAMLEAD),
    row("T4", TeamMachine, &[A::LineReopen], TEAMLEAD),
    row("T5", TeamMachine, &[A::TaskWrite], TEAMLEAD),
    row("T6", TeamMachine, &[A::TaskAssign], &[(Teamlead, &[S::TaskAndAgentInIntent])]),
    row("T6a", TeamMachine, &[A::TaskAssignNew], TEAMLEAD),
    row("T7", TeamMachine, &[A::TaskDrop], TEAMLEAD),
    row("T8", TeamMachine, &[A::TaskStart], &[(Worker, &[S::OwnTask]), (BlindWorker, &[S::BlindTask]), (Teamlead, &[S::OwnOrUnassignedTask])]),
    row("T9", TeamMachine, &[A::TaskDeliver], &[(Worker, &[S::OwnTask]), (BlindWorker, &[S::BlindTask]), (Teamlead, &[S::OwnTask])]),
    row("T10", TeamMachine, &[A::TaskAnnotate], &[(Worker, &[S::OwnTask]), (BlindWorker, &[S::BlindTask]), (Teamlead, INTENT)]),
    row("T11", TeamMachine, &[A::FindingDecide], TEAMLEAD),
    row("T12", TeamMachine, &[A::MergeRequest], TEAMLEAD),
    row("T13", TeamMachine, &[A::MergeWithdraw], TEAMLEAD),
    row("T13a", TeamMachine, &[A::MergeResult], TEAMLEAD),
    row("T14", TeamMachine, &[A::AgentStartWorker], TEAMLEAD),
    row("T15", TeamMachine, &[A::AgentStop], TEAMLEAD_WORKERS),
    row("T16", TeamMachine, &[A::AgentClose], TEAMLEAD_WORKERS),
    row("T17", TeamMachine, &[A::AgentResume], TEAMLEAD_WORKERS),
    row("T18", TeamMachine, &[A::ChatPost], &[(Teamlead, POSTS), (Worker, POSTS)]),
    row("T19", TeamMachine, &[A::ChatPost], &[(BlindWorker, POSTS)]),
    row("T20", TeamMachine, &[A::AttachmentAdd], &[(Teamlead, POSTS), (Worker, POSTS), (BlindWorker, POSTS)]),
    // Section 6: reads.
    row("R1", Read, &[A::ReadSidebar], USER),
    row("R2", Read, &[A::ReadProject], USER_MANAGER),
    row("R2a", Read, &[A::ReadRepositories], &[(User, ANY), (Manager, PROJECT), (Teamlead, PROJECT), (Worker, PROJECT)]),
    row("R3", Read, &[A::ReadMachines], &[(User, ANY), (Manager, ANY), (Teamlead, ANY), (Worker, ANY)]),
    row("R4", Read, &[A::ReadIntent], &[(User, ANY), (Manager, PROJECT), (Teamlead, &[S::OwnIntent, S::SourceOfOwnIntent]), (Worker, INTENT)]),
    row("R5", Read, &[A::ReadTeam], INTENT_READ),
    row("R6", Read, &[A::ReadLines], INTENT_READ),
    row("R7", Read, &[A::ReadTasks], INTENT_READ),
    // `task show` and `task list` are R7, R8 for a blind worker (rule 9): one action.
    row("R8", Read, &[A::ReadTasks], &[(BlindWorker, &[S::BlindTask])]),
    row("R9", Read, &[A::ReadMerges], INTENT_READ),
    row(
        "R10",
        Read,
        &[A::ReadApproval],
        &[(User, ANY), (Manager, &[S::AgentOfProject, S::RaisedIt]), (Teamlead, &[S::AgentOfIntent, S::RaisedIt]), (Worker, &[S::RaisedIt]), (BlindWorker, &[S::RaisedIt])],
    ),
    row("R11", Read, &[A::ReadApprovalRequest], USER),
    row("R12", Read, &[A::ReadAgent], &[(User, ANY), (Manager, PROJECT), (Teamlead, INTENT), (Worker, INTENT)]),
    row("R13", Read, &[A::ReadOutput], &[(User, ANY), (Teamlead, &[S::WorkerOfIntent])]),
    row("R14", Read, &[A::ReadChat], CHAT_READ),
    row("R15", Read, &[A::ReadUnread], USER),
    row("R16", Read, &[A::ReadAttachment], CHAT_READ),
    row("R17", Read, &[A::ReadDiff], &[(User, ANY), (Teamlead, INTENT), (Worker, INTENT)]),
    row("R18", Read, &[A::ReadBrief], &[(Manager, &[S::Itself]), (Teamlead, &[S::Itself]), (Worker, &[S::Itself]), (BlindWorker, &[S::Itself])]),
    row("R19", Read, &[A::ReadLeftovers], &[(User, ANY), (Teamlead, &[S::AgentOfIntent])]),
    row("R20", Read, &[A::ReadLoad], &[(User, ANY), (Manager, ANY)]),
    row("R21", Read, &[A::ReadTodos], USER_MANAGER),
    row("R22", Read, &[A::ReadChanges], USER),
    row("R23", Read, &[A::ReadGuide], &[(User, ANY), (Manager, ANY), (Teamlead, ANY), (Worker, ANY), (BlindWorker, ANY)]),
    row("R24", Read, &[A::ReadReceipt], USER),
    // Section 7.1: sidecar notices.
    row("S1", Section::Sidecar, &[A::SidecarHello], SIDECAR),
    row("S2", Section::Sidecar, &[A::SidecarState], SIDECAR),
    row("S3", Section::Sidecar, &[A::SidecarPendingAdded], SIDECAR),
    row("S4", Section::Sidecar, &[A::SidecarPendingSettled], SIDECAR),
    row("S5", Section::Sidecar, &[A::SidecarOutcome], SIDECAR),
    row("S6", Section::Sidecar, &[A::SidecarTurnEnded], SIDECAR),
    row("S7", Section::Sidecar, &[A::SidecarClosed], SIDECAR),
    row("S8", Section::Sidecar, &[A::SidecarNotice], SIDECAR),
    // Section 7.2: peer calls.
    row("P0", Section::Peer, &[A::PeerPing], &[(Who::Peer, &[S::PeerPaired])]),
    row("P1", Section::Peer, &[A::PeerHello], &[(Who::Peer, &[S::PeerPaired])]),
    row("P2", Section::Peer, &[A::PeerPullOwn], PAGE_MACHINE),
    row("P3", Section::Peer, &[A::PeerPushProject], PAGE_MACHINE),
    row("P4", Section::Peer, &[A::PeerPushOther], PAGE_MACHINE),
    row("P5", Section::Peer, &[A::PeerChanged], &[(Who::Peer, &[S::PeerToPageMachine])]),
    row("P6", Section::Peer, &[A::PeerStoppedSource], &[(Who::Peer, &[S::PeerServeToPageMachine])]),
    row("P7", Section::Peer, &[A::PeerFetchAttachment], &[(Who::Peer, &[S::PeerIsPageMachine, S::PeerForItsAgent])]),
    row("P8", Section::Peer, &[A::PeerFetchOutput], PAGE_MACHINE),
    row("P9", Section::Peer, &[A::PeerDetect], PAGE_MACHINE),
    row("P10", Section::Peer, &[A::PeerCheck], PAGE_MACHINE),
    row("P11", Section::Peer, &[A::PeerDiff], PAGE_MACHINE),
    row("P12", Section::Peer, &[A::PeerLoad], PAGE_MACHINE),
    // Section 7.3: reactions, as workriver itself.
    row("X1", Reaction, &[A::StartTeam], WORKRIVER),
    row("X2", Reaction, &[A::StopTeam], WORKRIVER),
    row("X3", Reaction, &[A::CloseFinishedTeamlead], WORKRIVER),
    row("X4", Reaction, &[A::OrderArrived], WORKRIVER),
    row("X5", Reaction, &[A::AcceptInput], WORKRIVER),
    row("X6", Reaction, &[A::Dispatch], WORKRIVER),
    row("X7", Reaction, &[A::Reconcile], WORKRIVER),
    row("X8", Reaction, &[A::HandMessage], WORKRIVER),
    row("X9", Reaction, &[A::PostForRecord], WORKRIVER),
    row("X10", Reaction, &[A::RecoverAgent], WORKRIVER),
    row("X11", Reaction, &[A::CompleteLaunch], WORKRIVER),
    row("X12", Reaction, &[A::StartStopManagers], WORKRIVER),
    row("X13", Reaction, &[A::DetectHarnesses], WORKRIVER),
    row("X14", Reaction, &[A::SendReminder], WORKRIVER),
    row("X15", Reaction, &[A::ApplyStream], WORKRIVER),
    row("X16", Reaction, &[A::MarkRequestsGone], WORKRIVER),
    row("X17", Reaction, &[A::MakeGateWait], WORKRIVER),
    row("X18", Reaction, &[A::RecordSidecarNotice], WORKRIVER),
    row("X19", Reaction, &[A::OpenSettleApproval], WORKRIVER),
    row("X20", Reaction, &[A::RememberPageMachine], WORKRIVER),
    row("X21", Reaction, &[A::CarryOutRepair], WORKRIVER),
    row("X22", Reaction, &[A::RecordCheck], WORKRIVER),
    row("X23", Reaction, &[A::CarryOutTeamleadOrder], WORKRIVER),
    row("X25", Reaction, &[A::SpawnLaunch], WORKRIVER),
];
