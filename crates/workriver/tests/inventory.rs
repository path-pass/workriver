//! Row ids and who is allowed are checked against permissions.md sections 3 to 7.
//! The document comparison does not check scopes. The behavioural cases below supply
//! the action for each row and the targets inside and outside each scope.
//! The owning module checks the target's state. Section 8 covers substitution.

mod node;
#[path = "inventory/permissions.rs"]
mod permissions;

use node::*;
use workriver::access::chat::{Channel, Place};
use workriver::access::{self, Action, AgentRef, BlindTask, Caller, Error, Principal, Reaction, Role, TaskRef, Target, Who};
use workriver::ids::{AgentId, Fresh, IntentId, MessageId, ProjectId, TaskId};
use workriver_unit::Backend;

use Action as A;
use Reaction as R;

/// Actions and targets exercised by the authorization tests. A bare caller needs no
/// scope; "second" is the scope for a row that relates two objects.
const CASES: &[(&str, &[Action], &str)] = &[
    ("W1", &[A::ProjectMake], "user"),
    ("W2a", &[A::AgentMachine], "user"),
    ("W2", &[A::ProjectEdit], "user"),
    ("W2b", &[A::RulesSave], "user"),
    ("W2c", &[A::RulesPropose], "manager:project"),
    ("W2d", &[A::RulesAnswer], "user"),
    ("W3", &[A::ProjectRepository], "user"),
    ("W5", &[A::ProjectArchive], "user"),
    ("W6", &[A::ProjectStartManager], "user"),
    ("W7", &[A::MachineRegister], "user"),
    ("W8", &[A::IntentMake], "user; manager:project"),
    ("W9", &[A::IntentEdit], "user; manager:project"),
    ("W10", &[A::IntentLeadModel], "user; manager:project"),
    ("W11", &[A::IntentRank], "user; manager:project"),
    ("W12", &[A::IntentDelegate], "user; manager:project"),
    ("W13", &[A::IntentStartTeam], "user; manager:project"),
    ("W14", &[A::IntentAbandon], "user; manager:project"),
    ("W15", &[A::IntentSupersede], "user; manager:project; second:project"),
    ("W16", &[A::IntentSplit], "user; manager:project; second:project"),
    ("W17", &[A::IntentDone], "user; manager:project"),
    ("W18", &[A::TodoWrite], "user; manager:project"),
    ("W18a", &[A::TodoStart], "user; manager:project"),
    ("W22", &[A::ChatPost], "user"),
    ("W23", &[A::ChatPost], "manager:channels"),
    ("W23a", &[A::QuestionAsk], "manager:channels"),
    ("W23b", &[A::QuestionSettle], "manager:raised"),
    ("W24", &[A::ChatMarkRead], "user"),
    ("W25", &[A::InputVoid], "user"),
    ("W26", &[A::GateAnswer], "user"),
    ("W27", &[A::ApprovalAnswer], "user"),
    ("W28", &[A::AgentOrderStop], "user"),
    ("W29", &[A::AgentOrderClose], "user"),
    ("W30", &[A::ProcessOrderSweep], "user"),
    ("W32", &[A::AttachmentAdd], "user; manager:channels"),
    ("W33", &[A::HarnessDetect], "user"),
    ("W33a", &[A::HarnessRemove], "user"),
    ("W34", &[A::HarnessCheck], "user"),
    ("W36", &[A::FindingDecide], "user"),
    ("W37", &[A::FindingPutOff], "user"),
    ("W38", &[A::TaskDrop], "user"),
    ("W39", &[A::TaskNote], "user"),
    ("W40", &[A::TaskCommit], "user"),
    ("W41", &[A::LineDrop], "user"),
    ("W42", &[A::ScheduleWrite], "user"),
    ("W43", &[A::SchedulePropose], "manager:project"),
    ("W44", &[A::ScheduleAnswer], "user"),
    ("T1", &[A::TeamFinish], "teamlead:intent"),
    ("T2", &[A::LineWrite], "teamlead:intent; second:project"),
    ("T3", &[A::LineEnd, A::LineDrop], "teamlead:intent"),
    ("T4", &[A::LineReopen], "teamlead:intent"),
    ("T5", &[A::TaskWrite], "teamlead:intent"),
    ("T5a", &[A::TaskBlock], "worker:task; teamlead:intent"),
    ("T6", &[A::TaskAssign], "teamlead:task+agent"),
    ("T6a", &[A::TaskAssignNew], "teamlead:intent"),
    ("T7", &[A::TaskDrop], "teamlead:intent"),
    ("T7a", &[A::TaskDrop], "worker:task"),
    ("T8", &[A::TaskStart], "worker:task; blind:blind-task; teamlead:task|unassigned"),
    ("T9", &[A::TaskDeliver], "worker:task; blind:blind-task; teamlead:task"),
    ("T10", &[A::TaskAnnotate, A::TaskNote], "worker:task; blind:blind-task; teamlead:intent"),
    ("T11", &[A::FindingDecide], "teamlead:intent"),
    ("T12", &[A::MergeRequest], "teamlead:intent"),
    ("T13", &[A::MergeWithdraw], "teamlead:intent"),
    ("T13a", &[A::MergeResult], "teamlead:intent"),
    ("T14", &[A::AgentStartWorker], "teamlead:intent"),
    ("T15", &[A::AgentStop], "teamlead:worker"),
    ("T16", &[A::AgentClose], "teamlead:worker"),
    ("T17", &[A::AgentResume], "teamlead:worker"),
    ("T18", &[A::ChatPost], "teamlead:channels; worker:channels"),
    ("T18a", &[A::QuestionAsk], "teamlead:channels; worker:channels"),
    ("T18b", &[A::QuestionSettle], "teamlead:raised; worker:raised"),
    ("T19", &[A::ChatPost], "blind:thread"),
    ("T20", &[A::AttachmentAdd], "teamlead:channels; worker:channels; blind:thread"),
    ("T21", &[A::TaskCommit], "worker:task; teamlead:intent"),
    ("R1", &[A::ReadSidebar], "user"),
    ("R2", &[A::ReadProject], "user; manager:project"),
    ("R2a", &[A::ReadRepositories], "user; manager:project; teamlead:project; worker:project"),
    ("R2b", &[A::ReadRules], "user"),
    ("R3", &[A::ReadMachines], "user; manager; teamlead; worker"),
    ("R4", &[A::ReadIntent], "user; manager:project; teamlead:intent|source|split; worker:intent"),
    ("R5", &[A::ReadTeam], "user; manager:project; teamlead:intent; worker:intent"),
    ("R6", &[A::ReadLines], "user; manager:project; teamlead:intent; worker:intent"),
    ("R7", &[A::ReadTasks], "user; manager:project; teamlead:intent; worker:intent"),
    ("R8", &[A::ReadTasks], "blind:blind-task"),
    ("R9", &[A::ReadMerges], "user; manager:project; teamlead:intent; worker:intent"),
    ("R10", &[A::ReadApproval], "user; manager:agent-of-project|raised; teamlead:agent-of-intent|raised; worker:raised; blind:raised"),
    ("R11", &[A::ReadApprovalRequest], "user"),
    ("R12", &[A::ReadAgent], "user; manager:project; teamlead:intent; worker:intent"),
    ("R13", &[A::ReadOutput], "user; teamlead:worker"),
    ("R14", &[A::ReadChat], "user; manager:channels; teamlead:channels; worker:channels; blind:thread"),
    ("R15", &[A::ReadUnread], "user"),
    ("R16", &[A::ReadAttachment], "user; manager:channels; teamlead:channels; worker:channels; blind:thread"),
    ("R17", &[A::ReadDiff], "user; teamlead:intent; worker:intent"),
    ("R18", &[A::ReadBrief], "manager:itself; teamlead:itself; worker:itself; blind:itself"),
    ("R19", &[A::ReadLeftovers], "user; teamlead:agent-of-intent"),
    ("R20", &[A::ReadLoad], "user; manager"),
    ("R21", &[A::ReadTodos], "user; manager:project"),
    ("R22", &[A::ReadChanges], "user"),
    ("R24", &[A::ReadReceipt], "user"),
    ("R26", &[A::ListOutputs], "user; manager:channels; teamlead:channels; worker:channels"),
    ("R27", &[A::ShowOutput], "user; manager:channels; teamlead:channels; worker:channels; blind:blind-task"),
    ("R28", &[A::ReadSchedules], "user"),
    ("S1", &[A::SidecarHello], "sidecar:its-agent"),
    ("S2", &[A::SidecarState], "sidecar:its-agent"),
    ("S3", &[A::SidecarPendingAdded], "sidecar:its-agent"),
    ("S4", &[A::SidecarPendingSettled], "sidecar:its-agent"),
    ("S5", &[A::SidecarEntry], "sidecar:its-agent"),
    ("S6", &[A::SidecarTurnEnded], "sidecar:its-agent"),
    ("S7", &[A::SidecarClosed], "sidecar:its-agent"),
    ("S8", &[A::SidecarNotice], "sidecar:its-agent"),
];

