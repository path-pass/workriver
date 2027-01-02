//! The permission inventory (permissions.md) as one fixed table, and the one `authorize`.
//!
//! Every way in is a row: its action, the principals it allows, and each one's scope. What
//! is not a row is refused, for everyone (rule 1). A row's state is not here: the module
//! that owns the target checks it after `authorize`, in the same transaction (rule 3), and
//! says so in its refusal (rule 6).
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
    // Section 3: writes of the user and of managers.
    ProjectMake,
    AgentMachine,
    ProjectEdit,
    /// A text of a project's rules put in force.
    RulesSave,
    /// A change of one suggested.
    RulesPropose,
    /// A suggestion accepted or declined.
    RulesAnswer,
    /// A schedule made, changed, paused, resumed, run now or deleted.
    ScheduleWrite,
    /// A schedule suggested.
    SchedulePropose,
    /// That suggestion accepted or declined.
    ScheduleAnswer,
    /// The backup set up, changed, paused, resumed, run now or deleted.
    JobWrite,
    /// A folder looked at, for a backup.
    JobTryFolder,
    ProjectRepository,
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
    ChatPost,
    QuestionAsk,
    QuestionSettle,
    ChatMarkRead,
    InputVoid,
    GateAnswer,
    ApprovalAnswer,
    AgentOrderStop,
    AgentOrderClose,
    ProcessOrderSweep,
    AttachmentAdd,
    HarnessDetect,
    HarnessRemove,
    HarnessCheck,
    // Section 5: writes on a team's machine.
    TeamFinish,
    LineWrite,
    LineEnd,
    LineDrop,
    LineReopen,
    TaskWrite,
    /// A gate put before a task: the target is that task.
    TaskBlock,
    TaskAssign,
    TaskAssignNew,
    TaskDrop,
    TaskStart,
    TaskDeliver,
    TaskAnnotate,
    TaskNote,
    /// A commit linked to a task by hand, or its link taken back.
    TaskCommit,
    FindingDecide,
    /// Findings put off: done together, or dropped.
    FindingPutOff,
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
    ReadRules,
    ReadSchedules,
    ReadJobs,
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
    ReadReceipt,
    ListOutputs,
    ShowOutput,
    // Section 7.1: sidecar notices.
    SidecarHello,
    SidecarState,
    SidecarPendingAdded,
    SidecarPendingSettled,
    SidecarEntry,
    SidecarTurnEnded,
    SidecarClosed,
    SidecarNotice,
}

impl Action {
    /// The action's name as permissions.md writes it.
    pub fn name(self) -> &'static str {
        use Action::*;
        match self {
            ProjectMake => "project.make",
            AgentMachine => "agent.machine",
            ProjectEdit => "project.edit",
            RulesSave => "rules.save",
            RulesPropose => "rules.propose",
            RulesAnswer => "rules.answer",
            ScheduleWrite => "schedule.write",
            SchedulePropose => "schedule.propose",
            ScheduleAnswer => "schedule.answer",
            JobWrite => "job.write",
            JobTryFolder => "job.try_folder",
            ProjectRepository => "project.repository",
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
            ChatPost => "chat.post",
            QuestionAsk => "question.ask",
            QuestionSettle => "question.settle",
            ChatMarkRead => "chat.mark_read",
            InputVoid => "input.void",
            GateAnswer => "gate.answer",
            ApprovalAnswer => "approval.answer",
            AgentOrderStop => "agent.order_stop",
            AgentOrderClose => "agent.order_close",
            ProcessOrderSweep => "process.order_sweep",
            AttachmentAdd => "attachment.add",
            HarnessDetect => "harness.detect",
            HarnessRemove => "harness.remove",
            HarnessCheck => "harness.check",
            TeamFinish => "team.finish",
            LineWrite => "line.write",
            LineEnd => "line.end",
            LineDrop => "line.drop",
            LineReopen => "line.reopen",
            TaskWrite => "task.write",
            TaskBlock => "task.block",
            TaskAssign => "task.assign",
            TaskAssignNew => "task.assign_new",
            TaskDrop => "task.drop",
            TaskStart => "task.start",
            TaskDeliver => "task.deliver",
            TaskAnnotate => "task.annotate",
            TaskNote => "task.note",
            TaskCommit => "task.commit",
            FindingDecide => "finding.decide",
            FindingPutOff => "finding.put_off",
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
            ReadRules => "read a project's rules",
            ReadSchedules => "read a project's schedules",
            ReadJobs => "read the jobs",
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
            ReadReceipt => "read a receipt",
            ListOutputs => "list outputs",
            ShowOutput => "show an output",
            SidecarHello => "sidecar hello",
            SidecarState => "sidecar state",
            SidecarPendingAdded => "sidecar pending added",
            SidecarPendingSettled => "sidecar pending settled",
            SidecarEntry => "sidecar entry",
            SidecarTurnEnded => "sidecar turn_ended",
            SidecarClosed => "sidecar closed",
            SidecarNotice => "sidecar notice",
        }
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One reaction of section 7.3, which workriver performs as itself. It is not an
/// [`Action`]: [`authorize`] takes no reaction, so none is authorized at run time
/// (code.md section 5 item 8). Its row is listed all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reaction {
    StartTeam,
    StopTeam,
    CloseFinishedTeamlead,
    AcceptInput,
    Dispatch,
    Reconcile,
    PostForRecord,
    PutQuestion,
    RecoverAgent,
    CompleteLaunch,
    StartStopManagers,
    DetectHarnesses,
    SendReminder,
    MarkRequestsGone,
    ReopenQuestion,
    MakeGateWait,
    RecordSidecarNotice,
    OpenSettleApproval,
    RecordCheck,
    CarryOutTeamleadOrder,
    SpawnLaunch,
    TellOfMerge,
    SendRun,
}

