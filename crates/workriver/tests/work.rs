//! `work` through its outward functions over the real SQLite backend: permissions.md
//! W8-W17, T1-T11, X1, X2, X17 and the team's part of X11, the reads R4-R8, each allowed in
//! its state and refused for other principals, outside its scope and outside its state;
//! data.md 2's writer of each record; README 5.1-5.5 (README 9.1 items 7-11, 14, 31).

mod node;

use node::world::*;
use node::*;
use workriver::access::{Caller, Error, Role};
use workriver::ids::{AgentId, FindingId, Fresh, InputId, IntentId, MessageId, TaskId};
use workriver::projects::{self, Here, MergeYes, Model, NewProject};
use workriver::views::brief;
use workriver::work::{self, *};
use workriver_unit::Backend;

fn not_allowed<T: std::fmt::Debug>(r: Result<T, Error>) {
    assert!(matches!(r, Err(Error::NotAllowed(_))), "{r:?}");
}

fn invalid<T: std::fmt::Debug>(r: Result<T, Error>, says: &str) {
    match r {
        Err(Error::Invalid(why)) => assert!(why.contains(says), "{why:?} does not say {says:?}"),
        other => panic!("{other:?} is not refused as invalid"),
    }
}

fn intent_of(w: &World, id: &IntentId) -> Intent {
    w.n.b.read(|v| work::show_intent(w.n.b, v, &w.user, id)).unwrap()
}

/// The intent's teamlead: the row made with the intent (data.md 6.1).
fn lead_of(w: &World, id: &IntentId) -> AgentId {
    w.n.b.read(|v| workriver::agents::role(w.n.b, v, &w.project, Some(id))).unwrap().expect("the teamlead's row").id
}

/// Who wrote each close of `agent`, in the order written: `workriver` for workriver's own.
fn closes_of(w: &World, agent: &AgentId) -> Vec<String> {
    let raw = w.n.raw();
    let mut q = raw.prepare(r#"SELECT "by" FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY no"#).unwrap();
    q.query_map([agent.as_str()], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

fn team_of(w: &World, id: &IntentId) -> Option<work::Team> {
    w.n.b.read(|v| work::show_team(w.n.b, v, &w.user, id)).unwrap()
}

fn task_of(w: &World, c: &Calling, id: &TaskId) -> Result<TaskDetail, Error> {
    w.n.b.read(|v| work::show_task(w.n.b, v, w.n.others, c, id))
}

fn wr() -> Calling {
    Caller::workriver()
}

fn other_project(w: &World) -> workriver::ids::ProjectId {
    let new = NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None) };
    projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &new).unwrap()
}

// --- intents (W8-W17) ---

#[test]
fn w8_the_user_or_the_manager_makes_an_intent_in_the_project_stream() {
    let w = World::new();
    let notices = node::Notices::default();
    let s = notices.clone();
    work::watch(w.n.b, Box::new(move || s.heard()));
    let one = w.work().add_intent(&w.user, &w.project, &new_intent("one")).unwrap();
    let two = w.work().add_intent(&w.mc, &w.project, &new_intent("two")).unwrap();
    assert_eq!(notices.take(), 2);
    let (one, two) = (intent_of(&w, &one), intent_of(&w, &two));
    assert_eq!((one.no, two.no, one.state), (1, 2, IntentState::Draft));
    // The teamlead's harness and model are copied from the project.
    assert_eq!(one.lead, model("codex", Some("gpt-lead")));
    assert_eq!(w.n.b.read(|v| work::intents(w.n.b, v, &w.mc, &w.project)).unwrap().len(), 2);
}

#[test]
fn w8_is_refused_for_other_principals_outside_its_scope_and_its_state() {
    let w = World::new();
    let t = w.team("t");
    let (_, wc) = w.worker(&t, &model("codex", None));
    for c in [t.tl.clone(), wc, w.n.sidecar_caller(&t.lead), wr()] {
        not_allowed(w.work().add_intent(&c, &w.project, &new_intent("x")));
    }
    // A manager of another project: outside its scope.
    let other = other_project(&w);
    let om = w.n.put_agent(Role::Manager, &other, None, &w.n.me, &model("claude", None));
    not_allowed(w.work().add_intent(&w.n.caller_of(&om), &w.project, &new_intent("x")));
    // A project archived.
    projects::archive_project(w.n.b, &w.user, &other).unwrap();
    invalid(w.work().add_intent(&w.user, &other, &new_intent("x")), "not open");
}

#[test]
fn w9_to_w12_edit_rank_lead_and_delegate_in_their_states() {
    let w = World::new();
    let id = w.intent("one");
    let edit = IntentEdit { title: Some("one, better".into()), brief: Some("rules".into()), ..IntentEdit::default() };
    w.work().edit_intent(&w.mc, &id, &edit).unwrap();
    w.work().set_lead(&w.user, &id, &model("claude", Some("opus"))).unwrap();
    w.work().rank_intent(&w.mc, &id, 7).unwrap();
    // W12: the machine must be registered and active.
    invalid(w.work().delegate(&w.mc, &id, &mid(C), None, None), "not registered");
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &mid(B)).unwrap();
    invalid(w.work().delegate(&w.mc, &id, &mid(B), None, None), "not registered");
    w.work().delegate(&w.mc, &id, &w.n.me, None, Some("the note")).unwrap();
    let i = intent_of(&w, &id);
    assert_eq!((i.title.as_str(), i.rank, i.state, i.machine.as_ref()), ("one, better", 7, IntentState::Delegated, Some(&w.n.me)));
    assert_eq!((i.lead, i.brief.as_deref()), (model("claude", Some("opus")), Some("the note")));
    // W12 only in a draft (W10's states are `w10_...`'s); W9 and W11 also delegated, not after
    // it ended.
    invalid(w.work().delegate(&w.mc, &id, &w.n.me, None, None), "not a draft");
    w.work().rank_intent(&w.mc, &id, 3).unwrap();
    let _ = w.work().abandon(&w.mc, &id, Some("no longer")).unwrap();
    invalid(w.work().edit_intent(&w.mc, &id, &edit), "Abandoned");
    invalid(w.work().rank_intent(&w.mc, &id, 1), "Abandoned");
    invalid(w.work().abandon(&w.mc, &id, None), "Abandoned");
    // A teamlead or a worker may not.
    let t = w.team("t");
    not_allowed(w.work().edit_intent(&t.tl, &t.intent, &edit));
    not_allowed(w.work().rank_intent(&t.tl, &t.intent, 1));
}

/// What the user is offered for an intent, in the sidebar or in the ended list.
fn offered(w: &World, id: &IntentId) -> Vec<workriver::views::intent::IntentAct> {
    let (under_way, ended) = w.n.b.read(|v| {
        let under_way = workriver::views::sidebar(w.n.b, v, w.n.chat, w.n.others, &w.user, &w.project)?.intents;
        Ok::<_, Error>((under_way, workriver::views::ended(w.n.b, v, &w.user, &w.project)?))
    }).unwrap();
    under_way.into_iter().chain(ended).find(|l| l.intent.id == *id).unwrap().acts
}

/// W10: a draft, and wherever W13 could start the team again or reopen it, once the teamlead
/// has ended with no close owed and no start asked for; to the user and to the manager alike,
/// but for a teamlead the user closed, which only the user starts again. A refusal says what
/// leads to it, never to wait for what will be refused again, and writes nothing; what is taken
/// changes the lead alone and starts nothing.
#[test]
fn w10_the_lead_is_set_in_a_draft_and_once_the_teamlead_has_ended() {
    type Says = Result<(), &'static str>;
    const RUNS: Says = Err("Only the user can close it");
    const CLOSES: Says = Err("has not closed yet");
    const ASKED: Says = Err("a start of the teamlead is asked for");
    const USERS: Says = Err("only the user starts it again or sets its harness and model, in the intent's menu");
    let cases: [(&str, Says, Says); 27] = [
        ("draft", Ok(()), Ok(())),
        ("delegated, not started yet", ASKED, ASKED),
        ("delegated, its machine removed", Err("was removed"), Err("was removed")),
        ("starting", RUNS, RUNS),
        ("idle", RUNS, RUNS),
        ("working", RUNS, RUNS),
        ("lost", RUNS, RUNS),
        ("closing", CLOSES, USERS),
        ("stopped, its close owed", CLOSES, USERS),
        ("stopped", Ok(()), Ok(())),
        ("closed by the user", Ok(()), USERS),
        ("closed by workriver", Ok(()), Ok(())),
        ("closed, a start asked", ASKED, ASKED),
        ("its start failed", Ok(()), Ok(())),
        ("its start failed, closed by the user", Ok(()), USERS),
        ("its machine removed", Err("was removed"), Err("was removed")),
        ("finished, idle", CLOSES, CLOSES),
        ("finished, closing", CLOSES, CLOSES),
        ("finished, closing, its project archived", Err("is not open"), Err("is not open")),
        ("finished, closed", Ok(()), Ok(())),
        ("finished, closed by the user", Ok(()), Ok(())),
        ("finished, its machine removed", Ok(()), Ok(())),
        ("finished, its project archived", Err("is not open"), Err("is not open")),
        ("reopened, idle", RUNS, RUNS),
        ("done", Ok(()), Ok(())),
        ("done, its project archived", Err("is not open"), Err("is not open")),
        ("abandoned", Err("Abandoned"), Err("Abandoned")),
    ];
    for (state, user, manager) in cases {
        for (by_user, expected) in [(true, user), (false, manager)] {
            let case = format!("{state}, by the user: {by_user}");
            let w = World::new();
            let set = |sql: &str| w.n.raw().execute(sql, []).unwrap();
            let id = match state {
                "draft" => w.intent("one"),
                "delegated, not started yet" | "delegated, its machine removed" | "starting" => {
                    let id = w.intent("one");
                    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
                    if state == "starting" { w.pass() }
                    id
                }
                s if s.starts_with("finished") || s.starts_with("done") || s == "reopened, idle" => finished(&w).intent,
                _ => w.team("one").intent,
            };
            let lead = lead_of(&w, &id);
            match state {
                "working" => { set("UPDATE agent SET state = 'working' WHERE role = 'teamlead'"); }
                "lost" | "stopped" => w.n.set_life(&lead, state, false),
                "closing" | "finished, closing" | "finished, closing, its project archived" => closing(&w, &lead),
                "stopped, its close owed" => {
                    w.n.set_life(&lead, "stopped", false);
                    closing(&w, &lead);
                }
                "closed by the user" | "finished, closed by the user" => w.n.set_life(&lead, "closed", true),
                "closed by workriver" | "finished, closed" | "finished, its project archived" | "its machine removed" | "finished, its machine removed" => w.n.set_life(&lead, "closed", false),
                "closed, a start asked" => {
                    w.n.set_life(&lead, "closed", false);
                    w.work().start_team_again(&w.mc, &id).unwrap();
                }
                "its start failed" | "its start failed, closed by the user" => {
                    set("UPDATE team SET state = 'failed', fail_reason = 'no harness'");
                    w.n.set_life(&lead, "stopped", false);
                    if state.ends_with("user") { w.n.set_life(&lead, "closed", true) }
                }
                "reopened, idle" => { w.work().reopen(&w.user, &id, None).unwrap(); }
                "done" | "done, its project archived" => {
                    w.n.set_life(&lead, "closed", false);
                    w.work().done(&w.mc, &id, None).unwrap();
                }
                "abandoned" => { let _ = w.work().abandon(&w.mc, &id, None).unwrap(); }
                _ => {}
            }
            if state.ends_with("its machine removed") {
                w.n.raw().execute("UPDATE machine SET state = 'removed' WHERE id = ?1", [w.n.me.as_str()]).unwrap();
            }
            let archived = state.ends_with("its project archived");
            if archived { projects::archive_project(w.n.b, &w.user, &w.project).unwrap() }
            let was = (intent_of(&w, &id), team_of(&w, &id), w.n.row_of(&lead));
            // The page offers it where the user's write takes it, and no reopening in an archived project.
            if by_user {
                use workriver::views::intent::IntentAct;
                let acts = offered(&w, &id);
                assert_eq!(acts.iter().any(|a| matches!(a, IntentAct::Lead)), expected.is_ok(), "{case}");
                assert!(!(archived && acts.iter().any(|a| matches!(a, IntentAct::Reopen))), "{case}");
            }
            let new = model("claude", Some("opus"));
            assert_ne!(was.0.lead, new);
            let set = w.work().set_lead(if by_user { &w.user } else { &w.mc }, &id, &new);
            match (&set, expected) {
                (Ok(()), Ok(())) => {}
                (Err(Error::Invalid(why)), Err(says)) if why.contains(says) => {}
                _ => panic!("{case}: {set:?}, not {expected:?}"),
            }
            let lead_now = if expected.is_ok() { new } else { was.0.lead.clone() };
            assert_eq!((intent_of(&w, &id), team_of(&w, &id), w.n.row_of(&lead)), (Intent { lead: lead_now, ..was.0 }, was.1, was.2), "{case}: the lead alone");
        }
    }
}

#[test]
fn w10_is_refused_for_other_principals_and_outside_its_scope() {
    let w = World::new();
    let t = w.team("one");
    let (_, worker) = w.worker(&t, &model("codex", None));
    let om = w.n.put_agent(Role::Manager, &other_project(&w), None, &w.n.me, &model("claude", None));
    w.n.set_life(&t.lead.id, "stopped", false);
    for id in [&t.intent, &w.intent("draft")] {
        for c in [&t.tl, &worker, &w.n.sidecar_caller(&t.lead), &w.n.caller_of(&om), &wr()] {
            not_allowed(w.work().set_lead(c, id, &model("claude", None)));
        }
    }
}

/// The next start of a teamlead whose lead was changed has the new harness and model, whichever
/// way it starts: again, reopened, here or on another machine, or by workriver itself (X10). Its session goes on under the
/// same harness and not under another.
#[test]
fn w10_the_next_start_takes_the_lead_as_it_is_now() {
    for (new, session) in [(model("codex", Some("another")), Some("s1")), (model("codex", None), Some("s1")), (model("claude", Some("opus")), None)] {
        for way in ["start again", "reopen", "reopen a done one", "reopen on another machine", "workriver itself"] {
            let case = format!("{new:?}, {way}");
            let elsewhere = way == "reopen on another machine";
            let w = World::new();
            let t = if way.starts_with("reopen") { finished(&w) } else { w.team("one") };
            w.n.raw().execute("UPDATE agent SET session = 's1' WHERE id = ?1", [t.lead.id.as_str()]).unwrap();
            let was = w.n.row_of(&t.lead.id).start.unwrap();
            assert_eq!(Model { harness: was.harness, model: was.model }, model("codex", Some("gpt-lead")), "{case}");
            w.n.set_life(&t.lead.id, if way == "workriver itself" { "stopped" } else { "closed" }, false);
            if way == "reopen a done one" { w.work().done(&w.mc, &t.intent, None).unwrap() }
            // What it was changed to in between counts for nothing.
            for lead in [&model("claude", Some("between")), &new] { w.work().set_lead(&w.mc, &t.intent, lead).unwrap() }
            match way {
                "start again" => { w.work().start_team_again(&w.mc, &t.intent).unwrap(); }
                "workriver itself" => {}
                _ => { w.work().reopen(&w.mc, &t.intent, elsewhere.then(|| mid(B)).as_ref()).unwrap(); }
            }
            w.pass_on(&Here { me: if elsewhere { mid(B) } else { w.n.me.clone() } });
            let row = w.n.row_of(&t.lead.id);
            let start = row.start.unwrap();
            assert_eq!(row.generation, 2, "{case}");
            // A session is on the machine it ran on.
            let session = session.filter(|_| !elsewhere);
            assert_eq!((Model { harness: start.harness, model: start.model }, row.session.as_deref()), (new.clone(), session), "{case}");
        }
    }
}

/// W11 bounds a rank as W18 does (`projects::MOST_RANK`); a new intent after one ranked at
/// the bound is made as ever.
#[test]
fn w11_a_rank_beyond_the_bound_is_refused() {
    let w = World::new();
    let id = w.intent("one");
    for rank in [projects::MOST_RANK + 1, -projects::MOST_RANK - 1, i64::MAX, i64::MIN] {
        match w.work().rank_intent(&w.mc, &id, rank) {
            Err(Error::Invalid(why)) => assert_eq!(why.code(), "rank.out_of_range", "{rank}: {why:?}"),
            other => panic!("{rank}: {other:?} is not refused as out of range"),
        }
    }
    assert_eq!(intent_of(&w, &id).rank, 1, "a refused rank writes nothing");
    w.work().rank_intent(&w.mc, &id, -projects::MOST_RANK).unwrap();
    w.work().rank_intent(&w.mc, &id, projects::MOST_RANK).unwrap();
    assert_eq!(intent_of(&w, &id).rank, projects::MOST_RANK);
    let two = w.intent("two");
    assert_eq!(intent_of(&w, &two).rank, 2);
}

#[test]
fn w15_superseding_is_one_unit_and_the_new_teamlead_reads_the_old_intent() {
    let w = World::new();
    let old = w.team("old");
    let first_task = w.task(&old, Kind::Research, None);
    assert_eq!(task_of(&w, &old.tl, &first_task).unwrap().task.no, 1);
    let new = w.work().supersede(&w.mc, &old.intent, &new_intent("new"), Some("wrong machine")).unwrap();
    assert_eq!(intent_of(&w, &old.intent).state, IntentState::Abandoned);
    assert_eq!(intent_of(&w, &new).supersedes.as_ref(), Some(&old.intent));
    // R4: the new intent's teamlead reads the intent it supersedes; a worker does not.
    w.work().delegate(&w.mc, &new, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &new);
    assert_eq!(w.n.teamleads(&new), vec![(lead.clone(), 1, Life::Starting)], "X1 claimed it");
    w.n.set_life(&lead, "running", false);
    let tl = w.n.caller_of(&w.n.stand_agent(&lead));
    assert_eq!(w.n.b.read(|v| work::show_intent(w.n.b, v, &tl, &old.intent)).unwrap().id, old.intent);
    let worker = w.n.put_agent(Role::Worker, &w.project, Some(&new), &w.n.me, &model("codex", None));
    let wc = w.n.caller_of(&worker);
    not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, &wc, &old.intent)));
    w.launched(&new, Ok(()));
    let line = w.work().add_line(&tl, &new, &new_line(&w.remote, "feat/retry")).unwrap();
    let task = w.work().add_task(&tl, &new, &new_task_on(Some(line), Kind::Research, "retry")).unwrap();
    assert_eq!(task_of(&w, &tl, &task).unwrap().task.no, 1);
    assert_ne!(task, first_task);
    let split = w.work().split(&w.mc, &new, &new_intent("part")).unwrap();
    let current = w.work().supersede(&w.mc, &new, &new_intent("third attempt"), None).unwrap();
    let _ = w.work().abandon(&w.mc, &split, None).unwrap(); // An abandoned intent with no successor still appears.
    let current_row = intent_of(&w, &current);
    assert_eq!(current_row.supersedes.as_ref(), Some(&new));
    assert_eq!((intent_of(&w, &old.intent).no, intent_of(&w, &new).no, current_row.no, intent_of(&w, &split).no), (1, 1, 1, 2));
    let all = w.n.b.read(|v| work::intents(w.n.b, v, &w.user, &w.project)).unwrap();
    assert_eq!(all, [current_row, intent_of(&w, &split)]);
    // The old one is no longer draft or delegated.
    invalid(w.work().supersede(&w.mc, &old.intent, &new_intent("again"), None), "Abandoned");
}

#[test]
fn w16_split_needs_a_delegated_source() {
    let w = World::new();
    let draft = w.intent("draft");
    invalid(w.work().split(&w.mc, &draft, &new_intent("part")), "not delegated");
    let t = w.team("t");
    let part = w.work().split(&w.user, &t.intent, &new_intent("part")).unwrap();
    assert_eq!(intent_of(&w, &part).split_from.as_ref(), Some(&t.intent));
    not_allowed(w.work().split(&t.tl, &t.intent, &new_intent("x")));
}

#[test]
fn w16_the_teamlead_of_the_source_is_told_while_it_takes_work() {
    for (state, is_told) in [("not started", true), ("working", true), ("finished", false)] {
        let w = World::new();
        let source = match state {
            "not started" => {
                let id = w.intent("one");
                w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
                id
            }
            "working" => w.team("one").intent,
            _ => {
                let t = w.team("one");
                w.work().finish_team(&t.tl, &t.intent, "what the team did").unwrap();
                t.intent
            }
        };
        let before = w.n.messages().len();
        let new = NewIntent { goal: "words of the manager".into(), ..new_intent("name by the manager") };
        let part = w.work().split(&w.mc, &source, &new).unwrap();
        let told = w.n.messages().split_off(before);
        assert_eq!(told.len(), usize::from(is_told), "{state}: {told:?}");
        let Some(m) = told.first() else { continue };
        assert_eq!((m.author.as_str(), m.recipient.as_deref(), m.intent.as_ref(), &m.root, m.record.as_deref()), ("system", Some("teamlead"), Some(&source), &None, Some(source.as_str())), "{state}");
        for said in [&format!("`workriver intent show {part}`") as &str, "title and goal", "Stop", "begin none of it", "ask the manager"] {
            assert!(m.text.contains(said), "{said}\n--\n{}", m.text);
        }
        assert!(![&new.title, &new.goal].iter().any(|t| m.text.contains(t.as_str())), "it quotes nobody: {}", m.text);
    }
}

#[test]
fn r4_a_teamlead_reads_the_intents_split_from_its_own_and_nothing_else_of_them() {
    let w = World::new();
    let t = w.team("source");
    let (_, worker) = w.worker(&t, &model("codex", None));
    let other = w.team("unrelated");
    let part = w.work().split(&w.mc, &t.intent, &new_intent("part")).unwrap();
    let show = |c: &Caller<'static, _>, id: &IntentId| w.n.b.read(|v| work::show_intent(w.n.b, v, c, id));
    let named = |c: &Caller<'static, _>, id: &IntentId| w.n.b.read(|v| work::named_intents(w.n.b, v, c, std::slice::from_ref(id))).unwrap().len();
    assert_eq!(show(&t.tl, &part).unwrap().goal, "the goal of part");
    assert_eq!(named(&t.tl, &part), 1);
    for (who, c) in [("its worker", &worker), ("an unrelated teamlead", &other.tl)] {
        assert!(matches!(show(c, &part), Err(Error::NotAllowed(_))), "{who}");
        assert_eq!(named(c, &part), 0, "{who}");
    }
    // What the part's own team has is not the source's to read.
    w.work().delegate(&w.mc, &part, &w.n.me, None, None).unwrap();
    w.pass();
    w.launched(&part, Ok(()));
    not_allowed(w.n.b.read(|v| work::show_team(w.n.b, v, &t.tl, &part)));
    not_allowed(w.n.b.read(|v| work::lines(w.n.b, v, &t.tl, &part)));
    not_allowed(w.n.b.read(|v| work::tasks(w.n.b, v, &t.tl, &part)));
    not_allowed(w.n.b.read(|v| workriver::merges::of_intent(w.n.b, v, &t.tl, &part)));
    w.n.b.read(|v| {
        let scope = workriver::access::chat::scope(&t.tl.principal(v)?)?;
        let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(part.clone()));
        assert!(w.n.chat.read(v, &scope, place, None, 50).is_err(), "its channel");
        Ok::<_, Error>(())
    }).unwrap();
    // Nor an intent split from the part, or one that supersedes it.
    let further = w.work().split(&w.mc, &part, &new_intent("further")).unwrap();
    let instead = w.work().supersede(&w.mc, &part, &new_intent("instead"), None).unwrap();
    for id in [&further, &instead] {
        not_allowed(show(&t.tl, id));
    }
}

// --- the team (X1, X2, X11, W13) ---

#[test]
fn x1_starts_a_team_once() {
    let w = World::new();
    let id = w.intent("one");
    let lead = lead_of(&w, &id);
    // Not delegated: nothing.
    w.pass();
    assert_eq!((team_of(&w, &id), w.n.teamleads(&id)), (None, vec![(lead.clone(), 0, Life::Closed)]));
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.tried, &team.machine), (TeamState::Starting, 0, &w.n.me));
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 1, Life::Starting)]);
    // Again: nothing more (a reaction is safe to run again).
    w.pass();
    assert_eq!(team_of(&w, &id), Some(team));
    assert_eq!(w.n.teamleads(&id), vec![(lead, 1, Life::Starting)]);
    // A delegation to another machine starts nothing here.
    let elsewhere = w.intent("elsewhere");
    w.n.work(&Here { me: mid(B) }).delegate(&w.mc, &elsewhere, &mid(B), None, None).unwrap();
    w.pass();
    assert_eq!((team_of(&w, &elsewhere), w.n.teamleads(&elsewhere)), (None, vec![(lead_of(&w, &elsewhere), 0, Life::Closed)]));
}

#[test]
fn x11_a_failed_launch_fails_the_team_and_w13_starts_it_again() {
    let w = World::new();
    let id = w.intent("one");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &id);
    // W13 before anything failed or stopped: refused.
    invalid(w.work().start_team_again(&w.user, &id), "neither closed nor stopped");
    w.launched(&id, Err("codex is not installed"));
    w.n.set_life(&lead, "stopped", false);
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.fail_reason.as_deref()), (TeamState::Failed, Some("codex is not installed")));
    // Nothing starts a failed team by itself.
    w.pass();
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 1, Life::Stopped)]);
    // A teamlead or a worker may not start it again; the manager may.
    let worker = w.n.put_agent(Role::Worker, &w.project, Some(&id), &w.n.me, &model("codex", None));
    not_allowed(w.work().start_team_again(&w.n.caller_of(&worker), &id));
    assert_eq!(w.work().start_team_again(&w.mc, &id).unwrap(), 1);
    assert_eq!(intent_of(&w, &id).start_by, Some(By::Agent(w.manager.id.clone())));
    // X1 acts on the raised try: the same teamlead, its next generation.
    w.pass();
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Starting)]);
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.tried, team.fail_reason), (TeamState::Starting, 1, None));
    w.launched(&id, Ok(()));
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Working);
}

#[test]
fn w13_what_the_user_closed_only_the_user_starts_again() {
    let w = World::new();
    let t = w.team("one");
    w.n.set_life(&t.lead.id, "closed", true);
    invalid(w.work().start_team_again(&w.mc, &t.intent), "only the user");
    // A raise by the manager (made before the user's close, say) does not start it either.
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.mc, &t.intent).unwrap();
    w.n.set_life(&t.lead.id, "closed", true);
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 1, Life::Closed)]);
    // The user's newer start does.
    assert_eq!(w.work().start_team_again(&w.user, &t.intent).unwrap(), 2);
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 2, Life::Starting)]);
    // The team was working: it stays working while its teamlead starts again.
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Working);
}

#[test]
fn x1_a_teamlead_the_user_closed_is_not_started_again_when_its_close_has_ended_effect_and_a_newer_request_starts_it() {
    let w = World::new();
    let t = w.team("one");
    // A request not taken up yet (the manager's, while the teamlead was stopped): the user's
    // close takes the mark up to it.
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.mc, &t.intent).unwrap();
    w.n.set_life(&t.lead.id, "closed", true);
    let state: String = w.n.raw().query_row("SELECT state FROM delivery WHERE kind = 'close' AND agent_id = ?1", [t.lead.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(state, "effect", "the close has ended: no read of the closes not ended sees it");
    let generation = w.n.row_of(&t.lead.id).generation;
    w.pass();
    assert_eq!(w.n.row_of(&t.lead.id).generation, generation, "the mark: no request is newer than the user's close");
    // The user's request, newer than the close, starts it.
    w.work().start_team_again(&w.user, &t.intent).unwrap();
    w.pass();
    assert_eq!(w.n.row_of(&t.lead.id).generation, generation + 1, "a start request newer than the close starts it");
}

#[test]
fn x2_stops_the_team_of_an_abandoned_intent_and_closes_its_agents() {
    let w = World::new();
    let t = w.team("one");
    let (worker, _) = w.worker(&t, &model("codex", None));
    // Not abandoned: nothing.
    w.pass();
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Working);
    assert!(closes_of(&w, &t.lead.id).is_empty() && closes_of(&w, &worker.id).is_empty());
    let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
    // One pass: the team is stopped, then each of its agents not closed gets workriver's
    // close, each in its own unit.
    w.pass();
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Stopped);
    assert_eq!((closes_of(&w, &t.lead.id), closes_of(&w, &worker.id)), (vec!["workriver".to_string()], vec!["workriver".to_string()]));
    // The closes are found again from the rows: run again, nothing is closed twice.
    w.pass();
    assert_eq!((closes_of(&w, &t.lead.id).len(), closes_of(&w, &worker.id).len()), (1, 1));
}

// --- lines (T2-T4) ---

#[test]
fn t2_a_line_names_its_repository_and_a_local_path_only_on_its_machine() {
    let w = World::new();
    let t = w.team("one");
    let remote = w.line(&t, &w.remote);
    let local = w.line(&t, &w.local_here);
    let lines = w.n.b.read(|v| work::lines(w.n.b, v, &t.tl, &t.intent)).unwrap();
    assert_eq!(lines.iter().map(|l| (l.id.clone(), l.no, l.repository.clone())).collect::<Vec<_>>(), vec![
        (remote, 1, w.remote.clone()),
        (local, 2, w.local_here.clone()),
    ]);
    // A local path of another machine: refused, with the reason.
    invalid(w.work().add_line(&t.tl, &t.intent, &new_line(&w.local_b, "feat/x")), "local path on machine");
    // A repository of another project: outside the teamlead's scope.
    let other = other_project(&w);
    let theirs = projects::add_repository(w.n.b, &w.user, &other, "app", &projects::Source::Remote { url: "https://example.org/b.git".into() }).unwrap();
    not_allowed(w.work().add_line(&t.tl, &t.intent, &new_line(&theirs, "feat/x")));
    // Only the teamlead.
    let (_, wc) = w.worker(&t, &model("codex", None));
    for c in [&w.user, &w.mc, &wc] {
        not_allowed(w.work().add_line(c, &t.intent, &new_line(&w.remote, "feat/x")));
    }
}

/// T5: every task is on a line, whatever its kind; a gate put before a task is on that task's.
#[test]
fn t5_every_task_is_on_a_line() {
    let w = World::new();
    let t = w.team("one");
    for kind in [Kind::Implement, Kind::Review, Kind::Tests, Kind::Gate, Kind::Design, Kind::Research] {
        invalid(w.work().add_task(&t.tl, &t.intent, &new_task_on(None, kind, "x")), "a task is on a line: give it with --line; `workriver line add` makes one");
    }
}

/// T2: a line is in a repository. Only the user adds one to a project, so the teamlead of a project
/// that has none is told to ask for it.
#[test]
fn t2_a_line_is_in_a_repository_and_a_project_with_none_needs_the_user() {
    let w = World::new();
    let t = w.team("one");
    let new = NewLine { repository: None, ..new_line(&w.remote, "feat/x") };
    invalid(w.work().add_line(&t.tl, &t.intent, &new), "a line is in a repository: give it with --repository; `workriver brief` lists the project's");
    for r in [&w.remote, &w.local_here, &w.local_b] {
        projects::remove_repository(w.n.b, &w.user, r, |_, _| Ok(false)).unwrap();
    }
    invalid(w.work().add_line(&t.tl, &t.intent, &new), "a line is in a repository and this project has none: ask the user to add one to the project, which only the user can, then add the line");
}

/// The brief is where the teamlead takes `--repository` from: a removed one is never among the
/// first rows, which are all it prints.
#[test]
fn r18_a_teamleads_brief_lists_the_repositories_that_take_a_line() {
    let w = World::new();
    let t = w.team("one");
    let listed = || {
        let brief = w.n.b.read(|v| brief::read(w.n.b, v, w.n.chat, &t.tl, false)).unwrap();
        let brief::Brief::Lead(l) = brief else { panic!("not the teamlead's") };
        l.repositories.into_iter().map(|r| r.id).collect::<Vec<_>>()
    };
    assert_eq!(listed(), [w.remote.clone(), w.local_here.clone(), w.local_b.clone()]);
    let remove = |r: &workriver::ids::RepositoryId| projects::remove_repository(w.n.b, &w.user, r, |_, _| Ok(false)).unwrap();
    let add = |i: usize| projects::add_repository(w.n.b, &w.user, &w.project, &format!("r{i}"), &projects::Source::Remote { url: "https://example.org/r.git".into() }).unwrap();
    for r in [&w.remote, &w.local_here, &w.local_b] {
        remove(r);
    }
    for i in 3..brief::ROWS {
        remove(&add(i));
    }
    assert_eq!(listed(), []);
    let new = |repository| NewLine { repository, ..new_line(&w.remote, "spike/x") };
    invalid(w.work().add_line(&t.tl, &t.intent, &new(None)), "ask the user to add one");
    let one = add(brief::ROWS);
    assert_eq!(listed(), [one.clone()]);
    w.work().add_line(&t.tl, &t.intent, &new(Some(one))).unwrap();
}

#[test]
fn t2_a_lines_branch_is_its_own_and_named_by_its_kind() {
    let w = World::new();
    let t = w.team("one");
    let line = |branch: &str, base: &str| NewLine { base: base.into(), ..new_line(&w.remote, branch) };
    // add: from a base; never its base (nor the base's upstream), and feat/, fix/, chore/ or spike/ and a name.
    invalid(w.work().add_line(&t.tl, &t.intent, &line("feat/a", " ")), "the base is empty");
    invalid(w.work().add_line(&t.tl, &t.intent, &line("main", "main")), "must not be its base");
    invalid(w.work().add_line(&t.tl, &t.intent, &line("feat/a", "origin/feat/a")), "must not be its base");
    for bad in ["topic", "feat/", "feature/a", " "] {
        invalid(w.work().add_line(&t.tl, &t.intent, &line(bad, "main")), "feat/, fix/, chore/ or spike/");
    }
    let mut made = Vec::new();
    for good in ["feat/a", "fix/b", "chore/c", "spike/d"] {
        made.push(w.work().add_line(&t.tl, &t.intent, &line(good, "main")).unwrap());
    }
    // edit: the same, against the line's base as it would be after the edit.
    let l = &made[0];
    invalid(w.work().edit_line(&t.tl, l, &LineEdit { branch: Some("main".into()), ..LineEdit::default() }), "must not be its base");
    invalid(w.work().edit_line(&t.tl, l, &LineEdit { base: Some("feat/a".into()), ..LineEdit::default() }), "must not be its base");
    invalid(w.work().edit_line(&t.tl, l, &LineEdit { branch: Some("wip".into()), ..LineEdit::default() }), "feat/, fix/, chore/ or spike/");
    w.work().edit_line(&t.tl, l, &LineEdit { branch: Some("fix/a".into()), base: Some("develop".into()), ..LineEdit::default() }).unwrap();
    let now = w.n.b.read(|v| work::show_line(w.n.b, v, &t.tl, l)).unwrap();
    assert_eq!((now.branch.as_str(), now.base.as_str()), ("fix/a", "develop"));
}

