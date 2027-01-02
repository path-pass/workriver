//! A project's rules: permissions.md W2b to W2d and R2b over the real store, each allowed in its
//! state and refused to every other principal, and who is told of a change (chat.md 7).

use workriver::access::{BlindTask, Caller, Error, Role};
use workriver::ids::{Fresh, IntentId, ProjectId, RulesId, TaskId};
use workriver::projects::{self, Audience, Here, NewProject, Proposed, TextRules};
use workriver_unit::Backend;

use super::{agent, model, not_allowed};
use crate::node::stand::Msg;
use crate::node::world::{new_intent, Team, World};
use crate::node::{message_id, mid, Calling, Node, A, B, C};

const ALL: [Audience; 3] = [Audience::Everyone, Audience::Leads, Audience::Manager];

fn named(a: Audience) -> &'static str {
    match a {
        Audience::Everyone => "rules for everyone",
        Audience::Leads => "rules for running the work",
        Audience::Manager => "rules for the manager",
    }
}

fn save(w: &World, a: Audience, on: i64, text: &str) -> Result<(), Error> {
    projects::save_rules(w.n.b, &w.user, &w.project, a, on, text, &w.work())
}

fn suggest(w: &World, a: Audience, after: i64, text: &str) -> Result<Proposed, Error> {
    projects::propose_rules(w.n.b, &w.mc, &w.project, a, after, text, "why it helps", &w.work())
}

fn answer(w: &World, id: &RulesId, accept: bool) -> Result<ProjectId, Error> {
    projects::answer_rules(w.n.b, &w.user, id, accept, &w.work())
}

/// What stands of one text: the version in force and its text, the suggestion that waits.
type Now = (i64, String, Option<(i64, String)>);

fn of(w: &World, a: Audience) -> Now {
    let all: [TextRules; 3] = w.n.b.read(|v| projects::project_rules(w.n.b, v, &w.user, &w.project)).unwrap();
    assert_eq!(all.each_ref().map(|r| r.audience), ALL, "the three, in the page's order");
    let r = all.into_iter().find(|r| r.audience == a).unwrap();
    (r.version(), r.text().to_string(), r.proposed.map(|p| (p.no, p.text)))
}

fn now(no: i64, text: &str, waits: Option<(i64, &str)>) -> Now {
    (no, text.into(), waits.map(|(no, text)| (no, text.into())))
}

