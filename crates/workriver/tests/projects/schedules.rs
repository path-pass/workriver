//! A project's schedules (data.md 6.1; permissions.md W42 to W44, R28) over the real store: what
//! the table itself refuses, an archived project, and the manager's suggestions.

use std::time::Duration;

use workriver::access::{Error, Role};
use workriver::agents::order_schedule;
use workriver::ids::{Fresh, ProjectId, ScheduleId};
use workriver::projects::{self, NewProject, Schedule, ScheduleOrder, ScheduleProposed, ScheduleRule, ScheduleState};
use workriver::views;
use workriver_unit::Backend;

use super::{model, not_allowed};
use crate::node::Calling;
use crate::node::stand::Msg;
use crate::node::world::World;

#[test]
fn the_table_holds_a_schedule_to_one_rule_and_to_what_its_state_has() {
    let w = World::new();
    let raw = w.n.raw();
    let put = |state: &str, rule: [&str; 3], counts_from: &str, next_at: &str, by: [&str; 2]| {
        let [daily_at, zone, every] = rule;
        let [agent, message] = by;
        raw.execute_batch(&format!(
            "INSERT INTO schedule(id, created_at, updated_at, project_id, text, state, daily_at, zone, every_minutes, counts_from, next_at, agent_id, message_id)
             VALUES (lower(hex(randomblob(16))), 't', 't', 'p', 'x', '{state}', {daily_at}, {zone}, {every}, {counts_from}, {next_at}, {agent}, {message})"
        ))
        .is_ok()
    };
    const NONE: [&str; 2] = ["NULL", "NULL"];
    const BY: [&str; 2] = ["'a'", "'m'"];
    let daily = ["'08:00'", "'UTC'", "NULL"];
    let every = |minutes| ["NULL", "NULL", minutes];
    for rule in [daily, every("30"), every("60"), every("1440")] {
        assert!(put("active", rule, "'t'", "'t'", NONE), "{rule:?}");
    }
    for rule in [every("NULL"), ["'08:00'", "NULL", "NULL"], ["NULL", "'UTC'", "NULL"], ["'08:00'", "'UTC'", "30"], ["'08:00'", "NULL", "30"], every("0"), every("-30"), every("29"), every("45"), every("1441"), every("1470"), every("30.5")] {
        assert!(!put("active", rule, "'t'", "'t'", NONE), "{rule:?}");
    }
    // Its state, with the time it counts from and the next one.
    for (state, counts_from, next_at, held) in [
        ("active", "'t'", "NULL", false), ("active", "NULL", "'t'", false),
        ("paused", "'t'", "NULL", true), ("paused", "'t'", "'t'", false),
        ("deleted", "'t'", "NULL", true), ("deleted", "'t'", "'t'", false),
        ("proposed", "NULL", "NULL", true), ("proposed", "'t'", "NULL", false),
        ("declined", "NULL", "NULL", true), ("outdated", "NULL", "NULL", true),
        ("ended", "'t'", "NULL", false),
    ] {
        assert_eq!(put(state, daily, counts_from, next_at, BY), held, "{state} {counts_from} {next_at}");
    }
    // Who suggested it and the message: both or neither.
    for by in [["'a'", "NULL"], ["NULL", "'m'"]] {
        assert!(!put("proposed", daily, "NULL", "NULL", by), "{by:?}");
    }
}

#[test]
fn an_archived_projects_schedules_are_read_and_not_changed() {
    let w = World::new();
    let b = w.n.b;
    let every = ScheduleRule::Every { minutes: 30 };
    let make = || projects::make_schedule(b, &w.user, &w.project, "look", every.clone());
    let id = make().unwrap();
    projects::archive_project(b, &w.user, &w.project).unwrap();
    let refused = |r: Result<(), Error>| match r {
        Err(Error::Invalid(why)) => assert!(why.to_string().contains("not open"), "{why}"),
        other => panic!("{other:?}"),
    };
    refused(make().map(|_| ()));
    for order in [ScheduleOrder::Change { text: Some("x".into()), rule: Some(every.clone()) }, ScheduleOrder::Pause, ScheduleOrder::Resume, ScheduleOrder::RunNow { last: None }, ScheduleOrder::Delete] {
        refused(order_schedule(b, w.n.chat, &w.user, &id, &order).map(|_| ()));
    }
    let all = b.read(|v| views::schedules(b, v, w.n.chat, &w.user, &w.project)).unwrap();
    assert_eq!(all.iter().map(|s| (&s.schedule.id, s.last.is_none())).collect::<Vec<_>>(), [(&id, true)]);
}

// --- the manager suggests (W43), the user answers (W44) ---

fn hourly() -> ScheduleRule {
    ScheduleRule::Every { minutes: 60 }
}