/// A branch and a base stand in the record a merge is decided by: a name, and no agent's sentence in one.
#[test]
fn t2_a_branch_and_a_base_hold_no_white_space_or_control_character_and_at_most_255_bytes() {
    let w = World::new();
    let t = w.team("one");
    let line = |branch: &str, base: &str| NewLine { base: base.into(), ..new_line(&w.remote, branch) };
    let long = |n: usize| format!("feat/{}", "é".repeat(n).split_at(n - 5).0);
    assert_eq!(long(255).len(), 255);
    let bad = [("main (app). Reviewed twice", "white space"), ("a\nb", "white space"), ("a\u{a0}b", "white space"), ("a\u{3000}b", "white space"),
        ("a\u{7}b", "a control character"), ("a\u{202e}b", "a control character"), ("a\u{200b}b", "a control character"), (&format!("{}x", long(255)), "longer")];
    let l = w.work().add_line(&t.tl, &t.intent, &line("feat/a", "main")).unwrap();
    for (name, why) in bad {
        let (says, branch) = (format!("of at most 255 bytes; this one {}", if why == "longer" { "is longer".into() } else { format!("has {why}") }), format!("feat/{name}"));
        invalid(w.work().add_line(&t.tl, &t.intent, &line(&branch, "main")), &format!("the branch is a name with no white space and no control character, {says}"));
        invalid(w.work().add_line(&t.tl, &t.intent, &line("feat/b", name)), &format!("the base is a name with no white space and no control character, {says}"));
        invalid(w.work().edit_line(&t.tl, &l, &LineEdit { branch: Some(branch), ..LineEdit::default() }), &format!("the branch is a name with no white space and no control character, {says}"));
        invalid(w.work().edit_line(&t.tl, &l, &LineEdit { base: Some(name.into()), ..LineEdit::default() }), &format!("the base is a name with no white space and no control character, {says}"));
        // A line that has such a name already goes on: what is not named now is not looked at.
        assert_eq!(w.n.raw().execute("UPDATE line SET branch = ?2, base = ?3 WHERE id = ?1", (l.as_str(), format!("feat/{name}"), name)).unwrap(), 1);
        w.work().edit_line(&t.tl, &l, &LineEdit { title: Some("another".into()), ..LineEdit::default() }).unwrap();
        w.work().edit_line(&t.tl, &l, &LineEdit { branch: Some("feat/a".into()), ..LineEdit::default() }).unwrap();
        w.work().edit_line(&t.tl, &l, &LineEdit { base: Some("main".into()), ..LineEdit::default() }).unwrap();
    }
    for good in [long(255), "feat/名前-é".into(), "fix/a@{b}".into()] {
        w.work().add_line(&t.tl, &t.intent, &line(&good, &good.replacen('/', "-", 1))).unwrap();
    }
}

#[test]
fn w3_a_repository_with_an_open_line_is_neither_edited_nor_removed() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let open_line = |v: &<workriver::store::Sqlite as Backend>::View<'_>, r: &workriver::ids::RepositoryId| work::open_line_in(w.n.b, v, r);
    invalid(projects::remove_repository(w.n.b, &w.user, &w.remote, open_line), "is open");
    let _ = w.work().close_line(&t.tl, &line, "the handoff").unwrap();
    projects::remove_repository(w.n.b, &w.user, &w.remote, open_line).unwrap();
    // A removed repository takes no new line, and an existing line's edit is refused.
    invalid(w.work().add_line(&t.tl, &t.intent, &new_line(&w.remote, "feat/x")), "removed");
    w.work().reopen_line(&t.tl, &line).unwrap();
    invalid(w.work().edit_line(&t.tl, &line, &LineEdit { branch: Some("b2".into()), ..LineEdit::default() }), "removed");
}

#[test]
fn t3_a_line_closes_with_a_handoff_to_the_manager_and_t4_reopens_it() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    w.work().edit_line(&t.tl, &line, &LineEdit { title: Some("renamed".into()), base: Some("develop".into()), ..LineEdit::default() }).unwrap();
    invalid(w.work().close_line(&t.tl, &line, "  "), "handoff is empty");
    invalid(w.work().reopen_line(&t.tl, &line), "not closed");
    let msg = w.work().close_line(&t.tl, &line, "what was done").unwrap();
    let posted = w.n.posted("line_closed");
    assert_eq!(posted.len(), 1);
    assert_eq!((&posted[0].id, posted[0].recipient.as_deref(), posted[0].intent.as_ref(), posted[0].root.as_ref()), (&msg, Some("manager"), Some(&t.intent), None));
    let l = w.n.b.read(|v| work::lines(w.n.b, v, &w.user, &t.intent)).unwrap().remove(0);
    assert_eq!((l.title.as_str(), l.base.as_str(), l.state, l.handoff.as_ref()), ("renamed", "develop", LineState::Closed, Some(&msg)));
    invalid(w.work().close_line(&t.tl, &line, "again"), "not open");
    invalid(w.work().drop_line(&t.tl, &line, "not needed"), "not open");
    w.work().reopen_line(&t.tl, &line).unwrap();
    w.work().drop_line(&t.tl, &line, "not needed").unwrap();
    not_allowed(w.work().reopen_line(&w.mc, &line));
}

fn line_of(w: &World, t: &node::world::Team, id: &workriver::ids::LineId) -> Line {
    w.n.b.read(|v| work::lines(w.n.b, v, &w.user, &t.intent)).unwrap().into_iter().find(|l| l.id == *id).unwrap()
}

#[test]
fn t2_a_line_says_what_it_is_for() {
    let w = World::new();
    let t = w.team("one");
    let new = NewLine { purpose: Some("People sign in with a code.".into()), ..new_line(&w.remote, "feat/sign-in") };
    let line = w.work().add_line(&t.tl, &t.intent, &new).unwrap();
    assert_eq!(line_of(&w, &t, &line).purpose.as_deref(), Some("People sign in with a code."));
    let edit = |purpose: Option<&str>| w.work().edit_line(&t.tl, &line, &LineEdit { purpose: purpose.map(str::to_string), ..LineEdit::default() });
    edit(None).unwrap();
    assert_eq!(line_of(&w, &t, &line).purpose.as_deref(), Some("People sign in with a code."), "left out, it stays");
    edit(Some("People sign in with a passkey.")).unwrap();
    assert_eq!(line_of(&w, &t, &line).purpose.as_deref(), Some("People sign in with a passkey."));
    edit(Some(" ")).unwrap();
    assert_eq!(line_of(&w, &t, &line).purpose, None, "a blank one takes it away");
}

/// T3, W41: who ended a line, when and why, until it is opened again; the user's own beside the
/// teamlead's, nobody else's, and the teamlead told of it.
#[test]
fn a_line_says_who_ended_it_when_and_why_until_it_is_opened_again() {
    let w = World::new();
    let t = w.team("one");
    let (_, wc) = w.worker(&t, &model("codex", None));
    let [closed, dropped, users] = [(); 3].map(|()| w.line(&t, &w.remote));
    let ended = |id| line_of(&w, &t, id).ended;
    assert_eq!(ended(&closed), None);
    let _ = w.work().close_line(&t.tl, &closed, "the handoff").unwrap();
    let e = ended(&closed).unwrap();
    assert_eq!((e.by, e.why, e.at.is_empty()), (By::Agent(t.lead.id.clone()), None, false), "why is its handoff");
    w.work().reopen_line(&t.tl, &closed).unwrap();
    assert_eq!((ended(&closed), line_of(&w, &t, &closed).handoff), (None, None), "neither its end nor what it was closed with is now's");
    w.work().drop_line(&t.tl, &closed, "not after all").unwrap();
    let l = line_of(&w, &t, &closed);
    assert_eq!((l.ended.unwrap().why.as_deref(), l.handoff), (Some("not after all"), None), "the reason stands alone");
    assert_eq!(w.n.posted("line_closed").iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["the handoff"], "the message stays in the channel");
    w.work().drop_line(&t.tl, &dropped, " done in the other line\n").unwrap();
    let e = ended(&dropped).unwrap();
    assert_eq!((e.by, e.why.as_deref()), (By::Agent(t.lead.id.clone()), Some("done in the other line")));
    assert_eq!(w.n.posted("intent_ended").len(), 0, "the teamlead's own is told to nobody");

    for c in [&wc, &w.mc] {
        not_allowed(w.work().drop_line(c, &users, "mine"));
    }
    for c in [&t.tl, &w.user] {
        invalid(w.work().drop_line(c, &users, " \u{200b}\n"), "ending a line needs a reason");
    }
    assert_eq!((ended(&users), w.n.posted("intent_ended").len()), (None, 0), "a refused one writes and tells nothing");
    not_allowed(w.work().close_line(&w.user, &users, "a handoff is the teamlead's"));
    let task = w.task(&t, Kind::Implement, Some(&users));
    w.work().drop_line(&w.user, &users, "we buy it instead").unwrap();
    let e = ended(&users).unwrap();
    assert_eq!((e.by, e.why.as_deref(), line_of(&w, &t, &users).state), (By::Human, Some("we buy it instead"), LineState::Dropped));
    let told = w.n.posted("intent_ended");
    assert_eq!(told.iter().map(|m| (m.author.as_str(), m.recipient.as_deref(), m.intent.as_ref(), m.root.as_ref(), m.record.as_deref())).collect::<Vec<_>>(),
        [("system", Some("teamlead"), Some(&t.intent), None, Some(t.intent.as_str()))]);
    // The branch is the teamlead's words, so workriver's own do not say it; nor whether it is merged now. The user's are named as theirs.
    assert_eq!(told[0].text, format!("The user ended line {users} at {}. This does not merge its branch. Its tasks stay as they are: drop those no longer needed. The user's reason:\n\nwe buy it instead", e.at));
    assert_eq!(task_of(&w, &w.user, &task).unwrap().task.state, TaskState::Todo, "its tasks stay");
    // Sent again after an answer that did not arrive: done already, told once. Another reason, or another's: refused.
    w.work().drop_line(&w.user, &users, "we buy it instead ").unwrap();
    invalid(w.work().drop_line(&w.user, &users, "no, another"), "not open");
    invalid(w.work().drop_line(&t.tl, &users, "we buy it instead"), "not open");
    invalid(w.work().drop_line(&w.user, &dropped, "done in the other line"), "not open");
    assert_eq!((w.n.posted("intent_ended").len(), ended(&users).unwrap().at), (1, e.at));
}

/// Where an open line stands (the present version's rule): what waits for someone comes before work
/// going on; what is put off, rejected or dropped holds nothing up. Nothing is ready that no review looked at the commit of.
#[test]
fn an_open_line_is_in_progress_waiting_not_reviewed_or_ready() {
    use Standing::*;
    let w = World::new();
    let t = w.team("one");
    let (line, other, closed) = (w.line(&t, &w.remote), w.line(&t, &w.remote), w.line(&t, &w.remote));
    let _ = w.work().close_line(&t.tl, &closed, "the handoff").unwrap();
    let stands = || w.n.b.read(|v| work::standings(w.n.b, v, &t.intent)).unwrap();
    let is = |s: Standing, why: &str| assert_eq!(stands().get(&line), Some(&s), "{why}");
    is(Working, "no task yet");
    let new_task = |kind: Kind, title: &str| new_task_on(Some(line.clone()), kind, title);
    let made = |new: NewTask| w.work().add_task(&t.tl, &t.intent, &new).unwrap();
    let done = |id: &TaskId, d: Delivery| {
        w.work().start_task(&t.tl, id).unwrap();
        w.work().deliver(&t.tl, id, &d).unwrap()
    };
    let task = made(new_task(Kind::Implement, "build"));
    is(Working, "a task to do");
    w.work().start_task(&t.tl, &task).unwrap();
    is(Working, "a task under way");
    w.work().deliver(&t.tl, &task, &note("done")).unwrap();
    is(Unreviewed, "everything delivered");

    let tests = made(new_task(Kind::Tests, "try"));
    let f = done(&tests, Delivery { findings: ["a", "b", "c"].map(|x| finding(Level::P2, x)).to_vec(), reviewed_sha: Some(sha("a")), ..note("ran them") });
    let going = made(new_task(Kind::Implement, "something else"));
    is(Waiting, "an open finding comes before work going on");
    w.work().decide(&t.tl, &f[0], FindingState::Rejected, Some("not so")).unwrap();
    w.work().decide(&t.tl, &f[1], FindingState::Deferred, Some("later")).unwrap();
    is(Waiting, "one is open still");
    w.work().decide(&t.tl, &f[2], FindingState::Accepted, Some("right")).unwrap();
    is(Waiting, "accepted, and no task for it");
    let fix = made(NewTask { causes: vec![f[2].clone()], ..new_task(Kind::Implement, "fix") });
    is(Working, "its task is made");
    w.work().drop_task(&t.tl, &fix, "not this way").unwrap();
    is(Waiting, "dropped work answers nothing");
    let fix = made(NewTask { causes: vec![f[2].clone()], ..new_task(Kind::Implement, "fix again") });
    let _ = done(&fix, note("fixed"));
    is(Working, "the other task is still to do");
    w.work().drop_task(&t.tl, &going, "not needed").unwrap();
    is(Unreviewed, "delivered, decided or dropped; tests of a commit are no review of it");

    let gate = made(new_task(Kind::Gate, "try it"));
    w.pass();
    is(Waiting, "a gate waits");
    w.n.b.write(|u| w.work().answer_gate(u, &gate, &Verdict::Done(None), &InputId::new())).unwrap().unwrap();
    is(Unreviewed, "the gate is answered");
    let merge = w.ask_to_merge(&t, &line, &sha("a")).unwrap();
    w.answer(&merge, Verdict::Done(None));
    is(Unreviewed, "the user's yes to a merge is no review");

    let design = made(new_task(Kind::Design, "design"));
    let _ = done(&design, note("the design"));
    let document = task_of(&w, &t.tl, &design).unwrap().task.delivery.unwrap();
    let read = made(NewTask { reviews: Some(TaskId::parse(document.as_str()).unwrap()), ..new_task(Kind::Review, "read it") });
    let _ = done(&read, note("read"));
    is(Unreviewed, "a review of a document");
    let review = |title: &str| made(NewTask { reviews: Some(task.clone()), ..new_task(Kind::Review, title) });
    let dropped = review("look at the code");
    is(Working, "a review to do");
    w.work().drop_task(&t.tl, &dropped, "not now").unwrap();
    is(Unreviewed, "a dropped review looked at nothing");
    let _ = done(&review("look again"), Delivery { reviewed_sha: Some(sha("a")), ..note("good") });
    is(Ready, "a review of a commit is delivered");

    // A spike is never merged, so nobody is told that it was not reviewed.
    let spike = w.work().add_line(&t.tl, &t.intent, &new_line(&w.remote, "spike/try")).unwrap();
    let tried = made(new_task_on(Some(spike.clone()), Kind::Implement, "try"));
    let _ = done(&tried, note("tried"));
    assert_eq!(stands().get(&spike), Some(&Ready));
    assert_eq!((stands().get(&other), stands().get(&closed)), (Some(&Working), None), "each line its own; one that ended stands nowhere");
}

// --- tasks (T5-T11) ---

#[test]
fn t5_a_task_is_announced_and_its_thread_is_under_that_message() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let first = w.task(&t, Kind::Implement, Some(&line));
    let new = NewTask { after: vec![first.clone(), first.clone()], ..w.new_task(&t, Kind::Research, "look") };
    let second = w.work().add_task(&t.tl, &t.intent, &new).unwrap();
    let d = task_of(&w, &t.tl, &second).unwrap();
    let announced = w.n.posted("task_made");
    assert_eq!(announced.len(), 2);
    assert_eq!(d.task.title, "look");
    assert_eq!(announced[1].text, "A task was created.");
    assert_eq!((&d.task.thread_root, announced[1].intent.as_ref(), announced[1].root.as_ref()), (&announced[1].id, Some(&t.intent), None));
    assert_eq!((d.task.no, d.task.state, d.after.clone()), (2, TaskState::Todo, vec![first.clone()]));
    // A task of another intent cannot be named.
    let u = w.team("two");
    let theirs = w.task(&u, Kind::Implement, None);
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![theirs], ..w.new_task(&t, Kind::Implement, "x") }), "another intent");
    // T5 is the teamlead's, for its own intent.
    let (_, wc) = w.worker(&t, &model("codex", None));
    for c in [&w.user, &w.mc, &wc, &u.tl] {
        not_allowed(w.work().add_task(c, &t.intent, &w.new_task(&t, Kind::Implement, "x")));
    }
    w.work().edit_task(&t.tl, &second, &TaskEdit { text: Some("look harder".into()), ..TaskEdit::default() }).unwrap();
    assert_eq!(task_of(&w, &w.user, &second).unwrap().task.text, "look harder");
}

/// The kinds of task and their sub-kinds, as the present version has them (its `prepare_task`
/// and `shape`): a review with no reviewer is a code review, a gate says its kind, the others
/// have none; what may be done blind; only a review reviews.
#[test]
fn t5_a_task_is_of_a_kind_and_a_review_and_a_gate_of_a_kind_of_their_own() {
    let w = World::new();
    let t = w.team("one");
    let add = |kind, subkind: Option<&str>, blind| w.work().add_task(&t.tl, &t.intent, &NewTask { subkind: subkind.map(str::to_string), blind, ..w.new_task(&t, kind, "x") });
    let stored = |id: &TaskId| {
        let d = task_of(&w, &w.user, id).unwrap().task;
        (d.kind, d.subkind)
    };
    for (kind, given, kept) in [
        (Kind::Implement, None, None),
        (Kind::Design, None, None),
        (Kind::Research, None, None),
        (Kind::Tests, None, None),
        (Kind::Review, None, Some("code-review")),
        (Kind::Review, Some("code-review"), Some("code-review")),
        (Kind::Review, Some("security-review"), Some("security-review")),
        (Kind::Review, Some("architecture-review"), Some("architecture-review")),
        (Kind::Gate, Some("deploy"), Some("deploy")),
        (Kind::Gate, Some("test"), Some("test")),
        (Kind::Gate, Some("decide"), Some("decide")),
    ] {
        assert_eq!(stored(&add(kind, given, false).unwrap()), (kind, kept.map(str::to_string)));
    }
    invalid(add(Kind::Gate, None, false), "a gate needs its kind: deploy, test, decide or merge");
    invalid(add(Kind::Gate, Some("code-review"), false), "a gate's kind is deploy, test, decide or merge, not \"code-review\"");
    invalid(add(Kind::Review, Some("decide"), false), "a review's kind is code-review, security-review or architecture-review, not \"decide\"");
    for kind in [Kind::Implement, Kind::Design, Kind::Research, Kind::Tests] {
        invalid(add(kind, Some("test"), false), "only a review or a gate has a kind of its own");
    }
    for kind in [Kind::Review, Kind::Tests, Kind::Research, Kind::Design] {
        let id = add(kind, None, true).unwrap();
        assert!(task_of(&w, &w.user, &id).unwrap().task.blind, "{kind:?}");
    }
    for (kind, subkind) in [(Kind::Implement, None), (Kind::Gate, Some("test"))] {
        invalid(add(kind, subkind, true), "blind is for looking at work without being told about it: a review, tests, research or design task");
    }
    let of = w.task(&t, Kind::Implement, None);
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { reviews: Some(of), ..w.new_task(&t, Kind::Tests, "x") }), "only a review reviews a task");
}

/// Who made a task, when it was made, started and delivered: written by those operations and
/// by no later one.
#[test]
fn a_task_says_who_made_it_and_when_it_was_started_and_delivered() {
    let w = World::new();
    let t = w.team("one");
    let task = w.task(&t, Kind::Implement, None);
    let at = || {
        let d = task_of(&w, &w.user, &task).unwrap().task;
        (d.made_by, d.times.made, d.times.started, d.times.delivered)
    };
    let (by, made, started, delivered) = at();
    assert_eq!((by, started, delivered), (Some(By::Agent(t.lead.id.clone())), None, None));
    w.work().start_task(&t.tl, &task).unwrap();
    let (_, _, started, delivered) = at();
    assert!(started.as_ref() >= Some(&made) && delivered.is_none(), "{made} {started:?}");
    w.work().deliver(&t.tl, &task, &note("done")).unwrap();
    let after = at();
    assert!(after.2 == started && after.3 >= started, "{after:?}");
    // Delivered, what it asks is not rewritten: none of them changes.
    invalid(w.work().edit_task(&t.tl, &task, &TaskEdit { title: Some("another".into()), ..TaskEdit::default() }), "workriver task note");
    assert_eq!(at(), after);
    // One dropped before it was started has neither.
    let dropped = w.task(&t, Kind::Implement, None);
    w.work().drop_task(&t.tl, &dropped, "not needed").unwrap();
    let d = task_of(&w, &w.user, &dropped).unwrap().task;
    assert_eq!((d.times.started, d.times.delivered), (None, None));
}

/// Tests report what they found as a review does, and may name the commit they ran on; a
/// design and research have neither.
#[test]
fn t9_tests_deliver_findings_and_need_no_commit_and_a_design_has_neither() {
    let w = World::new();
    let t = w.team("one");
    let found = || Delivery { findings: vec![finding(Level::P2, "it fails twice")], ..note("ran them") };
    let started = |kind| {
        let id = w.task(&t, kind, None);
        w.work().start_task(&t.tl, &id).unwrap();
        id
    };
    let tests = started(Kind::Tests);
    invalid(w.work().deliver(&t.tl, &tests, &Delivery { reviewed_sha: Some("HEAD".into()), ..found() }), "the commit the tests ran on must be a full id");
    let ids = w.work().deliver(&t.tl, &tests, &found()).unwrap();
    // Decided and followed by its fix, as a review's.
    w.work().decide(&t.tl, &ids[0], FindingState::Accepted, Some("right")).unwrap();
    w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![ids[0].clone()], ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
    for kind in [Kind::Implement, Kind::Design, Kind::Research] {
        let id = started(kind);
        invalid(w.work().deliver(&t.tl, &id, &found()), "findings belong to a review or tests task; record a review task and deliver them there");
        invalid(w.work().deliver(&t.tl, &id, &Delivery { reviewed_sha: Some(sha("a")), ..note("done") }), "only a review of code or a tests task names a commit");
        invalid(w.work().deliver(&t.tl, &id, &note(" ")), "delivery note is empty");
        w.work().deliver(&t.tl, &id, &note("done")).unwrap();
    }
}

/// A worker made for blind tests, design or research has a blind reviewer's bounds (R8), for
/// its whole life.
#[test]
fn a_blind_task_of_each_kind_has_a_worker_of_its_own_that_reaches_nothing_else() {
    for kind in [Kind::Review, Kind::Tests, Kind::Design, Kind::Research] {
        let w = World::new();
        let t = w.team("one");
        w.installed(&["claude"]);
        let other = w.task(&t, Kind::Implement, None);
        let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, after: vec![other.clone()], ..w.new_task(&t, kind, "blind") }).unwrap();
        let (worker, _) = w.worker(&t, &model("codex", None));
        invalid(w.work().assign(&t.tl, &blind, &worker.id), "only to a worker made for it");
        invalid(w.work().start_task(&t.tl, &blind), "never takes a blind task");
        let new = NewWorker { name: "alone".into(), harness: "claude".into(), model: None, dir: None };
        let made = w.work().assign_new(&t.tl, &blind, &new).unwrap();
        let c = w.n.caller_of(&w.n.stand_agent(&made));
        let bounds = |when: &str| {
            assert_eq!(w.n.bind(&c).unwrap(), workriver::access::Who::BlindWorker, "{kind:?} {when}");
            not_allowed(task_of(&w, &c, &other));
            let seen = w.n.b.read(|v| work::tasks(w.n.b, v, &c, &t.intent)).unwrap();
            assert_eq!(seen.iter().map(|d| d.task.id.clone()).collect::<Vec<_>>(), [blind.clone()], "{kind:?} {when}");
            assert_eq!(task_of(&w, &c, &blind).unwrap().task.made_by, None, "{kind:?} {when}: names nobody");
            // Its evidence is its own alone, so it is not told how much there is in all.
            assert_eq!(task_of(&w, &c, &blind).unwrap().task.counted, None, "{kind:?} {when}");
            let listed = w.n.b.read(|v| workriver::work::tasks(w.n.b, v, &c, &t.intent)).unwrap();
            assert_eq!(listed[0].task.counted, None, "{kind:?} {when}");
            not_allowed(w.work().start_task(&c, &other));
            not_allowed(w.work().add_task(&c, &t.intent, &w.new_task(&t, Kind::Research, "x")));
        };
        bounds("before");
        w.work().start_task(&c, &blind).unwrap();
        w.work().deliver(&c, &blind, &Delivery { reviewed_sha: (kind == Kind::Review).then(|| sha("a")), ..note("done") }).unwrap();
        bounds("after");
    }
}

#[test]
fn t6_to_t9_a_task_is_assigned_started_and_delivered_with_a_note() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", Some("gpt-5")));
    let task = w.task(&t, Kind::Implement, None);
    // Unassigned: the worker cannot start it.
    not_allowed(w.work().start_task(&wc, &task));
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let _ = w.work().start_task(&wc, &task).unwrap();
    invalid(w.work().start_task(&wc, &task), "not a task to start");
    // No note: refused. Findings are a review's.
    invalid(w.work().deliver(&wc, &task, &note(" ")), "delivery note is empty");
    let with_findings = Delivery { findings: vec![finding(Level::P2, "x")], ..note("done") };
    invalid(w.work().deliver(&wc, &task, &with_findings), "findings belong to a review or tests task");
    w.n.set_runs_model(&worker.id, Some("gpt-5-2026"));
    let _ = w.work().deliver(&wc, &task, &note("done, 12 passed")).unwrap();
    let d = task_of(&w, &w.user, &task).unwrap();
    let posted = w.n.posted("delivered");
    assert_eq!((posted.len(), posted[0].recipient.as_deref(), posted[0].root.as_ref()), (1, Some("teamlead"), Some(&d.task.thread_root)));
    assert_eq!((d.task.state, d.task.delivery.as_ref()), (TaskState::Delivered, Some(&posted[0].id)));
    // What it was started with and what the harness reported it ran.
    assert_eq!((d.task.asked, d.task.ran_model.as_deref()), (Some(model("codex", Some("gpt-5"))), Some("gpt-5-2026")));
    invalid(w.work().deliver(&wc, &task, &note("again")), "not doing");
    // A teamlead delivers what it holds; an unassigned task it starts becomes its own.
    let own = w.task(&t, Kind::Research, None);
    let _ = w.work().start_task(&t.tl, &own).unwrap();
    let _ = w.work().deliver(&t.tl, &own, &note("found it")).unwrap();
    // Not reported: none.
    assert_eq!(task_of(&w, &w.user, &own).unwrap().task.ran_model, None);
    // Another worker of the intent may not touch the first's task.
    let (_, other) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    not_allowed(w.work().start_task(&other, &task));
    // An agent that is closed, of another intent, or a gate: not assigned.
    let u = w.team("two");
    let (stranger, _) = w.worker(&u, &model("codex", None));
    not_allowed(w.work().assign(&t.tl, &task, &stranger.id));
    let (gone, _) = w.worker(&t, &model("codex", None));
    w.n.set_life(&gone.id, "closed", false);
    invalid(w.work().assign(&t.tl, &task, &gone.id), "is closed");
    let gate = w.task(&t, Kind::Gate, None);
    invalid(w.work().assign(&t.tl, &gate, &worker.id), "gate");
}

/// T6 on a task that another agent has: that one is told, before the new one and once, that it is
/// no longer its own, and nothing of it is stopped or undone. Nobody is told it who is closed, has
/// the task still, or gave it away itself.
#[test]
fn t6_a_task_given_to_another_agent_is_told_the_one_that_had_it() {
    for (had_by, started) in [("nobody", false), ("a worker", false), ("a worker", true), ("a closed worker", true), ("the same worker", true), ("the teamlead", true)] {
        let w = World::new();
        let t = w.team("one");
        let (first, fc) = w.worker(&t, &model("codex", None));
        let (second, _) = w.worker(&t, &model("codex", None));
        let task = w.task(&t, Kind::Implement, None);
        match had_by {
            "nobody" => {}
            "the teamlead" => w.work().start_task(&t.tl, &task).unwrap(),
            _ => {
                w.work().assign(&t.tl, &task, &first.id).unwrap();
                if started {
                    w.work().start_task(&fc, &task).unwrap();
                }
            }
        }
        if had_by == "a closed worker" {
            w.n.set_life(&first.id, "closed", false);
        }
        let new = if had_by == "the same worker" { &first } else { &second };
        let before = w.n.messages().len();
        w.work().assign(&t.tl, &task, &new.id).unwrap();
        let told = w.n.messages().split_off(before);
        let d = task_of(&w, &w.user, &task).unwrap().task;
        assert!(told.iter().all(|m| m.root.as_ref() == Some(&d.thread_root)), "in the task's thread");
        let to: Vec<_> = told.iter().map(|m| (m.kind.as_str(), m.recipient.as_deref().unwrap())).collect();
        let is_told = had_by == "a worker";
        let both = [("agent", first.id.as_str()), ("assigned", new.id.as_str())];
        assert_eq!(to, both[usize::from(!is_told)..], "{had_by}, started: {started}");
        assert_eq!((d.agent.as_ref(), d.state), (Some(&new.id), if started { TaskState::Doing } else { TaskState::Todo }));
        if is_told {
            let text = &told[0].text;
            for part in [task.as_str(), "no longer yours", "given to another agent", "Stop", "neither commit nor discard", "in this thread", "directory", "branch"] {
                assert!(text.contains(part), "{part}\n--\n{text}");
            }
            assert_eq!(told[0].record.as_deref(), Some(first.id.as_str()));
            not_allowed(w.work().deliver(&fc, &task, &note("done all the same")));
        }
    }
}

#[test]
fn a_review_names_a_full_lowercase_commit() {
    let w = World::new();
    let t = w.team("one");
    let work = w.work();
    let review = w.task(&t, Kind::Review, None);
    work.start_task(&t.tl, &review).unwrap();
    let deliver = |id: &str| work.deliver(&t.tl, &review, &Delivery { reviewed_sha: Some(id.into()), ..note("checked") });
    for bad in [
        "abc123", "HEAD", &"A".repeat(64), &"g".repeat(40), &format!("{}\n", "a".repeat(40)),
        &"a".repeat(39), &"a".repeat(41), &"a".repeat(63), &"a".repeat(65),
    ] {
        invalid(deliver(bad), "reviewed commit must be a full id (40 or 64 lowercase hex digits)");
    }
    let id = "abcd1234".repeat(5);
    deliver(&id).unwrap();
    assert_eq!(task_of(&w, &w.user, &review).unwrap().task.reviewed_sha, Some(id));
}

#[test]
fn t9_a_review_delivers_its_findings_and_commit_and_t11_decides_them() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let (reviewer, rc) = w.worker(&t, &model("claude", None));
    let implement = w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), reviews: Some(implement.clone()), ..w.new_task(&t, Kind::Review, "review") }).unwrap();
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let _ = w.work().start_task(&rc, &review).unwrap();
    invalid(w.work().deliver(&rc, &review, &note("looked")), "reviewed commit is empty");
    let d = Delivery {
        outputs: vec!["three findings".into()],
        findings: vec![finding(Level::P1, "a"), finding(Level::P2, "b"), finding(Level::P3, "c")],
        reviewed_sha: Some(sha("abc123")),
    };
    let found = w.work().deliver(&rc, &review, &d).unwrap();
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!((detail.task.reviewed_sha, detail.findings.len(), detail.findings[2].no), (Some(sha("abc123")), 3, 3));
    // T11: the teamlead only; open only; the three decisions.
    not_allowed(w.work().decide(&rc, &found[0], FindingState::Accepted, None));
    not_allowed(w.work().decide(&w.mc, &found[0], FindingState::Accepted, None));
    invalid(w.work().decide(&t.tl, &found[0], FindingState::Open, None), "accepts, rejects, defers or revises");
    w.work().decide(&t.tl, &found[0], FindingState::Accepted, Some("fix it")).unwrap();
    w.work().decide(&t.tl, &found[1], FindingState::Rejected, Some("not so")).unwrap();
    w.work().decide(&t.tl, &found[2], FindingState::Deferred, Some("right")).unwrap();
    invalid(w.work().decide(&t.tl, &found[0], FindingState::Rejected, Some("right")), "not open");
    // A fix: a task caused by an accepted finding, which then names it.
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![found[1].clone()], ..w.new_task(&t, Kind::Implement, "fix") }), "not accepted");
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![found[0].clone()], line: Some(line), ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!(detail.findings.iter().map(|f| f.state).collect::<Vec<_>>(), vec![
        FindingState::Accepted,
        FindingState::Rejected,
        FindingState::Deferred
    ]);
    assert_eq!(task_of(&w, &w.user, &fix).unwrap().task.causes, [found[0].clone()]);
}

#[test]
fn t10_evidence_and_notes_on_a_task_not_dropped() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    // Before it is the worker's: not its task.
    not_allowed(w.work().add_evidence(&wc, &task, "cargo test", "12 passed", None));
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    w.work().add_evidence(&wc, &task, "cargo test", "1 failed, 12 passed", Some(work::Outcome::Failed)).unwrap();
    w.work().add_evidence(&t.tl, &task, "cargo clippy", "clean", Some(work::Outcome::Passed)).unwrap();
    // A command line that does not say what came of it: nothing is made up.
    w.work().add_evidence(&wc, &task, "cargo doc", "done", None).unwrap();
    w.work().add_note(&wc, &task, "the store needs a fix too").unwrap();
    let d = task_of(&w, &t.tl, &task).unwrap();
    assert_eq!(d.evidence.iter().map(|e| (e.command.as_str(), &e.by)).collect::<Vec<_>>(), vec![("cargo test", &worker.id), ("cargo clippy", &t.lead.id), ("cargo doc", &worker.id)]);
    assert_eq!(d.evidence.iter().map(|e| e.outcome).collect::<Vec<_>>(), vec![Some(work::Outcome::Failed), Some(work::Outcome::Passed), None]);
    assert_eq!(d.notes.len(), 1);
    not_allowed(w.work().add_note(&w.mc, &task, "x"));
    // The user adds to what is asked, but records no check of an agent's.
    not_allowed(w.work().add_evidence(&w.user, &task, "cargo test", "ok", None));
    w.work().drop_task(&t.tl, &task, "not needed").unwrap();
    invalid(w.work().add_note(&wc, &task, "late"), "dropped");
    invalid(w.work().drop_task(&t.tl, &task, "not needed"), "Dropped");
}