/// One run of a reaction over its targets: each target's outcome, its fault or refusal leaving
/// that one for the next run (code.md 2 rule 7). The pass, which runs every reaction, reports
/// the failures under the reaction's name.
pub type Each<K> = Vec<(K, Result<(), Error>)>;

/// The reactions of permissions.md 7.3 in the order the consumer's pass takes them in.
pub fn reactions() -> impl Iterator<Item = Reaction> {
    INVENTORY.iter().filter_map(|r| r.reaction)
}

impl Reaction {
    /// The reaction as permissions.md names it.
    pub fn name(self) -> &'static str {
        use Reaction::*;
        match self {
            StartTeam => "start a team",
            StopTeam => "stop a team",
            CloseFinishedTeamlead => "close a finished team's teamlead",
            AcceptInput => "accept an input",
            Dispatch => "dispatch an accepted action",
            Reconcile => "record or reconcile",
            PostForRecord => "post a message for a record",
            PutQuestion => "put a question before the user",
            RecoverAgent => "recover an agent",
            CompleteLaunch => "complete or fail a launch",
            StartStopManagers => "start and stop managers",
            DetectHarnesses => "detect harnesses",
            SendReminder => "send an idle reminder",
            MarkRequestsGone => "mark requests gone",
            ReopenQuestion => "open a question again",
            MakeGateWait => "make a gate wait",
            RecordSidecarNotice => "record a sidecar's notice",
            OpenSettleApproval => "open or settle an approval",
            RecordCheck => "record a behaviour test",
            CarryOutTeamleadOrder => "carry out a teamlead's stop or close",
            SpawnLaunch => "spawn a claimed launch",
            TellOfMerge => "tell of a merge without the user's yes",
            SendRun => "send a scheduled run",
        }
    }
}

/// The section of permissions.md a row is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// 3: writes of the user and of managers.
    UserAndManagers,
    /// 5: writes on a team's machine.
    TeamMachine,
    /// 6: reads.
    Read,
    /// 7.1: sidecar notices.
    Sidecar,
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
    /// A row of section 7.3 names its reaction here and no action.
    pub reaction: Option<Reaction>,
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
    /// The machine it runs on; none for a teamlead never started (data.md 6.1).
    pub machine: Option<MachineId>,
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

/// The whole inventory, with reactions in pass order.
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
    }
}

use Action as A;
use Reaction as R;
use Scope as S;
use Section::{Read, TeamMachine, UserAndManagers};
use Who::*;