fn in_project(w: &World, project: &ProjectId, c: &Calling, text: &str, rule: ScheduleRule, why: &str, replaces: Option<&ScheduleId>) -> Result<ScheduleProposed, Error> {
    projects::propose_schedule(w.n.b, c, project, text, rule, why, replaces, &w.work())
}

fn suggest(w: &World, text: &str, replaces: Option<&ScheduleId>) -> Result<ScheduleProposed, Error> {
    in_project(w, &w.project, &w.mc, text, hourly(), "it helps", replaces)
}

fn answer(w: &World, id: &ScheduleId, accept: bool) -> Result<ProjectId, Error> {
    projects::answer_schedule(w.n.b, &w.user, id, accept, &w.work())
}

/// Every schedule, in the order made, each `TEXT STATE`.
fn states(w: &World) -> Vec<String> {
    let raw = w.n.raw();
    let mut st = raw.prepare("SELECT text || ' ' || state FROM schedule ORDER BY created_at, id").unwrap();
    st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// The active, the paused and the waiting ones as they are.
fn schedules(w: &World) -> Vec<Schedule> {
    w.n.b.read(|v| views::schedules(w.n.b, v, w.n.chat, &w.user, &w.project)).unwrap().into_iter().map(|s| s.schedule).collect()
}

/// A suggestion as the page reads it by its id.
fn by_id(w: &World, project: &ProjectId, id: &ScheduleId) -> Result<Schedule, Error> {
    w.n.b.read(|v| views::suggestion(w.n.b, v, w.n.chat, &w.user, project, id)).map(|p| p.schedule)
}

#[track_caller]
fn refused<T: std::fmt::Debug>(r: Result<T, Error>, code: &str) -> String {
    match r {
        Err(Error::Invalid(why)) if why.code() == code => why.to_string(),
        other => panic!("{other:?} is not refused with {code}"),
    }
}

fn posted(w: &World) -> Vec<Msg> {
    w.n.posted("schedule_suggestion")
}

fn another(w: &World) -> ProjectId {
    projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "two".into(), manager: model("claude"), lead: model("codex") }).unwrap()
}

/// Nothing of it is in force before the user accepted it, and its time counts from then.
#[test]
fn a_suggestion_is_in_force_from_the_users_word_alone() {
    let w = World::new();
    let p = suggest(&w, "look\r\nat it \u{200B}\n", None).unwrap();
    let waits = by_id(&w, &w.project, &p.id).unwrap();
    assert_eq!((waits.state, waits.text.as_str(), waits.counts_from, waits.next_at, &waits.suggested.as_ref().unwrap().message), (ScheduleState::Proposed, "look\nat it", None, None, &p.message));
    assert!(schedules(&w).iter().all(|s| s.state == ScheduleState::Proposed));
    let m = posted(&w).pop().unwrap();
    assert_eq!((&m.id, m.author.as_str(), m.recipient.as_deref(), m.intent, m.root, m.text.as_str(), m.record.as_deref()),
        (&p.message, w.manager.id.as_str(), Some("user"), None, None, "it helps", Some(p.id.as_str())), "the manager's own message");

    assert_eq!(answer(&w, &p.id, true).unwrap(), w.project);
    let now = by_id(&w, &w.project, &p.id).unwrap();
    assert_eq!((now.state, now.next_at), (ScheduleState::Active, now.counts_from.map(|from| from + Duration::from_secs(3600))));
    assert!(now.counts_from.is_some());
    // The manager alone is told, in the thread of its message.
    let told = posted(&w).pop().unwrap();
    assert_eq!((told.author.as_str(), told.recipient.as_deref(), told.intent, told.root.as_ref(), told.text.as_str(), told.record.as_deref()),
        ("system", Some("manager"), None, Some(&p.message), "The user accepted your suggested schedule.", Some(p.id.as_str())));
    assert_eq!(w.n.messages().len(), 2);

    // From an old card, or a second tab: the answer stands, and nobody is told again.
    for accept in [true, false] {
        refused(answer(&w, &p.id, accept), "projects.schedule_answered");
    }
    assert_eq!((by_id(&w, &w.project, &p.id).unwrap(), w.n.messages().len()), (now, 2));
    // It is the user's now.
    order_schedule(w.n.b, w.n.chat, &w.user, &p.id, &ScheduleOrder::Delete).unwrap();
    refused(answer(&w, &p.id, true), "projects.schedule_answered");
    refused(suggest(&w, "x", Some(&p.id)), "projects.schedule_not_waiting");
    assert_eq!(by_id(&w, &w.project, &p.id).unwrap().state, ScheduleState::Deleted);
}