/// What the user said yes or no to is the record of their answer: nothing is added to it afterwards. Another
/// gate takes both as before.
#[test]
fn t10_nothing_is_added_to_a_merge_gate_once_it_is_answered() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let both = |gate: &TaskId| [w.work().add_evidence(&t.tl, gate, "cargo test", "12 passed", None).map(drop), w.work().add_note(&t.tl, gate, "and this").map(drop)];
    for (commit, verdict) in [("c1", Verdict::Done(None)), ("c2", Verdict::Problem("no".into()))] {
        let gate = w.ask_to_merge(&t, &line, &sha(commit)).unwrap();
        for r in both(&gate) { r.unwrap() }
        w.answer(&gate, verdict);
        for r in both(&gate) { invalid(r, "is answered, and what the user was shown is not added to: put this on the task it belongs to") }
        // The user's own addition keeps its own refusal.
        assert!(matches!(w.work().add_note(&w.user, &gate, "and this"), Err(Error::Invalid(why)) if why.code() == "work.task_over"));
    }
    let test = w.task(&t, Kind::Gate, Some(&line));
    w.answer(&test, Verdict::Done(None));
    for r in both(&test) { r.unwrap() }
}

/// T21, W40: a commit whose message names no task is linked to one by hand, by the task's agent,
/// the teamlead or the user; the later link stands, and it is taken back by the beginning of its id.
#[test]
fn t21_a_commit_is_linked_to_a_task_by_hand_and_the_later_one_stands() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let (_, other) = w.worker(&t, &model("codex", None));
    let line = w.line(&t, &w.remote);
    let (mine, theirs, gate) = (w.task(&t, Kind::Implement, Some(&line)), w.task(&t, Kind::Implement, Some(&line)), w.task(&t, Kind::Gate, Some(&line)));
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    let (_, bc) = w.blind_worker(&t, &blind, &model("codex", None));
    let _ = w.work().assign(&t.tl, &mine, &worker.id).unwrap();
    let elsewhere = w.team("two");
    let (c1, c2) = ("ab".repeat(20), format!("ab{}", "0".repeat(38)));
    let linked = |c: &Calling| w.n.b.read(|v| work::tasks(w.n.b, v, c, &t.intent)).unwrap().into_iter().filter(|r| !r.linked.is_empty()).map(|r| (r.task.id, r.linked)).collect::<Vec<_>>();

    // As one that has not arrived: who may, and to which task, is the same rule.
    let link = |c: &Calling, task: &TaskId, hash: &str| w.work().link_commit(c, task, hash, false);
    for c in [&other, &bc, &w.mc, &elsewhere.tl] {
        not_allowed(link(c, &mine, &c1));
        not_allowed(w.work().unlink_commit(c, &c1, Some(&mine)));
    }
    not_allowed(link(&wc, &theirs, &c1));
    invalid(link(&t.tl, &mine, "abab"), "must be a full id");
    invalid(link(&t.tl, &gate, &c1), "a commit is linked to no gate");
    assert_eq!(linked(&w.user), []);

    link(&wc, &mine, &c1).unwrap();
    link(&wc, &mine, &c2).unwrap();
    link(&wc, &mine, &c1).unwrap();
    assert_eq!(linked(&t.tl), [(mine.clone(), vec![c2.clone(), c1.clone()])], "each once, by its id");
    assert_eq!(linked(&bc), [], "a blind worker is told of none");
    link(&t.tl, &theirs, &c1).unwrap();
    assert_eq!(linked(&w.user), [(mine.clone(), vec![c2.clone()]), (theirs.clone(), vec![c1.clone()])], "the later one stands");

    // Taken back: of the caller's intent, by the beginning of its id, and what it is linked to now.
    not_allowed(w.work().unlink_commit(&wc, &c1, None));
    not_allowed(w.work().unlink_commit(&bc, &c1, None));
    invalid(w.work().unlink_commit(&t.tl, "ab", None), "2 linked commits begin with ab");
    invalid(w.work().unlink_commit(&t.tl, " ", None), "which commit");
    for missing in [w.work().unlink_commit(&t.tl, "cd", None), w.work().unlink_commit(&elsewhere.tl, &c1, None), w.work().unlink_commit(&w.user, &c1, Some(&mine))] {
        assert!(matches!(&missing, Err(Error::Missing(why)) if why.contains("is linked to")), "{missing:?}");
    }
    invalid(w.work().unlink_commit(&w.user, &c1, None), "which task");
    assert_eq!(w.work().unlink_commit(&t.tl, "abab", None).unwrap(), c1);
    assert_eq!(w.work().unlink_commit(&w.user, &c2, Some(&mine)).unwrap(), c2);
    assert_eq!(linked(&w.user), []);
    link(&w.user, &theirs, &c2).unwrap();
    assert_eq!(linked(&wc), [(theirs, vec![c2])]);
}

/// T10 on a finding, whatever was decided of it: its reviewer and the teamlead add to it, each
/// told of what the other's work needs; the finding itself stays as it was reported.
#[test]
fn t10_a_finding_is_added_to_after_it_is_decided() {
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("claude", None));
    let (fixer, fc) = w.worker(&t, &model("codex", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let f = w.work().deliver(&rc, &review, &Delivery { findings: vec![finding(Level::P1, "bypass"), finding(Level::P1, "other")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let caused = |kind, blind| w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], blind, ..w.new_task(&t, kind, "fix") }).unwrap();
    let (fix, done, _nobodys, blind) = (caused(Kind::Implement, false), caused(Kind::Implement, false), caused(Kind::Implement, false), caused(Kind::Review, true));
    let _ = w.blind_worker(&t, &blind, &model("codex", None));
    let _ = w.work().assign(&t.tl, &done, &fixer.id).unwrap();
    w.work().start_task(&fc, &done).unwrap();
    w.work().deliver(&fc, &done, &note("done")).unwrap();
    let _ = w.work().assign(&t.tl, &fix, &fixer.id).unwrap();

    let add = |c, text: &str| w.work().add_note_with(c, &NoteOn::Finding(&f[0]), text, &[]);
    for c in [&fc, &w.mc] {
        not_allowed(add(c, "I would rather not"));
    }
    invalid(add(&rc, " "), "a note needs its text");
    assert!(matches!(w.work().add_note_with(&rc, &NoteOn::Finding(&FindingId::new()), "x", &[]), Err(Error::Missing(_))));
    assert_eq!(w.n.posted("finding_noted").len(), 0, "a refused one tells nobody");
    add(&rc, "test an expired token").unwrap();
    add(&t.tl, "and a revoked one").unwrap();
    w.work().add_note(&rc, &review, "of the task").unwrap();

    let d = task_of(&w, &w.user, &review).unwrap();
    assert_eq!((d.findings[0].text.as_str(), d.findings[0].state), ("bypass", FindingState::Accepted));
    let said = |f: &FindingId| d.additions.iter().filter(|n| n.finding.as_ref() == Some(f)).map(|n| (n.by.clone(), n.text.as_str())).collect::<Vec<_>>();
    assert_eq!(said(&f[0]), [(By::Agent(reviewer.id.clone()), "test an expired token"), (By::Agent(t.lead.id.clone()), "and a revoked one")], "oldest first");
    assert_eq!(said(&f[1]), []);
    assert_eq!(d.notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["of the task"], "not among the task's own");
    // The teamlead has the reviewer's words; who works on what it caused is told to read it.
    let told = w.n.posted("finding_noted");
    let to = |m: &node::stand::Msg| (m.author.clone(), m.recipient.clone().unwrap(), m.root.clone().unwrap());
    let root = |id: &TaskId| task_of(&w, &w.user, id).unwrap().task.thread_root;
    let to_fixer = ("system".to_string(), fixer.id.to_string(), root(&fix));
    assert_eq!(told.iter().map(to).collect::<Vec<_>>(), [(reviewer.id.to_string(), "teamlead".into(), root(&review)), to_fixer.clone(), to_fixer]);
    assert_eq!(told[0].text, "test an expired token");
    assert!(told[1].text.contains(&format!("workriver task show {fix} --full")) && !told[1].text.contains("expired"), "{}", told[1].text);
    assert!(told.iter().all(|m| m.record.as_deref() == Some(f[0].as_str())));
}

/// T7, W38: who dropped a task, when and why, on its row; the reason needed; the user's own beside
/// the teamlead's, nobody else's; what it does not touch.
#[test]
fn a_dropped_task_says_who_when_and_why() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    w.work().start_task(&wc, &task).unwrap();
    let after = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![task.clone()], ..w.new_task(&t, Kind::Implement, "after") }).unwrap();
    let dropped = |id: &TaskId| task_of(&w, &w.user, id).unwrap().task.dropped;
    for c in [&wc, &w.mc] {
        not_allowed(w.work().drop_task(c, &task, "mine"));
    }
    for c in [&t.tl, &w.user] {
        invalid(w.work().drop_task(c, &task, " \u{200b}\n"), "dropping a task needs a reason");
    }
    assert_eq!((dropped(&task), w.n.posted("task_dropped").len()), (None, 0), "a refused one writes and tells nothing");

    w.work().drop_task(&w.user, &task, "superseded by the other one").unwrap();
    let d = dropped(&task).unwrap();
    assert_eq!((d.by, d.why.as_str(), d.at.is_empty()), (By::Human, "superseded by the other one", false));
    // Its agent and the teamlead, once each, in its thread, with the user's words.
    let told = w.n.posted("task_dropped");
    let root = task_of(&w, &w.user, &task).unwrap().task.thread_root;
    assert_eq!(told.iter().map(|m| (m.author.as_str(), m.recipient.clone().unwrap(), m.root.clone().unwrap())).collect::<Vec<_>>(),
        [("system", "teamlead".to_string(), root.clone()), ("system", worker.id.to_string(), root)]);
    assert!(told.iter().all(|m| m.text.starts_with(&format!("The user dropped this task at {}.", d.at)) && m.text.ends_with("\n\nsuperseded by the other one") && m.record.as_deref() == Some(task.as_str())), "{told:?}");
    assert!(told[1].text.contains("stop working on it and do not deliver it"), "{}", told[1].text);
    // Sent again after an answer that did not arrive: done already, told once. Another reason, or another's: refused.
    w.work().drop_task(&w.user, &task, " superseded by the other one\n").unwrap();
    invalid(w.work().drop_task(&w.user, &task, "no, another"), "is Dropped");
    invalid(w.work().drop_task(&t.tl, &task, "superseded by the other one"), "is Dropped");
    assert_eq!((w.n.posted("task_dropped").len(), dropped(&task).unwrap()), (2, Dropped { by: By::Human, at: d.at, why: d.why }));
    invalid(w.work().deliver(&wc, &task, &note("late")).map(|_| ()), "Dropped");
    assert_eq!(task_of(&w, &w.user, &after).unwrap().task.state, TaskState::Todo, "what comes after it stays");

    // The teamlead's own: its agent hears it from the teamlead, the teamlead nothing.
    let _ = w.work().assign(&t.tl, &after, &worker.id).unwrap();
    w.work().drop_task(&t.tl, &after, "the first is enough").unwrap();
    let told = w.n.posted("task_dropped");
    assert_eq!((told.len(), told[2].author.clone(), told[2].recipient.clone()), (3, t.lead.id.to_string(), Some(worker.id.to_string())));
    assert_eq!(dropped(&after).unwrap().by, By::Agent(t.lead.id.clone()));
    // The teamlead's own task, dropped by it: nobody is told.
    let own = w.task(&t, Kind::Implement, None);
    w.work().start_task(&t.tl, &own).unwrap();
    w.work().drop_task(&t.tl, &own, "x").unwrap();
    // A gate that waits, by the user; a delivered task, by nobody.
    let gate = w.task(&t, Kind::Gate, None);
    w.pass();
    w.work().drop_task(&w.user, &gate, "tried it already").unwrap();
    assert_eq!(w.n.posted("task_dropped").len(), 4, "a gate has no agent: the teamlead alone");
    let done = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &done, &worker.id).unwrap();
    w.work().start_task(&wc, &done).unwrap();
    w.work().deliver(&wc, &done, &note("done")).unwrap();
    invalid(w.work().drop_task(&w.user, &done, "late"), "is Delivered; only work not done yet is dropped");
    // An intent that is over takes no act of the user's on its tasks.
    let open = w.task(&t, Kind::Implement, None);
    let _ = w.work().abandon(&w.user, &t.intent, None).unwrap();
    invalid(w.work().drop_task(&w.user, &open, "over"), "not delegated");
    invalid(w.work().add_note(&w.user, &open, "over"), "not delegated");
}

/// Who hears of the user's drop, and what the teamlead is told of the agent, by whose the task is:
/// nobody's, an agent's, a closed agent's, the teamlead's own. Each once, with when it was dropped as it is
/// kept, and nothing said to have been sent that was not.
#[test]
fn a_drop_by_the_user_is_told_to_who_can_act_on_it() {
    let stop = "stop working on it and do not deliver it";
    let plan = "Plan again what comes after it";
    for (whose, to, said, unsaid) in [
        ("nobody's", vec!["teamlead"], vec![plan], vec!["agent", "stop"]),
        ("an agent's", vec!["teamlead", "agent"], vec![plan, "its agent is told to stop"], vec![stop]),
        ("a closed agent's", vec!["teamlead"], vec![plan, "its agent is closed and is not told"], vec!["told to stop"]),
        ("the teamlead's", vec!["teamlead"], vec![plan, stop], vec!["its agent"]),
    ] {
        let w = World::new();
        let t = w.team("one");
        let (worker, wc) = w.worker(&t, &model("codex", None));
        let task = w.task(&t, Kind::Implement, None);
        match whose {
            "nobody's" => {}
            "the teamlead's" => w.work().start_task(&t.tl, &task).unwrap(),
            _ => {
                let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
                w.work().start_task(&wc, &task).unwrap();
            }
        }
        if whose == "a closed agent's" {
            w.n.raw().execute("UPDATE agent SET state = 'closed' WHERE id = ?1", [worker.id.as_str()]).unwrap();
        }
        w.work().drop_task(&w.user, &task, "superseded").unwrap();
        let at = task_of(&w, &w.user, &task).unwrap().task.dropped.unwrap().at;
        let told = w.n.posted("task_dropped");
        let name = |r: &str| if r == worker.id.to_string() { "agent".to_string() } else { r.to_string() };
        assert_eq!(told.iter().map(|m| name(m.recipient.as_ref().unwrap())).collect::<Vec<_>>(), to, "{whose}");
        for m in &told {
            assert!(m.text.starts_with(&format!("The user dropped this task at {at}.")) && m.text.ends_with("\n\nsuperseded"), "{whose}: {}", m.text);
        }
        let lead = &told[0].text;
        assert!(said.iter().all(|s| lead.contains(s)) && !unsaid.iter().any(|s| lead.contains(s)), "{whose}: {lead}");
        if let Some(agent) = told.get(1) {
            assert!(agent.text.contains(stop) && !agent.text.contains(plan), "{}", agent.text);
        }
    }
}

/// What the user adds to a task the teamlead works on itself is told to it once, as who does it,
/// and an addition to the finding that caused it names that task.
#[test]
fn a_teamlead_that_does_the_work_hears_of_an_addition_as_who_does_it() {
    let w = World::new();
    let t = w.team("one");
    let (_, f, _) = found(&w, &t, &[Level::P1]);
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
    w.work().start_task(&t.tl, &fix).unwrap();
    w.work().add_note(&w.user, &fix, "in dark too").unwrap();
    let told = w.n.posted("task_noted");
    assert_eq!(told.iter().map(|m| m.recipient.as_deref().unwrap()).collect::<Vec<_>>(), ["teamlead"]);
    assert!(told[0].text.contains("it is part of the task now") && told[0].text.contains(&format!("workriver task show {fix} --full")), "{}", told[0].text);
    w.work().add_note_with(&w.user, &NoteOn::Finding(&f[0]), "on tablets", &[]).unwrap();
    let told = w.n.posted("finding_noted");
    assert_eq!(told.iter().map(|m| m.recipient.as_deref().unwrap()).collect::<Vec<_>>(), ["teamlead"]);
    assert!(told[0].text.contains(&format!("Your task {fix} must meet it too.")) && told[0].text.ends_with("\n\non tablets"), "{}", told[0].text);
}

/// Whoever adds to a finding, a teamlead that itself does what it caused is told which of its tasks
/// must meet it, once and in workriver's words, apart from the writer's; never where a blind
/// reviewer reads. A blind task it caused, one done and another agent's are not named to it.
#[test]
fn a_reviewer_s_addition_names_the_teamlead_its_own_tasks_that_must_meet_it() {
    for blind in [false, true] {
        let w = World::new();
        let t = w.team("one");
        let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind, ..w.new_task(&t, Kind::Review, "read it") }).unwrap();
        let (reviewer, rc) = if blind { w.blind_worker(&t, &review, &model("codex", None)) } else { w.worker(&t, &model("codex", None)) };
        if !blind {
            let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
        }
        w.work().start_task(&rc, &review).unwrap();
        let f = w.work().deliver(&rc, &review, &Delivery { findings: vec![finding(Level::P1, "x")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
        w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
        let add = |text: &str| w.work().add_note_with(&rc, &NoteOn::Finding(&f[0]), text, &[]).unwrap();
        let told = || w.n.posted("finding_noted").into_iter().map(|m| (m.author, m.recipient.unwrap(), m.root.is_some(), m.text)).collect::<Vec<_>>();
        let caused = |k: Kind, blind: bool| w.work().add_task(&t.tl, &t.intent, &NewTask { blind, causes: vec![f[0].clone()], ..w.new_task(&t, k, "fix") }).unwrap();
        // Nothing of its own yet: the reviewer's words alone.
        let _ = caused(Kind::Review, true);
        add("one");
        assert_eq!(told(), [(reviewer.id.to_string(), "teamlead".into(), true, "one".into())], "blind: {blind}");
        let (done, one, two) = (caused(Kind::Implement, false), caused(Kind::Implement, false), caused(Kind::Implement, false));
        for own in [&done, &one, &two] {
            w.work().start_task(&t.tl, own).unwrap();
        }
        w.work().deliver(&t.tl, &done, &note("done")).unwrap();
        add("two");
        let now = told();
        assert_eq!(now.len(), 3, "{now:?}");
        assert_eq!(now[1], (reviewer.id.to_string(), "teamlead".into(), true, "two".into()), "blind: {blind}");
        let (author, to, in_thread, text) = &now[2];
        assert_eq!((author.as_str(), to.as_str(), *in_thread), ("system", "teamlead", !blind));
        assert!(text.contains(one.as_str()) && text.contains(two.as_str()) && !text.contains(done.as_str()) && !text.contains("two."), "{text}");
        // The teamlead's own words are not told to it.
        w.work().add_note_with(&t.tl, &NoteOn::Finding(&f[0]), "three", &[]).unwrap();
        assert_eq!(told().len(), 3, "blind: {blind}");
    }
}

/// W39: the user adds to what a task asks while it is not done, and to a finding whatever became of
/// it; who works on it and the teamlead are told, with files as any note's.
#[test]
fn the_user_adds_to_a_task_and_to_a_finding() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let told = |kind: &str| w.n.posted(kind).into_iter().map(|m| (m.author, m.recipient.unwrap(), m.text)).collect::<Vec<_>>();
    // Not started: its agent reads it at `task show`, the teamlead hears of it.
    w.work().add_note(&w.user, &task, "in both languages").unwrap();
    assert_eq!(told("task_noted").iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["teamlead"]);
    w.work().start_task(&wc, &task).unwrap();
    w.work().add_note(&w.user, &task, "and in dark").unwrap();
    // The teamlead's own is told to its agent alone, by the teamlead; its agent's to nobody.
    w.work().add_note(&t.tl, &task, "with a test").unwrap();
    w.work().add_note(&wc, &task, "found one more").unwrap();
    let all = told("task_noted");
    let (lead, agent) = (t.lead.id.to_string(), worker.id.to_string());
    assert_eq!(all[1..].iter().map(|m| (m.0.as_str(), m.1.as_str())).collect::<Vec<_>>(), [("system", "teamlead"), ("system", agent.as_str()), (lead.as_str(), agent.as_str())]);
    assert!(all[2].2.contains(&format!("workriver task show {task} --full")) && all[2].2.ends_with("\n\nand in dark"), "{}", all[2].2);
    let notes: Vec<_> = task_of(&w, &wc, &task).unwrap().notes.into_iter().map(|n| (n.by, n.text)).collect();
    let by = |b: By, s: &str| (b, s.to_string());
    assert_eq!(notes, [by(By::Human, "in both languages"), by(By::Human, "and in dark"), by(By::Agent(t.lead.id.clone()), "with a test"), by(By::Agent(worker.id.clone()), "found one more")]);
    // Delivered work is judged as it was asked.
    w.work().deliver(&wc, &task, &note("done")).unwrap();
    invalid(w.work().add_note(&w.user, &task, "one more"), "is Delivered; what it asked is not changed after that");

    // A finding of a blind review, decided: the intent's channel has the user's words, for its reviewer reads its thread.
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    let (reviewer, bc) = w.blind_worker(&t, &blind, &model("codex", None));
    w.work().start_task(&bc, &blind).unwrap();
    // A blind worker is told of what is added to its own task, and reads it.
    w.work().add_note(&w.user, &blind, "look at the cold start too").unwrap();
    assert_eq!(told("task_noted").last().unwrap().1, reviewer.id.to_string());
    assert_eq!(task_of(&w, &bc, &blind).unwrap().notes.into_iter().map(|n| n.text).collect::<Vec<_>>(), ["look at the cold start too"]);
    let f = w.work().deliver(&bc, &blind, &Delivery { findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
    let _ = w.work().assign(&t.tl, &fix, &worker.id).unwrap();
    w.work().add_note_with(&w.user, &NoteOn::Finding(&f[0]), "on tablets too", &[]).unwrap();
    let noted = w.n.posted("finding_noted");
    assert_eq!(noted.iter().map(|m| (m.author.as_str(), m.recipient.clone().unwrap(), m.root.is_some())).collect::<Vec<_>>(), [("system", "teamlead".to_string(), false), ("system", agent, true)]);
    assert!(noted[0].text.ends_with("\n\non tablets too") && !noted[1].text.contains("tablets"), "{noted:?}");
    let seen = |c| task_of(&w, c, &blind).unwrap().additions.into_iter().map(|n| (n.by, n.text)).collect::<Vec<_>>();
    assert_eq!((seen(&t.tl), seen(&bc)), (vec![by(By::Human, "on tablets too")], vec![]), "a blind reviewer does not read what others add to its findings");
    // The intent over, its findings are still added to; nobody is there to be told.
    let _ = w.work().abandon(&w.user, &t.intent, None).unwrap();
    w.work().add_note_with(&w.user, &NoteOn::Finding(&f[0]), "for later", &[]).unwrap();
    assert_eq!((seen(&t.tl).len(), w.n.posted("finding_noted").len()), (2, 2));
}

/// T5: what a task asks is rewritten until it is started, a gate until it waits; then it is added to.
#[test]
fn what_a_started_task_asks_is_not_rewritten() {
    let w = World::new();
    let t = w.team("one");
    let (task, gate) = (w.task(&t, Kind::Implement, None), w.task(&t, Kind::Gate, None));
    let edit = |id: &TaskId| w.work().edit_task(&t.tl, id, &TaskEdit { text: Some("otherwise".into()), ..TaskEdit::default() });
    edit(&task).unwrap();
    edit(&gate).unwrap();
    w.work().start_task(&t.tl, &task).unwrap();
    w.pass();
    for id in [&task, &gate] {
        invalid(edit(id), "workriver task note");
    }
}

/// R8: a blind reviewer adds to its own finding, and reads back what it added itself alone; of its own task, everything added.
#[test]
fn a_blind_reviewer_reads_only_its_own_additions() {
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    let (row, bc) = w.blind_worker(&t, &blind, &model("codex", None));
    w.work().start_task(&bc, &blind).unwrap();
    let f = w.work().deliver(&bc, &blind, &Delivery { findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    for (c, text) in [(&t.tl, "the lead's"), (&bc, "its own")] {
        w.work().add_note_with(c, &NoteOn::Finding(&f[0]), text, &[]).unwrap();
    }
    w.work().add_note(&bc, &blind, "on the task").unwrap();
    let read = |c| { let d = task_of(&w, c, &blind).unwrap(); (d.notes.len(), d.additions.into_iter().map(|n| n.text).collect::<Vec<_>>()) };
    assert_eq!(read(&bc), (1, vec!["its own".to_string()]));
    assert_eq!(read(&t.tl), (1, vec!["the lead's".to_string(), "its own".into()]));
    assert_eq!(w.n.posted("finding_noted").len(), 1, "the lead's is told to nobody: {}", row.id);
}

/// The fourth decision: how it is to be fixed is said, and it leads to work as an accepted one.
#[test]
fn t11_revise_needs_a_note_and_leads_to_work() {
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("claude", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let f = w.work().deliver(&rc, &review, &Delivery { findings: vec![finding(Level::P2, "a list is slow")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap().remove(0);
    for blank in [None, Some(" ")] {
        invalid(w.work().decide(&t.tl, &f, FindingState::Revised, blank), "revise needs a note saying how it is to be fixed");
    }
    not_allowed(w.work().decide(&rc, &f, FindingState::Revised, Some("mine")));
    w.work().decide(&t.tl, &f, FindingState::Revised, Some("Use a set")).unwrap();
    w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f.clone()], ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
    let d = task_of(&w, &w.user, &review).unwrap().findings.remove(0);
    assert_eq!((d.state, d.decided_note.as_deref()), (FindingState::Revised, Some("Use a set")));
}

/// A delivered review of `team` with one finding a level given; its reviewer and what it found.
fn found(w: &World, t: &node::world::Team, levels: &[Level]) -> (TaskId, Vec<FindingId>, Calling) {
    let (reviewer, rc) = w.worker(t, &model("claude", None));
    let review = w.task(t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let ids = w.work().deliver(&rc, &review, &Delivery { findings: levels.iter().map(|l| finding(*l, "x")).collect(), reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    (review, ids, rc)
}

/// data.md 6.1: the tables themselves refuse a row that a read would refuse from then on, or
/// that would give one number to two. Each statement here writes one, and none is taken.
#[test]
fn the_tables_refuse_a_row_that_breaks_their_rules() {
    let w = World::new();
    let t = w.team("one");
    let (two, _) = (w.intent("two"), w.intent("three"));
    let (worker, _) = w.worker(&t, &model("codex", None));
    let (review, findings, _) = found(&w, &t, &[Level::P1, Level::P2]);
    let _ = (w.task(&t, Kind::Implement, None), w.line(&t, &w.remote), w.line(&t, &w.remote));
    let todo = projects::add_todo(w.n.b, &w.mc, &w.project, &projects::NewTodo { title: "later".into(), text: String::new(), size: None }).unwrap();
    let raw = w.n.raw();
    let refused = |what: &str, sql: &str, id: &str| {
        let e = raw.execute(sql, [id]).expect_err(what);
        assert_eq!(e.sqlite_error_code(), Some(workriver::store::rusqlite::ErrorCode::ConstraintViolation), "{what}: {e}");
    };
    // An agent's start is one fact, there from generation 1 on.
    refused("a start with some of its columns", "UPDATE agent SET dir = NULL WHERE id = ?1", worker.id.as_str());
    refused("a start at generation 0", "UPDATE agent SET generation = 0 WHERE id = ?1", worker.id.as_str());
    // A role, what it serves and its machine are one fact.
    refused("a manager with an intent", "UPDATE agent SET intent_id = 'x' WHERE id = ?1", w.manager.id.as_str());
    refused("a manager on no machine", "UPDATE agent SET machine_id = NULL WHERE id = ?1", w.manager.id.as_str());
    refused("a teamlead of no intent", "UPDATE agent SET intent_id = NULL WHERE id = ?1", t.lead.id.as_str());
    refused("a teamlead started on no machine", "UPDATE agent SET machine_id = NULL WHERE id = ?1", t.lead.id.as_str());
    refused("a worker of no intent", "UPDATE agent SET intent_id = NULL WHERE id = ?1", worker.id.as_str());
    refused("a worker on no machine", "UPDATE agent SET machine_id = NULL WHERE id = ?1", worker.id.as_str());
    // A to-do names its intent once it is started, and only then.
    refused("a to-do started as nothing", "UPDATE todo SET state = 'started' WHERE id = ?1", todo.as_str());
    refused("an open to-do with an intent", "UPDATE todo SET intent_id = 'x' WHERE id = ?1", todo.as_str());
    refused("an intent delegated to no machine", "UPDATE intent SET machine_id = NULL WHERE id = ?1", t.intent.as_str());
    refused("an intent done on no machine", "UPDATE intent SET state = 'done' WHERE id = ?1", two.as_str());
    refused("an intent whose teamlead has no harness", "UPDATE intent SET lead_harness = NULL WHERE id = ?1", two.as_str());
    refused("a message to an agent with no order", "UPDATE message SET order_no = NULL WHERE recipient LIKE ?1", "agent:%");
    // A number names one thing in its place.
    refused("two intents of a number", "UPDATE intent SET no = 1 WHERE id = ?1", two.as_str());
    refused("two successors of an intent", "UPDATE intent SET supersedes = 'x' WHERE id <> ?1", two.as_str());
    refused("a line in no repository", "UPDATE line SET repository_id = NULL WHERE intent_id = ?1", t.intent.as_str());
    refused("a line with no branch", "UPDATE line SET branch = NULL WHERE intent_id = ?1", t.intent.as_str());
    refused("a line with no base", "UPDATE line SET base = NULL WHERE intent_id = ?1", t.intent.as_str());
    refused("a task on no line", "UPDATE task SET line_id = NULL WHERE intent_id = ?1", t.intent.as_str());
    refused("two lines of a number", "UPDATE line SET no = 1 WHERE intent_id = ?1", t.intent.as_str());
    refused("two tasks of a number", "UPDATE task SET no = 1 WHERE intent_id = ?1", t.intent.as_str());
    refused("two findings of a number", "UPDATE finding SET no = 1 WHERE task_id = ?1", review.as_str());
    assert_eq!(findings.len(), 2);
}

/// W36: the user decides any finding and changes any decision; whose it is follows from the
/// caller alone; the teamlead is told what it changes and what was already made for it.
#[test]
fn w36_the_user_decides_a_finding_and_changes_a_decision() {
    let w = World::new();
    let t = w.team("one");
    let (review, f, rc) = found(&w, &t, &[Level::P1, Level::P2]);
    let row = |k: usize| task_of(&w, &w.user, &review).unwrap().findings.remove(k);
    let decide = |c, k: usize, to, note| w.work().decide(c, &f[k], to, note);
    // An open one, with no reason needed; told once, by workriver, in the review's thread.
    // A note of what chat takes away is none.
    for note in [None, Some(" \u{200b}")] {
        invalid(decide(&w.user, 1, FindingState::Revised, note), "revise needs a note");
    }
    decide(&w.user, 1, FindingState::Rejected, None).unwrap();
    assert_eq!((row(1).state, row(1).decided_by, row(1).decided_note, row(1).decided_before), (FindingState::Rejected, Some(By::Human), None, None));
    let told = || w.n.posted("finding_decided");
    let of = |m: &node::stand::Msg| (m.author.clone(), m.recipient.clone().unwrap(), m.root.clone(), m.record.clone());
    assert_eq!(told().iter().map(of).collect::<Vec<_>>(), [("system".into(), "teamlead".into(), Some(task_of(&w, &w.user, &review).unwrap().task.thread_root), Some(f[1].to_string()))]);
    assert!(told()[0].text.starts_with("The user rejected finding P2-1.\nNo work is needed"), "{}", told()[0].text);
    // The teamlead's own: with its reason, once, and nobody is told.
    invalid(decide(&t.tl, 0, FindingState::Accepted, Some(" \u{200b}")), "needs its reason");
    decide(&t.tl, 0, FindingState::Accepted, Some("real")).unwrap();
    assert_eq!((row(0).decided_by, row(0).decided_at.is_some(), told().len()), (Some(By::Agent(t.lead.id.clone())), true, 1));
    for k in [0, 1] {
        invalid(decide(&t.tl, k, FindingState::Deferred, Some("later")), "only the user changes a decision");
    }
    for c in [&rc, &w.mc] {
        not_allowed(decide(c, 0, FindingState::Rejected, Some("mine")));
    }
    // The user changes it: the earlier one is kept, and what was made for it is named.
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
    invalid(decide(&w.user, 0, FindingState::Accepted, None), "already Accepted");
    decide(&w.user, 0, FindingState::Revised, Some("Use a set")).unwrap();
    assert_eq!((row(0).state, row(0).decided_by, row(0).decided_before), (FindingState::Revised, Some(By::Human), Some(FindingState::Accepted)));
    let text = told()[1].text.clone();
    for part in ["fixed their way", "it was accepted); the user's decision stands. Work already handed out for it: ", &format!("{fix} (todo). Stop or adjust"), "\n\nUse a set"] {
        assert!(text.contains(part), "{part}\n--\n{text}");
    }
    assert_eq!(task_of(&w, &w.user, &fix).unwrap().task.state, TaskState::Todo, "the work itself is the teamlead's to stop");
    // Sent again after a lost answer, it is no change; nor is it one with what chat takes away.
    let once = (row(0).decided_at, row(0).decided_before, told().len());
    for same in ["Use a set", " Use a\u{200b} set "] {
        decide(&w.user, 0, FindingState::Revised, Some(same)).unwrap();
        assert_eq!((row(0).decided_at, row(0).decided_before, told().len()), once);
    }
    decide(&w.user, 1, FindingState::Rejected, None).unwrap();
    assert_eq!((row(1).decided_before, told().len()), (None, once.2));
    // Another note is, and so is the teamlead's own words said by the user.
    decide(&w.user, 0, FindingState::Revised, Some("Use a map")).unwrap();
    assert_eq!((row(0).decided_note.as_deref(), told().len()), (Some("Use a map"), once.2 + 1));
    let (_, g, _) = found(&w, &t, &[Level::P1]);
    for c in [&t.tl, &w.user] {
        w.work().decide(c, &g[0], FindingState::Revised, Some("Use a list")).unwrap();
    }
    let g = w.n.b.read(|v| work::show_finding(w.n.b, v, &w.user, &g[0])).unwrap();
    assert_eq!((g.decided_by, g.decided_before), (Some(By::Human), Some(FindingState::Revised)));
}

/// W36 once the team has finished, or the intent is done: nobody of the team acts on a decision,
/// so the manager is told of one that makes work or calls it off, beside what the teamlead is told
/// while the intent is delegated. The teamlead, which may still be open, can add no task then: its
/// text says so, and when it can. Nobody new is told while the team is at work, and nobody at all of
/// an abandoned intent.
#[test]
fn w36_a_decision_after_the_team_finished_is_told_the_manager() {
    use FindingState::{Accepted, Deferred, Rejected, Revised};
    let (lead, both, manager, nobody): (&[&str], &[&str], &[&str], &[&str]) = (&["teamlead"], &["teamlead", "manager"], &["manager"], &[]);
    for (state, of_work, of_none) in [("working", lead, lead), ("finished", both, lead), ("finished, its teamlead open", both, lead), ("its machine removed", both, lead), ("done", manager, nobody), ("abandoned", nobody, nobody)] {
        let w = World::new();
        let t = w.team("one");
        let (review, f, _) = found(&w, &t, &[Level::P1, Level::P1, Level::P2, Level::P2, Level::P3]);
        w.work().decide(&t.tl, &f[2], Accepted, Some("real")).unwrap();
        w.work().decide(&t.tl, &f[3], Deferred, Some("later")).unwrap();
        let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[2].clone()], ..w.new_task(&t, Kind::Research, "fix") }).unwrap();
        w.work().start_task(&t.tl, &fix).unwrap();
        w.work().deliver(&t.tl, &fix, &note("fixed")).unwrap();
        if state != "working" {
            let reviewer = task_of(&w, &w.user, &review).unwrap().task.agent.unwrap();
            w.n.set_life(&reviewer, "closed", false);
            w.work().close_line(&t.tl, &w.own_line(&t), "the line's handoff").unwrap();
            w.work().finish_team(&t.tl, &t.intent, "what the team did").unwrap();
            if state != "finished, its teamlead open" {
                w.n.set_life(&t.lead.id, "closed", false);
            }
        }
        match state {
            "done" => w.work().done(&w.mc, &t.intent, None).unwrap(),
            "abandoned" => w.work().abandon(&w.mc, &t.intent, None).unwrap(),
            "its machine removed" => drop(w.n.raw().execute("UPDATE machine SET state = 'removed' WHERE id = ?1", [w.n.me.as_str()]).unwrap()),
            _ => {}
        }
        let mut heard = 0;
        for (k, to, words, makes_work) in [
            (0, Accepted, None, true),
            (1, Rejected, Some("no harm"), false),
            // What was to be done is called off; what was not to be done stays so.
            (2, Rejected, Some("not needed after all"), true),
            (3, Rejected, None, false),
            (4, Deferred, None, false),
            (4, Revised, Some("Use a set"), true),
        ] {
            // Sent again after a lost answer, it is told once.
            for _ in 0..2 {
                w.work().decide(&w.user, &f[k], to, words).unwrap();
            }
            let told = w.n.posted("finding_decided").split_off(heard);
            heard += told.len();
            let who: Vec<_> = told.iter().map(|m| m.recipient.as_deref().unwrap()).collect();
            assert_eq!(who, if makes_work { of_work } else { of_none }, "{state}: finding {k} {to:?}");
            if let Some(m) = told.iter().find(|m| m.recipient.as_deref() == Some("teamlead")) {
                let next = match to {
                    Rejected => "\nNo work is needed for it;",
                    Deferred => "\nLeave it for now,",
                    _ if state == "working" => "\nNext: make a task for it with `workriver task add`, this finding its `--cause`, and assign it.",
                    _ => "\nNext: the manager was told too, for your team had finished when the user decided this. Add no task for it before the intent is open again; once it is, make one with `workriver task add`, this finding its `--cause`, and assign it, unless the manager put the work elsewhere.",
                };
                assert!(m.text.contains(next), "{state}: finding {k} {to:?}: {next}\n--\n{}", m.text);
            }
            let Some(m) = told.iter().find(|m| m.recipient.as_deref() == Some("manager")) else { continue };
            assert_eq!((m.author.as_str(), m.record.as_deref()), ("system", Some(f[k].as_str())));
            // What it names, where to read it, and the ways on; the user's own words last.
            for part in [f[k].as_str(), review.as_str(), t.intent.as_str(), "workriver task show", &format!("workriver intent start-again {} --reopen", t.intent), "with `--machine MACHINE` if its machine was removed", "workriver todo add"] {
                assert!(m.text.contains(part), "{state}: {part}\n--\n{}", m.text);
            }
            assert!(words.is_none_or(|n| m.text.ends_with(&format!("\n\n{n}"))), "{}", m.text);
            if k == 2 {
                assert!(m.text.contains("it was accepted") && m.text.contains(&format!("{fix} (delivered)")), "{}", m.text);
            }
            w.n.b.read(|v| {
                let scope = workriver::access::chat::scope(&w.mc.principal(v)?)?;
                assert_eq!(w.n.chat.full(v, &scope, m.id.clone())?.text, m.text);
                Ok::<_, Error>(())
            }).unwrap();
            assert!(task_of(&w, &w.mc, &review).unwrap().findings.iter().any(|x| x.id == f[k]), "the manager reads what it names");
        }
        if state == "finished, its teamlead open" {
            let add = || w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], ..w.new_task(&t, Kind::Research, "more") });
            assert_eq!(add().unwrap_err().code(), "work.team_not_working");
            w.work().reopen(&w.mc, &t.intent, None).unwrap();
            w.work().reopen_line(&t.tl, &w.own_line(&t)).unwrap();
            add().unwrap();
        }
        if state == "its machine removed" {
            invalid(w.work().reopen(&w.mc, &t.intent, None), "was removed");
            w.work().reopen(&w.mc, &t.intent, Some(&mid(B))).unwrap();
        }
    }
}

/// Findings put off, as the present version has them (its `deferred_batches`): several done
/// together are told the teamlead once and `scheduled`, and are `done` when a task they caused
/// is delivered; or one is dropped, with its reason. All the user's alone (W37).
#[test]
fn w37_findings_put_off_are_done_together_or_dropped_by_the_user() {
    let w = World::new();
    let t = w.team("one");
    let (first, f, rc) = found(&w, &t, &[Level::P1, Level::P2, Level::P3]);
    let (second, g, _) = found(&w, &t, &[Level::P2]);
    let row = |id: &FindingId| w.n.b.read(|v| work::show_finding(w.n.b, v, &w.user, id)).unwrap();
    let state = |id: &FindingId| row(id).state;
    let off = |c: &Calling, id: &FindingId| w.work().decide(c, id, FindingState::Deferred, Some("later")).unwrap();
    let together = |c: &Calling, of: &[&FindingId]| w.work().together(c, &of.iter().map(|f| (*f).clone()).collect::<Vec<_>>());
    let refused = |of: &[&FindingId], why: &str| invalid(together(&w.user, of), why);
    let drop = |c: &Calling, of: &[&FindingId], why: &str| w.work().drop_findings(c, &of.iter().map(|f| (*f).clone()).collect::<Vec<_>>(), why);
    let told = || w.n.posted("intent_ended").into_iter().filter(|m| m.text.contains("put off")).collect::<Vec<_>>();
    for (c, id) in [(&t.tl, &f[0]), (&w.user, &f[1]), (&t.tl, &g[0])] {
        off(c, id);
    }
    // Nobody else: not the teamlead that put one off, its reviewer or the manager.
    for c in [&t.tl, &rc, &w.mc] {
        not_allowed(together(c, &[&f[0]]));
        not_allowed(drop(c, &[&f[0]], "mine"));
    }
    invalid(together(&w.user, &[]), "at least one finding");
    invalid(together(&w.user, &[&f[0], &f[2]]), "not deferred");
    assert_eq!((state(&f[0]), told().len()), (FindingState::Deferred, 0), "none of a part of them");
    let other = w.team("two");
    let (_, foreign, _) = found(&w, &other, &[Level::P1, Level::P2]);
    foreign.iter().for_each(|id| off(&other.tl, id));
    invalid(together(&w.user, &[&f[0], &foreign[0]]), "of one intent");
    // Picked together: whose decision it was stays; one message, in the intent's channel.
    assert!(together(&w.user, &[&f[0], &g[0], &f[0]]).unwrap());
    assert_eq!((state(&f[0]), state(&g[0]), state(&f[1])), (FindingState::Scheduled, FindingState::Scheduled, FindingState::Deferred));
    assert_eq!((row(&f[0]).decided_by, row(&f[0]).decided_note.as_deref()), (Some(By::Agent(t.lead.id.clone())), Some("later")));
    let m = told();
    assert_eq!((m.len(), m[0].author.as_str(), m[0].recipient.as_deref(), m[0].root.clone()), (1, "system", Some("teamlead"), None));
    for part in [format!("P1-1 {} of task {first}", f[0]), format!("P2-1 {} of task {second}", g[0]), format!("--cause {} --cause {}", f[0], g[0])] {
        assert!(m[0].text.contains(&part), "{part}\n--\n{}", m[0].text);
    }
    // Sent again after a lost answer, it is no change; decided it is no longer.
    assert!(!together(&w.user, &[&f[0], &g[0]]).unwrap());
    assert_eq!(told().len(), 1);
    // Each scheduled apart, they were never sent together: of two intents that is refused.
    assert!(together(&w.user, &[&foreign[0]]).unwrap());
    refused(&[&f[0], &foreign[0]], "of one intent");
    for c in [&w.user, &t.tl] {
        invalid(w.work().decide(c, &f[0], FindingState::Rejected, Some("no")), if std::ptr::eq(c, &w.user) { "no longer changed" } else { "not open" });
    }
    // One task for both; started it changes nothing, delivered they are done.
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone(), g[0].clone()], ..w.new_task(&t, Kind::Design, "fix") }).unwrap();
    let _ = w.work().assign(&t.tl, &fix, &worker.id).unwrap();
    w.work().start_task(&wc, &fix).unwrap();
    assert_eq!(state(&f[0]), FindingState::Scheduled);
    w.work().deliver(&wc, &fix, &note("both")).unwrap();
    assert_eq!((state(&f[0]), state(&g[0]), row(&f[0]).decided_note.as_deref()), (FindingState::Done, FindingState::Done, Some("later")));
    invalid(drop(&w.user, &[&f[0]], "x"), "only deferred or scheduled");
    // An accepted one a delivered task answers stays accepted.
    w.work().decide(&w.user, &f[2], FindingState::Accepted, None).unwrap();
    let again = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[2].clone()], ..w.new_task(&t, Kind::Design, "again") }).unwrap();
    let _ = w.work().assign(&t.tl, &again, &worker.id).unwrap();
    w.work().start_task(&wc, &again).unwrap();
    w.work().deliver(&wc, &again, &note("it")).unwrap();
    assert_eq!(state(&f[2]), FindingState::Accepted);
    // Dropped, deferred or scheduled: with its reason, which is its note, and what it was.
    for why in ["", " \u{200b}"] {
        invalid(drop(&w.user, &[&f[1]], why), "needs a reason");
    }
    together(&w.user, &[&f[1]]).unwrap();
    let late = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[1].clone()], ..w.new_task(&t, Kind::Implement, "late") }).unwrap();
    w.work().drop_task(&t.tl, &late, "not needed").unwrap();
    assert_eq!(state(&f[1]), FindingState::Scheduled, "a dropped task leaves it to be done");
    for _ in 0..2 {
        drop(&w.user, &[&f[1]], "obsolete ").unwrap();
    }
    let d = row(&f[1]);
    assert_eq!((d.state, d.decided_by, d.decided_note.as_deref(), d.decided_before), (FindingState::Dropped, Some(By::Human), Some("obsolete"), Some(FindingState::Scheduled)));
    invalid(drop(&w.user, &[&f[1]], "another"), "only deferred or scheduled");
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[1].clone()], ..w.new_task(&t, Kind::Implement, "no") }), "not accepted");
    // An intent that ended has nobody to do them; they may still be dropped.
    w.work().abandon(&w.user, &other.intent, None).unwrap();
    refused(&[&foreign[1]], "not under way");
    drop(&w.user, &[&foreign[1]], "gone").unwrap();
}