/// Every version of one text, oldest first, each `NO STATE`.
fn states(w: &World, a: Audience) -> Vec<String> {
    let raw = w.n.raw();
    let mut st = raw.prepare("SELECT no || ' ' || state FROM project_rules WHERE project_id = ?1 AND audience = ?2 ORDER BY no").unwrap();
    let audience = serde_json::to_value(a).unwrap();
    st.query_map([w.project.as_str(), audience.as_str().unwrap()], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// What every version of one text holds, oldest first: its text and, of a suggestion, who wrote
/// it and its message.
fn held(w: &World, a: Audience) -> Vec<(String, Option<String>, Option<String>)> {
    let raw = w.n.raw();
    let mut st = raw.prepare("SELECT text, agent_id, message_id FROM project_rules WHERE project_id = ?1 AND audience = ?2 ORDER BY no").unwrap();
    let audience = serde_json::to_value(a).unwrap();
    st.query_map([w.project.as_str(), audience.as_str().unwrap()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

/// Refused with this code, and with this number when one is named.
fn refused<T: std::fmt::Debug>(r: Result<T, Error>, code: &str, no: Option<i64>) {
    match r {
        Err(Error::Invalid(why)) => {
            assert_eq!(why.code(), code, "{why:?}");
            assert_eq!(why.params().iter().find(|(k, _)| *k == "no").map(|(_, v)| v.to_string()), no.map(|n| n.to_string()), "{why:?}");
        }
        other => panic!("{other:?} is not refused with {code}"),
    }
}

/// The messages on the rules, in the order written.
fn posted(w: &World) -> Vec<Msg> {
    w.n.posted("rules")
}

/// What the table of a project's rules holds by itself (data.md 6.1).
#[test]
fn the_table_of_the_rules_refuses_what_no_row_may_be() {
    let n = Node::new(A);
    let conn = n.raw();
    let mut id = 0;
    let mut add = |project: &str, audience: &str, no: i64, state: &str, agent: Option<&str>, message: Option<&str>| {
        id += 1;
        conn.execute(
            "INSERT INTO project_rules(id, created_at, updated_at, project_id, audience, no, text, state, agent_id, message_id) VALUES (?1, '', '', ?2, ?3, ?4, '', ?5, ?6, ?7)",
            workriver::store::rusqlite::params![id.to_string(), project, audience, no, state, agent, message],
        ).is_ok()
    };
    for project in ["p", "q"] {
        for audience in ["everyone", "leads", "manager"] {
            assert!(add(project, audience, 1, "in_force", None, None), "{project} {audience}");
            assert!(add(project, audience, 2, "proposed", Some("a"), Some("m")));
        }
    }
    for state in ["past", "declined", "outdated"] {
        assert!(!add("p", "leads", 2, state, None, None), "a number twice");
    }
    assert!(add("p", "leads", 3, "past", None, None) && add("p", "leads", 4, "past", None, None));
    assert!(add("p", "leads", 5, "declined", Some("a"), Some("m")) && add("p", "leads", 6, "outdated", Some("a"), Some("m")));
    for (audience, no, state, agent, message) in [
        ("leads", 7, "in_force", None, None),
        ("leads", 7, "proposed", Some("a"), Some("m")),
        ("workers", 7, "past", None, None),
        ("leads", 7, "open", None, None),
        ("leads", 7, "past", Some("a"), None),
        ("leads", 7, "past", None, Some("m")),
    ] {
        assert!(!add("p", audience, no, state, agent, message), "{audience} {state} {agent:?} {message:?}");
    }
}

#[test]
fn w2b_the_user_saves_each_text_from_the_version_in_force() {
    for a in ALL {
        let w = World::new();
        assert_eq!(of(&w, a), now(0, "", None), "version 0: never in force");
        refused(save(&w, a, 1, "one"), "projects.rules_changed", Some(0));
        save(&w, a, 0, "one").unwrap();
        save(&w, a, 1, "two").unwrap();
        assert_eq!(of(&w, a), now(2, "two", None));
        let told = posted(&w).len();
        // A window that still shows version 1.
        refused(save(&w, a, 1, "old window"), "projects.rules_changed", Some(2));
        // The text in force writes nothing and tells nobody.
        save(&w, a, 2, "two\n").unwrap();
        assert_eq!(states(&w, a), ["1 past", "2 in_force"]);
        assert_eq!(posted(&w).len(), told);
        projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
        refused(save(&w, a, 2, "three"), "projects.not_open", None);
        assert_eq!(of(&w, a), now(2, "two", None), "an archived project's rules are still read");
    }
}

#[test]
fn w2c_and_w2d_the_manager_suggests_and_the_user_answers() {
    for a in ALL {
        let w = World::new();
        save(&w, a, 0, "one").unwrap();
        refused(suggest(&w, a, 0, "two"), "projects.rules_changed", Some(1));
        refused(suggest(&w, a, 1, "one \n"), "projects.rules_same", None);
        let first = suggest(&w, a, 1, "two").unwrap();
        assert_eq!((first.no, of(&w, a)), (2, now(1, "one", Some((2, "two")))));
        // The user saves what is in force already: the suggestion still waits.
        save(&w, a, 1, "one").unwrap();
        assert_eq!(of(&w, a), now(1, "one", Some((2, "two"))));

        // The manager's command repeated after a lost answer makes no second one.
        refused(suggest(&w, a, 1, "two"), "projects.rules_changed", Some(2));
        // A newer suggestion takes the place of the open one.
        let second = suggest(&w, a, 2, "three").unwrap();
        assert_eq!(states(&w, a), ["1 in_force", "2 outdated", "3 proposed"]);
        for accept in [true, false] {
            refused(answer(&w, &first.id, accept), "projects.rules_outdated", None);
        }
        w.n.raw().execute("UPDATE project_rules SET created_at = '2020-01-01T00:00:00.000Z', updated_at = '2020-01-01T00:00:00.000Z' WHERE id = ?1", [second.id.as_str()]).unwrap();
        assert_eq!(answer(&w, &second.id, true).unwrap(), w.project);
        assert_eq!(of(&w, a), now(3, "three", None), "the versions in force skip one");
        let since = w.n.b.read(|v| projects::project_rules(w.n.b, v, &w.user, &w.project)).unwrap().into_iter().find_map(|r| r.in_force).unwrap().updated_at;
        assert!(!since.starts_with("2020"), "in force since it was accepted, not since it was suggested: {since}");
        for accept in [true, false] {
            refused(answer(&w, &second.id, accept), "projects.rules_answered", None);
        }

        let third = suggest(&w, a, 3, "four").unwrap();
        answer(&w, &third.id, false).unwrap();
        assert_eq!(of(&w, a), now(3, "three", None));
        refused(answer(&w, &third.id, true), "projects.rules_answered", None);
        // A save takes the place of an open one too.
        let fourth = suggest(&w, a, 4, "five").unwrap();
        save(&w, a, 3, "the user's").unwrap();
        refused(answer(&w, &fourth.id, true), "projects.rules_outdated", None);
        let stood = ["1 past", "2 outdated", "3 past", "4 declined", "5 outdated", "6 in_force"];
        assert_eq!(states(&w, a), stood);
        // One that was accepted and then replaced does not come back by an old click.
        let told = posted(&w).len();
        for accept in [true, false] {
            refused(answer(&w, &second.id, accept), "projects.rules_answered", None);
        }
        assert_eq!((states(&w, a), posted(&w).len()), (stood.map(String::from).into(), told));

        let last = suggest(&w, a, 6, "seven").unwrap();
        projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
        refused(suggest(&w, a, 7, "eight"), "projects.not_open", None);
        for accept in [true, false] {
            refused(answer(&w, &last.id, accept), "projects.not_open", None);
        }
        // Whatever became of a version, it holds what it was written with.
        let users = |text: &str| (text.to_string(), None, None);
        let suggested = |text: &str, p: &Proposed| (text.to_string(), Some(w.manager.id.to_string()), Some(p.message.to_string()));
        assert_eq!(held(&w, a), [users("one"), suggested("two", &first), suggested("three", &second), suggested("four", &third), suggested("five", &fourth), users("the user's"), suggested("seven", &last)]);
    }
}

/// A suggestion sent before the manager read the user's answer waits as any other.
#[test]
fn w2c_a_suggestion_that_crosses_an_answer_waits() {
    for (accept, stands) in [(true, now(2, "two", Some((3, "three")))), (false, now(1, "one", Some((3, "three"))))] {
        let w = World::new();
        save(&w, Audience::Leads, 0, "one").unwrap();
        let open = suggest(&w, Audience::Leads, 1, "two").unwrap();
        answer(&w, &open.id, accept).unwrap();
        suggest(&w, Audience::Leads, 2, "three").unwrap();
        assert_eq!(of(&w, Audience::Leads), stands);
    }
}

#[test]
fn w2c_a_suggestion_says_why() {
    let w = World::new();
    for why in ["", " \n\u{200B}"] {
        let r = projects::propose_rules(w.n.b, &w.mc, &w.project, Audience::Leads, 0, "one", why, &w.work());
        refused(r, "chat.empty_text", None);
    }
    assert_eq!(states(&w, Audience::Leads), [""; 0]);
}

#[test]
fn the_three_texts_are_apart() {
    let w = World::new();
    save(&w, Audience::Everyone, 0, "e1").unwrap();
    save(&w, Audience::Everyone, 1, "e2").unwrap();
    save(&w, Audience::Leads, 0, "l1").unwrap();
    // The number of one text is refused for another.
    refused(suggest(&w, Audience::Leads, 2, "l2"), "projects.rules_changed", Some(1));
    refused(suggest(&w, Audience::Manager, 1, "m1"), "projects.rules_changed", Some(0));
    suggest(&w, Audience::Everyone, 2, "e3").unwrap();
    let leads = suggest(&w, Audience::Leads, 1, "l2").unwrap();
    suggest(&w, Audience::Manager, 0, "m1").unwrap();
    assert_eq!(ALL.map(|a| of(&w, a)), [now(2, "e2", Some((3, "e3"))), now(1, "l1", Some((2, "l2"))), now(0, "", Some((1, "m1")))], "three wait at once");
    answer(&w, &leads.id, true).unwrap();
    save(&w, Audience::Manager, 0, "the user's").unwrap();
    assert_eq!(ALL.map(|a| of(&w, a)), [now(2, "e2", Some((3, "e3"))), now(2, "l2", None), now(2, "the user's", None)]);
    // Another project has its own.
    let other = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "two".into(), manager: model("claude"), lead: model("codex") }).unwrap();
    projects::save_rules(w.n.b, &w.user, &other, Audience::Everyone, 0, "theirs", &w.work()).unwrap();
    assert_eq!(of(&w, Audience::Everyone), now(2, "e2", Some((3, "e3"))));
}

#[test]
fn rules_that_are_taken_away_keep_their_number() {
    for a in ALL {
        let w = World::new();
        // There is nothing to take away.
        refused(suggest(&w, a, 0, " "), "projects.rules_same", None);
        save(&w, a, 0, "").unwrap();
        assert_eq!(states(&w, a), [""; 0]);
        save(&w, a, 0, "one").unwrap();
        save(&w, a, 1, "").unwrap();
        assert_eq!(of(&w, a), now(2, "", None), "emptied, not version 0");
        refused(save(&w, a, 0, "an old window"), "projects.rules_changed", Some(2));
        refused(suggest(&w, a, 0, "an old command"), "projects.rules_changed", Some(2));
        let p = suggest(&w, a, 2, "three").unwrap();
        answer(&w, &p.id, true).unwrap();
        assert_eq!(of(&w, a), now(3, "three", None));
        // The manager may suggest to take them away.
        let p = suggest(&w, a, 3, "\n").unwrap();
        answer(&w, &p.id, true).unwrap();
        assert_eq!(of(&w, a), now(4, "", None));
    }
}

/// A text is taken when a brief shows it whole: 16 KiB as JSON, its quotes and escapes counted.
#[test]
fn a_text_is_as_long_as_a_brief_shows_whole() {
    for unit in ["a", "规", "\"", "\\", "\n\"规a"] {
        let json = |text: &str| serde_json::to_string(text).unwrap().len();
        let mut at = unit.repeat((16384 - 2) / (json(unit) - 2));
        at += &"a".repeat(16384 - json(&at));
        assert_eq!(json(&at), 16384);
        let over = format!("{at}a");
        let w = World::new();
        refused(save(&w, Audience::Leads, 0, &over), "projects.rules_too_long", None);
        refused(suggest(&w, Audience::Leads, 0, &over), "projects.rules_too_long", None);
        // White space at the end is not kept, so it does not count.
        suggest(&w, Audience::Leads, 0, &format!("{at}  \n\n")).unwrap();
        assert_eq!(of(&w, Audience::Leads), now(0, "", Some((1, &at))));
        save(&w, Audience::Leads, 0, &at).unwrap();
        assert_eq!(of(&w, Audience::Leads), now(2, &at, None));
    }
}

/// Saved or suggested, a text is stored in one form: what the user reads is what the agents do.
#[test]
fn a_text_is_stored_in_one_form() {
    for (given, stored) in [
        ("a\r\nb\rc\nd", "a\nb\nc\nd"),
        ("a\u{85}b\u{2028}c\u{2029}d", "a\nb\nc\nd"),
        // What stands between the two goes first, so this is one line end.
        ("a\r\u{200B}\nb\r\u{7}\nc", "a\nb\nc"),
        ("\ta\u{0}\u{7}\u{1b}[31mb\u{7f}\u{9b}c\u{b}\u{c}d", "\ta[31mbcd"),
        ("rm \u{202E}x\u{2066}y\u{200F}\u{061C}z\u{FEFF}\u{E0041}", "rm xyz"),
        ("👩\u{200D}💻 می\u{200C}خواهم", "👩\u{200D}💻 می\u{200C}خواهم"),
        ("a  \n b \u{3000}\n\n", "a  \n b"),
        (" \u{200D}\n\u{200B}\t", ""),
    ] {
        let w = World::new();
        save(&w, Audience::Leads, 0, "something").unwrap();
        suggest(&w, Audience::Leads, 1, given).unwrap();
        assert_eq!(of(&w, Audience::Leads), now(1, "something", Some((2, stored))), "{given:?}");
        save(&w, Audience::Leads, 1, given).unwrap();
        assert_eq!(of(&w, Audience::Leads), now(3, stored, None), "{given:?}");
        // The same text, whatever it was typed as.
        save(&w, Audience::Leads, 3, stored).unwrap();
        refused(suggest(&w, Audience::Leads, 3, given), "projects.rules_same", None);
        assert_eq!(states(&w, Audience::Leads).len(), 3);
    }
}

/// Every principal the rules are refused to, each with what it is refused.
pub(super) struct Refused {
    /// W2b, W2d and R2b are the user's alone.
    pub(super) not_user: Vec<Calling>,
    /// W2c is the project's manager's alone.
    pub(super) not_manager: Vec<Calling>,
}

pub(super) fn principals(w: &World, t: &Team) -> Refused {
    let worker = w.worker(t, &model("codex")).1;
    let blind = w.n.agent_caller(&agent(Role::Worker, &w.project, Some(&t.intent), &w.n.me), Some(BlindTask { task: TaskId::new(), intent: t.intent.clone(), thread_root: message_id() }));
    let other = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "two".into(), manager: model("claude"), lead: model("codex") }).unwrap();
    let others = w.n.agent_caller(&agent(Role::Manager, &other, None, &w.n.me), None);
    let sidecar = w.n.sidecar_caller(&agent(Role::Worker, &w.project, None, &w.n.me));
    let base = vec![t.tl.clone(), worker, blind, others, sidecar, Caller::workriver()];
    let with = |c: &Calling| base.iter().cloned().chain([c.clone()]).collect();
    Refused { not_user: with(&w.mc), not_manager: with(&w.user) }
}

/// Who is refused learns nothing of the rules by it: not that there are any, not their number,
/// not whether a suggestion is there.
#[test]
fn the_rules_are_the_users_and_a_suggestion_the_managers() {
    let w = World::new();
    let t = w.team("one");
    let who = principals(&w, &t);
    let none = RulesId::new();
    let refusals = |suggestion: &RulesId| -> Vec<String> {
        let mut said = Vec::new();
        let mut note = |r: Result<(), Error>| {
            said.push(format!("{r:?}"));
            not_allowed(r);
        };
        for c in &who.not_user {
            // A number that is right or wrong, and a text that is or is not taken.
            for (on, text) in [(0, "x"), (2, "x"), (9, "x"), (2, "two")] {
                note(projects::save_rules(w.n.b, c, &w.project, Audience::Leads, on, text, &w.work()));
            }
            for id in [suggestion, &none] {
                for accept in [true, false] {
                    note(projects::answer_rules(w.n.b, c, id, accept, &w.work()).map(|_| ()));
                }
            }
            note(w.n.b.read(|v| projects::project_rules(w.n.b, v, c, &w.project)).map(|_| ()));
        }
        for c in &who.not_manager {
            for (after, text) in [(0, "x"), (3, "x"), (9, "x"), (3, "two")] {
                note(projects::propose_rules(w.n.b, c, &w.project, Audience::Leads, after, text, "why", &w.work()).map(|_| ()));
            }
        }
        said
    };
    let without = refusals(&none);
    save(&w, Audience::Leads, 0, "one").unwrap();
    save(&w, Audience::Leads, 1, "two").unwrap();
    let open = suggest(&w, Audience::Leads, 2, "three").unwrap();
    assert_eq!(refusals(&open.id), without);
    assert_eq!(of(&w, Audience::Leads), now(2, "two", Some((3, "three"))));
    // What is not there is missing to who may ask for it. An agent's own version is no suggestion.
    assert!(matches!(answer(&w, &none, true), Err(Error::Missing(_))));
    let users = w.n.raw().query_row("SELECT id FROM project_rules WHERE no = 2", [], |r| r.get::<_, String>(0)).unwrap();
    assert!(matches!(answer(&w, &RulesId::parse(&users).unwrap(), false), Err(Error::Missing(_))));
    assert!(matches!(projects::save_rules(w.n.b, &w.user, &ProjectId::new(), Audience::Leads, 0, "x", &w.work()), Err(Error::Missing(_))));
}

// --- who is told (chat.md 7) ---

fn changed(a: Audience, no: i64) -> String {
    format!("The user changed this project's {}: they are version {no} now. Run `workriver brief` to read them.", named(a))
}

const TOO: &str = " The teamleads at work are told too.";

fn to_manager(a: Audience) -> &'static str {
    if a == Audience::Manager { "" } else { TOO }
}