const ANY: &[Scope] = &[S::Any];
const PROJECT: &[Scope] = &[S::OwnProject];
const INTENT: &[Scope] = &[S::OwnIntent];
const READS: &[Scope] = &[S::ChatRead];
const POSTS: &[Scope] = &[S::ChatPost];
const RAISED: &[Scope] = &[S::RaisedIt];
const USER: &[(Who, &[Scope])] = &[(User, ANY)];
const USER_MANAGER: &[(Who, &[Scope])] = &[(User, ANY), (Manager, PROJECT)];
const SIDECAR: &[(Who, &[Scope])] = &[(Who::Sidecar, &[S::SidecarAgent])];
const WORKRIVER: &[(Who, &[Scope])] = &[(Workriver, ANY)];
const TEAMLEAD: &[(Who, &[Scope])] = &[(Teamlead, INTENT)];
const TEAMLEAD_WORKERS: &[(Who, &[Scope])] = &[(Teamlead, &[S::WorkerOfIntent])];
/// R4-R7, R9: the user; a manager in its project; a teamlead or a worker in its intent.
const INTENT_READ: &[(Who, &[Scope])] = &[(User, ANY), (Manager, PROJECT), (Teamlead, INTENT), (Worker, INTENT)];
/// R26: chat.md section 5, and no blind worker.
const OUTPUTS_READ: &[(Who, &[Scope])] = &[(User, ANY), (Manager, READS), (Teamlead, READS), (Worker, READS)];
/// R27: the same; a blind worker, what its task was given (`work` asks which).
const OUTPUT_READ: &[(Who, &[Scope])] = &[(User, ANY), (Manager, READS), (Teamlead, READS), (Worker, READS), (BlindWorker, &[S::BlindTask])];
/// R14, R16: chat.md section 5.
const CHAT_READ: &[(Who, &[Scope])] = &[(User, ANY), (Manager, READS), (Teamlead, READS), (Worker, READS), (BlindWorker, READS)];

const fn row(id: &'static str, section: Section, actions: &'static [Action], allowed: &'static [(Who, &'static [Scope])]) -> Row {
    Row { id, section, actions, allowed, second: None, reaction: None }
}

/// A row that relates two objects: the second's scope is `second`.
const fn pair(id: &'static str, section: Section, actions: &'static [Action], allowed: &'static [(Who, &'static [Scope])], second: Scope) -> Row {
    Row { id, section, actions, allowed, second: Some(second), reaction: None }
}

/// A row of section 7.3: workriver itself performs `reaction`.
const fn reaction(id: &'static str, reaction: Reaction) -> Row {
    Row { id, section: Section::Reaction, actions: &[], allowed: WORKRIVER, second: None, reaction: Some(reaction) }
}