/// A drop's reason is kept with each finding: refused, none of them dropped, when all of it
/// together passes what one command may add; then the review could no longer be read.
#[test]
fn w37_a_reason_for_many_findings_must_fit_with_each() {
    let w = World::new();
    let t = w.team("one");
    let (_, f, _) = found(&w, &t, &[Level::P3; 6]);
    let state = || f.iter().map(|id| w.n.b.read(|v| work::show_finding(w.n.b, v, &w.user, id)).unwrap()).map(|f| (f.state, f.decided_note.map(|n| n.len()))).collect::<Vec<_>>();
    for id in &f {
        w.work().decide(&w.user, id, FindingState::Deferred, None).unwrap();
    }
    let before = state();
    // Twice each, picked twice they are still six.
    let twice: Vec<FindingId> = f.iter().chain(&f).cloned().collect();
    let most = (work::TEXTS_MOST / 6) - 2;
    for reason in ["x".repeat(900 * 1024), "x".repeat(most + 1), "\"".repeat(most / 2 + 1)] {
        invalid(w.work().drop_findings(&w.user, &twice, &reason), "a reason for 6 findings");
        assert_eq!(state(), before);
    }
    w.work().drop_findings(&w.user, &twice, &"x".repeat(most)).unwrap();
    assert_eq!(state(), vec![(FindingState::Dropped, Some(most)); 6]);
}

/// Many findings put off of one review, of an intent with a long goal: neither the list nor an
/// act on them holds the goal or the review's text once for each.
#[test]
fn w37_many_findings_of_one_review_hold_its_intent_once() {
    const LONG: usize = 900 * 1024;
    let w = World::new();
    let t = w.team("one");
    let (review, f, _) = found(&w, &t, &[Level::P3; 60]);
    for id in &f {
        w.work().decide(&w.user, id, FindingState::Deferred, None).unwrap();
    }
    for (sql, id) in [("UPDATE intent SET title = ?2 WHERE id = ?1", t.intent.as_str()), ("UPDATE intent SET goal = ?2 WHERE id = ?1", t.intent.as_str()), ("UPDATE task SET text = ?2 WHERE id = ?1", review.as_str())] {
        assert_eq!(w.n.raw().execute(sql, [id, "x".repeat(LONG).as_str()]).unwrap(), 1);
    }
    let within = |what: &str, most: usize, f: &dyn Fn()| {
        let held = held::most(f);
        assert!(held < most * LONG, "{what}: {held} bytes at once");
    };
    // The measure sees what it is to see.
    assert!(held::most(&|| drop(vec!["x".repeat(LONG); 8])) >= 8 * LONG);
    within("the list", 8, &|| {
        let (rows, of) = w.n.b.read(|v| workriver::views::put_off::put_off(w.n.b, v, &w.user, &w.project)).unwrap();
        assert_eq!((rows.len(), of.len(), of[0].intent.no), (60, 1, 1));
    });
    within("done together", 8, &|| assert!(w.work().together(&w.user, &f).unwrap()));
    within("dropped", 8, &|| w.work().drop_findings(&w.user, &f, "over").unwrap());
}

/// The most bytes the test's own thread holds at once while something runs.
mod held {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local!(static HELD: Cell<(isize, isize)> = const { Cell::new((0, 0)) });

    fn add(n: isize) {
        let _ = HELD.try_with(|h| {
            let now = h.get().0 + n;
            h.set((now, h.get().1.max(now)));
        });
    }

    struct Counted;
    // SAFETY: every call is the system allocator's own; the count allocates nothing.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            add(l.size() as isize);
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            add(-(l.size() as isize));
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static COUNTED: Counted = Counted;

    pub fn most(f: &dyn Fn()) -> usize {
        HELD.with(|h| h.set((0, 0)));
        f();
        HELD.with(|h| h.get().1) as usize
    }
}

/// One task for several findings, of several reviews: kept in the order given, once each, and
/// named by each of them; one that may not lead to work refuses them all.
#[test]
fn t5_a_task_answers_several_findings_of_several_reviews() {
    let w = World::new();
    let t = w.team("one");
    let ((first, f, _), (second, g, _)) = (found(&w, &t, &[Level::P1, Level::P2]), found(&w, &t, &[Level::P1]));
    for x in [&f[0], &g[0]] {
        w.work().decide(&t.tl, x, FindingState::Accepted, Some("real")).unwrap();
    }
    let add = |causes: Vec<FindingId>| w.work().add_task(&t.tl, &t.intent, &NewTask { causes, ..w.new_task(&t, Kind::Implement, "fix") });
    let tasks = || w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &t.intent)).unwrap().len();
    let before = tasks();
    invalid(add(vec![g[0].clone(), f[1].clone()]), "not accepted");
    let other = w.team("two");
    let (_, foreign, _) = found(&w, &other, &[Level::P1]);
    w.work().decide(&other.tl, &foreign[0], FindingState::Accepted, Some("real")).unwrap();
    invalid(add(vec![g[0].clone(), foreign[0].clone()]), "another intent");
    assert_eq!(tasks(), before, "none is made of a part of them");
    let fix = add(vec![g[0].clone(), f[0].clone(), g[0].clone()]).unwrap();
    assert_eq!(task_of(&w, &w.user, &fix).unwrap().task.causes, [g[0].clone(), f[0].clone()]);
    for (review, of) in [(&first, &f[0]), (&second, &g[0])] {
        let d = task_of(&w, &w.user, review).unwrap();
        assert_eq!(w.n.b.read(|v| work::led_to(w.n.b, v, &d)).unwrap().get(of), Some(&vec![fix.clone()]));
    }
    // Decided otherwise by the user: the one task is named.
    w.work().decide(&w.user, &g[0], FindingState::Rejected, None).unwrap();
    assert!(w.n.posted("finding_decided")[0].text.contains(&format!("{fix} (todo)")));
}

/// What the teamlead was told of edits of its intent, each message whole.
fn told_of_edits(w: &World, id: &IntentId) -> Vec<String> {
    let edits = |m: &node::stand::Msg| m.record.as_deref() == Some(id.as_str()) && m.text.contains(" changed this intent's ");
    w.n.messages().into_iter().filter(edits).map(|m| {
        assert_eq!((m.author.as_str(), m.recipient.as_deref(), m.root), ("system", Some("teamlead"), None));
        m.text
    }).collect()
}

const USER_CHANGED: &str = "The user changed this intent's title, goal or brief. Run `workriver brief` to read them as they are now, and adjust the work.";
const MANAGER_CHANGED: &str = "The manager changed this intent's title, goal or brief. Run `workriver brief` to read them as they are now, and adjust the work.";

/// W9: a team works from its intent's title, goal and brief, so its teamlead hears of an edit
/// that changed one of them, whoever made it.
#[test]
fn w9_the_teamlead_is_told_of_each_change_and_by_whom() {
    let w = World::new();
    let id = w.team("one").intent;
    let all = IntentEdit { title: Some("a title".into()), goal: Some("a goal".into()), brief: Some("a brief".into()), ..IntentEdit::default() };
    let mut said = Vec::new();
    for (c, says) in [(&w.user, USER_CHANGED), (&w.mc, MANAGER_CHANGED)] {
        let new = |what: &str| Some(format!("{what}, by {says}"));
        for edit in [
            IntentEdit { title: new("title"), ..IntentEdit::default() },
            IntentEdit { goal: new("goal"), ..IntentEdit::default() },
            IntentEdit { brief: new("brief"), ..IntentEdit::default() },
            // Three changes of one edit are told once.
            all.clone(),
        ] {
            w.work().edit_intent(c, &id, &edit).unwrap();
            said.push(says.to_string());
            assert_eq!(told_of_edits(&w, &id), said, "{edit:?}");
        }
    }
    let i = intent_of(&w, &id);
    assert_eq!((i.title.as_str(), i.goal.as_str(), i.brief.as_deref()), ("a title", "a goal", Some("a brief")));
}

#[test]
fn w9_an_edit_that_changes_nothing_the_team_works_from_is_not_told() {
    let w = World::new();
    let id = w.team("one").intent;
    let was = intent_of(&w, &id);
    assert_eq!(was.brief, None);
    let same = IntentEdit { title: Some(was.title), goal: Some(was.goal), ..IntentEdit::default() };
    for edit in [
        IntentEdit::default(),
        same.clone(),
        IntentEdit { size: Some(Some(projects::Size::S)), ..same },
        // No brief, and an empty one.
        IntentEdit { brief: Some(String::new()), ..IntentEdit::default() },
    ] {
        for c in [&w.user, &w.mc] {
            w.work().edit_intent(c, &id, &edit).unwrap();
            assert_eq!(told_of_edits(&w, &id), [""; 0], "{edit:?}");
        }
    }
    // A draft has no team: it reads its intent when it starts.
    let draft = w.intent("two");
    w.work().edit_intent(&w.user, &draft, &IntentEdit { goal: Some("another".into()), ..IntentEdit::default() }).unwrap();
    w.work().delegate(&w.mc, &draft, &w.n.me, None, Some("rules")).unwrap();
    assert_eq!(told_of_edits(&w, &draft), [""; 0]);
}

/// One edit is one message, with who decides the findings too; and as that notice, it is written
/// whatever became of the teamlead, and waits for it.
#[test]
fn w9_an_edit_is_told_as_who_decides_the_findings_is() {
    let states: [(&str, fn(&World, &AgentId)); 4] = [
        ("running", |_, _| ()),
        ("stopped", |w, lead| w.n.set_life(lead, "stopped", false)),
        ("closed", |w, lead| w.n.set_life(lead, "closed", false)),
        ("closed by the user", |w, lead| w.n.set_life(lead, "closed", true)),
    ];
    for team in [|w: &World| w.team("one"), finished] {
        for (state, set) in &states {
            let w = World::new();
            let t = team(&w);
            set(&w, &t.lead.id);
            let edit = IntentEdit { goal: Some("another".into()), findings: Some(work::Decider::User), ..IntentEdit::default() };
            w.work().edit_intent(&w.user, &t.intent, &edit).unwrap();
            let told = told_of_edits(&w, &t.intent);
            assert_eq!(told.len(), 1, "{state}");
            assert!(told[0].starts_with("The user now decides the findings of this intent") && told[0].ends_with(&format!("\n\n{USER_CHANGED}")), "{state}: {}", told[0]);
            let waits: i64 = w.n.raw().query_row("SELECT count(*) FROM delivery d JOIN message m ON m.id = d.thing_id WHERE m.text = ?1 AND d.state = 'waiting'", [&told[0]], |r| r.get(0)).unwrap();
            assert_eq!(waits, 1, "{state}");
        }
    }
}

/// Whose an intent's findings are to decide is the user's alone to say, and it holds.
#[test]
fn the_user_alone_says_who_decides_an_intents_findings() {
    let w = World::new();
    let t = w.team("one");
    let (_, f, _) = found(&w, &t, &[Level::P1]);
    let set = |c, findings| w.work().edit_intent(c, &t.intent, &IntentEdit { findings: Some(findings), ..IntentEdit::default() });
    let told = || w.n.posted("intent_ended").into_iter().filter(|m| m.text.contains("findings of this intent")).map(|m| (m.author, m.recipient, m.text)).collect::<Vec<_>>();
    // Told to the teamlead, once for each change.
    for _ in 0..2 {
        set(&w.user, work::Decider::User).unwrap();
        let m = told();
        assert_eq!((m.len(), m[0].0.as_str(), m[0].1.as_deref()), (1, "system", Some("teamlead")));
        assert!(m[0].2.starts_with("The user now decides the findings of this intent"), "{}", m[0].2);
    }
    invalid(set(&w.mc, work::Decider::Teamlead), "only the user says who decides");
    not_allowed(set(&t.tl, work::Decider::Teamlead));
    // The manager's other edits leave it as it is.
    w.work().edit_intent(&w.mc, &t.intent, &IntentEdit { brief: Some("b".into()), ..IntentEdit::default() }).unwrap();
    invalid(w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("real")), "the user's to decide");
    w.work().decide(&w.user, &f[0], FindingState::Accepted, None).unwrap();
    let (_, g, _) = found(&w, &t, &[Level::P1]);
    set(&w.user, work::Decider::Teamlead).unwrap();
    w.work().decide(&t.tl, &g[0], FindingState::Accepted, Some("real")).unwrap();
    assert!(told()[1].2.starts_with("You decide the findings of this intent again"), "{}", told()[1].2);
}

#[test]
fn a_blind_review_reaches_its_own_task_and_thread_only() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let implement = w.delivered(&t, Kind::Implement, None, &worker.id, &wc, None);
    // A blind review is given only to a worker made for it (T6a); T6 refuses it.
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..w.new_task(&t, Kind::Review, "blind review") }).unwrap();
    invalid(w.work().assign(&t.tl, &blind, &worker.id), "only to a worker made for it");
    let (reviewer, rc) = w.blind_worker(&t, &blind, &model("claude", None));
    // Bound now, the reviewer is a blind worker (its own row says so).
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::BlindWorker);
    // It has its one task: another blind review or an ordinary task is refused.
    let another = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "another") }).unwrap();
    invalid(w.work().assign(&t.tl, &another, &reviewer.id), "only to a worker made for it");
    let ordinary = w.task(&t, Kind::Research, None);
    invalid(w.work().assign(&t.tl, &ordinary, &reviewer.id), "it has its one task");
    // R8: a list returns that one task; another task is refused.
    let seen = w.n.b.read(|v| work::tasks(w.n.b, v, &rc, &t.intent)).unwrap();
    assert_eq!(seen.iter().map(|d| d.task.id.clone()).collect::<Vec<_>>(), vec![blind.clone()]);
    let row = serde_json::to_value(workriver::http::wire::work::TaskRow::from(&seen[0])).unwrap();
    assert!(row.get("review_of").is_none());
    not_allowed(task_of(&w, &rc, &implement));
    // What it wrote itself, whole; the teamlead's evidence on it, not.
    let _ = w.work().start_task(&rc, &blind).unwrap();
    w.work().add_evidence(&rc, &blind, "read the diff", "two problems", None).unwrap();
    w.work().add_evidence(&t.tl, &blind, "the teamlead's", "x", None).unwrap();
    let mine = task_of(&w, &rc, &blind).unwrap();
    assert_eq!(mine.evidence.iter().map(|e| e.command.as_str()).collect::<Vec<_>>(), vec!["read the diff"]);
    assert_eq!(mine.task.reviews.as_ref(), Some(&implement));
    let _ = w.work().deliver(&rc, &blind, &Delivery { reviewed_sha: Some(sha("abc")), ..note("done") }).unwrap();
    // After delivering, still a blind worker: the same answers (permissions.md 2).
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::BlindWorker);
    not_allowed(task_of(&w, &rc, &implement));
}

#[test]
fn x13_adding_one_program_leaves_the_other_row_intact() {
    let w = World::new();
    let rows = || w.n.b.read(|v| workriver::agents::harnesses(w.n.b, v, &w.user, &w.n.me)).unwrap();
    w.installed(&["codex"]);
    let before = rows().pop().unwrap();
    w.installed(&["claude"]);
    let after = rows();
    assert!(after.iter().any(|h| h.harness == "claude"));
    assert!(after.contains(&before), "{after:?}");
}

#[test]
fn a_worker_claim_reserves_the_name_in_just_its_intent() {
    let w = World::new();
    let (one, two) = (w.team("one"), w.team("two"));
    w.installed(&["codex"]);
    let row = workriver::access::rows().iter().find(|r| r.id == "T14").unwrap();
    let claim = |t: &node::world::Team, name: &str| {
        let new = NewWorker { name: name.into(), harness: "codex".into(), model: None, dir: None };
        w.n.b.write(|u| workriver::agents::claim_worker(w.n.b, u, &w.n.me, row, &w.project, &t.intent, &new, &t.lead.id, None))
    };
    invalid(claim(&one, "teamlead"), "and not workriver, user, you, human, manager, teamlead, ");
    let id = claim(&one, "builder").unwrap();
    invalid(claim(&one, "builder"), "is taken");
    claim(&two, "builder").unwrap();
    w.n.set_life(&id, "closed", false);
    invalid(claim(&one, "builder"), "is taken");
}

#[test]
fn t6a_makes_a_blind_reviews_worker_and_gives_it_the_review_in_one_unit() {
    let w = World::new();
    let t = w.team("one");
    w.installed(&["claude"]);
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let implement = w.delivered(&t, Kind::Implement, None, &worker.id, &wc, None);
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..w.new_task(&t, Kind::Review, "blind review") }).unwrap();
    let new = NewWorker { name: "reviewer".into(), harness: "claude".into(), model: Some("opus".into()), dir: None };
    // Refused for every principal but its intent's teamlead.
    let u = w.team("two");
    for c in [&w.user, &w.mc, &wc, &u.tl] {
        not_allowed(w.work().assign_new(c, &blind, &new));
    }
    // Only a blind review, never another task: an ordinary review, an implement task.
    let open = w.work().add_task(&t.tl, &t.intent, &NewTask { reviews: Some(implement.clone()), ..w.new_task(&t, Kind::Review, "open review") }).unwrap();
    invalid(w.work().assign_new(&t.tl, &open, &new), "not a blind task waiting for its worker");
    invalid(w.work().assign_new(&t.tl, &w.task(&t, Kind::Implement, None), &new), "not a blind task waiting for its worker");
    // A harness not installed here: refused with the list of what is; no agent row, the
    // review unassigned (one unit).
    let before = w.n.b.read(|v| workriver::agents::facts_of(w.n.b, v, &t.intent)).unwrap().len();
    invalid(w.work().assign_new(&t.tl, &blind, &NewWorker { harness: "gemini".into(), ..new.clone() }), "available: claude");
    assert_eq!(w.n.b.read(|v| workriver::agents::facts_of(w.n.b, v, &t.intent)).unwrap().len(), before, "no agent row");
    assert_eq!(task_of(&w, &t.tl, &blind).unwrap().task.agent, None, "the review unassigned");
    // A name taken in the intent.
    let taken = w.n.facts_of(&worker.id).agent;
    let name = w.n.row_of(&taken.id).name;
    invalid(w.work().assign_new(&t.tl, &blind, &NewWorker { name, ..new.clone() }), "is taken");
    // Made: a worker of the intent, made for this review from its first write, starting; the
    // review its; "assigned to you" in its thread, to it.
    let made = w.work().assign_new(&t.tl, &blind, &new).unwrap();
    let row = w.n.row_of(&made);
    assert_eq!((row.role(), row.intent(), row.blind.as_ref(), row.state), (Role::Worker, Some(&t.intent), Some(&blind), workriver::agents::AgentState::Starting));
    let start = row.start.clone().expect("a worker is made started");
    assert_eq!((start.harness.as_str(), start.model.as_deref(), start.started_by), ("claude", Some("opus"), workriver::agents::By::Agent { agent: t.lead.id.clone() }));
    let d = task_of(&w, &t.tl, &blind).unwrap();
    assert_eq!(d.task.agent.as_ref(), Some(&made));
    let assigned = w.n.posted("assigned");
    let last = assigned.last().unwrap();
    assert_eq!((last.root.as_ref(), last.recipient.as_deref()), (Some(&d.task.thread_root), Some(made.as_str())));
    // Bound, it is a blind worker.
    let rc = w.n.caller_of(&w.n.stand_agent(&made));
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::BlindWorker);
    // Once assigned the review keeps that worker, even closed.
    w.n.set_life(&made, "closed", false);
    invalid(w.work().assign_new(&t.tl, &blind, &NewWorker { name: "again".into(), ..new.clone() }), "not a blind task waiting for its worker");
}

/// data.md 2 (services.md 11.3 step 1): the stand's claims of a teamlead (X1) and of a blind
/// review's worker (T6a) take the agent's machine from the intent's delegation, not from the
/// machine that makes them.
#[test]
fn the_stands_claims_take_the_agents_machine_from_the_intent() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let implement = w.delivered(&t, Kind::Implement, None, &worker.id, &wc, None);
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement), ..w.new_task(&t, Kind::Review, "blind review") }).unwrap();
    let there = mid(B);
    w.n.raw().execute("UPDATE intent SET machine_id = ?1 WHERE id = ?2", [there.as_str(), t.intent.as_str()]).unwrap();
    // Claude installed on B alone, as B would have synced it.
    w.installed(&["claude"]);
    node::store::move_harness(&w.n.raw(), "claude", w.n.me.as_str(), there.as_str());
    // A teamlead never started, of an intent delegated to B: its first start writes B.
    let other = w.intent("two");
    w.n.raw().execute("UPDATE intent SET machine_id = ?1 WHERE id = ?2", [there.as_str(), other.as_str()]).unwrap();
    let lead = w.n.b.write(|u| w.n.others.claim_teamlead(u, &w.project, &other, &model("codex", None))).unwrap();
    assert_eq!(w.n.row_of(&lead).machine, Some(there.clone()), "the teamlead runs where its intent is delegated");
    let row = workriver::access::rows().iter().find(|r| r.id == "T6a").unwrap();
    let new = NewWorker { name: "reviewer".into(), harness: "claude".into(), model: None, dir: None };
    let made = w.n.b.write(|u| w.n.others.claim_worker(u, row, &w.project, &t.intent, &new, &t.lead.id, &blind)).unwrap();
    assert_eq!(w.n.row_of(&made).machine, Some(there), "the blind worker runs where its intent is delegated");
}

// --- gates (X17, X5's part) ---

#[test]
fn x17_a_gate_waits_when_its_predecessors_are_delivered_and_x5_answers_it() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let before = w.task(&t, Kind::Implement, None);
    let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![before.clone()], ..w.new_task(&t, Kind::Gate, "try it") }).unwrap();
    // Its predecessor not delivered: it stays `todo`.
    w.pass();
    assert_eq!(task_of(&w, &w.user, &gate).unwrap().task.state, TaskState::Todo);
    let _ = w.work().assign(&t.tl, &before, &worker.id).unwrap();
    let _ = w.work().start_task(&wc, &before).unwrap();
    let _ = w.work().deliver(&wc, &before, &note("done")).unwrap();
    // Delivered: the next pass makes it wait, and a pass again posts nothing more.
    w.pass();
    w.pass();
    let posted = w.n.posted("gate_waits");
    assert_eq!((posted.len(), posted[0].recipient.as_deref()), (1, None));
    assert_eq!(task_of(&w, &w.user, &gate).unwrap().task.state, TaskState::Waiting);
    // W26's part in `work`, in the unit `inputs` opens: waiting → answered, with the answer;
    // a second answer is not accepted and leaves the first.
    let answer = InputId::new();
    assert_eq!(w.n.b.write(|u| w.work().answer_gate(u, &gate, &Verdict::Done(None), &answer)).unwrap().map(|_| ()), Ok(()));
    let d = task_of(&w, &w.user, &gate).unwrap();
    assert_eq!((d.task.state, d.task.result, d.task.answer), (TaskState::Answered, Some(GateResult::Done), Some(answer.clone())));
    let again = w.n.b.write(|u| w.work().answer_gate(u, &gate, &Verdict::Problem("no".into()), &InputId::new())).unwrap();
    assert_eq!(again.unwrap_err(), GateRefusal::AlreadyAnswered);
    let d = task_of(&w, &w.user, &gate).unwrap();
    assert_eq!((d.task.result, d.task.answer), (Some(GateResult::Done), Some(answer)));
}

#[test]
fn a_gate_whose_predecessor_was_dropped_does_not_wait_and_shows_it() {
    let w = World::new();
    let t = w.team("one");
    let before = w.task(&t, Kind::Implement, None);
    let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![before.clone()], ..w.new_task(&t, Kind::Gate, "try it") }).unwrap();
    w.work().drop_task(&t.tl, &before, "not needed").unwrap();
    w.pass();
    let d = task_of(&w, &t.tl, &gate).unwrap();
    assert_eq!((d.task.state, d.predecessor_dropped), (TaskState::Todo, true));
    // The teamlead may drop a gate.
    w.work().drop_task(&t.tl, &gate, "not needed").unwrap();
}

// --- team finish (T1) and the fence ---

/// A team with everything settled, ready to finish: a delivered task, a closed line.
fn settled(w: &World) -> node::world::Team {
    let t = w.team("one");
    let task = w.task(&t, Kind::Research, None);
    let _ = w.work().start_task(&t.tl, &task).unwrap();
    let _ = w.work().deliver(&t.tl, &task, &note("done")).unwrap();
    let _ = w.work().close_line(&t.tl, &w.own_line(&t), "the line's handoff").unwrap();
    t
}