fn to_teamlead(a: Audience, no: i64) -> String {
    let more = match a {
        Audience::Everyone => "They hold for what you do from now on. Tell your workers at work, by a note on the task, to run it too. A blind worker does not see them: note what changes for its task.",
        Audience::Leads => "They hold for what you do from now on. Your workers do not see them: note on a task what changes for it.",
        Audience::Manager => unreachable!("no teamlead is told of the manager's"),
    };
    format!("{} {more}", changed(a, no))
}

/// One notice: to whom, where, under which message, the version that is its record, its text.
type Told = (String, Option<IntentId>, Option<String>, String, String);

/// A version by its text and its number: each text counts from 1.
fn version(a: Audience, no: i64) -> String {
    format!("{} {no}", serde_json::to_value(a).unwrap().as_str().unwrap())
}

fn notices(w: &World) -> Vec<Told> {
    let raw = w.n.raw();
    let record = |id: Option<String>| raw.query_row("SELECT audience || ' ' || no FROM project_rules WHERE id = ?1", [id], |r| r.get(0)).expect("a notice's record is a version");
    posted(w).into_iter().filter(|m| m.author == "system").map(|m| (m.recipient.unwrap(), m.intent, m.root.map(|r| r.to_string()), record(m.record), m.text)).collect()
}