/// The rows of section 7.3, after the others: each names its reaction, which no
/// `authorize` takes (code.md section 5 item 8), so they have no behavioural case.
const REACTIONS: &[(&str, Reaction)] = &[
    ("X1", R::StartTeam),
    ("X2", R::StopTeam),
    ("X3", R::CloseFinishedTeamlead),
    ("X5", R::AcceptInput),
    ("X6", R::Dispatch),
    ("X7", R::Reconcile),
    ("X9", R::PostForRecord),
    ("X9a", R::PutQuestion),
    ("X10", R::RecoverAgent),
    ("X11", R::CompleteLaunch),
    ("X12", R::StartStopManagers),
    ("X13", R::DetectHarnesses),
    ("X17", R::MakeGateWait),
    ("X14", R::SendReminder),
    ("X16", R::MarkRequestsGone),
    ("X16a", R::ReopenQuestion),
    ("X18", R::RecordSidecarNotice),
    ("X19", R::OpenSettleApproval),
    ("X22", R::RecordCheck),
    ("X23", R::CarryOutTeamleadOrder),
    ("X25", R::SpawnLaunch),
    ("X26", R::TellOfMerge),
    ("X27", R::SendRun),
];

fn who(word: &str) -> Who {
    match word {
        "user" => Who::User,
        "manager" => Who::Manager,
        "teamlead" => Who::Teamlead,
        "worker" => Who::Worker,
        "blind" => Who::BlindWorker,
        "sidecar" => Who::Sidecar,
        "workriver" => Who::Workriver,
        _ => panic!("{word}"),
    }
}