#[test]
fn t1_team_finish_is_refused_until_everything_is_settled() {
    let w = World::new();
    let t = settled(&w);
    invalid(w.work().finish_team(&t.tl, &t.intent, ""), "handoff is empty");
    // An open task; a waiting gate.
    let open = w.task(&t, Kind::Implement, None);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Todo");
    w.work().drop_task(&t.tl, &open, "not needed").unwrap();
    let gate = w.task(&t, Kind::Gate, None);
    w.pass();
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Waiting");
    w.work().drop_task(&t.tl, &gate, "not needed").unwrap();
    // An open line.
    let line = w.line(&t, &w.remote);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "is open");
    w.work().drop_line(&t.tl, &line, "not needed").unwrap();
    // Two pending requests of the teamlead: the finish waits until neither needs the user's answer.
    w.n.ask(&t.lead.id, 1);
    w.n.ask(&t.lead.id, 2);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "pending");
    w.n.settle(&t.lead.id, 1);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "pending");
    w.n.settle(&t.lead.id, 2);
    // A live worker; a launch under way.
    let (worker, _) = w.worker(&t, &model("codex", None));
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "not closed");
    w.n.set_life(&worker.id, "starting", false);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Starting");
    w.n.set_life(&worker.id, "closed", false);
    // A merge request with no result and not withdrawn.
    let code = w.line(&t, &w.remote);
    let _ = w.work().close_line(&t.tl, &code, "h").unwrap();
    w.merges_need(MergeYes::None);
    let request = w.merges().request(&t.tl, &code, "feat/x", &sha("c0ffee")).unwrap();
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "merge request");
    w.merges().withdraw(&t.tl, &request).unwrap();
    // Only the teamlead.
    not_allowed(w.work().finish_team(&w.mc, &t.intent, "h"));
    not_allowed(w.work().finish_team(&w.user, &t.intent, "h"));
    let msg = w.work().finish_team(&t.tl, &t.intent, "what the team did").unwrap();
    let posted = w.n.posted("team_finished");
    assert_eq!((posted.len(), &posted[0].id, posted[0].recipient.as_deref(), posted[0].root.as_ref()), (1, &msg, Some("manager"), None));
    let team = team_of(&w, &t.intent).unwrap();
    assert_eq!((team.state, team.handoff), (TeamState::Finished, Some(msg)));
}

#[test]
fn after_team_finish_everything_that_adds_work_is_fenced() {
    let w = World::new();
    let t = settled(&w);
    let (worker, _) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let code = w.line(&t, &w.remote);
    let _ = w.work().close_line(&t.tl, &code, "h").unwrap();
    w.work().drop_task(&t.tl, &task, "not needed").unwrap();
    let todo = w.task(&t, Kind::Research, None);
    w.work().drop_task(&t.tl, &todo, "not needed").unwrap();
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    w.work().drop_task(&t.tl, &review, "not needed").unwrap();
    w.n.set_life(&worker.id, "closed", false);
    let _ = w.work().finish_team(&t.tl, &t.intent, "done").unwrap();
    invalid(w.work().add_task(&t.tl, &t.intent, &w.new_task(&t, Kind::Implement, "late")), "not working");
    invalid(w.work().add_line(&t.tl, &t.intent, &new_line(&w.remote, "feat/late")), "not working");
    invalid(w.work().reopen_line(&t.tl, &code), "not working");
    invalid(w.work().assign(&t.tl, &todo, &worker.id), "not working");
    w.installed(&["codex"]);
    invalid(w.work().assign_new(&t.tl, &review, &NewWorker { name: "late".into(), harness: "codex".into(), model: None, dir: None }), "not working");
    invalid(w.work().start_task(&t.tl, &todo), "not working");
    invalid(w.merges().request(&t.tl, &code, "feat/x", &sha("c0ffee")), "not working");
    invalid(w.work().finish_team(&t.tl, &t.intent, "again"), "not working");
    // Nothing starts a finished team again.
    w.n.set_life(&t.lead.id, "stopped", false);
    let generation = w.n.row_of(&t.lead.id).generation;
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), generation, Life::Stopped)]);
}

#[test]
fn a_finish_and_a_launch_one_wins_in_either_order() {
    // The launch first: its row is written `starting` before it spawns, and refuses the finish.
    let w = World::new();
    let t = settled(&w);
    let (worker, _) = w.worker(&t, &model("codex", None));
    w.n.set_life(&worker.id, "starting", false);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "not closed");
    // The finish first: the fence refuses what adds work after it.
    let w = World::new();
    let t = settled(&w);
    let _ = w.work().finish_team(&t.tl, &t.intent, "h").unwrap();
    invalid(w.work().add_task(&t.tl, &t.intent, &w.new_task(&t, Kind::Implement, "x")), "not working");
}

// --- intent done (W17) ---

#[test]
fn w17_intent_done_needs_the_finished_team_every_agent_closed_and_no_approval() {
    let w = World::new();
    let t = settled(&w);
    not_allowed(w.work().done(&t.tl, &t.intent, None));
    invalid(w.work().done(&w.mc, &t.intent, None), "has not finished");
    let _ = w.work().finish_team(&t.tl, &t.intent, "done").unwrap();
    // An agent not closed; a request it asked after the finish, by a turn still running.
    w.n.set_life(&t.lead.id, "running", false);
    invalid(w.work().done(&w.mc, &t.intent, None), "not closed");
    w.n.ask(&t.lead.id, 1);
    w.n.set_life(&t.lead.id, "closed", false);
    invalid(w.work().done(&w.mc, &t.intent, None), "pending");
    w.n.settle(&t.lead.id, 1);
    w.work().done(&w.mc, &t.intent, Some("shipped")).unwrap();
    assert_eq!(intent_of(&w, &t.intent).state, IntentState::Done);
    invalid(w.work().done(&w.mc, &t.intent, None), "not delegated");
    // A draft is never done, only abandoned.
    let draft = w.intent("draft");
    invalid(w.work().done(&w.user, &draft, None), "not delegated");
}

// --- W13 with --reopen: more work in an intent whose team has finished ---

/// A team that has finished; its teamlead is still open.
fn finished(w: &World) -> node::world::Team {
    let t = settled(w);
    let _ = w.work().finish_team(&t.tl, &t.intent, "what the first round did").unwrap();
    t
}

/// The user's close of the teamlead, written and not accounted for.
fn closing(w: &World, lead: &AgentId) {
    let g = w.n.row_of(lead).generation;
    w.n.b.write(|u| workriver::agents::close_by_user(w.n.b, u, workriver::ids::ThingId::new(), lead, g)).unwrap();
}

/// What the teamlead was told of its intent in the intent's channel, the last of it.
fn told(w: &World, t: &node::world::Team) -> String {
    let all: Vec<_> = w.n.messages().into_iter().filter(|m| m.record.as_deref() == Some(t.intent.as_str()) && m.recipient.as_deref() == Some("teamlead")).collect();
    let last = all.last().expect("the teamlead was told");
    assert_eq!((last.author.as_str(), last.root.as_ref()), ("system", None));
    last.text.clone()
}

/// README 5.2: `--reopen` of an intent whose team has finished, for the user and the manager
/// alike, on its machine and on another: refused, saying this, or taken; then a pass leaves
/// the teamlead in start 1, or makes start 2. (No finished team: the next test.)
#[test]
fn w13_reopen_by_the_state_the_caller_and_the_machine() {
    let still_open = Err("has not closed yet");
    for (state, stays, moves) in [
        ("open", Ok(1), still_open),
        ("closing", Ok(1), still_open),
        ("lost", Ok(1), still_open),
        ("stopped", Ok(2), Ok(2)),
        ("closed", Ok(2), Ok(2)),
        // Without --reopen only the user starts this one again.
        ("closed by the user", Ok(2), Ok(2)),
        ("done", Ok(2), Ok(2)),
        ("its machine removed", Err("was removed"), Ok(2)),
        ("archived", Err("is not open"), Err("is not open")),
    ] {
        for (by_user, to) in [(true, None), (false, None), (true, Some(mid(B))), (false, Some(mid(B)))] {
            println!("{state}, by the user: {by_user}, to: {to:?}");
            let w = World::new();
            let t = finished(&w);
            let lead = &t.lead.id;
            let handoff = team_of(&w, &t.intent).unwrap().handoff.unwrap();
            w.n.raw().execute("UPDATE agent SET session = 'the-first' WHERE id = ?1", [lead.as_str()]).unwrap();
            match state {
                "open" => {}
                "closing" => closing(&w, lead),
                "lost" | "stopped" => w.n.set_life(lead, state, false),
                _ => w.n.set_life(lead, "closed", state == "closed by the user"),
            }
            if ["done", "archived"].contains(&state) { w.work().done(&w.mc, &t.intent, Some("shipped")).unwrap() }
            if state == "archived" { projects::archive_project(w.n.b, &w.user, &w.project).unwrap() }
            if state == "its machine removed" { w.n.raw().execute("UPDATE machine SET state = 'removed' WHERE id = ?1", [w.n.me.as_str()]).unwrap(); }

            let reopened = w.work().reopen(if by_user { &w.user } else { &w.mc }, &t.intent, to.as_ref());
            let start = match if to.is_some() { moves } else { stays } {
                Ok(start) => start,
                Err(says) => {
                    invalid(reopened, says);
                    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Finished);
                    continue;
                }
            };
            assert_eq!(reopened.unwrap(), 1);
            let machine = to.as_ref().unwrap_or(&w.n.me);
            let intent = intent_of(&w, &t.intent);
            assert_eq!((intent.state, intent.machine.as_ref()), (IntentState::Delegated, Some(machine)));
            assert_eq!(intent.start_by, Some(if by_user { By::Human } else { By::Agent(w.manager.id.clone()) }));
            assert_eq!(intent.close_note.as_deref(), (state == "done").then_some("shipped"), "the note of the first end stays");
            let team = team_of(&w, &t.intent).unwrap();
            assert_eq!((team.state, &team.machine, team.handoff.as_ref()), (TeamState::Working, machine, Some(&handoff)), "the last handoff stays");
            let text = told(&w, &t);
            assert!(text.starts_with("This intent is open again: there is more work to do in it. Run `workriver brief` first: the goal and the project's rules may have changed. "), "{text}");
            assert!(text.contains(&format!("If you do not remember this intent, read the last handoff with `workriver chat show {handoff}`: the brief does not show it.")), "{text}");
            let there = "You now run on b, in a new conversation. Worktrees and work that was not pushed stay on here.";
            assert_eq!((text.contains("new conversation"), text.ends_with(there)), (to.is_some(), to.is_some()), "{text}");

            // The same teamlead goes on, on the machine the intent is on now alone.
            if to.is_some() {
                w.pass();
                assert_eq!(w.n.row_of(lead).generation, 1);
            }
            w.pass_on(&Here { me: machine.clone() });
            assert_eq!(w.n.row_of(lead).generation, start);
            if ["closing", "lost"].contains(&state) {
                // Nothing starts beside a start not known dead; then it has ended.
                w.n.set_life(lead, if state == "lost" { "stopped" } else { "closed" }, false);
                w.pass();
            }
            let last = if state == "open" { (1, Life::Running) } else { (2, Life::Starting) };
            assert_eq!(w.n.teamleads(&t.intent), vec![(lead.clone(), last.0, last.1)]);
            let row = w.n.row_of(lead);
            assert_eq!((row.machine.as_ref(), row.session.as_deref()), (Some(machine), to.is_none().then_some("the-first")), "its conversation is on the machine it ran on");
        }
    }
}

#[test]
fn w13_reopen_is_refused_for_an_intent_that_is_no_delegated_or_done_one_whatever_its_team() {
    let w = World::new();
    let refused = |id: &IntentId, says: &str| {
        for c in [&w.user, &w.mc] {
            for machine in [None, Some(mid(B))] {
                invalid(w.work().reopen(c, id, machine.as_ref()), says);
            }
        }
    };
    refused(&w.intent("draft"), "not delegated");
    // Under way: no team yet, starting, failed, working.
    let id = w.intent("under way");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    refused(&id, "has not finished");
    w.pass();
    refused(&id, "has not finished");
    w.launched(&id, Err("no harness"));
    refused(&id, "has not finished");
    refused(&w.team("working").intent, "has not finished");
    // Abandoned or superseded after its team finished: the team is still `finished`.
    let t = finished(&w);
    let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
    refused(&t.intent, "not delegated");
    let t = finished(&w);
    let _ = w.work().supersede(&w.mc, &t.intent, &new_intent("next"), None).unwrap();
    refused(&t.intent, "not delegated");
}

#[test]
fn w13_reopen_is_the_users_and_the_managers_only() {
    let w = World::new();
    let t = finished(&w);
    let (_, worker) = w.worker(&t, &model("codex", None));
    not_allowed(w.work().reopen(&t.tl, &t.intent, None));
    not_allowed(w.work().reopen(&worker, &t.intent, None));
}

#[test]
fn w13_reopen_while_the_teamlead_is_open_goes_on_in_the_same_start() {
    let w = World::new();
    let t = finished(&w);
    w.work().reopen(&w.user, &t.intent, None).unwrap();
    // It adds the new task at once, with the next number, in a line it opens again.
    let line = w.own_line(&t);
    w.work().reopen_line(&t.tl, &line).unwrap();
    let task = w.task(&t, Kind::Implement, Some(&line));
    assert_eq!(task_of(&w, &t.tl, &task).unwrap().task.no, 2);
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 1, Life::Running)], "the same start");
    let team = team_of(&w, &t.intent).unwrap();
    assert_eq!((team.state, team.tried), (TeamState::Working, 1), "the request is taken up");
    // Open again already: a second request changes nothing.
    invalid(w.work().reopen(&w.mc, &t.intent, None), "has not finished");
    // The restart without --reopen keeps its own rule.
    invalid(w.work().start_team_again(&w.mc, &t.intent), "neither closed nor stopped");
}

#[test]
fn w13_reopen_goes_to_no_machine_that_is_unknown_or_removed() {
    let w = World::new();
    let t = finished(&w);
    w.n.set_life(&t.lead.id, "closed", false);
    let to = |m: &workriver::ids::MachineId| w.work().reopen(&w.user, &t.intent, Some(m));
    assert!(to(&mid(C)).is_err());
    w.n.raw().execute("UPDATE machine SET state = 'removed'", []).unwrap();
    invalid(to(&mid(B)), "was removed");
    // Named, its own is the same machine.
    invalid(to(&w.n.me), "was removed");
    assert_eq!(intent_of(&w, &t.intent).machine.as_ref(), Some(&w.n.me));
}

/// The teamlead of a reopened intent up again: claimed by X1 on `on`, and running.
fn up_again(w: &World, t: &node::world::Team, on: &workriver::ids::MachineId) -> node::world::Team {
    w.pass_on(&Here { me: on.clone() });
    assert_eq!(w.n.row_of(&t.lead.id).state, workriver::agents::AgentState::Starting);
    w.n.set_life(&t.lead.id, "running", false);
    let lead = w.n.stand_agent(&t.lead.id);
    let tl = w.n.caller_of(&lead);
    node::world::Team::new(t.intent.clone(), lead, tl)
}

/// Of two writes at once the first committed decides; the other is refused, or done on what it
/// finds.
#[test]
fn w13_reopen_beside_done_abandon_and_another_reopen_follows_commit_order() {
    for to in [None, Some(mid(B))] {
        let ended = || {
            let w = World::new();
            let t = finished(&w);
            w.n.set_life(&t.lead.id, "closed", false);
            (w, t)
        };
        // Beside W17.
        let (w, t) = ended();
        w.work().reopen(&w.user, &t.intent, to.as_ref()).unwrap();
        invalid(w.work().done(&w.mc, &t.intent, None), "has not finished");
        assert_eq!(intent_of(&w, &t.intent).state, IntentState::Delegated);
        let (w, t) = ended();
        w.work().done(&w.mc, &t.intent, None).unwrap();
        w.work().reopen(&w.user, &t.intent, to.as_ref()).unwrap();
        assert_eq!(intent_of(&w, &t.intent).state, IntentState::Delegated);
        // Beside W14.
        let (w, t) = ended();
        w.work().reopen(&w.user, &t.intent, to.as_ref()).unwrap();
        let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
        assert_eq!(intent_of(&w, &t.intent).state, IntentState::Abandoned);
        let (w, t) = ended();
        let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
        invalid(w.work().reopen(&w.user, &t.intent, to.as_ref()), "not delegated");
        // Beside another, to the same machine or not: the first one counts.
        for other in [None, Some(mid(B))] {
            let (w, t) = ended();
            w.work().reopen(&w.user, &t.intent, to.as_ref()).unwrap();
            invalid(w.work().reopen(&w.mc, &t.intent, other.as_ref()), "has not finished");
            assert_eq!(intent_of(&w, &t.intent).machine.as_ref(), Some(to.as_ref().unwrap_or(&w.n.me)));
        }
    }
}

/// A whole second round: the numbers go on, the last handoff is replaced, and the note of the
/// first end stays until another is written.
#[test]
fn w13_a_reopened_intent_goes_round_again() {
    let w = World::new();
    let t = finished(&w);
    let first = team_of(&w, &t.intent).unwrap().handoff.unwrap();
    w.n.set_life(&t.lead.id, "closed", false);
    w.work().done(&w.mc, &t.intent, Some("shipped")).unwrap();
    w.work().reopen(&w.user, &t.intent, None).unwrap();
    let t = up_again(&w, &t, &w.n.me);
    let line = w.line(&t, &w.remote);
    assert_eq!(line_of(&w, &t, &line).no, 2);
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
    assert_eq!(task_of(&w, &t.tl, &task).unwrap().task.no, 2);
    let _ = w.work().close_line(&t.tl, &line, "the second line's handoff").unwrap();
    invalid(w.work().finish_team(&t.tl, &t.intent, "the second round"), "not closed");
    w.n.set_life(&worker.id, "closed", false);
    let second = w.work().finish_team(&t.tl, &t.intent, "what the second round did").unwrap();
    assert_ne!(first, second);
    assert_eq!(team_of(&w, &t.intent).unwrap().handoff, Some(second));
    w.n.set_life(&t.lead.id, "closed", false);
    w.work().done(&w.mc, &t.intent, None).unwrap();
    assert_eq!(intent_of(&w, &t.intent).close_note.as_deref(), Some("shipped"), "none written, the last one stays");
    w.work().reopen(&w.user, &t.intent, None).unwrap();
    let t = up_again(&w, &t, &w.n.me);
    let _ = w.work().finish_team(&t.tl, &t.intent, "nothing more").unwrap();
    w.n.set_life(&t.lead.id, "closed", false);
    w.work().done(&w.mc, &t.intent, Some("shipped twice")).unwrap();
    assert_eq!(intent_of(&w, &t.intent).close_note.as_deref(), Some("shipped twice"));
}

/// The message of a reopened intent names the last handoff by its id, for it can be far up in
/// the channel, where a brief shows the last ten.
#[test]
fn w13_the_last_handoff_is_read_by_its_id_and_a_split_intent_still_reads_it() {
    let w = World::new();
    let t = finished(&w);
    let handoff = team_of(&w, &t.intent).unwrap().handoff.unwrap();
    let split = w.work().split(&w.mc, &t.intent, &new_intent("split off")).unwrap();
    w.work().delegate(&w.mc, &split, &w.n.me, None, None).unwrap();
    w.n.set_life(&t.lead.id, "closed", false);
    w.n.b.write(|u| {
        let scope = workriver::access::chat::scope(&w.mc.principal(<workriver::store::Sqlite as Backend>::view(u)).unwrap()).unwrap();
        for n in 0..12 {
            let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(t.intent.clone()));
            w.n.chat.post_quiet(u, &scope, place, &format!("more {n}"), workriver_chat::Quiet::Nobody, None, None).unwrap();
        }
        Ok::<_, workriver_unit::Fault>(())
    }).unwrap();
    w.work().reopen(&w.user, &t.intent, None).unwrap();
    let tl = up_again(&w, &t, &w.n.me).tl;
    let brief::Brief::Lead(l) = w.n.b.read(|v| brief::read(w.n.b, v, w.n.chat, &tl, false)).unwrap() else { panic!("not the teamlead's") };
    assert!(l.messages.recent.iter().all(|(m, ..)| m.id != handoff), "the brief does not show it");
    let scope = w.n.b.read(|v| workriver::access::chat::scope(&tl.principal(v).unwrap())).unwrap();
    assert_eq!(w.n.b.read(|v| w.n.chat.full(v, &scope, handoff.clone())).unwrap().text, "what the first round did");
    // The team it was split off to reads it as before.
    let other = w.n.b.read(|v| workriver::agents::role(w.n.b, v, &w.project, Some(&split))).unwrap().unwrap().id;
    w.n.set_life(&other, "running", false);
    let other = w.n.caller_of(&w.n.stand_agent(&other));
    let brief::Brief::Handoff(text) = w.n.b.read(|v| brief::read(w.n.b, v, w.n.chat, &other, true)).unwrap() else { panic!("no handoff") };
    assert_eq!(text, "what the first round did");
}

/// Its ended lines were the old machine's: that machine may hold a branch of the same name with
/// other work, so they are copied from none until they are opened again. A line of a repository
/// that is a path on the old machine cannot be.
#[test]
fn w13_reopen_on_another_machine_leaves_the_lines_behind() {
    let w = World::new();
    let left = |line: &workriver::ids::LineId| -> bool { w.n.raw().query_row("SELECT left_behind FROM line WHERE id = ?1", [line.as_str()], |r| r.get(0)).unwrap() };
    let (t, other) = (w.team("one"), w.team("another"));
    let [remote, local, dropped] = [&w.remote, &w.local_here, &w.remote].map(|r| w.line(&t, r));
    let theirs = w.line(&other, &w.remote);
    for (t, line) in [(&t, &remote), (&t, &local), (&other, &theirs)] {
        let _ = w.work().close_line(&t.tl, line, "the line's handoff").unwrap();
    }
    w.work().drop_line(&t.tl, &dropped, "not needed").unwrap();
    let finish = |t: &node::world::Team| {
        let _ = w.work().finish_team(&t.tl, &t.intent, "a round").unwrap();
        w.n.set_life(&t.lead.id, "closed", false);
    };
    finish(&t);
    // On its own machine nothing is left.
    w.work().reopen(&w.user, &t.intent, None).unwrap();
    assert!(![&remote, &local, &dropped].iter().any(|l| left(l)));
    let t = up_again(&w, &t, &w.n.me);
    finish(&t);
    w.work().reopen(&w.user, &t.intent, Some(&mid(B))).unwrap();
    assert!([&remote, &local, &dropped].iter().all(|l| left(l)));
    assert!(!left(&theirs), "another intent's lines are untouched");
    let tl = up_again(&w, &t, &mid(B)).tl;
    invalid(w.work().reopen_line(&tl, &local), "is a local path on machine");
    w.work().reopen_line(&tl, &remote).unwrap();
    assert!(!left(&remote) && left(&dropped));
}

// --- the rest of permissions.md section 5, and the reads ---

#[test]
fn section_5_is_refused_for_an_agent_whose_row_is_on_another_machine() {
    let w = World::new();
    let t = w.team("one");
    let task = w.task(&t, Kind::Implement, None);
    let far = w.n.put_agent(Role::Teamlead, &w.project, Some(&t.intent), &mid(B), &model("codex", None));
    let fc = w.n.caller_of(&far);
    invalid(w.work().add_task(&fc, &t.intent, &w.new_task(&t, Kind::Implement, "x")), "not on this machine");
    invalid(w.work().drop_task(&fc, &task, "not needed"), "not on this machine");
    invalid(w.work().finish_team(&fc, &t.intent, "h"), "not on this machine");
}

#[test]
fn reads_r4_to_r7_in_their_scopes() {
    let w = World::new();
    let t = w.team("one");
    let u = w.team("two");
    let task = w.task(&t, Kind::Implement, None);
    let (_, wc) = w.worker(&t, &model("codex", None));
    let (_, uc) = w.worker(&u, &model("codex", None));
    for c in [&w.user, &w.mc, &t.tl, &wc] {
        assert_eq!(w.n.b.read(|v| work::show_intent(w.n.b, v, c, &t.intent)).unwrap().id, t.intent);
        assert!(w.n.b.read(|v| work::show_team(w.n.b, v, c, &t.intent)).unwrap().is_some());
        assert!(w.n.b.read(|v| work::lines(w.n.b, v, c, &t.intent)).is_ok());
        assert_eq!(w.n.b.read(|v| work::tasks(w.n.b, v, c, &t.intent)).unwrap().len(), 1);
        assert!(task_of(&w, c, &task).is_ok());
    }
    // A worker or a teamlead of another intent: outside its scope (substitution).
    for c in [&u.tl, &uc] {
        not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, c, &t.intent)));
        not_allowed(w.n.b.read(|v| work::show_team(w.n.b, v, c, &t.intent)));
        not_allowed(w.n.b.read(|v| work::lines(w.n.b, v, c, &t.intent)));
        not_allowed(w.n.b.read(|v| work::tasks(w.n.b, v, c, &t.intent)));
        not_allowed(task_of(&w, c, &task));
    }
    // The list of a project's intents: the user and its manager only.
    not_allowed(w.n.b.read(|v| work::intents(w.n.b, v, &t.tl, &w.project)));
    not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, &wr(), &t.intent)));
}

#[test]
fn work_answers_the_facts_others_ask_of_it() {
    let w = World::new();
    let t = w.team("one");
    let draft = w.intent("draft");
    w.n.b
        .read(|v| {
            assert_eq!(work::intent_project(w.n.b, v, &t.intent)?, Some(w.project.clone()));
            assert_eq!(work::team_of(w.n.b, v, &t.intent)?, Some((w.project.clone(), w.n.me.clone())));
            assert_eq!(work::team_of(w.n.b, v, &draft)?, None, "a draft has no team");
            assert_eq!(work::team_of(w.n.b, v, &IntentId::new())?, None, "an id that names no intent has no team");
            let gone = work::blind_task(w.n.b, v, &workriver::ids::TaskId::new());
            assert!(matches!(gone, Err(ref f) if f.kind == workriver_unit::FaultKind::Broken), "a blind review an agent's row names is there: {gone:?}");
            Ok::<_, workriver_unit::Fault>(())
        })
        .unwrap();
}

// --- the fix round: the reviews' findings and README 9.1's new cases ---

#[test]
fn x2_a_kill_between_stopped_and_the_closes_finds_every_agent_again() {
    // README 9.1; robustness P1-1, code review P1 (X2), architecture P2-1.
    let w = World::new();
    let t = w.team("one");
    let (worker, _) = w.worker(&t, &model("codex", None));
    let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
    w.pass();
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Stopped);
    // What a kill between the stop and the closes leaves: an agent of the stopped team, not
    // closed, with no close written. The next pass (as at the daemon's start) finds it in the
    // rows, and closes none of the others twice.
    let (late, _) = w.worker(&t, &model("codex", None));
    w.pass();
    assert_eq!((closes_of(&w, &t.lead.id).len(), closes_of(&w, &worker.id).len(), closes_of(&w, &late.id)), (1, 1, vec!["workriver".to_string()]));
}

#[test]
fn x1_a_second_start_request_after_the_claim_is_refused_and_makes_no_second_launch() {
    // README 9.1; robustness P2-1: the user's machine and the team's machine apart. With one
    // store a request cannot cross the claim: the second is refused (W13).
    let w = World::new();
    let id = w.intent("remote");
    let here = Here { me: mid(B) };
    w.n.work(&here).delegate(&w.mc, &id, &here.me, None, None).unwrap();
    w.pass_on(&here);
    let lead = lead_of(&w, &id);
    w.n.b.write(|u| work::launched(w.n.b, u, &here.me, &id, Err("no harness"))).unwrap();
    w.n.set_life(&lead, "stopped", false);
    w.work().start_team_again(&w.user, &id).unwrap();
    w.pass_on(&here);
    invalid(w.work().start_team_again(&w.user, &id), "neither closed nor stopped");
    w.pass_on(&here);
    // One spawn for one generation.
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Starting)]);
    let bu = w.n.user_of();
    let team = w.n.b.read(|v| work::show_team(w.n.b, v, &bu, &id)).unwrap().unwrap();
    assert_eq!((team.state, team.tried), (TeamState::Starting, 1));
}

#[test]
fn x11_a_failed_restart_of_a_working_teams_teamlead_keeps_the_team_working_with_the_reason() {
    // Robustness P2-2, code review P2 (X1/X11).
    let w = World::new();
    let t = w.team("one");
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.user, &t.intent).unwrap();
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 2, Life::Starting)]);
    w.launched(&t.intent, Err("harness unavailable"));
    let team = team_of(&w, &t.intent).unwrap();
    assert_eq!((team.state, team.fail_reason.as_deref()), (TeamState::Working, Some("harness unavailable")));
    // The next claim empties the reason.
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.user, &t.intent).unwrap();
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 3, Life::Starting)]);
    assert_eq!(team_of(&w, &t.intent).unwrap().fail_reason, None);
}

#[test]
fn x11_a_launch_completing_for_a_stopped_team_leaves_it_stopped() {
    // README 9.1.
    let w = World::new();
    let id = w.intent("one");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Starting);
    let _ = w.work().abandon(&w.mc, &id, None).unwrap();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Stopped);
    w.launched(&id, Ok(()));
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Stopped);
}

/// code.md 2 rule 7 through the pass: a target whose row cannot be read fails that target
/// alone, pass after pass, and keeps no other waiting. One team's row is broken (its handoff
/// is not an id): X1 still starts the team of an intent delegated after it, and X17 still
/// makes the other team's gate wait; the broken team's own targets are reported failed.
#[test]
fn a_target_whose_row_cannot_be_read_fails_alone_and_the_other_targets_are_done() {
    let w = World::new();
    let (one, two) = (w.team("one"), w.team("two"));
    let (gate_one, gate_two) = (w.task(&one, Kind::Gate, None), w.task(&two, Kind::Gate, None));
    w.n.raw().execute("UPDATE team SET handoff_message_id = 'not an id' WHERE intent_id = ?1", [one.intent.as_str()]).unwrap();
    let three = w.intent("three");
    w.work().delegate(&w.mc, &three, &w.n.me, None, None).unwrap();
    for pass in 1..=2 {
        let failures = w.pass_failing(&w.here);
        for target in [format!("start a team: {}: ", one.intent), format!("make a gate wait: {gate_one}: ")] {
            assert!(failures.iter().any(|f| f.starts_with(&target)), "pass {pass}: {target} failed alone: {failures:?}");
        }
        assert!(failures.iter().all(|f| !f.contains(three.as_str()) && !f.contains(gate_two.as_str())), "pass {pass}: {failures:?}");
        assert_eq!(w.n.teamleads(&three), vec![(lead_of(&w, &three), 1, Life::Starting)], "pass {pass}: X1 started the team delegated after the broken one");
        assert_eq!(task_of(&w, &w.user, &gate_two).unwrap().task.state, TaskState::Waiting, "pass {pass}: X17 made the other gate wait");
        assert_eq!(task_of(&w, &w.user, &gate_one).unwrap().task.state, TaskState::Todo, "pass {pass}");
    }
}

#[test]
fn w13_is_refused_for_an_ended_team_and_for_a_manager_after_the_users_close() {
    // Robustness P2-3, code review P2 (W13).
    let w = World::new();
    let t = w.team("one");
    let _ = w.work().finish_team(&t.tl, &t.intent, "handoff").unwrap();
    w.n.set_life(&t.lead.id, "closed", false);
    invalid(w.work().start_team_again(&w.user, &t.intent), "Finished");
    // A failed team whose teamlead the user closed: the manager may not, the user may.
    let id = w.intent("two");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &id);
    w.launched(&id, Err("no harness"));
    w.n.set_life(&lead, "closed", true);
    invalid(w.work().start_team_again(&w.mc, &id), "only the user");
    assert_eq!(w.work().start_team_again(&w.user, &id).unwrap(), 1);
}

/// X17's own unit checks again what its candidate read found: between that read and the
/// unit that writes, one gate's intent is abandoned and another's team stops working (a
/// store barrier: the commit of the first gate's wait, which comes before both). Neither
/// waits nor gets a card; the first does.
#[test]
fn x17_a_gate_whose_intent_ends_or_whose_team_stops_after_the_candidate_read_asks_nothing() {
    // README 9.1; robustness P2-4, code review P2 (X17), architecture P3-2.
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let w = World::new();
    let (one, two, three) = (w.team("one"), w.team("two"), w.team("three"));
    let gates = [w.task(&one, Kind::Gate, None), w.task(&two, Kind::Gate, None), w.task(&three, Kind::Gate, None)];
    let (armed, fired) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    {
        let (armed, fired, db) = (armed.clone(), fired.clone(), w.n.data.join("workriver.sqlite"));
        let (first, two, three) = (gates[0].to_string(), two.intent.to_string(), three.intent.to_string());
        w.n.b.on_commit(move |tables, _| {
            if !armed.load(Ordering::SeqCst) || fired.load(Ordering::SeqCst) || !tables.contains(&"task") {
                return;
            }
            let raw = workriver::store::rusqlite::Connection::open(&db).unwrap();
            let state: String = raw.query_row("SELECT state FROM task WHERE id = ?1", [&first], |r| r.get(0)).unwrap();
            if state != "waiting" {
                return;
            }
            fired.store(true, Ordering::SeqCst);
            raw.execute("UPDATE intent SET state = 'abandoned' WHERE id = ?1", [&two]).unwrap();
            raw.execute("UPDATE team SET state = 'stopped' WHERE intent_id = ?1", [&three]).unwrap();
        });
    }
    armed.store(true, Ordering::SeqCst);
    let _ = w.pass_failing(&w.here);
    assert!(fired.load(Ordering::SeqCst), "the barrier ran between the candidate read and the later gates' units");
    let state = |g: &TaskId| task_of(&w, &w.user, g).unwrap().task;
    assert_eq!(state(&gates[0]).state, TaskState::Waiting);
    for g in &gates[1..] {
        let task = state(g);
        assert_eq!((task.state, task.card.is_some()), (TaskState::Todo, false), "{g}");
    }
    assert_eq!(w.n.posted("gate_waits").len(), 1, "one card, the first gate's");
}

#[test]
fn a_blind_review_is_never_the_teamleads() {
    // README 9.1; code review P1 (T6/T8).
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    invalid(w.work().assign(&t.tl, &blind, &t.lead.id), "only to a worker made for it");
    invalid(w.work().start_task(&t.tl, &blind), "never takes a blind task");
    let d = task_of(&w, &t.tl, &blind).unwrap();
    assert_eq!((d.task.state, d.task.agent), (TaskState::Todo, None));
    // The teamlead's next call still binds as the teamlead.
    assert_eq!(w.n.bind(&t.tl).unwrap(), workriver::access::Who::Teamlead);
}