#[test]
fn the_manager_is_told_of_each_change_and_answer() {
    // One project for the three: each number is there once in each text.
    let w = World::new();
    let mut told = Vec::new();
    for a in ALL {
        let manager = |under: Option<&Proposed>, no: i64, text: String| -> Told { ("manager".into(), None, under.map(|p| p.message.to_string()), version(a, no), text) };

        save(&w, a, 0, "one").unwrap();
        told.push(manager(None, 1, changed(a, 1) + to_manager(a)));
        assert_eq!(notices(&w), told);

        let p = suggest(&w, a, 1, "two").unwrap();
        assert_eq!(notices(&w), told, "a suggestion is the manager's own message, to nobody: its row is what waits");
        let m = posted(&w).pop().unwrap();
        assert_eq!((m.id.clone(), m.author.as_str(), m.recipient.as_deref(), m.intent, m.root, m.text.as_str(), m.record.as_deref()),
            (p.message.clone(), w.manager.id.as_str(), None, None, None, "why it helps", Some(p.id.as_str())));

        save(&w, a, 1, "three").unwrap();
        told.push(manager(None, 3, changed(a, 3) + to_manager(a) + " Your suggestion was not answered and no longer stands."));
        assert_eq!(notices(&w), told);

        let p = suggest(&w, a, 3, "four").unwrap();
        answer(&w, &p.id, true).unwrap();
        told.push(manager(Some(&p), 4, format!("The user accepted your change: this project's {} are version 4 now. Run `workriver brief` to read them.{}", named(a), to_manager(a))));
        assert_eq!(notices(&w), told);

        let p = suggest(&w, a, 4, "five").unwrap();
        answer(&w, &p.id, false).unwrap();
        told.push(manager(Some(&p), 5, format!("The user declined your change. This project's {} stay as they were.", named(a))));
        assert_eq!(notices(&w), told);
    }
}