/// "user; manager:project" → [(User, []), (Manager, ["project"])].
fn allowed(text: &'static str) -> Vec<(Who, Vec<&'static str>)> {
    text.split("; ")
        .filter(|part| !part.is_empty() && !part.starts_with("second:"))
        .map(|part| match part.split_once(':') {
            Some((w, scopes)) => (who(w), scopes.split('|').collect()),
            None => (who(part), vec![]),
        })
        .collect()
}

/// The records the cases speak of: one project with intents I1 and I2, another project
/// with intent I3; this machine and machine B (the peer).
struct World {
    /// Holds the data directory the principals' tokens are in.
    _n: Node,
    p1: ProjectId,
    p2: ProjectId,
    i0: IntentId,
    i1: IntentId,
    i2: IntentId,
    manager: AgentRef,
    teamlead: AgentRef,
    worker: AgentRef,
    blind_agent: AgentRef,
    /// A worker of I2.
    other_worker: AgentRef,
    /// A worker of I3, in the other project.
    foreign: AgentRef,
    blind: BlindTask,
    /// The user, a manager, a teamlead, a worker, a blind worker, a sidecar, a peer and
    /// workriver itself, bound in each test's view.
    callers: Vec<Calling>,
}

fn world() -> World {
    let n = Node::new(A);
    let (p1, p2) = (ProjectId::new(), ProjectId::new());
    let (i0, i1, i2, i3) = (IntentId::new(), IntentId::new(), IntentId::new(), IntentId::new());
    let manager = agent(Role::Manager, &p1, None, &n.me);
    let teamlead = agent(Role::Teamlead, &p1, Some(&i1), &n.me);
    let worker = agent(Role::Worker, &p1, Some(&i1), &n.me);
    let blind_agent = agent(Role::Worker, &p1, Some(&i1), &n.me);
    let other_worker = agent(Role::Worker, &p1, Some(&i2), &n.me);
    let foreign = agent(Role::Worker, &p2, Some(&i3), &n.me);
    let blind = BlindTask { task: TaskId::new(), intent: i1.clone(), thread_root: message_id() };
    let callers = vec![
        n.user_caller(),
        n.agent_caller(&manager, None),
        n.agent_caller(&teamlead, None),
        n.agent_caller(&worker, None),
        n.agent_caller(&blind_agent, Some(blind.clone())),
        n.sidecar_caller(&worker),
        Caller::workriver(),
    ];
    World { _n: n, p1, p2, i0, i1, i2, manager, teamlead, worker, blind_agent, other_worker, foreign, blind, callers }
}