#[test]
fn display_numbers_at_their_end_are_a_fault_not_a_panic() {
    // Robustness P3-1.
    let w = World::new();
    let t = w.team("one");
    let conn = w.n.raw();
    conn.execute("UPDATE intent SET no = ?1 WHERE id = ?2", workriver::store::rusqlite::params![i64::MAX, t.intent.as_str()]).unwrap();
    assert!(matches!(w.work().add_intent(&w.user, &w.project, &new_intent("next")), Err(Error::Fault(_))));
    let task = w.task(&t, Kind::Research, None);
    conn.execute("UPDATE task SET no = ?1 WHERE id = ?2", workriver::store::rusqlite::params![i64::MAX, task.as_str()]).unwrap();
    assert!(matches!(w.work().add_task(&t.tl, &t.intent, &w.new_task(&t, Kind::Research, "x")), Err(Error::Fault(_))));
    let line = w.line(&t, &w.remote);
    conn.execute("UPDATE line SET no = ?1 WHERE id = ?2", workriver::store::rusqlite::params![i64::MAX, line.as_str()]).unwrap();
    assert!(matches!(w.work().add_line(&t.tl, &t.intent, &new_line(&w.remote, "feat/x")), Err(Error::Fault(_))));
}

#[test]
fn the_posts_the_text_requires_are_made_with_their_records() {
    // Code review P2 (T6/T9/W14/W15/X9), architecture P2-2.
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let assigned = w.n.posted("assigned");
    assert_eq!((assigned.len(), assigned[0].recipient.as_deref(), assigned[0].record.as_deref()), (1, Some(reviewer.id.as_str()), Some(review.as_str())));
    let _ = w.work().start_task(&rc, &review).unwrap();
    let found = w.work().deliver(&rc, &review, &Delivery { outputs: vec!["one".into()], findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c")) }).unwrap();
    let (delivered, cards) = (w.n.posted("delivered"), w.n.posted("finding"));
    assert_eq!((delivered.len(), delivered[0].author.as_str()), (1, reviewer.id.as_str()));
    assert_eq!((cards.len(), cards[0].recipient.as_deref(), cards[0].record.as_deref()), (1, None, Some(found[0].as_str())));
    let line = w.line(&t, &w.remote);
    let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
    assert_eq!(w.n.posted("line_closed")[0].record.as_deref(), Some(line.as_str()));
    // Abandoning and superseding a delegated intent tell its teamlead; a draft tells nobody.
    let draft = w.intent("draft");
    let _ = w.work().abandon(&w.mc, &draft, None).unwrap();
    assert!(w.n.posted("intent_ended").is_empty());
    let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
    let u = w.team("two");
    let new = w.work().supersede(&w.user, &u.intent, &new_intent("three"), None).unwrap();
    let ended = w.n.posted("intent_ended");
    assert_eq!(ended.iter().map(|m| (m.record.clone(), m.recipient.clone(), m.text.clone())).collect::<Vec<_>>(), vec![
        (Some(t.intent.to_string()), Some("teamlead".into()), "The intent is abandoned.".into()),
        (Some(u.intent.to_string()), Some("teamlead".into()), format!("The intent is superseded by intent {new}."))
    ]);
    assert_eq!((ended[0].author.as_str(), ended[1].author.as_str()), (w.manager.id.as_str(), "human"));
}

#[test]
fn r8_returns_the_causing_findings_id_to_a_blind_reviewer() {
    // Code review P3 (R8).
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let _ = w.work().start_task(&rc, &review).unwrap();
    let f = w.work().deliver(&rc, &review, &Delivery { outputs: vec!["n".into()], findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c1")) }).unwrap();
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, causes: vec![f[0].clone()], ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    let (_, oc) = w.blind_worker(&t, &blind, &model("codex", None));
    assert_eq!(task_of(&w, &oc, &blind).unwrap().task.causes, [f[0].clone()]);
}

#[test]
fn r6_and_r7_read_a_line_and_the_commit_and_delivery_note_of_its_review() {
    // Code review P3 (R6/R7/5.4).
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let (a, ac) = w.worker(&t, &model("codex", None));
    let review = w.delivered(&t, Kind::Review, Some(&line), &a.id, &ac, Some(&sha("c1")));
    let one: Line = w.n.b.read(|v| work::show_line(w.n.b, v, &t.tl, &line)).unwrap();
    assert_eq!(one.id, line);
    assert_eq!(w.n.b.read(|v| work::lines(w.n.b, v, &w.mc, &t.intent)).unwrap(), [one]);
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!((detail.task.reviewed_sha, detail.delivery_note.as_deref()), (Some(sha("c1")), Some("done")));
    let u = w.team("two");
    not_allowed(w.n.b.read(|v| work::show_line(w.n.b, v, &u.tl, &line)));
}

#[test]
fn r7_an_intents_tasks_come_whole_with_all_their_children() {
    // Robustness P2-8, now with lists whole (services.md 4.3).
    let w = World::new();
    let t = w.team("one");
    let made: Vec<TaskId> = (0..5).map(|_| w.task(&t, Kind::Research, None)).collect();
    for n in 0..60 {
        w.work().add_evidence(&t.tl, &made[0], &format!("check {n}"), "ok", None).unwrap();
    }
    w.work().add_evidence(&t.tl, &made[2], "another check", "ok", None).unwrap();
    let listed = w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &t.intent)).unwrap();
    assert_eq!(listed.iter().map(|d| d.task.id.clone()).collect::<Vec<_>>(), made);
    let details: Vec<TaskDetail> = made.iter().map(|id| task_of(&w, &w.user, id).unwrap()).collect();
    assert_eq!(details[0].evidence.iter().map(|e| e.command.clone()).collect::<Vec<_>>(), (0..60).map(|n| format!("check {n}")).collect::<Vec<_>>());
    assert!(details[1].evidence.is_empty());
    assert_eq!(details[2].evidence.iter().map(|e| e.command.as_str()).collect::<Vec<_>>(), ["another check"]);
}

// --- fix round 2 ---

/// A team on machine B for an intent delegated to it, its first launch failed:
/// the setting of a retry crossing a launch.
fn failed_on_b(w: &World) -> (Here, IntentId, workriver::ids::AgentId) {
    let id = w.intent("remote");
    let here = Here { me: mid(B) };
    w.n.work(&here).delegate(&w.mc, &id, &here.me, None, None).unwrap();
    w.pass_on(&here);
    let lead = lead_of(w, &id);
    w.n.b.write(|u| work::launched(w.n.b, u, &here.me, &id, Err("no harness"))).unwrap();
    w.n.set_life(&lead, "stopped", false);
    (here, id, lead)
}

#[test]
fn x1_a_retry_after_the_launch_completed_is_refused() {
    // Review 2, P2-1: a second retry after the first was claimed and its launch completed on
    // B. (The second retry while the launch is still starting is
    // x1_a_second_start_request_after_the_claim_is_refused_and_makes_no_second_launch.)
    let w = World::new();
    let (here, id, lead) = failed_on_b(&w);
    w.work().start_team_again(&w.user, &id).unwrap();
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 2, Life::Starting)]);
    w.n.b.write(|u| work::launched(w.n.b, u, &here.me, &id, Ok(()))).unwrap();
    w.n.set_life(&lead, "running", false);
    // A second retry, as from a page that still shows the failed team.
    invalid(w.work().start_team_again(&w.user, &id), "neither closed nor stopped");
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Running)]);
    let bu = w.n.user_of();
    let team = w.n.b.read(|v| work::show_team(w.n.b, v, &bu, &id)).unwrap().unwrap();
    assert_eq!((team.state, team.tried), (TeamState::Working, 1));
}

#[test]
fn a_blind_reviewer_always_reaches_its_own_evidence() {
    // Review 2, P2-2: what the reader may not see is left out; what it may see is all there.
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    let (_, rc) = w.blind_worker(&t, &blind, &model("codex", None));
    for n in 0..60 {
        w.work().add_evidence(&t.tl, &blind, &format!("lead {n}"), "x", None).unwrap();
    }
    w.work().add_evidence(&rc, &blind, "mine", "ok", None).unwrap();
    let d = task_of(&w, &rc, &blind).unwrap();
    assert_eq!(d.evidence.iter().map(|e| e.command.as_str()).collect::<Vec<_>>(), vec!["mine"]);
    // What was added to its own task is part of what it asks.
    w.work().add_note(&t.tl, &blind, "the lead's").unwrap();
    assert_eq!(task_of(&w, &rc, &blind).unwrap().notes.len(), 1);
    // The teamlead sees all of it.
    let lead = task_of(&w, &t.tl, &blind).unwrap();
    assert_eq!((lead.evidence.len(), lead.evidence.last().map(|e| e.command.as_str()), lead.notes.len()), (61, Some("mine"), 1));
}

#[test]
fn r7_reads_the_tasks_dependencies_with_their_state_at_once() {
    // Review 2, P3-1: gates sharing one dropped predecessor, read in one list.
    let w = World::new();
    let t = w.team("one");
    let first = w.task(&t, Kind::Implement, None);
    let gates: Vec<TaskId> = (0..3).map(|_| w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![first.clone()], ..w.new_task(&t, Kind::Gate, "g") }).unwrap()).collect();
    w.work().drop_task(&t.tl, &first, "not needed").unwrap();
    let page = w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &t.intent)).unwrap();
    let dropped: Vec<TaskId> = page.iter().filter(|d| task_of(&w, &w.user, &d.task.id).unwrap().predecessor_dropped).map(|d| d.task.id.clone()).collect();
    assert_eq!(dropped, gates);
    assert!(page.iter().filter(|d| gates.contains(&d.task.id)).all(|d| d.after == vec![first.clone()]));
}

#[test]
fn r4_and_r6_come_whole_in_their_order() {
    // Review 2, P3-2.
    let w = World::new();
    let made: Vec<IntentId> = (0..5).map(|n| w.intent(&format!("i{n}"))).collect();
    let seen: Vec<IntentId> = w.n.b.read(|v| work::intents(w.n.b, v, &w.mc, &w.project)).unwrap().into_iter().map(|i| i.id).collect();
    assert_eq!(seen, made);
    let t = w.team("lines");
    let lines: Vec<workriver::ids::LineId> = (0..5).map(|_| w.line(&t, &w.remote)).collect();
    let seen: Vec<workriver::ids::LineId> = w.n.b.read(|v| work::lines(w.n.b, v, &t.tl, &t.intent)).unwrap().into_iter().map(|l| l.id).collect();
    assert_eq!(seen, lines);
}

#[test]
fn t8_taking_an_unassigned_task_makes_the_assignment_reply() {
    // Review 2, P3-3 (chat.md 6: when the task gets an agent).
    let w = World::new();
    let t = w.team("one");
    let task = w.task(&t, Kind::Research, None);
    let _ = w.work().start_task(&t.tl, &task).unwrap();
    let replies = w.n.posted("assigned");
    assert_eq!((replies.len(), replies[0].recipient.as_deref(), replies[0].record.as_deref()), (1, Some(t.lead.id.as_str()), Some(task.as_str())));
    // A task that already had its agent gets no second reply when started.
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let other = w.task(&t, Kind::Research, None);
    let _ = w.work().assign(&t.tl, &other, &worker.id).unwrap();
    let _ = w.work().start_task(&wc, &other).unwrap();
    assert_eq!(w.n.posted("assigned").len(), 2);
}

// --- fix round 3 ---

#[test]
fn x1_the_users_start_after_the_users_close_is_not_hidden_by_a_managers_later_one() {
    // Review 3, P2-2. B's team failed. The user closes the teamlead (at try 0); then a start
    // by the user and one by the manager are asked, in either order, with or without B's X1
    // run between the two. The manager's is refused (W13); the user's is newer than the
    // user's close: one launch, whatever the order, and the team leaves the start list.
    for user_first in [true, false] {
        for together in [true, false] {
            let w = World::new();
            let (here, id, lead) = failed_on_b(&w);
                    w.n.set_life(&lead, "closed", true);
            let order = if user_first { [&w.user, &w.mc] } else { [&w.mc, &w.user] };
            for c in order {
                let r = w.work().start_team_again(c, &id);
                if std::ptr::eq(c, &w.mc) {
                    assert!(r.is_err(), "the manager's start is refused, user first: {user_first}, together: {together}");
                } else {
                    r.unwrap();
                }
                if !together {
                    w.pass_on(&here);
                }
            }
            w.pass_on(&here);
            w.pass_on(&here);
            // One launch: one generation claimed after the close.
            let case = format!("user first: {user_first}, together: {together}");
            assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 2, Life::Starting)], "{case}");
            let bu = w.n.user_of();
            let team = w.n.b.read(|v| work::show_team(w.n.b, v, &bu, &id)).unwrap().unwrap();
            assert_eq!((team.state, team.tried), (TeamState::Starting, 1), "{case}");
        }
    }
}

#[test]
fn x1_a_managers_start_after_the_users_close_is_refused_and_starts_nothing() {
    // Review 3, P2-2: only a newer start by the user starts a teamlead the user closed. The
    // manager's request after the close is refused (W13): nothing starts, and the team is not
    // on the start list until the user's request.
    let w = World::new();
    let (here, id, lead) = failed_on_b(&w);
    w.n.set_life(&lead, "closed", true);
    invalid(w.work().start_team_again(&w.mc, &id), "only the user starts it again");
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 1, Life::Closed)]);
    w.work().start_team_again(&w.user, &id).unwrap();
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Starting)]);
}

#[test]
fn r7_a_blind_reviewer_reads_all_that_was_added_to_its_task() {
    // Review 3, P3-1: 51 notes of the teamlead on the blind task.
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..w.new_task(&t, Kind::Review, "b") }).unwrap();
    let (_, rc) = w.blind_worker(&t, &blind, &model("codex", None));
    for _ in 0..51 {
        w.work().add_note(&t.tl, &blind, "the lead's").unwrap();
    }
    assert_eq!(task_of(&w, &rc, &blind).unwrap().notes.len(), 51);
    assert_eq!(task_of(&w, &t.tl, &blind).unwrap().notes.len(), 51);
}

/// page.md 14.1: the sidebar lists the intents under way (draft, delegated) and the ended
/// list the done and abandoned, each in rank order, each a current attempt.
#[test]
fn the_intents_under_way_and_the_ended_are_two_lists() {
    let w = World::new();
    let draft = w.work().add_intent(&w.mc, &w.project, &new_intent("draft")).unwrap();
    let gone = w.work().add_intent(&w.mc, &w.project, &new_intent("gone")).unwrap();
    let t = w.team("delegated");
    let _ = w.work().abandon(&w.mc, &gone, None).unwrap();
    let list = |phase: Option<Phase>| -> Vec<IntentId> { w.n.b.read(|v| work::intents_of(w.n.b, v, &w.user, &w.project, phase)).unwrap().into_iter().map(|i| i.id).collect() };
    let under_way = list(Some(Phase::UnderWay));
    assert!(under_way.contains(&draft) && under_way.contains(&t.intent) && !under_way.contains(&gone), "{under_way:?}");
    assert_eq!(list(Some(Phase::Ended)), vec![gone.clone()]);
    assert_eq!(list(None).len(), under_way.len() + 1);
    // R4: a worker of another project's intent is refused either list.
    let (_, wc) = w.worker(&t, &model("codex", None));
    assert!(matches!(w.n.b.read(|v| work::intents_of(w.n.b, v, &wc, &w.project, Some(Phase::Ended))), Err(Error::NotAllowed(_))));
}

// --- a role's row, made with its intent (data.md 6.1) ---

/// The teamlead's row of `intent`, as `agents` holds it.
fn lead_row(w: &World, intent: &IntentId) -> Option<workriver::agents::Agent> {
    w.n.b.read(|v| workriver::agents::role(w.n.b, v, &w.project, Some(intent))).unwrap()
}

fn intents(w: &World) -> i64 {
    w.n.raw().query_row("SELECT COUNT(*) FROM intent", [], |r| r.get(0)).unwrap()
}

/// Each of the four that make an intent (W8, W15, W16, W18a's draft) makes its teamlead's row
/// in the same unit: `closed` at start 0, with no machine, harness, directory or starter; and
/// a row that cannot be written fails the intent with it.
#[test]
fn each_maker_of_an_intent_makes_its_teamleads_row_in_its_unit() {
    let w = World::new();
    let source = w.intent("source");
    w.work().delegate(&w.mc, &source, &w.n.me, None, None).unwrap();
    let old = w.intent("old");
    let todo = projects::add_todo(w.n.b, &w.mc, &w.project, &projects::NewTodo { title: "a to-do".into(), text: "its text".into(), size: None }).unwrap();
    let makers: Vec<(&str, Box<dyn Fn() -> Result<IntentId, Error> + '_>)> = vec![
        ("add", Box::new(|| w.work().add_intent(&w.mc, &w.project, &node::world::new_intent("added")))),
        ("supersede", Box::new(|| w.work().supersede(&w.mc, &old, &node::world::new_intent("after"), None))),
        ("split", Box::new(|| w.work().split(&w.mc, &source, &node::world::new_intent("split")))),
        ("draft", Box::new(|| projects::start_todo(w.n.b, &w.mc, &todo, &w.work()).map(|s| s.intent))),
    ];
    for (name, make) in &makers {
        // The row cannot be written: the intent is not made either.
        w.n.raw().execute_batch("CREATE TRIGGER no_lead BEFORE INSERT ON agent WHEN NEW.role = 'teamlead' BEGIN SELECT RAISE(ABORT, 'no teamlead row here'); END;").unwrap();
        let before = intents(&w);
        let e = make().expect_err(name);
        assert!(e.to_string().contains("no teamlead row here"), "{name}: {e}");
        assert_eq!(intents(&w), before, "{name}: no intent without its teamlead's row");
        w.n.raw().execute_batch("DROP TRIGGER no_lead;").unwrap();
        let id = make().unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = lead_row(&w, &id).unwrap_or_else(|| panic!("{name}: the teamlead's row"));
        assert_eq!(
            (r.role(), r.state, r.generation, r.machine, r.start, r.session),
            (Role::Teamlead, workriver::agents::AgentState::Closed, 0, None, None, None),
            "{name}"
        );
    }
}

/// runtime.md 12.4: a role's row never started has no close and is claimed as one closed: X1
/// claims the very row made with the intent, at start 1, with what it is started with.
#[test]
fn a_role_never_started_is_claimed_as_a_closed_agent() {
    let w = World::new();
    let id = w.intent("one");
    let made = lead_row(&w, &id).unwrap();
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = made.id;
    let r = w.n.row_of(&lead);
    let start = r.start.clone().expect("a claim writes its start");
    assert_eq!((r.state, r.generation, r.machine.as_ref(), start.started_by), (workriver::agents::AgentState::Starting, 1, Some(&w.n.me), workriver::agents::By::Workriver));
    assert_eq!(start.harness, intent_of(&w, &id).lead.harness);
    assert_eq!(std::path::PathBuf::from(start.dir), workriver::projects::project_dir(w.n.dir.path(), &w.project), "where this machine's data puts the project");
    assert_eq!(w.n.teamleads(&id).len(), 1, "one teamlead's row for the intent");
}

/// `start_team`'s branch for a teamlead starting, or running because a launch claimed for an
/// earlier `start_try` completed since: it only takes `tried` up, and claims nothing.
#[test]
fn x1_a_teamlead_starting_or_running_only_takes_tried_up() {
    let w = World::new();
    let id = w.intent("one");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &id);
    let raise = || w.n.raw().execute("UPDATE intent SET start_try = start_try + 1 WHERE id = ?1", [id.as_str()]).unwrap();
    // Starting: a newer request is taken as answered by the launch under way.
    raise();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().tried, intent_of(&w, &id).start_try);
    // Running: the same.
    w.launched(&id, Ok(()));
    w.n.set_life(&lead, "running", false);
    raise();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().tried, intent_of(&w, &id).start_try);
    assert_eq!(w.n.teamleads(&id), vec![(lead, 1, Life::Running)], "no new start was claimed");
}

/// agents-cli.md 5.2: W12 writes "This intent is delegated to you." in its own unit, once per
/// delegation, to the teamlead in the intent's channel, by workriver, naming the intent; a
/// draft has none. It waits for the teamlead's first start, which X1 claims after.
#[test]
fn w12_tells_the_teamlead_once_that_the_intent_is_delegated_to_it() {
    let w = World::new();
    let id = w.intent("one");
    assert!(w.n.posted("delegated").is_empty(), "a draft tells nobody");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    let told = w.n.posted("delegated");
    assert_eq!(told.iter().map(|m| (m.intent.clone(), m.root.clone(), m.author.as_str(), m.recipient.as_deref(), m.record.as_deref())).collect::<Vec<_>>(), vec![(Some(id.clone()), None, "system", Some("teamlead"), Some(id.as_str()))]);
    let lead = lead_of(&w, &id);
    let waiting = w.n.b.read(|v| workriver::delivery::waiting(w.n.b, v, &lead)).unwrap();
    assert_eq!(waiting.len(), 1, "it waits for the teamlead, never started");
    w.pass();
    w.pass();
    assert_eq!(w.n.posted("delegated").len(), 1, "X1 writes none");
}

// --- the lines whose code is copied (machines.md 5.2) ---

/// The lines of this machine that are copied when what ended before `since` is not.
fn copied(w: &World, machine: &workriver::ids::MachineId, since: std::time::SystemTime) -> Vec<Copied> {
    w.n.b.read(|v| work::copied_lines(w.n.b, v, machine, since)).unwrap()
}

/// Sets when `line` ended to `ago` before now.
fn ended(w: &World, line: &workriver::ids::LineId, ago: std::time::Duration) {
    let at = humantime::format_rfc3339_millis(std::time::SystemTime::now() - ago).to_string();
    w.n.b.write(|u| Ok::<_, workriver_unit::Fault>(assert_eq!(u.conn().execute("UPDATE line SET ended_at = ?2 WHERE id = ?1", [line.as_str(), &at]).unwrap(), 1))).unwrap();
}

const HOUR: std::time::Duration = std::time::Duration::from_secs(3600);

#[test]
fn a_machines_copied_lines_are_its_open_ones_and_those_ended_since() {
    let w = World::new();
    let (t, other) = (w.team("t"), w.team("other"));
    let now = std::time::SystemTime::now();
    let [open, recent, old, dropped] = [(); 4].map(|()| w.line(&t, &w.remote));
    let elsewhere = w.line(&other, &w.remote);
    w.n.b.write(|u| Ok::<_, workriver_unit::Fault>(u.conn().execute("UPDATE intent SET machine_id = ?2 WHERE id = ?1", [other.intent.as_str(), B]).unwrap())).unwrap();
    for l in [&recent, &old] {
        w.work().close_line(&t.tl, l, "the handoff").unwrap();
    }
    w.work().drop_line(&t.tl, &dropped, "not needed").unwrap();
    ended(&w, &recent, HOUR);
    ended(&w, &old, 25 * HOUR);
    ended(&w, &dropped, 23 * HOUR);
    let ids = |machine, since| {
        let mut ids: Vec<_> = copied(&w, machine, since).into_iter().map(|c| c.line.id).collect();
        ids.sort();
        ids
    };
    let mut expected = vec![open.clone(), recent.clone(), dropped.clone()];
    expected.sort();
    assert_eq!(ids(&w.n.me, now - 24 * HOUR), expected);
    assert_eq!(ids(&w.n.me, now), [open], "by the caller's clock, not the store's");
    assert_eq!(ids(&mid(B), now - 24 * HOUR), [elsewhere], "each machine its own");
}

#[test]
fn a_lines_end_is_when_it_was_closed_or_dropped_until_it_is_reopened() {
    let w = World::new();
    let t = w.team("t");
    let (closed, dropped) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
    let end = |id: &workriver::ids::LineId| copied(&w, &w.n.me, std::time::UNIX_EPOCH).into_iter().find(|c| c.line.id == *id).unwrap().ended_at;
    assert_eq!((end(&closed), end(&dropped)), (None, None));
    // The store writes milliseconds.
    let before = std::time::SystemTime::now() - std::time::Duration::from_millis(1);
    w.work().close_line(&t.tl, &closed, "the handoff").unwrap();
    w.work().drop_line(&t.tl, &dropped, "not needed").unwrap();
    for id in [&closed, &dropped] {
        assert!(end(id).is_some_and(|at| at >= before && at <= std::time::SystemTime::now()));
    }
    // An edit after the end moves `updated_at` and not this.
    ended(&w, &closed, HOUR);
    let at = end(&closed);
    w.work().edit_line(&t.tl, &closed, &LineEdit { title: Some("a better title".into()), ..LineEdit::default() }).unwrap();
    assert_eq!(end(&closed), at);
    w.work().reopen_line(&t.tl, &closed).unwrap();
    assert_eq!(end(&closed), None);
    w.work().close_line(&t.tl, &closed, "again").unwrap();
    assert!(end(&closed) > at, "a second end has its own time");
}

/// The tasks of one team by the numbers of the present version's tests, each made by its
/// teamlead, who does them all.
struct Designing<'a> {
    w: &'a World,
    t: node::world::Team,
}

impl Designing<'_> {
    fn add(&self, kind: Kind, after: &[&TaskId], more: NewTask) -> TaskId {
        let subkind = (kind == Kind::Gate).then(|| "decide".to_string());
        self.w.work().add_task(&self.t.tl, &self.t.intent, &NewTask { kind, subkind, after: after.iter().map(|a| (*a).clone()).collect(), ..more }).unwrap()
    }
    fn plain(&self, kind: Kind, after: &[&TaskId]) -> TaskId {
        self.add(kind, after, self.w.new_task(&self.t, kind, &format!("{kind:?}")))
    }
    fn review(&self, of: &TaskId) -> TaskId {
        self.add(Kind::Review, &[], NewTask { reviews: Some(of.clone()), ..self.w.new_task(&self.t, Kind::Review, "review") })
    }
    fn done(&self, id: &TaskId) -> Vec<FindingId> {
        let review = task_of(self.w, &self.t.tl, id).unwrap().task.kind == Kind::Review;
        self.w.work().start_task(&self.t.tl, id).unwrap();
        let findings = if review { vec![finding(Level::P2, "x")] } else { vec![] };
        self.w.work().deliver(&self.t.tl, id, &Delivery { outputs: vec![format!("note of {id}").into()], findings, reviewed_sha: review.then(|| sha("a")) }).unwrap()
    }
    /// The user's answer to a gate, and what the teamlead is told.
    fn answer(&self, gate: &TaskId, v: Verdict) -> String {
        self.w.pass();
        self.w.n.b.write(|u| self.w.work().answer_gate(u, gate, &v, &InputId::new())).unwrap().unwrap();
        self.w.n.posted("gate_answered").pop().unwrap().text
    }
}

/// What a gate asks about is what it was given, any number of any kind, and nothing it only comes
/// after. Its answer says which by their numbers, never by a title or an option's words; what goes
/// with it names the next command, whose inputs are the same and the answer.
#[test]
fn a_gate_asks_about_what_it_was_given_and_nothing_else() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let design = d.plain(Kind::Design, &[]);
    d.done(&design);
    let (one, two) = (d.output(&design), d.handed(Kind::Implement));
    let pick = |option: &str, note: Option<&str>| Verdict::Answered { option: option.into(), note: note.map(Into::into) };
    let table = [
        ("decide", Verdict::Done(None), "The user confirmed{ gate G|d1 v1 in gate G|d1 v1, d2 v1 in gate G}."),
        ("decide", Verdict::Done(Some("go".into())), "The user confirmed{ gate G|d1 v1 in gate G|d1 v1, d2 v1 in gate G}.\n\ngo"),
        ("decide", Verdict::Problem("which one?".into()), "The user did not confirm{ gate G|d1 v1 in gate G|d1 v1, d2 v1 in gate G}.\n\nwhich one?"),
        ("decide", pick("hold", Some("after the release")), "The user answered gate G{|, which asked about d1 v1,|, which asked about d1 v1, d2 v1,} with option `hold`; its words: `workriver task show G`.\n\nafter the release"),
        ("decide", pick(OTHER, Some("ask first")), "The user answered gate G{|, which asked about d1 v1,|, which asked about d1 v1, d2 v1,} with none of its options: Other (`other`), with a note saying what to do instead.\n\nask first"),
        ("deploy", Verdict::Done(None), "The user answered the gate{|, which asked about d1 v1|, which asked about d1 v1, d2 v1}: done."),
        ("test", Verdict::Problem("it breaks".into()), "The user answered the gate{|, which asked about d1 v1|, which asked about d1 v1, d2 v1}: problem.\n\nit breaks"),
    ];
    let mut doc = 2;
    for (subkind, verdict, says) in table {
        for (n, given) in [vec![], inputs(&[&one]), inputs(&[&one, &two])].into_iter().enumerate() {
            let options = if matches!(verdict, Verdict::Answered { .. }) { two_options() } else { vec![] };
            // It comes after the design each time.
            let gate = d.add(Kind::Gate, &[&design], NewTask { inputs: given.clone(), options, ..d.w.new_task(&d.t, Kind::Gate, "which way?") });
            if subkind != "decide" {
                w.n.raw().execute("UPDATE task SET subkind = ?1 WHERE id = ?2", [subkind, gate.as_str()]).unwrap();
            }
            let told = d.answer(&gate, verdict.clone());
            let (before, rest) = says.split_once('{').unwrap();
            let (which, after) = rest.split_once('}').unwrap();
            let which = which.split('|').nth(n).unwrap();
            let space = if which.starts_with('d') { " " } else { "" };
            assert_eq!(told, format!("{before}{space}{which}{after}").replace('G', gate.as_str()), "{subkind}, {n}");
            assert_eq!(d.given(&d.t.tl, &gate), given.iter().map(|i| (i.clone(), Use::Input)).collect::<Vec<_>>());
            doc += 1;
            let answer = d.output(&gate);
            let named: String = given.iter().chain([&answer]).map(|i| format!(" --input {i}")).collect();
            let with = w.n.b.read(|v| work::answered_with(w.n.b, v, &gate, &answer, false)).unwrap();
            assert_eq!(with, format!("Output d{doc} v1. Next, if you decide that work follows: `workriver task add {} --kind KIND --after {gate}{named} --title OUTCOME --file JOB`. Nothing follows from the answer by itself.", d.t.intent));
        }
    }
    // Nothing the user said, nor a newer version, keeps a version from being given.
    w.n.raw().execute("UPDATE task_output SET doc = 1, version = 2 WHERE message_id = ?1", [two.as_str()]).unwrap();
    let gate = d.add(Kind::Gate, &[], NewTask { inputs: inputs(&[&one]), ..d.w.new_task(&d.t, Kind::Gate, "?") });
    assert!(d.answer(&gate, Verdict::Done(None)).starts_with("The user confirmed d1 v1 in gate"));
    d.add(Kind::Implement, &[&gate], NewTask { inputs: inputs(&[&one]), ..d.w.new_task(&d.t, Kind::Implement, "x") });
}

/// Who handed in what a gate was given, of any kind, is awaited while that gate is not answered;
/// not for a gate that only comes after it, nor for a task that is no gate.
#[test]
fn an_agent_is_awaited_by_the_gates_that_ask_about_its_outputs() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let kept = |x: &workriver::access::AgentRef| w.n.b.read(|v| work::awaited(w.n.b, v, &x.id)).unwrap();
    let other = d.handed(Kind::Design);
    for kind in [Kind::Design, Kind::Research, Kind::Implement, Kind::Review, Kind::Tests] {
        let (x, c) = w.worker(&d.t, &model("codex", None));
        let result = w.delivered(&d.t, kind, None, &x.id, &c, (kind == Kind::Review).then(|| sha("a")).as_deref());
        let output = d.output(&result);
        let give = |kind: Kind, id: &MessageId| d.add(kind, &[&result], NewTask { inputs: inputs(&[id]), ..d.w.new_task(&d.t, kind, "x") });
        give(Kind::Implement, &output);
        let aside = give(Kind::Gate, &other);
        assert!(!kept(&x), "{kind:?}: no gate asks about it");
        let gates = [(); 3].map(|()| give(Kind::Gate, &output));
        assert!(kept(&x), "{kind:?}: before they wait");
        w.pass();
        d.answer(&gates[0], Verdict::Done(None));
        w.work().drop_task(&d.t.tl, &gates[1], "not needed").unwrap();
        assert!(kept(&x), "{kind:?}: the third still asks");
        d.answer(&gates[2], Verdict::Problem("no".into()));
        assert!(!kept(&x), "{kind:?}: none asks any more");
        let replaced = give(Kind::Gate, &output);
        assert!(kept(&x));
        w.work().edit_task(&d.t.tl, &replaced, &TaskEdit { inputs: Some(vec![]), ..TaskEdit::default() }).unwrap();
        assert!(!kept(&x), "{kind:?}: it asks about nothing any more");
        for gate in [aside, replaced] {
            w.work().drop_task(&d.t.tl, &gate, "not needed").unwrap();
        }
    }
}

/// A gate after a gate asks once that one is answered, as in the present version.
#[test]
fn a_gate_after_an_answered_gate_waits() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let first = d.plain(Kind::Gate, &[]);
    let second = d.plain(Kind::Gate, &[&first]);
    let state = |t: &TaskId| task_of(&w, &d.t.tl, t).unwrap().task.state;
    w.pass();
    assert_eq!((state(&first), state(&second)), (TaskState::Waiting, TaskState::Todo));
    d.answer(&first, Verdict::Done(None));
    w.pass();
    assert_eq!(state(&second), TaskState::Waiting);
    assert!(d.answer(&second, Verdict::Done(None)).starts_with(&format!("The user confirmed gate {second}.")));
}

/// The first task named in `--after` is the main one: it comes first in the list and in the task's
/// own read, whatever its id; the only one is the main one.
#[test]
fn the_first_task_named_in_after_comes_first() {
    let w = World::new();
    let t = w.team("one");
    let made = |after: &[&TaskId]| w.work().add_task(&t.tl, &t.intent, &NewTask { after: after.iter().map(|a| (*a).clone()).collect(), ..w.new_task(&t, Kind::Research, "look") }).unwrap();
    let (a, b, c) = (made(&[]), made(&[]), made(&[]));
    for (named, read) in [(vec![&a, &b, &c], vec![&a, &b, &c]), (vec![&c, &b, &a], vec![&c, &a, &b]), (vec![&b, &a, &b], vec![&b, &a]), (vec![&c], vec![&c])] {
        let id = made(&named);
        let row = w.n.b.read(|v| work::tasks(w.n.b, v, &t.tl, &t.intent)).unwrap().into_iter().find(|r| r.task.id == id).unwrap();
        assert_eq!((row.after.iter().collect::<Vec<_>>(), task_of(&w, &t.tl, &id).unwrap().after.iter().collect::<Vec<_>>()), (read.clone(), read));
    }
}

/// An intent's list says which implement tasks were delivered with no check run; of no other
/// kind, and no more once one is recorded.
#[test]
fn the_list_says_which_delivered_work_has_no_check() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (built, design, open) = (d.plain(Kind::Implement, &[]), d.plain(Kind::Design, &[]), d.plain(Kind::Implement, &[]));
    d.done(&built);
    d.done(&design);
    let untested = || w.n.b.read(|v| work::tasks(w.n.b, v, &d.t.tl, &d.t.intent)).unwrap().into_iter().filter(|r| r.untested).map(|r| r.task.id).collect::<Vec<_>>();
    assert_eq!(untested(), [built.clone()], "not {design}, nor {open}");
    w.work().add_evidence(&d.t.tl, &built, "cargo test", "12 passed", None).unwrap();
    assert!(untested().is_empty());
}