static INVENTORY: &[Row] = &[
    // Section 3: writes of the user and of managers.
    row("W1", UserAndManagers, &[A::ProjectMake], USER),
    row("W2a", UserAndManagers, &[A::AgentMachine], USER),
    row("W2", UserAndManagers, &[A::ProjectEdit], USER),
    row("W2b", UserAndManagers, &[A::RulesSave], USER),
    row("W2c", UserAndManagers, &[A::RulesPropose], &[(Manager, PROJECT)]),
    row("W2d", UserAndManagers, &[A::RulesAnswer], USER),
    row("W3", UserAndManagers, &[A::ProjectRepository], USER),
    row("W5", UserAndManagers, &[A::ProjectArchive], USER),
    row("W6", UserAndManagers, &[A::ProjectStartManager], USER),
    row("W7", UserAndManagers, &[A::MachineRegister], USER),
    row("W8", UserAndManagers, &[A::IntentMake], USER_MANAGER),
    row("W9", UserAndManagers, &[A::IntentEdit], USER_MANAGER),
    row("W10", UserAndManagers, &[A::IntentLeadModel], USER_MANAGER),
    row("W11", UserAndManagers, &[A::IntentRank], USER_MANAGER),
    row("W12", UserAndManagers, &[A::IntentDelegate], USER_MANAGER),
    row("W13", UserAndManagers, &[A::IntentStartTeam], USER_MANAGER),
    row("W14", UserAndManagers, &[A::IntentAbandon], USER_MANAGER),
    pair("W15", UserAndManagers, &[A::IntentSupersede], USER_MANAGER, S::OwnProject),
    pair("W16", UserAndManagers, &[A::IntentSplit], USER_MANAGER, S::OwnProject),
    row("W17", UserAndManagers, &[A::IntentDone], USER_MANAGER),
    row("W18", UserAndManagers, &[A::TodoWrite], USER_MANAGER),
    row("W18a", UserAndManagers, &[A::TodoStart], USER_MANAGER),
    row("W22", UserAndManagers, &[A::ChatPost], USER),
    row("W23", UserAndManagers, &[A::ChatPost], &[(Manager, POSTS)]),
    row("W23a", UserAndManagers, &[A::QuestionAsk], &[(Manager, POSTS)]),
    row("W23b", UserAndManagers, &[A::QuestionSettle], &[(Manager, RAISED)]),
    row("W24", UserAndManagers, &[A::ChatMarkRead], USER),
    row("W25", UserAndManagers, &[A::InputVoid], USER),
    row("W26", UserAndManagers, &[A::GateAnswer], USER),
    row("W27", UserAndManagers, &[A::ApprovalAnswer], USER),
    row("W28", UserAndManagers, &[A::AgentOrderStop], USER),
    row("W29", UserAndManagers, &[A::AgentOrderClose], USER),
    row("W30", UserAndManagers, &[A::ProcessOrderSweep], USER),
    row("W32", UserAndManagers, &[A::AttachmentAdd], &[(User, ANY), (Manager, POSTS)]),
    row("W33", UserAndManagers, &[A::HarnessDetect], USER),
    row("W33a", UserAndManagers, &[A::HarnessRemove], USER),
    row("W34", UserAndManagers, &[A::HarnessCheck], USER),
    row("W36", UserAndManagers, &[A::FindingDecide], USER),
    row("W37", UserAndManagers, &[A::FindingPutOff], USER),
    row("W38", UserAndManagers, &[A::TaskDrop], USER),
    row("W39", UserAndManagers, &[A::TaskNote], USER),
    row("W40", UserAndManagers, &[A::TaskCommit], USER),
    row("W41", UserAndManagers, &[A::LineDrop], USER),
    row("W42", UserAndManagers, &[A::ScheduleWrite], USER),
    row("W43", UserAndManagers, &[A::SchedulePropose], &[(Manager, PROJECT)]),
    row("W44", UserAndManagers, &[A::ScheduleAnswer], USER),
    row("W45", UserAndManagers, &[A::JobWrite], USER),
    row("W46", UserAndManagers, &[A::JobTryFolder], USER),
    // Section 5: writes on a team's machine (that machine's stream).
    row("T1", TeamMachine, &[A::TeamFinish], TEAMLEAD),
    pair("T2", TeamMachine, &[A::LineWrite], TEAMLEAD, S::OwnProject),
    row("T3", TeamMachine, &[A::LineEnd, A::LineDrop], TEAMLEAD),
    row("T4", TeamMachine, &[A::LineReopen], TEAMLEAD),
    row("T5", TeamMachine, &[A::TaskWrite], TEAMLEAD),
    row("T5a", TeamMachine, &[A::TaskBlock], &[(Worker, &[S::OwnTask]), (Teamlead, INTENT)]),
    row("T6", TeamMachine, &[A::TaskAssign], &[(Teamlead, &[S::TaskAndAgentInIntent])]),
    row("T6a", TeamMachine, &[A::TaskAssignNew], TEAMLEAD),
    row("T7", TeamMachine, &[A::TaskDrop], TEAMLEAD),
    // A gate it put before a task: `work` names its maker as the target's agent, and none for any other task.
    row("T7a", TeamMachine, &[A::TaskDrop], &[(Worker, &[S::OwnTask])]),
    row("T8", TeamMachine, &[A::TaskStart], &[(Worker, &[S::OwnTask]), (BlindWorker, &[S::BlindTask]), (Teamlead, &[S::OwnOrUnassignedTask])]),
    row("T9", TeamMachine, &[A::TaskDeliver], &[(Worker, &[S::OwnTask]), (BlindWorker, &[S::BlindTask]), (Teamlead, &[S::OwnTask])]),
    row("T10", TeamMachine, &[A::TaskAnnotate, A::TaskNote], &[(Worker, &[S::OwnTask]), (BlindWorker, &[S::BlindTask]), (Teamlead, INTENT)]),
    row("T11", TeamMachine, &[A::FindingDecide], TEAMLEAD),
    row("T12", TeamMachine, &[A::MergeRequest], TEAMLEAD),
    row("T13", TeamMachine, &[A::MergeWithdraw], TEAMLEAD),
    row("T13a", TeamMachine, &[A::MergeResult], TEAMLEAD),
    row("T14", TeamMachine, &[A::AgentStartWorker], TEAMLEAD),
    row("T15", TeamMachine, &[A::AgentStop], TEAMLEAD_WORKERS),
    row("T16", TeamMachine, &[A::AgentClose], TEAMLEAD_WORKERS),
    row("T17", TeamMachine, &[A::AgentResume], TEAMLEAD_WORKERS),
    row("T18", TeamMachine, &[A::ChatPost], &[(Teamlead, POSTS), (Worker, POSTS)]),
    row("T18a", TeamMachine, &[A::QuestionAsk], &[(Teamlead, POSTS), (Worker, POSTS)]),
    row("T18b", TeamMachine, &[A::QuestionSettle], &[(Teamlead, RAISED), (Worker, RAISED)]),
    row("T19", TeamMachine, &[A::ChatPost], &[(BlindWorker, POSTS)]),
    row("T20", TeamMachine, &[A::AttachmentAdd], &[(Teamlead, POSTS), (Worker, POSTS), (BlindWorker, POSTS)]),
    row("T21", TeamMachine, &[A::TaskCommit], &[(Worker, &[S::OwnTask]), (Teamlead, INTENT)]),
    // Section 6: reads.
    row("R1", Read, &[A::ReadSidebar], USER),
    row("R2", Read, &[A::ReadProject], USER_MANAGER),
    row("R2a", Read, &[A::ReadRepositories], &[(User, ANY), (Manager, PROJECT), (Teamlead, PROJECT), (Worker, PROJECT)]),
    row("R2b", Read, &[A::ReadRules], USER),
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
    row("R24", Read, &[A::ReadReceipt], USER),
    row("R26", Read, &[A::ListOutputs], OUTPUTS_READ),
    row("R27", Read, &[A::ShowOutput], OUTPUT_READ),
    row("R28", Read, &[A::ReadSchedules], USER),
    row("R29", Read, &[A::ReadJobs], USER),
    // Section 7.1: sidecar notices.
    row("S1", Section::Sidecar, &[A::SidecarHello], SIDECAR),
    row("S2", Section::Sidecar, &[A::SidecarState], SIDECAR),
    row("S3", Section::Sidecar, &[A::SidecarPendingAdded], SIDECAR),
    row("S4", Section::Sidecar, &[A::SidecarPendingSettled], SIDECAR),
    row("S5", Section::Sidecar, &[A::SidecarEntry], SIDECAR),
    row("S6", Section::Sidecar, &[A::SidecarTurnEnded], SIDECAR),
    row("S7", Section::Sidecar, &[A::SidecarClosed], SIDECAR),
    row("S8", Section::Sidecar, &[A::SidecarNotice], SIDECAR),
    // Section 7.3: reactions, as workriver itself.
    reaction("X1", R::StartTeam),
    reaction("X2", R::StopTeam),
    reaction("X3", R::CloseFinishedTeamlead),
    reaction("X5", R::AcceptInput),
    reaction("X6", R::Dispatch),
    reaction("X7", R::Reconcile),
    reaction("X9", R::PostForRecord),
    reaction("X9a", R::PutQuestion),
    reaction("X10", R::RecoverAgent),
    reaction("X11", R::CompleteLaunch),
    reaction("X12", R::StartStopManagers),
    reaction("X13", R::DetectHarnesses),
    // X17 must precede X14: a gate made to wait in this pass holds back the idle
    // reminder for a worker whose task depends on that gate.
    reaction("X17", R::MakeGateWait),
    reaction("X14", R::SendReminder),
    reaction("X16", R::MarkRequestsGone),
    reaction("X16a", R::ReopenQuestion),
    reaction("X18", R::RecordSidecarNotice),
    reaction("X19", R::OpenSettleApproval),
    reaction("X22", R::RecordCheck),
    reaction("X23", R::CarryOutTeamleadOrder),
    reaction("X25", R::SpawnLaunch),
    reaction("X26", R::TellOfMerge),
    reaction("X27", R::SendRun),
];