#[test]
fn a_declined_suggestion_is_never_in_force_and_a_closed_manager_is_told() {
    let w = World::new();
    w.team("at work");
    let (one, two) = (suggest(&w, "one", None).unwrap(), suggest(&w, "two", None).unwrap());
    w.n.set_life(&w.manager.id, "closed", false);
    answer(&w, &one.id, false).unwrap();
    assert_eq!(states(&w), ["one declined", "two proposed"], "an answer is to the one it names");
    let told = posted(&w).pop().unwrap();
    assert_eq!((told.recipient.as_deref(), told.root.as_ref(), told.text.as_str()), (Some("manager"), Some(&one.message), "The user declined your suggested schedule."));
    for accept in [true, false] {
        refused(answer(&w, &one.id, accept), "projects.schedule_answered");
    }
    for order in [ScheduleOrder::Change { text: Some("x".into()), rule: Some(hourly()) }, ScheduleOrder::Resume, ScheduleOrder::Pause, ScheduleOrder::RunNow { last: None }, ScheduleOrder::Delete] {
        for id in [&one.id, &two.id] {
            refused(order_schedule(w.n.b, w.n.chat, &w.user, id, &order), "projects.schedule_ended");
        }
    }
    answer(&w, &two.id, true).unwrap();
    assert_eq!(states(&w), ["one declined", "two active"]);
}

#[test]
fn five_suggestions_wait_at_the_most_and_a_correction_takes_the_place_of_the_one_it_names() {
    let w = World::new();
    let mut ids: Vec<_> = ["a", "b", "c", "d", "e"].map(|t| suggest(&w, t, None).unwrap().id).into();
    let why = refused(suggest(&w, "f", None), "projects.schedules_waiting");
    assert!(why.contains("5 suggested schedules of this project wait"), "{why}");
    // Another of the user's, or of another project, counts for nothing here.
    projects::make_schedule(w.n.b, &w.user, &w.project, "the user's", hourly()).unwrap();
    let other = another(&w);
    let theirs = w.n.agent_caller(&w.n.put_agent(Role::Manager, &other, None, &w.n.me, &model("claude")), None);
    let foreign = in_project(&w, &other, &theirs, "elsewhere", hourly(), "why", None).unwrap().id;
    let users = w.n.raw().query_row("SELECT id FROM schedule WHERE text = 'the user''s'", [], |r| r.get::<_, String>(0)).unwrap();

    // At five, one is corrected; twice of one, and of one that does not wait here, is refused.
    let g = suggest(&w, "g", Some(&ids[0])).unwrap().id;
    let before = (states(&w), w.n.messages().len());
    assert_eq!(before.0, ["a outdated", "b proposed", "c proposed", "d proposed", "e proposed", "the user's active", "elsewhere proposed", "g proposed"]);
    for id in [&ids[0], &foreign, &ScheduleId::parse(&users).unwrap(), &ScheduleId::new()] {
        refused(suggest(&w, "x", Some(id)), "projects.schedule_not_waiting");
    }
    refused(answer(&w, &ids[0], true), "projects.schedule_outdated");
    assert_eq!((states(&w), w.n.messages().len()), before, "nothing is written, and nothing retired");

    // One answered meanwhile is not replaced, though there is room; the next is made without.
    answer(&w, &ids.remove(1), true).unwrap();
    let b = by_id(&w, &w.project, &g).unwrap();
    assert_eq!(b.state, ScheduleState::Proposed);
    let accepted = w.n.raw().query_row("SELECT id FROM schedule WHERE text = 'b'", [], |r| r.get::<_, String>(0)).unwrap();
    refused(suggest(&w, "x", Some(&ScheduleId::parse(&accepted).unwrap())), "projects.schedule_not_waiting");
    suggest(&w, "h", None).unwrap();
    refused(suggest(&w, "i", None), "projects.schedules_waiting");
}

#[test]
fn a_suggestion_is_checked_as_a_schedule_and_takes_2_kib() {
    let w = World::new();
    for unit in ["a", "规"] {
        let at = unit.repeat(2048 / unit.len()) + &"a".repeat(2048 % unit.len());
        let why = refused(suggest(&w, &format!("{at}a"), None), "projects.schedule_too_long");
        assert!(why.contains("2048 bytes"), "{why}");
        // What is not kept does not count.
        let p = suggest(&w, &format!("{at} \u{200B}\n"), None).unwrap();
        assert_eq!(by_id(&w, &w.project, &p.id).unwrap().text, at);
    }
    let made = states(&w);
    refused(suggest(&w, " \u{200B}\n", None), "empty");
    for (rule, code) in [
        (ScheduleRule::Daily { at: "24:00".into(), zone: "UTC".into() }, "projects.schedule_time"),
        (ScheduleRule::Daily { at: "08:00".into(), zone: "Nowhere/Land".into() }, "projects.schedule_zone"),
        (ScheduleRule::Every { minutes: 45 }, "projects.schedule_every"),
    ] {
        refused(in_project(&w, &w.project, &w.mc, "x", rule, "why", None), code);
    }
    assert_eq!(states(&w), made);
}