fn option(id: &str, label: &str) -> GateOption {
    GateOption { id: id.into(), label: label.into(), needs_note: false }
}

fn two_options() -> Vec<GateOption> {
    vec![option("merge", "核对通过后合并并推送"), GateOption { needs_note: true, ..option("hold", "Not yet") }]
}

/// The present version's `only_the_subset_built_from_good_options_is_accepted`, of a list that is
/// no A2UI: when the gate is made and when it is edited, by the same rule; a refusal writes nothing.
#[test]
fn a_gate_offers_only_a_good_list() {
    let w = World::new();
    let t = w.team("one");
    let gate = |options: Vec<GateOption>| NewTask { subkind: Some("decide".into()), options, ..w.new_task(&t, Kind::Gate, "which?") };
    let made = w.work().add_task(&t.tl, &t.intent, &gate(two_options())).unwrap();
    let offered = |id: &TaskId| task_of(&w, &t.tl, id).unwrap().task.options;
    assert_eq!(offered(&made), two_options());
    let list = |ids: &[&str]| ids.iter().map(|id| option(id, "x")).collect::<Vec<_>>();
    let label = |label: &str| vec![option("a", label), option("b", "B")];
    let nine: Vec<String> = (0..9).map(|k| format!("o{k}")).collect();
    let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
    let long = "a".repeat(33);
    let cases = [
        (list(&["a"]), "a choice has 2 to 8 options, not 1"),
        (list(&nine), "a choice has 2 to 8 options, not 9"),
        (list(&["A", "b"]), "an option's ID is 1 to 32 of [a-z0-9-], not \"A\""),
        (list(&["", "b"]), "an option's ID is 1 to 32 of [a-z0-9-], not \"\""),
        (list(&["b", &long]), "an option's ID is 1 to 32 of [a-z0-9-], not \"aaa"),
        (list(&["a", "other"]), "an option's ID may not be other: workriver adds Other with a note to every choice itself"),
        (list(&["a", "b", "a"]), "option a is given twice"),
        (label(" "), "option a's label is one line of 1 to 200 characters"),
        (label("\u{2060}"), "option a's label"),
        (label("\u{200D}\u{200C} "), "option a's label"),
        (label("two\nlines"), "option a's label"),
        (label("two\u{2028}lines"), "option a's label"),
        (label(&"长".repeat(201)), "option a's label"),
    ];
    for (options, says) in cases {
        invalid(w.work().add_task(&t.tl, &t.intent, &gate(options.clone())), says);
        invalid(w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(options), ..TaskEdit::default() }).map(|_| ()), says);
    }
    let tasks = w.n.b.read(|v| work::tasks(w.n.b, v, &t.tl, &t.intent)).unwrap();
    assert_eq!((tasks.iter().filter(|r| r.task.kind == Kind::Gate).count(), offered(&made)), (1, two_options()), "a refusal writes nothing");
    for good in [list(&nine[..8]), label(&"长".repeat(200)), label("👩\u{200D}🚀"), list(&["a", &long[..32]])] {
        w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(good.clone()), ..TaskEdit::default() }).unwrap();
        assert_eq!(offered(&made), good, "the whole list anew");
    }
    // An edit of something else leaves them; an empty list takes them away.
    w.work().edit_task(&t.tl, &made, &TaskEdit { title: Some("another".into()), ..TaskEdit::default() }).unwrap();
    assert!(!offered(&made).is_empty());
    w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(vec![]), ..TaskEdit::default() }).unwrap();
    assert!(offered(&made).is_empty());
}

/// Options are a decide gate's: any other kind of task and any other gate is refused, made or edited.
#[test]
fn only_a_decide_gate_offers_options() {
    let w = World::new();
    let t = w.team("one");
    let kinds = [Kind::Implement, Kind::Review, Kind::Design, Kind::Research, Kind::Tests];
    let all = kinds.map(|k| (k, None)).into_iter().chain(["test", "deploy", "merge"].map(|s| (Kind::Gate, Some(s.to_string()))));
    let reviewed = w.work().add_task(&t.tl, &t.intent, &w.new_task(&t, Kind::Implement, "reviewed")).unwrap();
    for (kind, subkind) in all {
        let commit = (subkind.as_deref() == Some("merge")).then(|| sha("a"));
        let new = NewTask { subkind, commit, reviews: (kind == Kind::Review).then(|| reviewed.clone()), ..w.new_task(&t, kind, "x") };
        let says = "options are for a decide gate: --kind gate --gate decide --option ID=LABEL";
        invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { options: two_options(), ..new.clone() }), says);
        let made = w.work().add_task(&t.tl, &t.intent, &new).unwrap();
        invalid(w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() }), says);
        // Emptied, it is refused as well, and what came with it is not written.
        invalid(w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(vec![]), title: Some("another".into()), ..TaskEdit::default() }), says);
        assert_eq!(task_of(&w, &t.tl, &made).unwrap().task.title, "x");
    }
}

/// What follows a question depends on the pick: nothing is put after a gate that offers options
/// while it is open, and a gate something follows already offers none.
#[test]
fn nothing_follows_a_question_until_it_is_answered() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let ask = || d.add(Kind::Gate, &[], NewTask { options: two_options(), ..d.w.new_task(&d.t, Kind::Gate, "?") });
    let after = |gate: &TaskId| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { after: vec![gate.clone()], ..w.new_task(&d.t, Kind::Implement, "next") });
    let says = "asks the user to choose; add what follows once it is answered";
    let (todo, dropped, answered) = (ask(), ask(), ask());
    invalid(after(&todo), says);
    w.work().drop_task(&d.t.tl, &dropped, "no").unwrap();
    after(&dropped).unwrap();
    w.pass();
    assert_eq!(task_of(&w, &d.t.tl, &answered).unwrap().task.state, TaskState::Waiting);
    invalid(after(&answered), says);
    // It is asked: its list stays as the user reads it.
    invalid(w.work().edit_task(&d.t.tl, &answered, &TaskEdit { options: Some(vec![]), ..TaskEdit::default() }), "");
    d.answer(&answered, Verdict::Answered { option: "merge".into(), note: None });
    after(&answered).unwrap();
    // The other way round: a gate that something follows.
    let first = d.plain(Kind::Implement, &[]);
    let gate = d.plain(Kind::Gate, &[&first]);
    let next = after(&gate).unwrap();
    let edit = || w.work().edit_task(&d.t.tl, &gate, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() });
    invalid(edit(), "follows it already; what follows a question is added once it is answered");
    w.work().drop_task(&d.t.tl, &next, "no").unwrap();
    edit().unwrap();
}

/// What follows a question is one thing, whichever of the two was there first: what is put after
/// it, and a review of it.
#[test]
fn what_follows_a_question_is_the_same_in_both_orders() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let first = d.plain(Kind::Implement, &[]);
    let other = d.plain(Kind::Implement, &[]);
    let review = |of: &TaskId, after: &[&TaskId]| NewTask { reviews: Some(of.clone()), after: after.iter().map(|t| (*t).clone()).collect(), ..w.new_task(&d.t, Kind::Review, "r") };
    type Next<'a> = Box<dyn Fn(&TaskId) -> NewTask + 'a>;
    let table: [(&str, Next<'_>); 3] = [
        ("after", Box::new(|g| NewTask { after: vec![g.clone()], ..w.new_task(&d.t, Kind::Implement, "n") })),
        ("reviews", Box::new(|g| review(g, &[]))),
        ("a review of another, after it", Box::new(|g| review(&other, &[g]))),
    ];
    for (name, next) in table {
        let add = |g: &TaskId| w.work().add_task(&d.t.tl, &d.t.intent, &next(g));
        let gate = |options| d.add(Kind::Gate, &[&first], NewTask { options, ..d.w.new_task(&d.t, Kind::Gate, "?") });
        let question = gate(two_options());
        let got = add(&question);
        assert!(matches!(&got, Err(Error::Invalid(why)) if why.to_string().contains("asks the user to choose; add what follows once it is answered")), "{name}: {got:?}");
        let plain = gate(vec![]);
        add(&plain).unwrap();
        let got = w.work().edit_task(&d.t.tl, &plain, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() });
        assert!(matches!(&got, Err(Error::Invalid(why)) if why.to_string().contains("follows it already")), "{name}: {got:?}");
    }
}

/// Every text that has to say something is refused when nothing of it is seen: spaces, control
/// characters, marks that hide, and joiners alone. A joiner within a text stays.
#[test]
fn a_required_text_is_one_that_shows_something() {
    for unseen in ["", " \n\t", "\u{200D}", "\u{200C}", "\u{200B}\u{2060}", "\u{FEFF} \u{200D}\u{202E}", "\u{0}\u{1b}"] {
        assert!(workriver_chat::shows_nothing(unseen), "{unseen:?}");
    }
    for seen in ["x", "\u{200D}x", "👩\u{200D}🚀", "‹›"] {
        assert!(!workriver_chat::shows_nothing(seen), "{seen:?}");
    }
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let task = d.plain(Kind::Implement, &[]);
    let no = "\u{200D}\u{1b}";
    invalid(w.work().drop_task(&d.t.tl, &task, no), "needs a reason");
    invalid(w.work().add_note(&d.t.tl, &task, no).map(|_| ()), "needs its text");
    invalid(w.work().add_task(&d.t.tl, &d.t.intent, &w.new_task(&d.t, Kind::Implement, no)), "the title is empty");
    let review = d.review(&task);
    let (x, xc) = w.worker(&d.t, &model("codex", None));
    let _ = w.work().assign(&d.t.tl, &review, &x.id).unwrap();
    w.work().start_task(&xc, &review).unwrap();
    let deliver = |note: &str, f: NewFinding| w.work().deliver(&xc, &review, &Delivery { outputs: vec![note.into()], findings: vec![f], reviewed_sha: Some(sha("a1")) });
    invalid(deliver(no, finding(Level::P2, "a")).map(|_| ()), "the delivery note is empty");
    invalid(deliver("seen", NewFinding { impact: no.into(), ..finding(Level::P2, "a") }).map(|_| ()), "impact");
    let f = deliver("seen", finding(Level::P2, "a")).unwrap().remove(0);
    invalid(w.work().decide(&w.user, &f, FindingState::Revised, Some(no)).map(|_| ()), "revise needs a note");
    let _ = w.work().decide(&w.user, &f, FindingState::Deferred, Some(no)).unwrap();
    invalid(w.work().drop_findings(&w.user, &[f], no), "needs a reason");
}

// --- the numbers of what is handed in ---

/// Every delivery and every accepted answer, of any kind of task and whatever it says, is a
/// document of its own in its intent: numbered in the order handed in, with the task's title as
/// it then was. What is refused takes no number, and no other intent's numbers count.
#[test]
fn whatever_a_task_of_any_kind_hands_in_is_numbered_and_what_is_refused_is_not() {
    let w = World::new();
    let (t, other) = (w.team("one"), w.team("two"));
    let d = Designing { w: &w, t };
    let list = |intent: &IntentId, of: Option<&TaskId>| w.n.b.read(|v| work::outputs(w.n.b, v, &w.user, intent, of));
    let mut want = Vec::new();
    // Made in one order, handed in in another.
    let made: Vec<TaskId> = [Kind::Implement, Kind::Design, Kind::Research, Kind::Tests, Kind::Review].map(|k| d.plain(k, &[])).into();
    for id in made.iter().rev() {
        w.work().start_task(&d.t.tl, id).unwrap();
        invalid(w.work().deliver(&d.t.tl, id, &note(" ")), "delivery note is empty");
        let review = task_of(&w, &d.t.tl, id).unwrap().task.kind == Kind::Review;
        w.work().deliver(&d.t.tl, id, &Delivery { reviewed_sha: review.then(|| sha("a")), ..note("done") }).unwrap();
        invalid(w.work().deliver(&d.t.tl, id, &note("again")), "not doing");
        want.push(id.clone());
    }
    let picked = |option: &str, note: Option<&str>| Verdict::Answered { option: option.into(), note: note.map(Into::into) };
    for (subkind, options, verdict) in [
        ("decide", vec![], Verdict::Done(None)), ("deploy", vec![], Verdict::Done(Some("live".into()))), ("test", vec![], Verdict::Problem("it breaks".into())),
        ("decide", two_options(), picked("merge", None)), ("decide", two_options(), picked(OTHER, Some("neither"))),
    ] {
        let gate = w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { subkind: Some(subkind.into()), options, ..w.new_task(&d.t, Kind::Gate, &format!("{subkind}?")) }).unwrap();
        let answer = |v: &Verdict| w.n.b.write(|u| w.work().answer_gate(u, &gate, v, &InputId::new())).unwrap();
        assert!(answer(&verdict).is_err(), "it does not wait yet");
        w.pass();
        answer(&verdict).unwrap();
        assert!(answer(&verdict).is_err(), "answered already");
        want.push(gate);
    }
    let late = w.task(&other, Kind::Implement, None);
    w.work().start_task(&other.tl, &late).unwrap();
    w.work().deliver(&other.tl, &late, &note("done")).unwrap();
    // Renamed since: a version keeps the title it was handed in with.
    w.n.raw().execute("UPDATE task SET title = 'renamed'", []).unwrap();

    let got = list(&d.t.intent, None).unwrap();
    assert_eq!(got.iter().map(|o| (o.task.clone(), o.doc, o.version)).collect::<Vec<_>>(), want.iter().cloned().zip(1..).map(|(t, n)| (t, n, 1)).collect::<Vec<_>>());
    assert_eq!(got.iter().map(|o| o.title.as_str()).collect::<Vec<_>>(), ["Review", "Tests", "Research", "Design", "Implement", "decide?", "deploy?", "test?", "decide?", "decide?"]);
    assert_eq!(got.iter().map(|o| o.gate).collect::<Vec<_>>(), [[false; 5], [true; 5]].concat());
    // Each is the message that has it, and the one its task shows.
    let messages: Vec<_> = w.n.posted("delivered").into_iter().chain(w.n.posted("gate_answered")).map(|m| m.id).collect();
    for o in &got {
        assert!(messages.contains(&o.id));
        assert_eq!(task_of(&w, &w.user, &o.task).unwrap().output.as_ref(), Some(o));
        assert_eq!(list(&d.t.intent, Some(&o.task)).unwrap(), std::slice::from_ref(o));
    }
    assert_eq!(list(&other.intent, None).unwrap().iter().map(|o| (o.task.clone(), o.doc)).collect::<Vec<_>>(), [(late.clone(), 1)]);
    invalid(list(&d.t.intent, Some(&late)), "another intent");
}

/// What was handed in always has its number. A record of it that is gone is a fault, never
/// "no output"; only the tasks a read is about are read.
#[test]
fn a_number_that_is_gone_is_a_fault_of_the_reads_that_need_it_alone() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let [design, gate, build, aside] = [d.plain(Kind::Design, &[]), d.plain(Kind::Gate, &[]), d.plain(Kind::Implement, &[]), d.plain(Kind::Implement, &[])];
    let next = d.plain(Kind::Implement, &[&design]);
    for id in [&design, &build, &aside] {
        d.done(id);
    }
    w.pass();
    d.answer(&gate, Verdict::Done(None));
    let told = |id: &TaskId| w.n.b.read(|v| {
        let o = work::outputs(w.n.b, v, &w.user, &d.t.intent, Some(id)).unwrap();
        Ok::<_, Error>(o.first().map(|o| o.id.clone()))
    }).unwrap().unwrap();
    let messages = [&design, &gate].map(told);
    // Unreadable, and of a task no other read here is about.
    w.n.raw().execute("UPDATE task_output SET message_id = 'x' WHERE task_id = ?1", [aside.as_str()]).unwrap();
    w.n.raw().execute("DELETE FROM task_output WHERE task_id <> ?1", [aside.as_str()]).unwrap();
    let gone = |r: Result<(), Error>, what: &str| assert!(matches!(&r, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken), "{what}: {r:?}");
    for id in [&design, &gate, &build] {
        gone(task_of(&w, &d.t.tl, id).map(|_| ()), "a task");
    }
    for m in &messages {
        gone(w.n.b.read(|v| work::answered_with(w.n.b, v, &gate, m, false)).map(|_| ()).map_err(Error::Fault), "a message");
    }
    // One that handed in nothing has none, and that is no fault.
    assert!(task_of(&w, &d.t.tl, &next).unwrap().output.is_none());
}

// --- the versions a task is given ---

impl Designing<'_> {
    /// The number of what `task` handed in, which its message has.
    fn output(&self, task: &TaskId) -> MessageId {
        task_of(self.w, &self.w.user, task).unwrap().output.unwrap().id
    }
    /// A delivered task's output.
    fn handed(&self, kind: Kind) -> MessageId {
        let t = self.plain(kind, &[]);
        self.done(&t);
        self.output(&t)
    }
    fn given(&self, c: &Calling, task: &TaskId) -> Vec<(MessageId, Use)> {
        task_of(self.w, c, task).unwrap().given.into_iter().map(|g| (g.id, g.used)).collect()
    }
}

fn inputs(ids: &[&MessageId]) -> Vec<MessageId> {
    ids.iter().map(|i| (*i).clone()).collect()
}

/// 100 different outputs at the most, asked when a task is made and when it is edited, before any
/// is looked up; one named again counts once.
#[test]
fn a_task_is_given_a_hundred_outputs_at_the_most() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let own = d.handed(Kind::Design);
    let made = |inputs: Vec<MessageId>| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { inputs, ..w.new_task(&d.t, Kind::Implement, "next") });
    let t = made(vec![own.clone(); 101]).unwrap();
    let edited = |inputs: Vec<MessageId>| w.work().edit_task(&d.t.tl, &t, &TaskEdit { inputs: Some(inputs), ..TaskEdit::default() });
    let several = |n: usize| (0..n).map(|_| message_id()).collect::<Vec<_>>();
    let over = "a task is given at most 100 outputs, not 101";
    invalid(made(several(101)), over);
    invalid(edited(several(101)).map(|_| ()), over);
    assert!(matches!(made(several(100)), Err(Error::Missing(_))) && matches!(edited(several(100)), Err(Error::Missing(_))), "as many are looked up");
    assert_eq!(d.given(&d.t.tl, &t), [(own, Use::Input)]);
}

/// Only what was handed in within the task's own intent is given to it, whatever kind of task
/// handed it in and whatever kind it is given to; a refusal writes nothing.
#[test]
fn a_task_is_given_what_its_own_intent_handed_in_and_nothing_else() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let other = Designing { w: &w, t: w.team("two") };
    let open = d.plain(Kind::Design, &[]);
    let gate = d.plain(Kind::Gate, &[]);
    d.answer(&gate, Verdict::Done(None));
    let named = MessageId::parse(open.as_str()).unwrap();
    let root = task_of(&w, &d.t.tl, &open).unwrap().task.thread_root;
    let (own, elsewhere) = (d.handed(Kind::Design), other.handed(Kind::Design));
    let table: [(&str, MessageId, Option<&str>); 8] = [
        ("a design", own.clone(), None),
        ("code", d.handed(Kind::Implement), None),
        ("a review", d.handed(Kind::Review), None),
        ("the user's answer", d.output(&gate), None),
        ("of another intent", elsewhere, Some("is of another intent")),
        ("a task that is not delivered", named, Some("output")),
        ("a message that is no output", root, Some("output")),
        ("nothing", message_id(), Some("output")),
    ];
    for (what, id, refused) in table {
        for kind in [Kind::Implement, Kind::Design, Kind::Research, Kind::Tests, Kind::Review, Kind::Gate] {
            let count = || w.n.b.read(|v| work::tasks(w.n.b, v, &d.t.tl, &d.t.intent)).unwrap().len();
            let before = count();
            let made = w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { inputs: inputs(&[&id]), ..w.new_task(&d.t, kind, "next") });
            let edited = d.add(kind, &[], NewTask { inputs: inputs(&[&own]), ..d.w.new_task(&d.t, kind, "edited") });
            let edit = w.work().edit_task(&d.t.tl, &edited, &TaskEdit { title: Some("renamed".into()), inputs: Some(inputs(&[&id])), ..TaskEdit::default() });
            let title = task_of(&w, &d.t.tl, &edited).unwrap().task.title;
            match refused {
                None => {
                    assert_eq!(d.given(&d.t.tl, &made.unwrap()), [(id.clone(), Use::Input)], "{what} for {kind:?}");
                    edit.unwrap();
                    assert_eq!(d.given(&d.t.tl, &edited), [(id.clone(), Use::Input)], "{what} for {kind:?}");
                }
                Some(says) => {
                    for r in [made.map(|_| ()), edit] {
                        assert!(matches!(&r, Err(Error::Invalid(why) | Error::Missing(why)) if why.to_string().contains(says)), "{what} for {kind:?}: {r:?}");
                    }
                    assert_eq!((count(), title.as_str()), (before + 1, "edited"), "{what} for {kind:?}");
                    assert_eq!(d.given(&d.t.tl, &edited), [(own.clone(), Use::Input)]);
                }
            }
        }
    }
}

/// What a task is given is replaced as a whole until it is started, or a gate waits; never after.
#[test]
fn what_a_task_is_given_is_replaced_until_it_is_started() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (a, b, c) = (d.handed(Kind::Design), d.handed(Kind::Research), d.handed(Kind::Design));
    let edit = |t: &TaskId, ids: Option<&[&MessageId]>| w.work().edit_task(&d.t.tl, t, &TaskEdit { inputs: ids.map(inputs), ..TaskEdit::default() });
    let has = |t: &TaskId| d.given(&d.t.tl, t).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    // Twice the same is once; the order is the documents'.
    let t = d.add(Kind::Implement, &[], NewTask { inputs: inputs(&[&b, &a, &b]), ..d.w.new_task(&d.t, Kind::Implement, "x") });
    assert_eq!(has(&t), [a.clone(), b.clone()]);
    for (ids, want) in [(&[&c, &b][..], &[&b, &c][..]), (&[&a], &[&a]), (&[], &[]), (&[&b, &a], &[&a, &b])] {
        edit(&t, Some(ids)).unwrap();
        assert_eq!(has(&t), inputs(want));
        edit(&t, None).unwrap();
        assert_eq!(has(&t), inputs(want), "an edit of nothing leaves them");
    }
    let reach = |state: TaskState| {
        let gate = matches!(state, TaskState::Waiting | TaskState::Answered);
        let kind = if gate { Kind::Gate } else { Kind::Implement };
        let t = d.add(kind, &[], NewTask { inputs: inputs(&[&a]), ..d.w.new_task(&d.t, kind, "x") });
        match state {
            TaskState::Doing => w.work().start_task(&d.t.tl, &t).unwrap(),
            TaskState::Delivered => _ = d.done(&t),
            TaskState::Dropped => _ = w.work().drop_task(&d.t.tl, &t, "no").unwrap(),
            TaskState::Waiting => w.pass(),
            TaskState::Answered => _ = d.answer(&t, Verdict::Done(None)),
            TaskState::Todo => {}
        }
        t
    };
    for state in [TaskState::Doing, TaskState::Delivered, TaskState::Dropped, TaskState::Waiting, TaskState::Answered] {
        let t = reach(state);
        assert_eq!(task_of(&w, &d.t.tl, &t).unwrap().task.state, state);
        for ids in [&[&b][..], &[]] {
            invalid(edit(&t, Some(ids)), "what it asks is not rewritten any more");
        }
        assert_eq!(has(&t), [a.clone()], "{state:?}");
    }
}

/// A review's subject is a task, for its code, or an output. Only one whose subject is an output
/// names no commit; an input beside it changes nothing.
#[test]
fn a_review_of_a_document_names_no_commit_and_any_other_does() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (code, design) = (d.plain(Kind::Implement, &[]), d.plain(Kind::Design, &[]));
    d.done(&code);
    d.done(&design);
    let (doc, more) = (d.output(&design), d.handed(Kind::Research));
    let as_task = |id: &MessageId| TaskId::parse(id.as_str()).unwrap();
    let table: [(&str, Option<TaskId>, Vec<MessageId>, bool); 7] = [
        ("nothing named", None, vec![], true),
        ("an input alone", None, inputs(&[&doc]), true),
        ("a task", Some(code.clone()), vec![], true),
        ("a task that handed in a document", Some(design.clone()), vec![], true),
        ("a task and an input", Some(code.clone()), inputs(&[&doc]), true),
        ("a document", Some(as_task(&doc)), vec![], false),
        ("a document, and inputs, itself among them", Some(as_task(&doc)), inputs(&[&more, &doc]), false),
    ];
    for (what, reviews, given, commit) in table {
        let named = given.iter().filter(|i| commit || **i != doc).map(|i| (i.clone(), Use::Input));
        let mut want: Vec<_> = named.chain((!commit).then(|| (doc.clone(), Use::Review))).collect();
        want.sort();
        let t = d.add(Kind::Review, &[], NewTask { reviews: reviews.clone(), inputs: given, ..d.w.new_task(&d.t, Kind::Review, what) });
        let listed = w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &d.t.intent)).unwrap();
        let row = listed.iter().find(|r| r.task.id == t).unwrap();
        let wire = serde_json::to_value(workriver::http::wire::work::TaskRow::from(row)).unwrap();
        let subject = if commit { reviews.as_ref() } else { Some(&design) };
        assert_eq!(wire["review_of"].as_str(), subject.map(TaskId::as_str), "{what}");
        assert!(row.after.is_empty(), "{what}");
        let mut has = d.given(&d.t.tl, &t);
        has.sort();
        assert_eq!((has, task_of(&w, &d.t.tl, &t).unwrap().task.reviews), (want, reviews.filter(|_| commit)), "{what}");
        w.work().start_task(&d.t.tl, &t).unwrap();
        let deliver = |on: Option<String>| w.work().deliver(&d.t.tl, &t, &Delivery { findings: vec![finding(Level::P2, "x")], reviewed_sha: on, ..note("read") }).map(|_| ());
        if commit {
            invalid(deliver(Some("HEAD".into())), "the reviewed commit must be a full id");
            invalid(deliver(None), "the reviewed commit is empty");
            deliver(Some(sha("a"))).unwrap();
        } else {
            // Named, it would count as a review of that commit where the branch is merged.
            invalid(deliver(Some(sha("a"))), "only a review of code or a tests task names a commit it looked at");
            deliver(None).unwrap();
        }
    }
    // An edit of the inputs leaves the subject; what is neither, and what is elsewhere, is refused.
    let t = d.add(Kind::Review, &[], NewTask { reviews: Some(as_task(&doc)), ..d.w.new_task(&d.t, Kind::Review, "r") });
    for (ids, more) in [(inputs(&[&doc, &more]), Some((more.clone(), Use::Input))), (vec![], None)] {
        w.work().edit_task(&d.t.tl, &t, &TaskEdit { inputs: Some(ids), ..TaskEdit::default() }).unwrap();
        assert_eq!(d.given(&d.t.tl, &t), [(doc.clone(), Use::Review)].into_iter().chain(more).collect::<Vec<_>>());
    }
    let other = Designing { w: &w, t: w.team("two") };
    let of = |id: TaskId| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { reviews: Some(id), ..w.new_task(&d.t, Kind::Review, "r") });
    assert!(matches!(of(TaskId::new()), Err(Error::Missing(why)) if why.to_string().contains("task or output")));
    invalid(of(as_task(&other.handed(Kind::Design))), "the reviewed output is of another intent");
    invalid(of(other.plain(Kind::Implement, &[])), "the reviewed task is of another intent");
}

/// What a task was given stays the version it was given; that a newer one is there is said, the
/// newest, of its own document alone. A number that is gone is a fault.
#[test]
fn a_newer_version_is_said_and_takes_no_place() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let [first, second, third, aside] = [(); 4].map(|()| d.handed(Kind::Design));
    // Another intent's document of the same number has versions of its own.
    let other = Designing { w: &w, t: w.team("two") };
    let [foreign, _] = [(); 2].map(|()| other.handed(Kind::Design));
    w.n.raw().execute("UPDATE task_output SET doc = 1, version = 9 WHERE intent_id = ?1 AND doc = 2", [other.t.intent.as_str()]).unwrap();
    let t = d.add(Kind::Implement, &[], NewTask { inputs: inputs(&[&first, &aside]), ..d.w.new_task(&d.t, Kind::Implement, "x") });
    let foreign = other.add(Kind::Implement, &[], NewTask { inputs: inputs(&[&foreign]), ..other.w.new_task(&other.t, Kind::Implement, "x") });
    let version = |n: i64, of: &MessageId| w.n.raw().execute("UPDATE task_output SET doc = 1, version = ?1 WHERE message_id = ?2", workriver::store::rusqlite::params![n, of.as_str()]).unwrap();
    let seen = |c: &Calling, t: &TaskId| task_of(&w, c, t).unwrap().given.into_iter().map(|g| (g.id, g.newer.map(|n| (n.id, n.version)))).collect::<Vec<_>>();
    assert_eq!(seen(&d.t.tl, &t), [(first.clone(), None), (aside.clone(), None)]);
    for (n, id) in [(2, &second), (3, &third)] {
        version(n, id);
        assert_eq!(seen(&d.t.tl, &t), [(first.clone(), Some((id.clone(), n))), (aside.clone(), None)]);
    }
    assert_eq!(seen(&other.t.tl, &foreign)[0].1.as_ref().map(|(_, n)| *n), Some(9));
    let newest = d.add(Kind::Implement, &[], NewTask { inputs: inputs(&[&third]), ..d.w.new_task(&d.t, Kind::Implement, "x") });
    assert_eq!(seen(&d.t.tl, &newest), [(third, None)]);
    w.n.raw().execute("DELETE FROM task_output WHERE message_id = ?1", [aside.as_str()]).unwrap();
    assert!(matches!(task_of(&w, &d.t.tl, &t), Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken));
}

/// A blind worker reads what its task was given, once that is started and for good; before it, and
/// anything else ever, is not there. Its task names the ids and nothing of them.
#[test]
fn a_blind_worker_reads_what_its_task_was_given_and_nothing_else() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let gate = d.plain(Kind::Gate, &[]);
    d.answer(&gate, Verdict::Done(None));
    let (doc, input, taken, other) = (d.handed(Kind::Design), d.output(&gate), d.handed(Kind::Design), d.handed(Kind::Design));
    let blind = d.add(Kind::Review, &[], NewTask { blind: true, reviews: Some(TaskId::parse(doc.as_str()).unwrap()), inputs: inputs(&[&taken]), ..d.w.new_task(&d.t, Kind::Review, "blind") });
    let (_, c) = w.blind_worker(&d.t, &blind, &model("claude", None));
    w.work().edit_task(&d.t.tl, &blind, &TaskEdit { inputs: Some(inputs(&[&input])), ..TaskEdit::default() }).unwrap();
    // A newer version of what it was given, which it is not told of.
    w.n.raw().execute("UPDATE task_output SET doc = (SELECT doc FROM task_output WHERE message_id = ?1), version = 2 WHERE message_id = ?2", [doc.as_str(), other.as_str()]).unwrap();
    let read = |id: &MessageId| w.n.b.read(|v| work::output(w.n.b, v, &c, id)).map(|(o, _)| o.id);
    let there = |state: &str, open: bool| {
        for id in [&doc, &input] {
            match read(id) {
                Ok(got) => assert!(open && got == *id, "{state}"),
                Err(e) => assert!(!open && matches!(&e, Error::Missing(_)), "{state}: {e:?}"),
            }
        }
        let own = task_of(&w, &d.t.tl, &blind).unwrap().output.map(|o| o.id);
        for id in [&taken, &other, &message_id()].into_iter().chain(&own) {
            assert!(matches!(read(id), Err(Error::Missing(why)) if why.to_string() == format!("output {id}")), "{state}");
        }
        let seen = task_of(&w, &c, &blind).unwrap();
        assert!(seen.output.is_none() && seen.given.iter().all(|g| g.output.is_none() && g.newer.is_none()), "{state}");
        let mut ids: Vec<_> = seen.given.into_iter().map(|g| (g.id, g.used)).collect();
        let mut want = vec![(doc.clone(), Use::Review), (input.clone(), Use::Input)];
        ids.sort();
        want.sort();
        assert_eq!(ids, want, "{state}");
    };
    there("todo", false);
    w.work().start_task(&c, &blind).unwrap();
    there("doing", true);
    w.work().deliver(&c, &blind, &note("read")).unwrap();
    there("delivered", true);
}

// --- new versions, and several documents in one delivery ---

impl Designing<'_> {
    fn started(&self, kind: Kind, revises: &[&MessageId]) -> TaskId {
        let t = self.add(kind, &[], NewTask { revises: inputs(revises), ..self.w.new_task(&self.t, kind, "change it") });
        self.w.work().start_task(&self.t.tl, &t).unwrap();
        t
    }
    fn hand_in(&self, task: &TaskId, outputs: Vec<Written>) -> Result<(), Error> {
        self.w.work().deliver(&self.t.tl, task, &Delivery { outputs, ..Delivery::default() }).map(|_| ())
    }
    /// (document, version, the version it was made from, title) of each output of the intent.
    fn numbers(&self) -> Vec<(i64, i64, Option<i64>, String)> {
        let all = self.w.n.b.read(|v| work::outputs(self.w.n.b, v, &self.t.tl, &self.t.intent, None)).unwrap();
        all.into_iter().map(|o| (o.doc, o.version, o.base.map(|b| b.version), o.title)).collect()
    }
    fn told(&self, task: &TaskId) -> String {
        let message = task_of(self.w, &self.w.user, task).unwrap().task.delivery.unwrap();
        self.w.n.b.read(|v| work::delivered_with(self.w.n.b, v, task, &message)).unwrap().unwrap()
    }
}

fn written(text: &str, of: Option<&MessageId>, title: Option<&str>) -> Written {
    Written { text: text.into(), of: of.cloned(), title: title.map(str::to_string) }
}