/// A suggestion is one row and one of the project's number while it is not answered, and never an
/// unread message.
#[test]
fn a_suggestion_waits_for_the_user_as_one_row() {
    use workriver::views::needs;
    let w = World::new();
    let waits = || w.n.b.read(|v| {
        let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &needs::open(w.n.b, v, &w.user)?)?;
        let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
        assert!(list.messages.items.is_empty());
        Ok::<_, Error>((list.rules.iter().map(|r| (r.audience, r.no, r.suggested.as_ref().unwrap().message.clone())).collect::<Vec<_>>(), counts.of_project(&w.project)))
    }).unwrap();
    assert_eq!(waits(), (vec![], 0));
    let one = suggest(&w, Audience::Leads, 0, "one").unwrap();
    let two = suggest(&w, Audience::Everyone, 0, "two").unwrap();
    assert_eq!(waits(), (vec![(Audience::Leads, 1, one.message), (Audience::Everyone, 1, two.message)], 2));
    let again = suggest(&w, Audience::Leads, 1, "better").unwrap();
    assert_eq!(waits().1, 2, "in place of the first");
    answer(&w, &two.id, true).unwrap();
    assert_eq!(waits(), (vec![(Audience::Leads, 2, again.message)], 1));
    projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    assert!(waits().0.is_empty());
}