impl World {
    /// `f` with every principal bound in one view, inside that view.
    fn run(&self, f: impl Fn(&[Principal<'_>])) {
        self._n
            .b
            .read(|v| {
                let principals = self.callers.iter().map(|c| c.principal(v)).collect::<Result<Vec<_>, Error>>()?;
                f(&principals);
                Ok::<_, Error>(())
            })
            .unwrap()
    }

    /// The agent row of principal `p`, for the cases that name the caller.
    fn own(&self, p: &Principal) -> AgentRef {
        p.agent().cloned().unwrap_or_else(|| self.worker.clone())
    }

    fn intent_of(&self, p: &Principal) -> IntentId {
        p.intent().cloned().unwrap_or_else(|| self.i1.clone())
    }

    /// A target within `scope` for `p`.
    fn fit(&self, scope: &str, p: &Principal) -> Target {
        let i = self.intent_of(p);
        let me = p.agent_id().cloned();
        match scope {
            "project" => Target::project(&self.p1),
            "intent" => Target::intent(&self.p1, &i),
            "task" => Target::task(&self.p1, &i, TaskRef { id: TaskId::new(), agent: me }),
            "unassigned" => Target::task(&self.p1, &i, TaskRef { id: TaskId::new(), agent: None }),
            "task+agent" => Target { agent: Some(self.worker.clone()), ..Target::task(&self.p1, &i, TaskRef { id: TaskId::new(), agent: None }) },
            "worker" | "agent-of-intent" | "agent-of-project" => Target::agent(self.worker.clone()),
            "raised" | "itself" => Target::agent(self.own(p)),
            "source" => Target { followed_by: vec![i], ..Target::intent(&self.p1, &self.i0) },
            "split" => Target { split_from: Some(i), ..Target::intent(&self.p1, &self.i0) },
            "blind-task" => Target::task(&self.p1, &self.i1, TaskRef { id: self.blind.task.clone(), agent: Some(self.blind_agent.id.clone()) }),
            "channels" => place_target(&self.p1, p.intent().cloned(), None),
            "thread" => place_target(&self.p1, Some(self.i1.clone()), Some(self.blind.thread_root.clone())),
            "its-agent" => Target::agent(self.worker.clone()),
            _ => panic!("{scope}"),
        }
    }

    /// A target outside `scope` for `p`, and outside the row's other scopes too.
    fn misfit(&self, scope: &str, p: &Principal) -> Target {
        let i = self.intent_of(p);
        match scope {
            "project" => Target::project(&self.p2),
            "intent" => Target::intent(&self.p1, &self.i2),
            // A task of its intent that is another's.
            "task" | "unassigned" => Target::task(&self.p1, &i, TaskRef { id: TaskId::new(), agent: Some(AgentId::new()) }),
            "task+agent" => Target { agent: Some(self.other_worker.clone()), ..Target::task(&self.p1, &i, TaskRef { id: TaskId::new(), agent: None }) },
            "worker" | "agent-of-intent" => Target::agent(self.other_worker.clone()),
            "agent-of-project" | "raised" => Target::agent(self.foreign.clone()),
            // Another agent's brief.
            "itself" => Target::agent(self.other_worker.clone()),
            "source" => Target { followed_by: vec![self.i2.clone()], ..Target::intent(&self.p1, &self.i0) },
            "split" => Target { split_from: Some(self.i2.clone()), ..Target::intent(&self.p1, &self.i0) },
            "blind-task" => Target::task(&self.p1, &self.i1, TaskRef { id: TaskId::new(), agent: Some(self.blind_agent.id.clone()) }),
            "channels" => match p.who() {
                Who::Manager => place_target(&self.p2, None, None),
                _ => place_target(&self.p1, Some(self.i2.clone()), None),
            },
            // The channel of its own intent, and another thread of it.
            "thread" => place_target(&self.p1, Some(self.i1.clone()), Some(message_id())),
            // Its agent at another generation.
            "its-agent" => Target::agent(AgentRef { generation: 2, ..self.worker.clone() }),
            _ => panic!("{scope}"),
        }
    }
}

/// The scope of a row's second object, if it relates two.
/// A chat place as a target: an intent's channel when `intent` is set, the project's
/// otherwise; `project` is the place's project as `work`'s `team_of` says.
fn place_target(project: &ProjectId, intent: Option<IntentId>, root: Option<MessageId>) -> Target {
    let channel = intent.map_or(Channel::Project(project.clone()), Channel::Intent);
    Target::place(project, Place { channel, root })
}

fn second(text: &'static str) -> Option<&'static str> {
    text.split("; ").find_map(|part| part.strip_prefix("second:"))
}

fn row_id(r: Result<&'static access::Row, Error>) -> Result<&'static str, Error> {
    r.map(|row| row.id)
}

#[test]
fn the_behavioural_cases_cover_every_inventory_action() {
    let code: Vec<&str> = access::rows().iter().map(|r| r.id).collect();
    let text: Vec<&str> = CASES.iter().map(|t| t.0).chain(REACTIONS.iter().map(|t| t.0)).collect();
    assert_eq!(code, text);
    for (id, actions, _) in CASES {
        let row = access::rows().iter().find(|r| r.id == *id).unwrap();
        assert_eq!((row.actions, row.reaction), (*actions, None), "{id}");
        assert_eq!(row.section == access::Section::UserAndManagers, id.starts_with('W'), "{id}: section 3 is the W rows");
    }
    for (id, reaction) in REACTIONS {
        let row = access::rows().iter().find(|r| r.id == *id).unwrap();
        assert_eq!((row.section, row.actions, row.reaction), (access::Section::Reaction, &[][..], Some(*reaction)), "{id}");
        assert!(row.allowed.iter().all(|(who, _)| *who == Who::Workriver), "{id}");
    }
}

#[test]
fn each_row_allows_its_principals_within_their_scope_and_refuses_every_other() {
    let w = world();
    w.run(|principals| {
        let mut cases = 0;
        for (id, actions, text) in CASES {
            let allowed = allowed(text);
            let second = second(text);
            // A row that relates two objects names the second, within its scope for `p`.
            let both = |t: Target, p: &Principal| match second {
                Some(s) => t.and(w.fit(s, p)),
                None => t,
            };
            for action in *actions {
                for p in principals {
                    match allowed.iter().find(|(who, _)| *who == p.who()) {
                        Some((_, scopes)) if scopes.is_empty() => {
                            assert_eq!(row_id(access::authorize(p, *action, &both(Target::none(), p))), Ok(*id), "{id} {action} as {}", p.who());
                            if second.is_some() {
                                let r = access::authorize(p, *action, &Target::none());
                                assert!(matches!(r, Err(Error::NotAllowed(_))), "{id} {action} as {} without its second object: {r:?}", p.who());
                            }
                            cases += 1;
                        }
                        Some((_, scopes)) => {
                            for scope in scopes {
                                assert_eq!(row_id(access::authorize(p, *action, &both(w.fit(scope, p), p))), Ok(*id), "{id} {action} as {} within {scope}", p.who());
                                let r = access::authorize(p, *action, &both(w.misfit(scope, p), p));
                                assert!(matches!(r, Err(Error::NotAllowed(_))), "{id} {action} as {} outside {scope}: {r:?}", p.who());
                                if let Some(s) = second {
                                    // The first object within its scope, the second outside, or not named.
                                    for t in [w.fit(scope, p).and(w.misfit(s, p)), w.fit(scope, p)] {
                                        let r = access::authorize(p, *action, &t);
                                        assert!(matches!(r, Err(Error::NotAllowed(_))), "{id} {action} as {}: second object {s}: {r:?}", p.who());
                                    }
                                }
                                cases += 2;
                            }
                        }
                        None => {
                            // Refused whatever the target: the scopes of the row, as they would fit this principal.
                            let targets: Vec<Target> = allowed.iter().flat_map(|(_, s)| s.iter().map(|s| both(w.fit(s, p), p))).chain([both(Target::none(), p)]).collect();
                            for t in targets {
                                let r = access::authorize(p, *action, &t);
                                // Another row of the same action may allow this principal (chat.post, attachment.add).
                                let other_row = CASES.iter().any(|(o, acts, txt)| o != id && acts.contains(action) && self::allowed(txt).iter().any(|(who, _)| *who == p.who()));
                                if other_row {
                                    assert_ne!(row_id(r), Ok(*id), "{id} {action} as {}", p.who());
                                } else {
                                    assert!(matches!(r, Err(Error::NotAllowed(_))), "{id} {action} as {}: {r:?}", p.who());
                                }
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(cases > 1000, "{cases}");
    });
}

/// What naming the intent it was split from opens of an intent: its row, to that one's teamlead.
#[test]
fn an_intent_split_from_ones_own_opens_its_row_to_the_teamlead_alone() {
    let w = world();
    w.run(|principals| {
        for t in [Target::intent(&w.p1, &w.i0), place_target(&w.p1, Some(w.i0.clone()), None)] {
            let part = Target { split_from: Some(w.i1.clone()), ..t.clone() };
            for p in principals {
                let opened: Vec<_> = CASES.iter().flat_map(|(_, actions, _)| *actions)
                    .filter(|a| access::authorize(p, **a, &part).is_ok() && access::authorize(p, **a, &t).is_err()).collect();
                let row: &[&A] = if p.who() == Who::Teamlead { &[&A::ReadIntent] } else { &[] };
                assert_eq!(opened, row, "as {}", p.who());
            }
        }
    });
}

#[test]
fn section_8_substitution_is_refused() {
    let w = world();
    w.run(|principals| {
        let worker = &principals[3];
        let teamlead = &principals[2];
        // A worker reads R7 with a task of another intent; R9 with a merge request of another.
        let other_task = Target::task(&w.p1, &w.i2, TaskRef { id: TaskId::new(), agent: Some(w.worker.id.clone()) });
        assert!(access::authorize(worker, A::ReadTasks, &other_task).is_err());
        assert!(access::authorize(worker, A::ReadMerges, &Target::intent(&w.p1, &w.i2)).is_err());
        // R16 with a hash it knows from another message: the attachment's own message decides.
        let elsewhere = place_target(&w.p1, Some(w.i2.clone()), None);
        assert!(access::authorize(worker, A::ReadAttachment, &elsewhere).is_err());
        // T15 with a worker of another intent.
        assert!(access::authorize(teamlead, A::AgentStop, &Target::agent(w.other_worker.clone())).is_err());
    });
}

#[test]
fn section_8_old_generation_and_old_connection() {
    let w = world();
    w.run(|principals| {
        let sidecar = &principals[5];
        // A sidecar notice of G after G+1 began.
        assert!(access::authorize(sidecar, A::SidecarState, &Target::agent(AgentRef { generation: 2, ..w.worker.clone() })).is_err());
        assert!(access::authorize(sidecar, A::SidecarState, &Target::agent(w.teamlead.clone())).is_err());
        assert!(access::authorize(sidecar, A::SidecarState, &Target::agent(w.worker.clone())).is_ok());
    });
}

#[test]
fn section_8_a_credential_serves_one_purpose() {
    let w = world();
    w.run(|principals| {
        // A sidecar calls no route of sections 3 to 6.
        let sidecar = &principals[5];
        for row in access::rows().iter().filter(|r| r.section != access::Section::Sidecar) {
            for action in row.actions {
                assert!(access::authorize(sidecar, *action, &Target::none()).is_err(), "{} {action}", sidecar.who());
            }
        }
        // Workriver itself does only section 7.3, whose reactions are no action: no row allows it.
        let workriver = &principals[6];
        for row in access::rows() {
            for action in row.actions {
                assert!(access::authorize(workriver, *action, &Target::project(&w.p1)).is_err(), "workriver {action}");
            }
        }
    });
}

#[test]
fn a_refusal_names_the_row_or_says_none_allows_it() {
    let w = world();
    w.run(|principals| {
        let r = access::authorize(&principals[1], A::TodoWrite, &Target::project(&w.p2));
        assert!(matches!(&r, Err(Error::NotAllowed(why)) if why.starts_with("W18")), "{r:?}");
        let r = access::authorize(&principals[0], A::TeamFinish, &Target::none());
        assert!(matches!(&r, Err(Error::NotAllowed(why)) if why.contains("no row allows a user")), "{r:?}");
        assert_eq!(w.manager.role, Role::Manager);
    });
}

// --- review round 1 ---

#[test]
fn t2_needs_the_repository_s_project_and_refuses_another() {
    let w = world();
    w.run(|principals| {
        let teamlead = &principals[2];
        // A line of its intent that names a repository: the target says only the intent.
        let r = access::authorize(teamlead, A::LineWrite, &Target::intent(&w.p1, &w.i1));
        assert!(matches!(r, Err(Error::NotAllowed(_))), "the repository's project is not named: {r:?}");
        // A repository of another project, named as the second object.
        let r = access::authorize(teamlead, A::LineWrite, &Target::intent(&w.p1, &w.i1).and(Target::project(&w.p2)));
        assert!(matches!(r, Err(Error::NotAllowed(_))), "a repository of another project: {r:?}");
        assert!(access::authorize(teamlead, A::LineWrite, &Target::intent(&w.p1, &w.i1).and(Target::project(&w.p1))).is_ok());
    });
}

#[test]
fn a_blind_worker_posts_in_its_thread_only_even_when_a_message_is_named() {
    let w = world();
    w.run(|principals| {
        let blind = &principals[4];
        let main_line = Target { message: Some(w.blind.thread_root.clone()), ..place_target(&w.p1, Some(w.i1.clone()), None) };
        for action in [A::ChatPost, A::AttachmentAdd] {
            assert!(access::authorize(blind, action, &main_line).is_err(), "{action} on the main line");
        }
        // Reading its thread's root whole stays allowed.
        assert!(access::authorize(blind, A::ReadChat, &main_line).is_ok());
    });
}

#[test]
fn task_show_is_one_action_r7_or_r8_by_who_calls() {
    let w = world();
    w.run(|principals| {
        let blind = &principals[4];
        let own = Target::task(&w.p1, &w.i1, TaskRef { id: w.blind.task.clone(), agent: Some(w.blind_agent.id.clone()) });
        assert_eq!(row_id(access::authorize(blind, A::ReadTasks, &own)), Ok("R8"));
        assert_eq!(row_id(access::authorize(&principals[3], A::ReadTasks, &Target::intent(&w.p1, &w.i1))), Ok("R7"));
    });
}

/// page.md 21.2, "A refusal": an authorization's refusal has a stable code and names its row.
#[test]
fn a_refusal_of_a_row_has_its_code_and_row() {
    use workriver::access::{Action, Target, authorize};
    let p = workriver::access::Principal::workriver();
    let e = authorize(&p, Action::ReadSidebar, &Target::none()).unwrap_err();
    assert_eq!(e.code(), "access.no_row", "{e:?}");
    let Error::NotAllowed(why) = &e else { panic!("{e:?}") };
    assert!(why.params().iter().any(|(k, _)| *k == "action"), "{why:?}");
}