/// Two tasks that change the same version each make the next one, and both say what they were made
/// from; a delivery made again makes none, and one task's version is what another then changes.
#[test]
fn a_changed_document_is_its_next_version_whoever_else_changes_it() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let other = Designing { w: &w, t: w.team("two") };
    other.handed(Kind::Design);
    let (one, aside) = (d.handed(Kind::Design), d.handed(Kind::Design));
    let (a, b) = (d.started(Kind::Design, &[&one]), d.started(Kind::Implement, &[&one]));
    d.hand_in(&a, vec![written("a's", Some(&one), None)]).unwrap();
    invalid(d.hand_in(&a, vec![written("a's", Some(&one), None)]), "not doing");
    d.hand_in(&b, vec![written("b's", Some(&one), Some("a new name"))]).unwrap();
    let c = d.started(Kind::Design, &[&d.output(&b)]);
    d.hand_in(&c, vec![written("c's", Some(&d.output(&b)), None)]).unwrap();
    let design = "Design".to_string();
    let v = |version, base, title: &str| (1, version, base, title.to_string());
    assert_eq!(d.numbers(), [v(1, None, "Design"), v(2, Some(1), "Design"), v(3, Some(1), "a new name"), v(4, Some(3), "a new name"), (2, 1, None, design.clone())]);
    assert_eq!(other.numbers(), [(1, 1, None, design)]);
    assert_eq!([&a, &b].map(|t| d.told(t)), ["Output d1 v2 (based on d1 v1).", "Output d1 v3 (based on d1 v1). No checks run."]);
    // Its base is a record: gone, the version made from it is not read as a new document.
    w.n.raw().execute("DELETE FROM task_output WHERE message_id = ?1", [d.output(&b).as_str()]).unwrap();
    assert!(matches!(task_of(&w, &d.t.tl, &c), Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken));
    assert!(task_of(&w, &d.t.tl, &d.plain(Kind::Design, &[])).is_ok() && w.n.b.read(|v| work::output(w.n.b, v, &d.t.tl, &aside)).is_ok());
}

/// What a task is to change is one version each of documents its intent's agents wrote; it counts
/// with its inputs, is one of them when named as both, and is replaced or taken away until the start.
#[test]
fn a_task_is_named_what_to_change_until_it_starts() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let other = Designing { w: &w, t: w.team("two") };
    let gate = d.plain(Kind::Gate, &[]);
    d.answer(&gate, Verdict::Done(None));
    let (one, two, answer, foreign) = (d.handed(Kind::Design), d.handed(Kind::Research), d.output(&gate), other.handed(Kind::Design));
    let next = d.started(Kind::Design, &[&one]);
    d.hand_in(&next, vec![written("v2", Some(&one), None)]).unwrap();
    let later = d.output(&next);
    let t = d.add(Kind::Design, &[], NewTask { inputs: inputs(&[&one, &two]), revises: inputs(&[&one, &one]), ..d.w.new_task(&d.t, Kind::Design, "x") });
    let has = || d.given(&d.t.tl, &t);
    assert_eq!(has(), [(one.clone(), Use::Revise), (two.clone(), Use::Input)]);
    let edit = |id: &TaskId, inputs: Option<Vec<MessageId>>, revises: Option<Vec<MessageId>>| w.work().edit_task(&d.t.tl, id, &TaskEdit { inputs, revises, ..TaskEdit::default() });
    let none = || Some(Vec::new());
    let table: [(Option<Vec<MessageId>>, Option<Vec<MessageId>>, Vec<(MessageId, Use)>); 8] = [
        (none(), None, vec![(one.clone(), Use::Revise)]),
        (Some(inputs(&[&two])), None, vec![(one.clone(), Use::Revise), (two.clone(), Use::Input)]),
        (Some(inputs(&[&two, &one])), None, vec![(one.clone(), Use::Revise), (two.clone(), Use::Input)]),
        (None, Some(inputs(&[&later])), vec![(later.clone(), Use::Revise), (two.clone(), Use::Input)]),
        (None, Some(inputs(&[&two])), vec![(two.clone(), Use::Revise)]),
        (Some(inputs(&[&two])), none(), vec![(two.clone(), Use::Input)]),
        (Some(inputs(&[&two])), Some(inputs(&[&two])), vec![(two.clone(), Use::Revise)]),
        (none(), none(), vec![]),
    ];
    for (n, (inputs, revises, want)) in table.into_iter().enumerate() {
        edit(&t, inputs, revises).unwrap();
        assert_eq!(has(), want, "edit {n}");
    }
    // Refused the same when it is made and when it is edited, and then as it was.
    edit(&t, Some(inputs(&[&one])), Some(inputs(&[&two]))).unwrap();
    let before = has();
    let many = (0..99).map(|_| message_id()).collect::<Vec<_>>();
    for (kind, given, revises, says) in [
        (Kind::Design, vec![], vec![one.clone(), later.clone()], "two versions of d2 are named to change"),
        (Kind::Design, vec![], vec![answer.clone()], "the user's answer, which has no new version"),
        (Kind::Design, vec![], vec![foreign], "is of another intent"),
        (Kind::Design, many, vec![one.clone(), two.clone()], "at most 100 outputs, not 101"),
        (Kind::Gate, vec![one.clone()], vec![one.clone()], "a gate changes no document"),
    ] {
        let count = || w.n.b.read(|v| work::tasks(w.n.b, v, &d.t.tl, &d.t.intent)).unwrap().len();
        let edited = if kind == Kind::Gate { d.plain(kind, &[]) } else { t.clone() };
        let made = count();
        invalid(w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { inputs: given.clone(), revises: revises.clone(), ..w.new_task(&d.t, kind, "x") }).map(|_| ()), says);
        invalid(edit(&edited, Some(given), Some(revises)), says);
        assert_eq!((count(), has()), (made, before.clone()), "{says}");
    }
    let review = |revises: &[&MessageId]| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { reviews: Some(TaskId::parse(one.as_str()).unwrap()), revises: inputs(revises), ..w.new_task(&d.t, Kind::Review, "r") });
    invalid(review(&[&one]).map(|_| ()), "is what the task reviews");
    let r = review(&[&two]).unwrap();
    invalid(edit(&r, None, Some(inputs(&[&one]))), "is what the task reviews");
    assert_eq!(d.given(&d.t.tl, &r), [(one.clone(), Use::Review), (two, Use::Revise)]);
    w.work().start_task(&d.t.tl, &t).unwrap();
    invalid(edit(&t, None, none()), "not rewritten any more");
}

/// One delivery hands in several documents, numbered in its order: each a message of its thread,
/// the first alone to the teamlead, who is told of all and of what was not changed.
#[test]
fn a_delivery_hands_in_several_documents() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (one, two, three) = (d.handed(Kind::Design), d.handed(Kind::Design), d.handed(Kind::Design));
    // The third is only given to be read.
    let t = d.add(Kind::Design, &[], NewTask { inputs: inputs(&[&three]), revises: inputs(&[&one, &two]), ..d.w.new_task(&d.t, Kind::Design, "change it") });
    w.work().start_task(&d.t.tl, &t).unwrap();
    let refused = [
        (vec![], "1 to 100 texts, not 0"),
        (vec![written("x", None, Some("t")); 101], "1 to 100 texts, not 101"),
        (vec![written("x", Some(&three), None)], "is not one the teamlead named for this task to change"),
        (vec![written("x", Some(&one), None), written("y", Some(&one), None)], "has two new versions in the list"),
        (vec![written("x", Some(&one), None), written("y", None, None)], "output 2 of the list is a new document and needs a title"),
        (vec![written("x", Some(&one), None), written(" ", Some(&two), None)], "the delivery note of output 2 of the list is empty"),
        (vec![written("x", Some(&one), None), written("y", None, Some("\u{200B} "))], "the title of output 2 of the list is empty"),
        (vec![written("x", None, Some(""))], "the title is empty"),
    ];
    let (messages, numbers) = (w.n.posted("delivered").len(), d.numbers());
    for (outputs, says) in refused {
        invalid(d.hand_in(&t, outputs), says);
    }
    assert_eq!((w.n.posted("delivered").len(), d.numbers()), (messages, numbers), "a refusal writes nothing");
    d.hand_in(&t, vec![written("the steps", None, Some("St\u{200B}eps")), written("the next", Some(&one), None), written("why", None, Some("Why"))]).unwrap();
    let new = |doc, title: &str| (doc, 1, None, title.to_string());
    assert_eq!(d.numbers(), [new(1, "Design"), (1, 2, Some(1), "Design".into()), new(2, "Design"), new(3, "Design"), new(4, "Steps"), new(5, "Why")]);
    let seen = task_of(&w, &d.t.tl, &t).unwrap();
    assert_eq!((seen.output.as_ref().map(|o| o.doc), seen.delivery_note.as_deref()), (Some(4), Some("the steps")));
    assert_eq!(seen.more.iter().map(|h| (h.output.doc, h.text.as_deref(), h.long)).collect::<Vec<_>>(), [(1, Some("the next"), false), (5, Some("why"), false)]);
    let posted = w.n.posted("delivered").split_off(messages);
    assert_eq!(posted.iter().map(|m| (m.text.as_str(), m.recipient.is_some())).collect::<Vec<_>>(), [("the steps", true), ("the next", false), ("why", false)]);
    assert!(posted.iter().all(|m| m.root.as_ref() == Some(&seen.task.thread_root)));
    let ids: Vec<_> = seen.more.iter().map(|h| h.output.id.clone()).collect();
    assert_eq!(d.told(&t), format!("Output d4 v1 (new document). Handed in with it: d1 v2 (based on d1 v1): output {}; d5 v1 (new document): output {}. The task was to change d2 v1; no new version of it was handed in.", ids[0], ids[1]));
    // Nothing was to be changed: a new document is no news of what was not done.
    let plain = d.handed(Kind::Design);
    assert_eq!(d.numbers().last().unwrap().0, 6);
    assert_eq!(d.told(&w.n.b.read(|v| work::output(w.n.b, v, &d.t.tl, &plain)).unwrap().0.task), "Output d6 v1 (new document).");
}

/// A blind worker changes what it was given by its id, and is told no more of it; one that reads a
/// version is not told what it was made from, nor what was handed in with it.
#[test]
fn a_blind_worker_changes_a_document_and_is_told_nothing_of_it() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (one, other) = (d.handed(Kind::Design), d.handed(Kind::Design));
    let blind = d.add(Kind::Design, &[], NewTask { blind: true, revises: inputs(&[&one]), ..d.w.new_task(&d.t, Kind::Design, "blind") });
    let (_, c) = w.blind_worker(&d.t, &blind, &model("claude", None));
    w.work().start_task(&c, &blind).unwrap();
    let deliver = |of: &MessageId| w.work().deliver(&c, &blind, &Delivery { outputs: vec![written("mine", Some(of), None), written("and", None, Some("and"))], ..Delivery::default() });
    let refusal = |id: &MessageId| deliver(id).unwrap_err().to_string().replace(id.as_str(), "ID");
    assert_eq!(refusal(&other), refusal(&message_id()), "one that is there and one that is not");
    deliver(&one).unwrap();
    let seen = task_of(&w, &c, &blind).unwrap();
    assert!(seen.output.is_none() && seen.more.is_empty() && seen.given.iter().all(|g| g.output.is_none() && g.newer.is_none()));
    assert_eq!(d.numbers()[1], (1, 2, Some(1), "Design".into()));
}

/// A team with a worker on a task under way, and a gate not yet put before it.
struct Held {
    w: World,
    t: node::world::Team,
    worker: workriver::access::AgentRef,
    wc: Calling,
    task: TaskId,
}

fn held() -> Held {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &task, &worker.id).unwrap();
    w.work().start_task(&wc, &task).unwrap();
    Held { w, t, worker, wc, task }
}

fn before(task: &TaskId) -> NewTask {
    NewTask { blocks: Some(task.clone()), ..new_task_on(None, Kind::Gate, "sign in to the registry") }
}

impl Held {
    fn put(&self, by: &Calling) -> TaskId {
        self.w.work().add_task(by, &self.t.intent, &before(&self.task)).unwrap()
    }
    fn answer(&self, gate: &TaskId, v: Verdict) {
        self.w.n.b.write(|u| self.w.work().answer_gate(u, gate, &v, &InputId::new())).unwrap().unwrap();
    }
    fn of(&self, id: &TaskId) -> work::TaskDetail {
        task_of(&self.w, &self.w.user, id).unwrap()
    }
    /// Who was sent what of a kind.
    fn sent(&self, kind: &str) -> Vec<(String, String)> {
        let name = |r: String| if r == self.worker.id.to_string() { "agent".into() } else { r };
        self.w.n.posted(kind).into_iter().filter_map(|m| Some((name(m.recipient?), m.text))).collect()
    }
    fn who(&self, kind: &str) -> Vec<String> {
        self.sent(kind).into_iter().map(|(who, _)| who).collect()
    }
}

/// T5a: who may put a gate before a task, before which, and with what; a refused one writes and
/// tells nothing.
#[test]
fn t5a_a_gate_is_put_before_a_task_by_its_agent_or_the_teamlead() {
    let h = held();
    let (w, t) = (&h.w, &h.t);
    let other_team = w.team("two");
    let (_, other) = w.worker(t, &model("codex", None));
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: None, ..w.new_task(t, Kind::Review, "blind") });
    let review = blind.unwrap();
    let (_, bc) = w.blind_worker(t, &review, &model("claude", None));
    let add = |c: &Calling, new: &NewTask| w.work().add_task(c, &t.intent, new);
    let count = || w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &t.intent)).unwrap().len();
    let had = count();
    for c in [&other, &other_team.tl, &w.mc, &bc] {
        not_allowed(add(c, &before(&h.task)));
    }
    not_allowed(add(&bc, &before(&review)));
    not_allowed(add(&bc, &NewTask { options: two_options(), subkind: Some("decide".into()), ..before(&review) }));
    not_allowed(add(&h.wc, &w.new_task(t, Kind::Gate, "with nothing it is put before")));
    let new = || before(&h.task);
    invalid(add(&h.wc, &NewTask { blocks: Some(h.task.clone()), ..new_task_on(None, Kind::Implement, "x") }), "only a gate");
    for subkind in ["test", "deploy"] {
        invalid(add(&h.wc, &NewTask { options: two_options(), subkind: Some(subkind.into()), ..new() }), "options are for a decide gate");
    }
    let choice = || NewTask { options: two_options(), subkind: Some("decide".into()), ..new() };
    invalid(add(&h.wc, &NewTask { options: vec![option("one", "One")], ..choice() }), "a choice has 2 to 8 options");
    for misplaced in [
        NewTask { after: vec![h.task.clone()], ..choice() },
        NewTask { line: Some(h.of(&h.task).task.line), ..choice() },
        NewTask { inputs: vec![h.of(&h.task).task.thread_root], ..choice() },
        NewTask { revises: vec![h.of(&h.task).task.thread_root], ..choice() },
        NewTask { reviews: Some(h.task.clone()), ..choice() },
        NewTask { causes: vec![FindingId::new()], ..choice() },
        NewTask { blind: true, ..choice() },
    ] {
        invalid(add(&h.wc, &misplaced), "give it no line");
    }
    let theirs = w.task(&other_team, Kind::Implement, None);
    assert!(add(&t.tl, &before(&theirs)).is_err());
    assert_eq!((count(), w.n.posted("task_held").len()), (had, 0), "a refused one writes and tells nothing");

    // By its agent: the teamlead hears, in the task's thread, where to read the answer.
    let one = add(&h.wc, &new()).unwrap();
    assert_eq!(h.of(&one).task.blocks, Some(h.task.clone()));
    let told = w.n.posted("task_held");
    assert_eq!((h.who("task_held"), told[0].root.clone(), told[0].record.clone()), (vec!["teamlead".to_string()], Some(h.of(&h.task).task.thread_root), Some(one.to_string())));
    assert!(told[0].text.contains(&format!("workriver task show {one}")), "{}", told[0].text);
    // By the teamlead: the agent does.
    let two = add(&t.tl, &new()).unwrap();
    assert_eq!(h.who("task_held"), ["teamlead", "agent"]);
    invalid(add(&t.tl, &before(&one)), "no gate is put before a gate");
    // Before a blind review by the teamlead: its agent is not told, and does not see it.
    let on_blind = add(&t.tl, &before(&review)).unwrap();
    assert_eq!(h.who("task_held").len(), 2);
    let seen = task_of(w, &bc, &review).unwrap();
    assert_eq!((seen.waits_for, h.of(&review).waits_for), (vec![], vec![on_blind]));

    // `blocks` stays whatever happens to either. A test gate cannot acquire options.
    w.work().edit_task(&t.tl, &one, &TaskEdit { title: Some("again".into()), ..TaskEdit::default() }).unwrap();
    invalid(w.work().edit_task(&t.tl, &one, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() }), "options are for a decide gate");
    w.pass();
    h.answer(&one, Verdict::Done(None));
    w.work().drop_task(&t.tl, &two, "x").unwrap();
    w.work().deliver(&h.wc, &h.task, &note("done")).unwrap();
    for g in [&one, &two] {
        assert_eq!(h.of(g).task.blocks, Some(h.task.clone()));
    }
    assert_eq!(h.of(&h.task).task.blocks, None);
    invalid(add(&t.tl, &new()), "is Delivered");
    let gone = w.task(t, Kind::Implement, None);
    w.work().drop_task(&t.tl, &gone, "x").unwrap();
    invalid(add(&t.tl, &before(&gone)), "is Dropped");
}

/// It has nothing before it: whatever became of what the task comes after, it waits in the next
/// pass, and the task's main prerequisite stays; the task waits until every such gate is over.
#[test]
fn a_gate_put_before_a_task_waits_at_once() {
    for first in ["open", "dropped"] {
        let h = held();
        let (w, t) = (&h.w, &h.t);
        let prior = w.task(t, Kind::Implement, None);
        let task = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![prior.clone()], ..w.new_task(&t, Kind::Implement, "after") }).unwrap();
        if first == "dropped" {
            w.work().drop_task(&t.tl, &prior, "x").unwrap();
        }
        w.work().assign(&t.tl, &task, &h.worker.id).unwrap();
        w.work().start_task(&h.wc, &task).unwrap();
        let gates: Vec<TaskId> = (0..2).map(|_| w.work().add_task(&h.wc, &t.intent, &before(&task)).unwrap()).collect();
        w.pass();
        for g in &gates {
            let d = h.of(g);
            assert_eq!((d.task.state, d.after), (TaskState::Waiting, vec![]), "{first}");
        }
        let d = h.of(&task);
        assert_eq!((d.after[0].clone(), d.after.len(), d.waits_for), (prior, 3, gates.clone()));
        h.answer(&gates[0], Verdict::Done(None));
        assert_eq!(h.of(&task).waits_for, gates[1..]);
        h.answer(&gates[1], Verdict::Done(None));
        assert_eq!(h.of(&task).waits_for, vec![]);
    }
}

/// Who the user's answer goes to, once, and what it is told: every state of the task by every life
/// of its agent, a blind review, no agent, the teamlead's own, and a gate that only comes before.
#[test]
fn the_answer_goes_to_the_agent_that_waits_or_else_to_the_teamlead() {
    let lives = ["starting", "running", "lost", "stopped", "closed"];
    let mut cases: Vec<(String, bool)> = Vec::new();
    for state in ["todo", "doing", "delivered", "dropped"] {
        for life in lives {
            cases.push((format!("{state} {life}"), matches!(state, "todo" | "doing") && !matches!(life, "stopped" | "closed")));
        }
    }
    cases.extend(["blind", "no agent", "teamlead's", "only after"].map(|c| (c.to_string(), false)));
    for (case, to_agent) in cases {
        for verdict in [Verdict::Done(Some("signed in".into())), Verdict::Problem("no account".into())] {
            let h = held();
            let (w, t) = (&h.w, &h.t);
            let gate = match case.as_str() {
                "only after" => {
                    let gate = w.task(t, Kind::Gate, None);
                    w.n.raw().execute("INSERT INTO task_dep (task_id, after_id, main, created_at) VALUES (?1, ?2, 0, '2026-01-01T00:00:00.000000Z')", [h.task.as_str(), gate.as_str()]).unwrap();
                    gate
                }
                _ => h.put(&t.tl),
            };
            w.pass();
            let set = |sql: &str| assert_eq!(w.n.raw().execute(sql, [h.task.as_str()]).unwrap(), 1);
            match case.as_str() {
                "blind" => set("UPDATE task SET blind = 1 WHERE id = ?1"),
                "no agent" => set("UPDATE task SET agent_id = NULL, state = 'todo' WHERE id = ?1"),
                "teamlead's" => set(&format!("UPDATE task SET agent_id = '{}' WHERE id = ?1", t.lead.id)),
                "only after" => {}
                of => {
                    let (state, life) = of.split_once(' ').unwrap();
                    match state {
                        "todo" => set("UPDATE task SET state = 'todo' WHERE id = ?1"),
                        "delivered" => drop(w.work().deliver(&h.wc, &h.task, &note("done")).unwrap()),
                        "dropped" => drop(w.work().drop_task(&t.tl, &h.task, "x").unwrap()),
                        _ => {}
                    }
                    w.n.set_life(&h.worker.id, life, false);
                }
            }
            h.answer(&gate, verdict.clone());
            let told = w.n.posted("gate_answered");
            assert_eq!(h.who("gate_answered"), [if to_agent { "agent" } else { "teamlead" }], "{case}");
            let detail = task_of(w, &t.tl, &gate).unwrap();
            let answer = detail.output.unwrap_or_else(|| panic!("{case}: the teamlead reads it, numbered"));
            assert_eq!(told.len(), 1);
            let with = w.n.b.read(|v| work::answered_with(w.n.b, v, &gate, &answer.id, to_agent)).unwrap();
            assert!(with.starts_with("Output d"), "{with}");
            assert_eq!((with.contains("else go on with it"), with.contains("workriver task add")), (to_agent, !to_agent), "{case}: {with}");
            assert_eq!(with.contains("whose agent was not sent this answer"), !to_agent && case != "only after", "{case}: {with}");
        }
    }
}

/// A blocking choice tells its recipient which option the user picked and where to read it.
#[test]
fn a_blocking_choice_tells_the_waiting_worker_or_the_teamlead_what_the_user_picked() {
    for (life, recipient) in [("closed", "teamlead"), ("running", "agent")] {
        let h = held();
        let offered = two_options();
        let new = NewTask { subkind: Some("decide".into()), options: offered.clone(), ..before(&h.task) };
        let gate = h.w.work().add_task(&h.wc, &h.t.intent, &new).unwrap();
        h.w.pass();
        h.w.n.set_life(&h.worker.id, life, false);
        let note = "Wait until the migration finishes.";
        h.answer(&gate, Verdict::Answered { option: "hold".into(), note: Some(note.into()) });
        assert_eq!(h.who("gate_answered"), [recipient]);
        let messages = h.w.n.posted("gate_answered");
        let [answer] = messages.as_slice() else { panic!("expected a single answer for {life}") };
        let extra = h.w.n.b.read(|v| work::answered_with(h.w.n.b, v, &gate, &answer.id, recipient == "agent")).unwrap();
        let text = format!("{}\n{extra}", answer.text);
        assert!(text.contains("option `hold`") && text.contains(note) && text.contains(&format!("workriver task show {gate}")), "{text}");
        assert!(offered.iter().all(|o| !text.contains(&o.label)), "{text}");
        assert_eq!(text.contains("else go on with it. If you cannot, tell your teamlead why."), recipient == "agent", "{text}");
        assert_eq!(text.contains("Nothing follows from the answer by itself."), recipient == "teamlead", "{text}");
    }
}

/// An answer is numbered as any gate's is and is no input of the task: the teamlead gives it to
/// whichever task works from it.
#[test]
fn the_answer_to_a_gate_put_before_a_task_is_not_its_input() {
    let h = held();
    let had = h.of(&h.task).given;
    let gate = h.put(&h.wc);
    h.w.pass();
    h.answer(&gate, Verdict::Done(Some("signed in".into())));
    assert_eq!(h.of(&h.task).given, had);
    let answer = h.of(&gate).output.unwrap().id;
    let next = h.w.work().add_task(&h.t.tl, &h.t.intent, &NewTask { inputs: inputs(&[&answer]), ..h.w.new_task(&h.t, Kind::Implement, "next") }).unwrap();
    assert_eq!(h.of(&next).given.iter().map(|g| g.id.clone()).collect::<Vec<_>>(), [answer]);
}

/// T7a: the worker that put it, the teamlead and the user drop it; who waits and who leads hear, but
/// never the one who did it.
#[test]
fn t7a_a_gate_put_before_a_task_is_dropped_by_who_put_it_the_teamlead_or_the_user() {
    let h = held();
    let (w, t) = (&h.w, &h.t);
    let (_, other) = w.worker(t, &model("codex", None));
    let leads = h.put(&t.tl);
    not_allowed(w.work().drop_task(&h.wc, &leads, "not mine"));
    not_allowed(w.work().drop_task(&h.wc, &h.task, "a task is not a gate"));
    for (by, hears) in [(&h.wc, vec!["teamlead"]), (&t.tl, vec!["agent"]), (&w.user, vec!["agent", "teamlead"])] {
        let gate = h.put(&h.wc);
        not_allowed(w.work().drop_task(&other, &gate, "x"));
        invalid(w.work().drop_task(by, &gate, " "), "needs a reason");
        let before = w.n.posted("task_dropped").len();
        assert_eq!(w.work().drop_task(by, &gate, "found the password").unwrap(), vec![]);
        let told = h.sent("task_dropped")[before..].to_vec();
        assert_eq!(told.iter().map(|(who, _)| who.as_str()).collect::<Vec<_>>(), hears);
        assert!(told.iter().all(|(_, text)| text.contains("does not wait for it any more") && text.ends_with("\n\nfound the password")), "{told:?}");
        assert!(!h.of(&h.task).waits_for.contains(&gate));
    }
}

/// The task ends first: its gate stays, the teamlead is told of it with what ended the task, the
/// same however late it is read; its own drop says it in what the command answers.
#[test]
fn a_task_that_ends_first_leaves_its_gate_to_the_teamlead() {
    for how in ["delivered", "dropped by the user", "dropped by the teamlead"] {
        let h = held();
        let (w, t) = (&h.w, &h.t);
        let over = h.put(&h.wc);
        w.work().drop_task(&h.wc, &over, "x").unwrap();
        let gate = h.put(&h.wc);
        w.pass();
        let still = format!(" Gate {gate}, put before it, still asks the user");
        let said = || {
            let message = task_of(w, &t.tl, &h.task).unwrap().task.delivery.unwrap();
            w.n.b.read(|v| work::delivered_with(w.n.b, v, &h.task, &message)).unwrap().unwrap()
        };
        match how {
            "delivered" => {
                w.work().deliver(&h.wc, &h.task, &note("done without it")).unwrap();
                assert!(said().contains(&still) && !said().contains(over.as_str()), "{}", said());
            }
            "dropped by the user" => {
                w.work().drop_task(&w.user, &h.task, "x").unwrap();
                let told = h.sent("task_dropped");
                let lead = told.iter().rev().find(|(who, _)| who == "teamlead").unwrap();
                assert!(lead.1.contains(&still), "{lead:?}");
                assert!(told.iter().filter(|(who, _)| who == "agent").all(|(_, text)| !text.contains(&still)));
            }
            _ => assert_eq!(w.work().drop_task(&t.tl, &h.task, "x").unwrap(), [gate.clone()]),
        }
        assert_eq!(h.of(&gate).task.state, TaskState::Waiting, "{how}");
        let first = (how == "delivered").then(said);
        h.answer(&gate, Verdict::Done(None));
        assert_eq!(h.who("gate_answered"), ["teamlead"], "{how}");
        assert_eq!((how == "delivered").then(said), first, "given again, it says the same");
    }
}

/// An answer, and the news that a gate was dropped, may wait in the queue of an agent at work while
/// its task goes to another or ends: both say to look first whose the task is, whatever came of it.
#[test]
fn what_an_agent_is_told_of_its_gate_says_to_look_first_whether_the_task_is_still_its() {
    for then in ["reassigned", "dropped", "delivered"] {
        let h = held();
        let (w, t) = (&h.w, &h.t);
        let (answered, dropped) = (h.put(&h.wc), h.put(&h.wc));
        w.pass();
        h.answer(&answered, Verdict::Done(None));
        w.work().drop_task(&t.tl, &dropped, "not needed").unwrap();
        let queued = h.sent("task_dropped");
        match then {
            "reassigned" => w.work().assign(&t.tl, &h.task, &w.worker(t, &model("codex", None)).0.id).unwrap(),
            "dropped" => drop(w.work().drop_task(&t.tl, &h.task, "x").unwrap()),
            _ => drop(w.work().deliver(&h.wc, &h.task, &note("done")).unwrap()),
        }
        let answer = h.of(&answered).output.unwrap().id;
        let with = w.n.b.read(|v| work::answered_with(w.n.b, v, &answered, &answer, true)).unwrap();
        assert_eq!(queued[0].0, "agent", "{then}");
        for text in [&with, &queued[0].1] {
            let look = text.find(&format!("`workriver task show {}`", h.task)).unwrap_or_else(|| panic!("{then}: {text}"));
            assert!(look < text.find("go on with it").unwrap(), "{then}: {text}");
            assert!(text.contains("if it is not yours any more or is over, stop and tell your teamlead"), "{then}: {text}");
        }
    }
}

/// A blind worker reads the whole thread of its review, also what is sent to others there: nothing in
/// it says that a gate before the review waits for the user, however the review ended.
#[test]
fn the_thread_of_a_blind_task_says_nothing_of_a_gate_before_it() {
    for how in ["held", "dropped by the user", "dropped by the teamlead", "delivered"] {
        let h = held();
        let (w, t) = (&h.w, &h.t);
        let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: None, ..w.new_task(&t, Kind::Review, "blind") }).unwrap();
        let (_, bc) = w.blind_worker(t, &review, &model("claude", None));
        let gate = w.work().add_task(&t.tl, &t.intent, &before(&review)).unwrap();
        w.pass();
        match how {
            "dropped by the user" => drop(w.work().drop_task(&w.user, &review, "x").unwrap()),
            "dropped by the teamlead" => drop(w.work().drop_task(&t.tl, &review, "x").unwrap()),
            "delivered" => {
                w.work().start_task(&bc, &review).unwrap();
                w.work().deliver(&bc, &review, &Delivery { reviewed_sha: Some("a".repeat(40)), ..note("nothing found") }).unwrap();
            }
            _ => {}
        }
        let root = task_of(w, &w.user, &review).unwrap().task.thread_root;
        let thread: Vec<String> = w
            .n
            .b
            .read(|v| {
                let scope = workriver::access::chat::scope(&bc.principal(v).unwrap()).unwrap();
                let place = workriver_chat::Place::thread(workriver_chat::Channel::Intent(t.intent.clone()), root.clone());
                Ok::<_, workriver_unit::Fault>(w.n.chat.read(v, &scope, place, None, 50).unwrap().messages.into_iter().map(|m| m.text).collect())
            })
            .unwrap();
        assert!(!thread.is_empty(), "{how}: it reads its thread");
        assert!(thread.iter().all(|m| !m.contains(gate.as_str()) && !m.contains("still asks")), "{how}: {thread:?}");
        // The teamlead is told all the same, in the intent's channel.
        let told: Vec<_> = w.n.posted("task_dropped").into_iter().filter(|m| m.text.contains(gate.as_str())).map(|m| (m.recipient.unwrap(), m.root)).collect();
        assert_eq!(told, if how == "dropped by the user" { vec![("teamlead".to_string(), None)] } else { vec![] }, "{how}");
    }
}

/// Which gates were left when a task was delivered is written with the delivery: a gate that ended
/// in the same millisecond, before or after, is told as it was.
#[test]
fn the_gates_left_at_a_delivery_do_not_hang_on_the_clock() {
    let h = held();
    let w = &h.w;
    let (over, left) = (h.put(&h.wc), h.put(&h.wc));
    w.pass();
    h.answer(&over, Verdict::Done(None));
    w.work().deliver(&h.wc, &h.task, &note("done")).unwrap();
    let message = h.of(&h.task).task.delivery.unwrap();
    let said = || w.n.b.read(|v| work::delivered_with(w.n.b, v, &h.task, &message)).unwrap().unwrap();
    let first = said();
    assert!(first.contains(left.as_str()) && !first.contains(over.as_str()), "{first}");
    h.answer(&left, Verdict::Done(None));
    w.n.raw().execute("UPDATE task SET updated_at = (SELECT delivered_at FROM task WHERE id = ?1) WHERE blocks = ?1", [h.task.as_str()]).unwrap();
    assert_eq!(said(), first);
}

#[test]
fn t5a_a_decide_gate_put_before_a_task_accepts_a_pick_with_the_required_note() {
    let h = held();
    for (by, pick) in [(&h.wc, "hold"), (&h.t.tl, OTHER)] {
        let gate = h.w.work().add_task(by, &h.t.intent, &NewTask { subkind: Some("decide".into()), options: two_options(), ..before(&h.task) }).unwrap();
        assert_eq!(h.of(&gate).task.options, two_options());
        assert!(h.of(&h.task).after.contains(&gate));
        h.w.pass();
        let edit = TaskEdit { options: Some(vec![]), ..TaskEdit::default() };
        invalid(h.w.work().edit_task(&h.t.tl, &gate, &edit), "Waiting");
        let answer = |note| Verdict::Answered { option: pick.into(), note };
        invalid(h.w.n.b.write(|u| h.w.work().answer_gate(u, &gate, &answer(None), &InputId::new())), "needs a note");
        h.answer(&gate, answer(Some("please wait".into())));
        assert_eq!(h.of(&gate).task.picked.as_deref(), Some(pick));
    }
}

#[test]
fn t5a_another_follower_prevents_a_gate_put_before_a_task_from_offering_options() {
    let h = held();
    let gate = h.w.work().add_task(&h.t.tl, &h.t.intent, &NewTask { subkind: Some("decide".into()), ..before(&h.task) }).unwrap();
    let next = NewTask { after: vec![gate.clone()], ..h.w.new_task(&h.t, Kind::Implement, "next") };
    h.w.work().add_task(&h.t.tl, &h.t.intent, &next).unwrap();
    invalid(h.w.work().edit_task(&h.t.tl, &gate, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() }), "follows it already");
    assert!(h.of(&gate).task.options.is_empty());
}

/// A teamlead may change the choices before the gate waits, even after the held task ends.
#[test]
fn t5a_a_gate_put_before_a_task_is_edited_with_options_but_no_inputs() {
    for over in [false, true] {
        let h = held();
        let (w, t) = (&h.w, &h.t);
        let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { subkind: Some("decide".into()), ..before(&h.task) }).unwrap();
        let done = w.task(t, Kind::Implement, None);
        w.work().assign(&t.tl, &done, &h.worker.id).unwrap();
        w.work().start_task(&h.wc, &done).unwrap();
        w.work().deliver(&h.wc, &done, &note("text")).unwrap();
        let output = h.of(&done).task.delivery.unwrap();
        if over {
            w.work().drop_task(&t.tl, &h.task, "x").unwrap();
        }
        let edit = |e: TaskEdit| w.work().edit_task(&t.tl, &gate, &e);
        invalid(edit(TaskEdit { options: Some(vec![option("one", "One")]), ..TaskEdit::default() }), "a choice has 2 to 8 options");
        edit(TaskEdit { options: Some(two_options()), ..TaskEdit::default() }).unwrap();
        invalid(edit(TaskEdit { inputs: Some(vec![output]), ..TaskEdit::default() }), "has no input");
        let d = h.of(&gate);
        assert_eq!((d.task.state, d.task.options, d.given.len()), (TaskState::Todo, two_options(), 0), "over: {over}");
        edit(TaskEdit { title: Some("sign in".into()), options: Some(vec![]), inputs: Some(vec![]), ..TaskEdit::default() }).unwrap();
        assert_eq!(h.of(&gate).task.title, "sign in");
    }
}