/// A teamlead of any intent that takes work hears of a change once, whatever became of its
/// process or its machine's connection; no other one does.
#[test]
fn the_teamleads_at_work_are_told_of_what_they_read() {
    for accepted in [false, true] {
        for a in ALL {
            let w = World::new();
            let delegated = |title: &str, machine: &str| {
                let id = w.intent(title);
                w.work().delegate(&w.mc, &id, &mid(machine), None, None).unwrap();
                id
            };
            let me = w.n.me.as_str().to_string();
            let at_work = w.team("at work").intent;
            let stopped = w.team("stopped");
            w.n.set_life(&stopped.lead.id, "stopped", false);
            let failed = delegated("failed", &me);
            w.pass();
            w.launched(&failed, Err("no harness"));
            let cut_off = delegated("cut off", B);
            w.pass_on(&Here { me: mid(B) });
            w.n.raw().execute("UPDATE machine SET heard_at = '2020-01-01T00:00:00Z' WHERE id = ?1", [B]).unwrap();
            projects::add_machine(w.n.b, &w.user, &mid(C), "c").unwrap();
            delegated("removed", C);
            workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &mid(C)).unwrap();
            let finished = w.team("finished");
            w.work().finish_team(&finished.tl, &finished.intent, "done").unwrap();
            let abandoned = w.team("abandoned");
            let _ = w.work().abandon(&w.mc, &abandoned.intent, None).unwrap();
            w.intent("draft");
            let not_started = delegated("not started", &me);
            // Another project's team at work: nothing of these rules is its to hear.
            let two = NewProject { title: "two".into(), manager: model("claude"), lead: model("codex") };
            let other = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &two).unwrap();
            let theirs = w.work().add_intent(&w.user, &other, &new_intent("theirs")).unwrap();
            w.work().delegate(&w.user, &theirs, &w.n.me, None, None).unwrap();

            if a != Audience::Manager {
                // The same number of another text, of which no teamlead is told.
                save(&w, Audience::Manager, 0, "one").unwrap();
            }
            if accepted {
                let p = suggest(&w, a, 0, "one").unwrap();
                answer(&w, &p.id, true).unwrap();
            } else {
                save(&w, a, 0, "one").unwrap();
            }
            let told: Vec<_> = notices(&w).into_iter().filter(|(to, ..)| to != "manager").collect();
            if a == Audience::Manager {
                assert_eq!(told, []);
                continue;
            }
            let mut want: Vec<Told> = [at_work, stopped.intent, failed, cut_off, not_started].map(|i| ("teamlead".into(), Some(i), None, version(a, 1), to_teamlead(a, 1))).into();
            let mut told = told;
            told.sort();
            want.sort();
            assert_eq!(told, want);
        }
    }
}

