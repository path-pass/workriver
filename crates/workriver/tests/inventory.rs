//! permissions.md sections 3 to 7 at the table's level (README 9.1 item 31): for every row,
//! each principal it allows succeeds within its scope and is refused outside it; every
//! other principal is refused. The rows are written here a second time, from the text, so
//! that the table in code is checked against the text and not against itself. A row's state
//! is checked by the module that owns its target (tests/projects.rs for W1-W7, W18, L1).
//! Also section 8's cases that are decided by authorization alone.

mod node;

use node::*;
use workriver::access::chat::{Channel, Place};
use workriver::access::{self, Action, AgentRef, BlindTask, Caller, Error, PeerFacts, Principal, Role, TaskRef, Target, Who};
use workriver::ids::{AgentId, Fresh, IntentId, MachineId, MessageId, ProjectId, TaskId};
use workriver_unit::Backend;

use Action as A;

/// permissions.md, row by row: its actions, and "who:scope|scope; who:scope" as written there
/// (a bare who has no scope); "second:scope" for a row that relates two objects (T2: the
/// line's intent and the repository's project; W15, W16: two intents).
const TEXT: &[(&str, &[Action], &str)] = &[
    ("W1", &[A::ProjectMake], "user"),
    ("W2", &[A::ProjectEdit], "user"),
    ("W3", &[A::ProjectRepository], "user"),
    ("W4", &[A::ProjectMachineApprovals], "user"),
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
    ("W19", &[A::MergeQueue], "user; manager:project"),
    ("W20", &[A::MergeTurn], "user; manager:project"),
    ("W21", &[A::MergeReturn], "user; manager:project"),
    ("W22", &[A::ChatPost], "user"),
    ("W23", &[A::ChatPost], "manager:channels"),
    ("W24", &[A::ChatMarkRead], "user"),
    ("W25", &[A::InputVoid], "user"),
    ("W26", &[A::GateAnswer], "user"),
    ("W27", &[A::ApprovalAnswer], "user"),
    ("W28", &[A::AgentOrderStop], "user"),
    ("W29", &[A::AgentOrderClose], "user"),
    ("W30", &[A::ProcessOrderSweep], "user"),
    ("W31", &[A::ChatResend], "user"),
    ("W32", &[A::AttachmentAdd], "user; manager:channels"),
    ("W33", &[A::HarnessDetect], "user"),
    ("W34", &[A::HarnessCheck], "user"),
    ("W35", &[A::SyncRepair], "user"),
    ("L1", &[A::RouteSet], "user"),
    ("L2", &[A::HubServe], "user"),
    ("L3", &[A::HubEmergency], "user"),
    ("L4", &[A::HubKeep], "user"),
    ("L5", &[A::HarnessDetectHere, A::HarnessCheckHere], "user"),
    ("T1", &[A::TeamFinish], "teamlead:intent"),
    ("T2", &[A::LineWrite], "teamlead:intent; second:project"),
    ("T3", &[A::LineEnd], "teamlead:intent"),
    ("T4", &[A::LineReopen], "teamlead:intent"),
    ("T5", &[A::TaskWrite], "teamlead:intent"),
    ("T6", &[A::TaskAssign], "teamlead:task+agent"),
    ("T6a", &[A::TaskAssignNew], "teamlead:intent"),
    ("T7", &[A::TaskDrop], "teamlead:intent"),
    ("T8", &[A::TaskStart], "worker:task; blind:blind-task; teamlead:task|unassigned"),
    ("T9", &[A::TaskDeliver], "worker:task; blind:blind-task; teamlead:task"),
    ("T10", &[A::TaskAnnotate], "worker:task; blind:blind-task; teamlead:intent"),
    ("T11", &[A::FindingDecide], "teamlead:intent"),
    ("T12", &[A::MergeRequest], "teamlead:intent"),
    ("T13", &[A::MergeWithdraw], "teamlead:intent"),
    ("T13a", &[A::MergeResult], "teamlead:intent"),
    ("T14", &[A::AgentStartWorker], "teamlead:intent"),
    ("T15", &[A::AgentStop], "teamlead:worker"),
    ("T16", &[A::AgentClose], "teamlead:worker"),
    ("T17", &[A::AgentResume], "teamlead:worker"),
    ("T18", &[A::ChatPost], "teamlead:channels; worker:channels"),
    ("T19", &[A::ChatPost], "blind:thread"),
    ("T20", &[A::AttachmentAdd], "teamlead:channels; worker:channels; blind:thread"),
    ("R1", &[A::ReadSidebar], "user"),
    ("R2", &[A::ReadProject], "user; manager:project"),
    ("R2a", &[A::ReadRepositories], "user; manager:project; teamlead:project; worker:project"),
    ("R3", &[A::ReadMachines], "user; manager; teamlead; worker"),
    ("R4", &[A::ReadIntent], "user; manager:project; teamlead:intent|source; worker:intent"),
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
    ("R23", &[A::ReadGuide], "user; manager; teamlead; worker; blind"),
    ("R24", &[A::ReadReceipt], "user"),
    ("S1", &[A::SidecarHello], "sidecar:its-agent"),
    ("S2", &[A::SidecarState], "sidecar:its-agent"),
    ("S3", &[A::SidecarPendingAdded], "sidecar:its-agent"),
    ("S4", &[A::SidecarPendingSettled], "sidecar:its-agent"),
    ("S5", &[A::SidecarOutcome], "sidecar:its-agent"),
    ("S6", &[A::SidecarTurnEnded], "sidecar:its-agent"),
    ("S7", &[A::SidecarClosed], "sidecar:its-agent"),
    ("S8", &[A::SidecarNotice], "sidecar:its-agent"),
    ("P0", &[A::PeerPing], "peer:paired"),
    ("P1", &[A::PeerHello], "peer:paired"),
    ("P2", &[A::PeerPullOwn], "peer:page"),
    ("P3", &[A::PeerPushProject], "peer:page"),
    ("P4", &[A::PeerPushOther], "peer:page"),
    ("P5", &[A::PeerChanged], "peer:to-page"),
    ("P6", &[A::PeerStoppedSource], "peer:serve-to-page"),
    ("P7", &[A::PeerFetchAttachment], "peer:page|agent-machine"),
    ("P8", &[A::PeerFetchOutput], "peer:page"),
    ("P9", &[A::PeerDetect], "peer:page"),
    ("P10", &[A::PeerCheck], "peer:page"),
    ("P11", &[A::PeerDiff], "peer:page"),
    ("P12", &[A::PeerLoad], "peer:page"),
    ("X1", &[A::StartTeam], "workriver"),
    ("X2", &[A::StopTeam], "workriver"),
    ("X3", &[A::CloseFinishedTeamlead], "workriver"),
    ("X4", &[A::OrderArrived], "workriver"),
    ("X5", &[A::AcceptInput], "workriver"),
    ("X6", &[A::Dispatch], "workriver"),
    ("X7", &[A::Reconcile], "workriver"),
    ("X8", &[A::HandMessage], "workriver"),
    ("X9", &[A::PostForRecord], "workriver"),
    ("X10", &[A::RecoverAgent], "workriver"),
    ("X11", &[A::CompleteLaunch], "workriver"),
    ("X12", &[A::StartStopManagers], "workriver"),
    ("X13", &[A::DetectHarnesses], "workriver"),
    ("X14", &[A::SendReminder], "workriver"),
    ("X15", &[A::ApplyStream], "workriver"),
    ("X16", &[A::MarkRequestsGone], "workriver"),
    ("X17", &[A::MakeGateWait], "workriver"),
    ("X18", &[A::RecordSidecarNotice], "workriver"),
    ("X19", &[A::OpenSettleApproval], "workriver"),
    ("X20", &[A::RememberPageMachine], "workriver"),
    ("X21", &[A::CarryOutRepair], "workriver"),
    ("X22", &[A::RecordCheck], "workriver"),
    ("X23", &[A::CarryOutTeamleadOrder], "workriver"),
    ("X25", &[A::SpawnLaunch], "workriver"),
];