/// The suggestion, the one it takes the place of and the message are one write; so are the
/// answer and its message.
#[test]
fn a_post_that_fails_writes_nothing_and_retires_none() {
    let w = World::new();
    let p = suggest(&w, "one", None).unwrap();
    for why in ["", " \n\u{200B}"] {
        refused(in_project(&w, &w.project, &w.mc, "two", hourly(), why, Some(&p.id)), "chat.empty_text");
    }
    w.n.raw().execute_batch("CREATE TRIGGER no_post BEFORE INSERT ON message BEGIN SELECT RAISE(ABORT, 'no post'); END").unwrap();
    assert!(suggest(&w, "two", Some(&p.id)).is_err());
    for accept in [true, false] {
        assert!(answer(&w, &p.id, accept).is_err());
    }
    assert_eq!((states(&w), w.n.messages().len()), (vec!["one proposed".to_string()], 1));
}

#[test]
fn an_archived_projects_suggestion_is_read_and_not_answered() {
    let w = World::new();
    let p = suggest(&w, "one", None).unwrap();
    projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    for r in [answer(&w, &p.id, true).map(|_| ()), answer(&w, &p.id, false).map(|_| ()), suggest(&w, "two", None).map(|_| ())] {
        assert!(matches!(&r, Err(Error::Invalid(why)) if why.to_string().contains("not open")), "{r:?}");
    }
    assert_eq!(by_id(&w, &w.project, &p.id).unwrap().state, ScheduleState::Proposed);
}

/// Who is refused learns nothing by it: not whether a schedule or a suggestion is there, nor how
/// many wait.
#[test]
fn a_suggestion_is_the_managers_and_its_answer_and_every_schedule_the_users() {
    let w = World::new();
    let t = w.team("one");
    let who = super::rules::principals(&w, &t);
    let none = ScheduleId::new();
    let refusals = |suggestion: &ScheduleId, schedule: &ScheduleId| -> Vec<String> {
        let mut said = Vec::new();
        let mut note = |r: Result<(), Error>| {
            said.push(format!("{r:?}"));
            not_allowed(r);
        };
        for c in &who.not_user {
            for id in [suggestion, &none] {
                for accept in [true, false] {
                    note(projects::answer_schedule(w.n.b, c, id, accept, &w.work()).map(|_| ()));
                }
                note(w.n.b.read(|v| views::suggestion(w.n.b, v, w.n.chat, c, &w.project, id)).map(|_| ()));
            }
            for id in [schedule, &none] {
                for order in [ScheduleOrder::Change { text: Some("x".into()), rule: Some(hourly()) }, ScheduleOrder::Pause, ScheduleOrder::Resume, ScheduleOrder::RunNow { last: None }, ScheduleOrder::Delete] {
                    note(order_schedule(w.n.b, w.n.chat, c, id, &order).map(|_| ()));
                }
            }
            note(w.n.b.read(|v| views::schedules(w.n.b, v, w.n.chat, c, &w.project)).map(|_| ()));
        }
        for c in &who.not_manager {
            for (text, replaces) in [("x", None), ("", None), ("x", Some(suggestion)), ("x", Some(&none))] {
                note(in_project(&w, &w.project, c, text, hourly(), "why", replaces).map(|_| ()));
            }
        }
        said
    };
    let without = refusals(&none, &none);
    let users = projects::make_schedule(w.n.b, &w.user, &w.project, "mine", hourly()).unwrap();
    let open = suggest(&w, "one", None).unwrap();
    for text in ["two", "three", "four", "five"] {
        suggest(&w, text, None).unwrap();
    }
    let were = schedules(&w);
    assert_eq!(refusals(&open.id, &users), without);
    assert_eq!(schedules(&w), were);
    // What is not there is missing to who may ask for it: of another project, or the user's own.
    let other = another(&w);
    for (project, id) in [(&other, &open.id), (&w.project, &users), (&w.project, &none), (&ProjectId::new(), &open.id)] {
        assert!(matches!(by_id(&w, project, id), Err(Error::Missing(_))), "{project} {id}");
    }
    for id in [&users, &none] {
        assert!(matches!(answer(&w, id, true), Err(Error::Missing(_))));
    }
    assert!(matches!(in_project(&w, &ProjectId::new(), &w.mc, "x", hourly(), "why", None), Err(Error::Missing(_))));
}