/// A declined suggestion changes no text, so no teamlead is told of it.
#[test]
fn a_decline_is_told_to_the_manager_alone() {
    for a in ALL {
        let w = World::new();
        w.team("at work");
        let p = suggest(&w, a, 0, "one").unwrap();
        answer(&w, &p.id, false).unwrap();
        assert_eq!(notices(&w).into_iter().map(|(to, ..)| to).collect::<Vec<_>>(), ["manager"]);
    }
}

/// A change before a delegation is in the brief the teamlead starts with; one after it is told.
#[test]
fn a_delegation_and_a_change_miss_nothing_in_either_order() {
    let w = World::new();
    let id = w.intent("one");
    save(&w, Audience::Everyone, 0, "one").unwrap();
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    let told = || notices(&w).into_iter().filter(|(to, ..)| to == "teamlead").map(|(.., text)| text).collect::<Vec<_>>();
    assert_eq!(told(), [""; 0]);
    save(&w, Audience::Everyone, 1, "two").unwrap();
    assert_eq!(told(), [to_teamlead(Audience::Everyone, 2)]);
}

/// The rules and every notice of them are one write.
#[test]
fn a_notice_that_fails_leaves_the_rules_as_they_were() {
    let w = World::new();
    w.team("one");
    w.team("two");
    save(&w, Audience::Everyone, 0, "one").unwrap();
    let p = suggest(&w, Audience::Everyone, 1, "two").unwrap();
    let before = (states(&w, Audience::Everyone), w.n.messages().len());
    // The second teamlead's message, the last of a change's three.
    w.n.raw().execute_batch(&format!("CREATE TRIGGER last_notice BEFORE INSERT ON message
        WHEN NEW.recipient = 'teamlead' AND (SELECT count(*) FROM message WHERE recipient = 'teamlead' AND record_kind = 'rules') = {}
        BEGIN SELECT RAISE(ABORT, 'the last notice fails'); END", 2 + 1)).unwrap();
    assert!(save(&w, Audience::Everyone, 1, "three").is_err());
    assert!(answer(&w, &p.id, true).is_err());
    assert_eq!((states(&w, Audience::Everyone), w.n.messages().len()), before);
    w.n.raw().execute_batch("DROP TRIGGER last_notice").unwrap();
    answer(&w, &p.id, true).unwrap();
    assert_eq!(w.n.messages().len(), before.1 + 3);
}