fn who(word: &str) -> Who {
    match word {
        "user" => Who::User,
        "manager" => Who::Manager,
        "teamlead" => Who::Teamlead,
        "worker" => Who::Worker,
        "blind" => Who::BlindWorker,
        "sidecar" => Who::Sidecar,
        "peer" => Who::Peer,
        "workriver" => Who::Workriver,
        _ => panic!("{word}"),
    }
}

/// "user; manager:project" → [(User, []), (Manager, ["project"])].
fn allowed(text: &'static str) -> Vec<(Who, Vec<&'static str>)> {
    text.split("; ")
        .filter(|part| !part.starts_with("second:"))
        .map(|part| match part.split_once(':') {
            Some((w, scopes)) => (who(w), scopes.split('|').collect()),
            None => (who(part), vec![]),
        })
        .collect()
}

/// The records the cases speak of: one project with intents I1 and I2, another project
/// with intent I3; this machine, machine B (the peer) and machine C.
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
        n.peer_caller(B),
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

    fn peer(&self, f: impl FnOnce(&mut PeerFacts)) -> Target {
        let mut facts = PeerFacts::default();
        f(&mut facts);
        Target::peer(facts)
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
            "blind-task" => Target::task(&self.p1, &self.i1, TaskRef { id: self.blind.task.clone(), agent: Some(self.blind_agent.id.clone()) }),
            "channels" => place_target(&self.p1, p.intent().cloned(), None),
            "thread" => place_target(&self.p1, Some(self.i1.clone()), Some(self.blind.thread_root.clone())),
            "its-agent" => Target::agent(self.worker.clone()),
            "paired" => self.peer(|_| {}),
            "page" => self.peer(|f| f.page_machine = Some(mid(B))),
            "to-page" => self.peer(|f| f.answerer_is_page_machine = true),
            "serve-to-page" => self.peer(|f| {
                f.answerer_is_page_machine = true;
                f.for_serve = true;
            }),
            "agent-machine" => self.peer(|f| f.agent_machine = Some(mid(B))),
            _ => panic!("{scope}"),
        }
    }

    /// A target outside `scope` for `p`, and outside the row's other scopes too.
    fn misfit(&self, scope: &str, p: &Principal) -> Target {
        let i = self.intent_of(p);
        let c = Some(mid(C));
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
            "blind-task" => Target::task(&self.p1, &self.i1, TaskRef { id: TaskId::new(), agent: Some(self.blind_agent.id.clone()) }),
            "channels" => match p.who() {
                Who::Manager => place_target(&self.p2, None, None),
                _ => place_target(&self.p1, Some(self.i2.clone()), None),
            },
            // The channel of its own intent, and another thread of it.
            "thread" => place_target(&self.p1, Some(self.i1.clone()), Some(message_id())),
            // Its agent at another generation.
            "its-agent" => Target::agent(AgentRef { generation: 2, ..self.worker.clone() }),
            // A call that is not a peer call; an unregistered peer is not bound at all.
            "paired" => Target::none(),
            "page" => self.peer(|f| f.page_machine = c),
            "to-page" => self.peer(|_| {}),
            // The page machine, but not a session of `workriver serve`.
            "serve-to-page" => self.peer(|f| f.answerer_is_page_machine = true),
            "agent-machine" => self.peer(|f| f.agent_machine = c),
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
fn the_table_has_every_row_of_the_text_in_its_order() {
    let code: Vec<&str> = access::rows().iter().map(|r| r.id).collect();
    let text: Vec<&str> = TEXT.iter().map(|t| t.0).collect();
    assert_eq!(code, text);
    for (id, actions, _) in TEXT {
        let row = access::rows().iter().find(|r| r.id == *id).unwrap();
        assert_eq!(row.actions, *actions, "{id}");
        assert_eq!(row.needs_page_machine(), id.starts_with('W'), "{id}: only section 3 needs the page machine serving");
    }
}

#[test]
fn each_row_allows_its_principals_within_their_scope_and_refuses_every_other() {
    let w = world();
    w.run(|principals| {
        let mut cases = 0;
        for (id, actions, text) in TEXT {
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
                                let other_row = TEXT.iter().any(|(o, acts, txt)| o != id && acts.contains(action) && self::allowed(txt).iter().any(|(who, _)| *who == p.who()));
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
        // P7, P8, P11 naming an object of another machine.
        let peer = &principals[6];
        let of = |m: Option<MachineId>| Target::peer(PeerFacts { agent_machine: m, ..PeerFacts::default() });
        assert!(access::authorize(peer, A::PeerFetchAttachment, &of(Some(mid(C)))).is_err());
        assert!(access::authorize(peer, A::PeerFetchAttachment, &of(Some(mid(B)))).is_ok());
        for action in [A::PeerFetchOutput, A::PeerDiff] {
            assert!(access::authorize(peer, action, &of(Some(mid(B)))).is_err(), "{action}: machine B is not the page machine");
        }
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
        // A sidecar and a peer call no route of sections 3 to 6.
        for p in [&principals[5], &principals[6]] {
            for row in access::rows().iter().filter(|r| !matches!(r.section, access::Section::Sidecar | access::Section::Peer)) {
                for action in row.actions {
                    assert!(access::authorize(p, *action, &Target::none()).is_err(), "{} {action}", p.who());
                }
            }
        }
        // Workriver itself does only section 7.3.
        let workriver = &principals[7];
        for row in access::rows().iter().filter(|r| r.section != access::Section::Reaction) {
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

#[test]
fn p6_is_for_a_serve_session_to_the_page_machine_and_p5_is_not() {
    let w = world();
    w.run(|principals| {
        let peer = &principals[6];
        let ordinary = Target::peer(PeerFacts { answerer_is_page_machine: true, ..PeerFacts::default() });
        assert!(access::authorize(peer, A::PeerChanged, &ordinary).is_ok());
        assert!(access::authorize(peer, A::PeerStoppedSource, &ordinary).is_err());
        let serve = Target::peer(PeerFacts { answerer_is_page_machine: true, for_serve: true, ..PeerFacts::default() });
        assert!(access::authorize(peer, A::PeerStoppedSource, &serve).is_ok());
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
