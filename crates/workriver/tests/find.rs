//! Searching the chats by words (chat.md 10; permissions.md R29), through the view over a real
//! store: what is found and by whom, what an answer never tells, and how it goes on.

mod node;

use node::deliver::{Crew, Keeper};
use node::world::*;
use node::*;
use serde_json::json;
use workriver::access::{Error, Role};
use workriver::ids::{DraftId, IntentId, MessageId, ProjectId, TaskId};
use workriver::inputs::{self, Post, Question};
use workriver::projects::{self, NewProject};
use workriver::store::rusqlite::params;
use workriver::views::find::{Found, Of, Search, find};
use workriver::work::{GateOption, Kind, NewTask, Verdict};
use workriver_chat::{Author, Channel, Place, Recipient, Sought, Words};
use workriver_unit::{Backend, FaultKind};

/// The kinds of notice that may hold the user's words (chat.md 10).
const TOLD: [&str; 6] = ["gate_answered", "finding_decided", "finding_noted", "task_noted", "task_dropped", "intent"];

struct Chats {
    k: Keeper,
    c: Crew,
    /// The next id of a row written as it stands, and its time.
    next: std::cell::Cell<u32>,
}

/// A team with two workers, in the project of a manager.
fn chats() -> Chats {
    let k = Keeper::new();
    let c = k.crew();
    Chats { k, c, next: 1.into() }
}

fn search(words: &[&str]) -> Search {
    Search { words: Words::of(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>()).unwrap(), channel: None, sought: Sought::default(), limit: 50 }
}

fn by_user(words: &[&str]) -> Search {
    Search { sought: Sought { by: Some(Author::Human), ..Sought::default() }, ..search(words) }
}

/// A search that reads to the beginning.
const ALL: usize = usize::MAX;

impl Chats {
    fn w(&self) -> &World {
        &self.k.w
    }

    fn intent(&self) -> Channel {
        Channel::Intent(self.c.team.intent.clone())
    }

    fn project(&self) -> Channel {
        Channel::Project(self.w().project.clone())
    }

    /// A search whose time is over after `rows` messages.
    fn within(&self, by: &Calling, s: &Search, rows: usize) -> Result<Found, Error> {
        let n = &self.w().n;
        let read = std::cell::Cell::new(0);
        n.b.read(|v| find(n.b, v, n.chat, by, s, &|| { read.set(read.get() + 1); read.get() < rows }))
    }

    fn find(&self, by: &Calling, s: &Search) -> Found {
        self.within(by, s, ALL).unwrap()
    }

    fn post(&self, by: &Calling, p: Post) -> MessageId {
        inputs::post(self.w().n.b, self.w().n.chat, by, &p).unwrap()
    }

    fn say(&self, by: &Calling, channel: Channel, text: &str) -> MessageId {
        let to = self.w().n.bind(by).is_ok_and(|who| who != workriver::access::Who::User).then_some(Recipient::Human);
        self.post(by, Post { place: Place::main(channel), to, text: text.into(), draft: None, files: vec![], ask: None })
    }

    /// A gate of the team that offers two options.
    fn gate(&self, title: &str, text: &str, options: [&str; 2]) -> TaskId {
        let option = |id: &str, label: &str| GateOption { id: id.into(), label: label.into(), needs_note: false };
        let new = NewTask {
            subkind: Some("decide".into()), text: text.into(),
            options: vec![option("one", options[0]), option("two", options[1])],
            ..self.w().new_task(&self.c.team, Kind::Gate, title)
        };
        self.w().work().add_task(&self.c.team.tl, &self.c.team.intent, &new).unwrap()
    }

    fn root(&self, task: &TaskId) -> MessageId {
        let m = self.w().n.messages().into_iter().find(|m| m.kind == "task_made" && m.record.as_deref() == Some(task.as_str()));
        m.expect("the message of its making").id
    }

    /// A message as it stands, written behind chat's back: its id is smaller than every id made
    /// now, and grows with each.
    fn row(&self, project: &ProjectId, intent: Option<&IntentId>, author: &str, record: Option<(&str, &str)>, at: &str, text: &str) -> MessageId {
        let id = format!("0193a000-0000-7000-8000-{:012x}", self.next.replace(self.next.get() + 1));
        self.w().n.raw().execute(
            "INSERT INTO message(id, created_at, project_id, intent_id, author, kind, text, record_kind, record_id, pos)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, (SELECT coalesce(max(pos), 0) + 1 FROM message WHERE project_id = ?3 AND intent_id IS ?4))",
            params![id, at, project.as_str(), intent.map(|i| i.as_str()), author, if record.is_some() { "system" } else { "text" }, text, record.map(|r| r.0), record.map(|r| r.1)],
        ).unwrap();
        MessageId::parse(&id).unwrap()
    }
}

/// What was found: a gate by its id, a message by its own.
fn ids(f: &Found) -> Vec<String> {
    f.hits.iter().map(|h| match &h.of { Of::Gate { id, .. } => id.clone(), Of::Message { .. } => h.message.clone() }).collect()
}

fn marks(f: &Found) -> Vec<Vec<String>> {
    f.hits.iter().map(|h| match &h.of { Of::Message { marks, .. } => marks.clone(), Of::Gate { .. } => panic!("a gate") }).collect()
}

const AT: &str = "2026-12-01T00:00:00.000Z";

// ---- who, and what an answer never tells ----

/// Words of another project and of another intent are in no answer: not a hit, a count, a title, an
/// option, how far back was read, nor the place to go on from.
#[test]
fn nothing_outside_the_caller_s_places_is_found_or_told() {
    let a = chats();
    let w = a.w();
    let team = &a.c.team;
    let far = w.team("a secret title");
    let two = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None) }).unwrap();
    let other = w.n.caller_of(&w.n.put_agent(Role::Manager, &two, None, &w.n.me, &model("claude", None)));

    let in_project = a.say(&w.user, a.project(), "a marker in the project");
    let in_intent = a.say(&w.user, a.intent(), "a marker in the intent");
    let gate = a.gate("a marker?", "which", ["this", "that"]);
    // Nothing else is there yet: what each answer is without the rest.
    let narrowed = |channel: Channel| Search { channel: Some(channel), ..search(&["marker"]) };
    let searches = [(&team.tl, search(&["marker"])), (&team.tl, narrowed(a.intent())), (&w.mc, narrowed(a.intent())), (&w.mc, narrowed(a.project()))];
    let all = |rows| searches.each_ref().map(|(by, s)| a.within(by, s, rows).unwrap());
    let before = (all(ALL), all(1));
    assert_eq!(before.0.each_ref().map(ids), [
        vec![gate.to_string(), in_intent.to_string()], vec![gate.to_string(), in_intent.to_string()],
        vec![gate.to_string(), in_intent.to_string()], vec![in_project.to_string()],
    ]);

    let elsewhere = a.say(&w.user, Channel::Intent(far.intent.clone()), "a marker elsewhere");
    let asks = NewTask { subkind: Some("decide".into()), options: vec![GateOption { id: "x".into(), label: "a marker".into(), needs_note: false }, GateOption { id: "y".into(), label: "no".into(), needs_note: false }], ..w.new_task(&far, Kind::Gate, "marker") };
    let far_gate = w.work().add_task(&far.tl, &far.intent, &asks).unwrap();
    a.say(&w.user, Channel::Project(two.clone()), "a marker of project two");
    a.row(&two, None, "human", None, AT, "an old marker of project two");
    assert_eq!((all(ALL), all(1)), before, "nothing of it is told");

    // Each finds its own, and the project's manager its intents'.
    assert_eq!(ids(&a.find(&far.tl, &search(&["marker"]))), [far_gate.to_string(), elsewhere.to_string()]);
    assert_eq!(a.find(&other, &search(&["marker"])).found, 2);
    assert_eq!(a.find(&w.mc, &search(&["marker"])).found, 5);

    // A place outside is refused as `chat read` refuses it, one that is not there alike.
    let nowhere = Channel::Intent(workriver::ids::Fresh::new());
    for (by, channel) in [(&team.tl, Channel::Intent(far.intent.clone())), (&team.tl, a.project()), (&w.mc, Channel::Project(two)), (&other, a.intent()), (&w.mc, nowhere)] {
        let refused = a.within(by, &narrowed(channel.clone()), ALL).unwrap_err();
        let n = &w.n;
        let read = n.b.read(|v| Ok::<_, Error>(n.chat.read(v, &workriver::access::chat::scope(&by.principal(v)?)?, Place::main(channel.clone()), None, 1)?)).unwrap_err();
        assert_eq!(refused, read, "{channel:?}");
    }
}

/// A gate is matched only by the task of that message: its intent and its root are the message's.
#[test]
fn a_gate_is_matched_only_at_the_message_of_its_own_making() {
    let a = chats();
    let gate = a.gate("a marker?", "which", ["this", "that"]);
    let far = a.w().team("another");
    for intent in [&far.intent, &a.c.team.intent] {
        a.row(&a.w().project, Some(intent), "system", Some(("task", gate.as_str())), AT, "A task was created.");
    }
    assert_eq!(ids(&a.find(&a.w().mc, &search(&["marker"]))), [gate.to_string()]);
    assert_eq!(a.find(&far.tl, &search(&["marker"])).found, 0);
}

#[test]
fn only_a_manager_and_a_teamlead_may_search() {
    let a = chats();
    let w = a.w();
    let review = w.work().add_task(&a.c.team.tl, &a.c.team.intent, &NewTask { blind: true, ..w.new_task(&a.c.team, Kind::Review, "blind") }).unwrap();
    let (_, blind) = w.blind_worker(&a.c.team, &review, &model("claude", None));
    let worker = w.n.caller_of(&a.c.x);
    for (by, who) in [(&worker, "a worker"), (&blind, "a blind worker"), (&w.user, "the user")] {
        for channel in [None, Some(a.intent())] {
            let e = a.within(by, &Search { channel, ..search(&["marker"]) }, ALL).unwrap_err();
            assert!(matches!(&e, Error::NotAllowed(why) if why.code() != "chat.out_of_scope"), "{who}: {e:?}");
        }
    }
    a.find(&w.mc, &search(&["marker"]));
    a.find(&a.c.team.tl, &search(&["marker"]));
}

// ---- what is found, and as whose ----

/// A notice of each of the six kinds may hold the user's words: it is found among them, and shown
/// as what it is, whoever caused it. The same kind from an agent is no such notice.
#[test]
fn a_notice_that_may_hold_the_users_words_is_found_and_not_shown_as_theirs() {
    let a = chats();
    let w = a.w();
    let task = w.task(&a.c.team, Kind::Implement, None);
    let finding = {
        let review = w.task(&a.c.team, Kind::Review, None);
        let by = w.n.caller_of(&a.c.y);
        let _ = w.work().assign(&a.c.team.tl, &review, &a.c.y.id).unwrap();
        let _ = w.work().start_task(&by, &review).unwrap();
        let sha = sha("reviewed");
        let _ = w.work().deliver(&by, &review, &workriver::work::Delivery { outputs: vec!["read".into()], findings: vec![finding(workriver::work::Level::P2, "a problem")], reviewed_sha: Some(sha) }).unwrap();
        w.n.raw().query_row("SELECT id FROM finding", [], |r| r.get::<_, String>(0)).unwrap()
    };
    let of = |kind: &str| match kind {
        "finding_decided" | "finding_noted" => finding.clone(),
        "intent" => a.c.team.intent.to_string(),
        _ => task.to_string(),
    };
    let mut told: Vec<String> = TOLD.iter().map(|kind| a.row(&w.project, Some(&a.c.team.intent), "system", Some((kind, &of(kind))), AT, &format!("{kind} marker")).to_string()).collect();
    told.reverse();
    for kind in TOLD {
        a.row(&w.project, Some(&a.c.team.intent), a.c.x.id.as_str(), Some((kind, &of(kind))), AT, "an agent's marker");
    }
    a.row(&w.project, Some(&a.c.team.intent), "system", Some(("delivered", task.as_str())), AT, "a delivery's marker");

    for s in [by_user(&["marker"]), search(&["marker"])] {
        let f = a.find(&w.mc, &s);
        assert_eq!(ids(&f), told);
        for h in &f.hits {
            let Of::Message { head, marks, .. } = &h.of else { panic!("a gate") };
            assert!(head.starts_with("[workriver] from workriver · ") && *marks == ["a notice, which may hold the user's words"], "{head} {marks:?}");
        }
        let called: Vec<_> = f.hits.iter().rev().map(|h| match &h.of { Of::Message { about, .. } => about.clone(), _ => None }).collect();
        let (t, p) = (Some(("task".to_string(), "a task".to_string())), Some(("finding".to_string(), "P2-1".to_string())));
        assert_eq!(called, [t.clone(), p.clone(), p, t.clone(), t, None]);
        assert!(f.hits.iter().all(|h| h.intent.as_deref() == Some("delivered")), "the intent's title");
    }
    assert_eq!(a.find(&w.mc, &Search { sought: Sought { all: true, ..Sought::default() }, ..search(&["marker"]) }).found, 13);

    // One that an agent's act caused: the manager delegated the intent.
    let f = a.find(&w.mc, &by_user(&["is delegated to you"]));
    let Of::Message { head, marks, .. } = &f.hits[0].of else { panic!("a gate") };
    assert!(f.found == 1 && head.starts_with("[workriver] from workriver · ") && *marks == ["a notice, which may hold the user's words"], "{head}");
}

/// A gate is found by its title, its text and each option, with how it was answered; the phrases
/// may stand in several of them, and the user's own words are none of it.
#[test]
fn a_gate_is_found_by_what_it_asked_and_says_how_it_was_answered() {
    let a = chats();
    let w = a.w();
    let gate = a.gate("How many copies", "Each day one copy is made", ["Keep fourteen", "Keep all"]);
    let stands = |words: &[&str]| {
        let f = a.find(&a.c.team.tl, &search(words));
        assert_eq!(ids(&f), [gate.to_string()], "{words:?}");
        let h = &f.hits[0];
        let Of::Gate { title, stands, picked, .. } = &h.of else { panic!("a message") };
        assert_eq!((title.as_str(), h.intent.as_deref(), h.message.clone()), ("How many copies", Some("delivered"), a.root(&gate).to_string()));
        (stands.clone(), picked.clone(), h.excerpt.clone())
    };
    assert_eq!(stands(&["many"]), ("not answered".into(), None, "How many copies".into()));
    assert_eq!(stands(&["fourteen", "each day"]).2, "Keep fourteen");
    assert_eq!(a.find(&a.c.team.tl, &by_user(&["fourteen"])).found, 0, "an agent's words");
    assert_eq!(a.find(&a.c.team.tl, &search(&["copies Each"])).found, 0, "not from the title into the text");
    assert_eq!(a.find(&a.c.team.tl, &search(&["fourteen Keep"])).found, 0, "nor from one option into another");

    // Picked without a note, the option stands in the gate alone.
    w.answer(&gate, Verdict::Answered { option: "one".into(), note: None });
    let f = a.find(&w.mc, &search(&["fourteen"]));
    assert!(ids(&f).contains(&gate.to_string()));
    assert_eq!(stands(&["Each day"]), ("answered with the option (an agent's words)".into(), Some("Keep fourteen".into()), "Each day one copy is made".into()));
    let other = a.gate("Which disk", "x", ["a", "b"]);
    w.answer(&other, Verdict::Answered { option: "other".into(), note: Some("none of them".into()) });
    let plain = w.task(&a.c.team, Kind::Gate, None);
    let told = |words: &str| a.find(&w.mc, &search(&[words])).hits.iter().filter_map(|h| match &h.of { Of::Gate { stands, .. } => Some(stands.clone()), _ => None }).collect::<Vec<_>>();
    assert_eq!(told("Which disk"), ["answered with none of its options: its note says what"]);
    w.answer(&plain, Verdict::Problem("it is off".into()));
    assert_eq!(told("do a task"), ["answered: a problem"]);
    let gone = a.gate("Which colour", "x", ["a", "b"]);
    w.work().drop_task(&a.c.team.tl, &gone, "no longer").unwrap();
    assert_eq!(told("Which colour"), ["dropped"]);
}

/// What an agent asks the user is found by its title and its choices, which stand beside its text.
#[test]
fn a_question_is_found_by_its_choices() {
    let a = chats();
    let ask = Some(Question { title: "Which colour?".into(), options: vec!["deep red".into(), "blue".into()] });
    let card = a.post(&a.c.team.tl, Post { place: Place::main(a.intent()), to: None, text: "For the logo.".into(), draft: None, files: vec![], ask });
    for words in [&["colour"][..], &["deep red"], &["logo", "blue"]] {
        assert_eq!(ids(&a.find(&a.w().mc, &search(words))), [card.to_string()], "{words:?}");
    }
    assert_eq!(a.find(&a.w().mc, &search(&["red blue"])).found, 0);
    assert_eq!(a.find(&a.w().mc, &by_user(&["colour"])).found, 0);
    let lead = Search { sought: Sought { by: Some(Author::Agent(a.c.team.lead.id.clone())), ..Sought::default() }, ..search(&["colour"]) };
    assert_eq!(a.find(&a.w().mc, &lead).found, 1);
}

/// A gate's fields and a question's are kept as they were given; they are matched and shown as a
/// post is, without what hides in a word or turns the order of reading.
#[test]
fn what_hides_or_turns_letters_is_neither_matched_nor_shown() {
    let a = chats();
    let gate = a.gate("备\u{200b}份 plan", "每天\u{202e}一次", ["红\u{2060}色", "b"]);
    let ask = Some(Question { title: "x".into(), options: vec![] });
    let card = a.post(&a.c.team.tl, Post { place: Place::main(a.intent()), to: None, text: String::new(), draft: None, files: vec![], ask });
    let said = json!({ "questions": [{ "title": "颜\u{200b}色", "options": ["深\u{202e}蓝"] }], "at": AT }).to_string();
    a.w().n.raw().execute("UPDATE message SET said = ?1 WHERE id = ?2", params![said, card.as_str()]).unwrap();
    for (words, found, excerpt) in [("备份", gate.to_string(), "备份 plan"), ("每天一次", gate.to_string(), "每天一次"), ("红色", gate.to_string(), "红色"), ("颜色", card.to_string(), "颜色"), ("深蓝", card.to_string(), "深蓝")] {
        let f = a.find(&a.w().mc, &search(&[words]));
        assert_eq!((ids(&f), f.hits.first().map(|h| h.excerpt.as_str())), (vec![found], Some(excerpt)), "{words}");
    }
}

/// A title of any length is matched whole and shown by its beginning: fifty hits that name it make
/// no answer larger than the command line reads.
#[test]
fn a_long_title_is_matched_whole_and_shown_by_its_beginning() {
    let a = chats();
    let w = a.w();
    let long = format!("{}needle", "long ".repeat(22_000));
    let gate = a.gate("x", "x", ["first", "b"]);
    w.answer(&gate, Verdict::Answered { option: "one".into(), note: None });
    w.n.raw().execute("UPDATE task SET title = ?1, options = replace(options, 'first', ?1) WHERE id = ?2", params![long, gate.as_str()]).unwrap();
    w.n.raw().execute("UPDATE intent SET title = ?1 WHERE id = ?2", params![long, a.c.team.intent.as_str()]).unwrap();
    for _ in 0..49 {
        a.row(&w.project, Some(&a.c.team.intent), "system", Some(("gate_answered", gate.as_str())), AT, "a needle");
    }
    let f = a.find(&w.mc, &search(&["needle"]));
    assert!(f.hits.len() == 50 && ids(&f).contains(&gate.to_string()), "{}", f.found);
    let shown = workriver_chat::beginning(&long);
    for h in &f.hits {
        assert_eq!(h.intent.as_ref(), Some(&shown));
        match &h.of {
            Of::Gate { title, picked, .. } => assert_eq!((title, picked.as_ref()), (&shown, Some(&shown))),
            Of::Message { about, .. } => assert_eq!(about.as_ref().map(|(_, name)| name), Some(&shown)),
        }
    }
    assert!(serde_json::to_vec(&f).unwrap().len() < 1024 * 1024);
}

/// A search that could not read all it says it read is no answer.
#[test]
fn a_gate_or_a_question_that_cannot_be_read_is_a_fault() {
    let a = chats();
    let w = a.w();
    let broken = |s: &Search| match a.within(&w.mc, s, ALL).unwrap_err() {
        Error::Fault(f) => assert_eq!(f.kind, FaultKind::Broken, "{f:?}"),
        e => panic!("{e:?}"),
    };
    let card = a.post(&a.c.team.tl, Post { place: Place::main(a.intent()), to: None, text: String::new(), draft: None, files: vec![], ask: Some(Question { title: "x".into(), options: vec![] }) });
    w.n.raw().execute("UPDATE message SET said = '{}' WHERE id = ?1", [card.as_str()]).unwrap();
    broken(&search(&["marker"]));
    w.n.raw().execute("UPDATE message SET said = ?1 WHERE id = ?2", params![json!({ "questions": [], "at": AT }).to_string(), card.as_str()]).unwrap();
    a.find(&w.mc, &search(&["marker"]));
    a.row(&w.project, None, "system", Some(("task", TaskId::new().as_str())), AT, "A task was created.");
    broken(&search(&["marker"]));
    a.find(&w.mc, &by_user(&["marker"]));
}

/// How many texts were read is said also when nothing was found: a post and a gate's words, and with
/// `--all` a delivery and the sentence of the gate's making too.
#[test]
fn the_texts_read_are_counted() {
    let a = chats();
    let w = a.w();
    const LATER: &str = "2030-01-01T00:00:00.000Z";
    a.row(&w.project, Some(&a.c.team.intent), "human", None, LATER, "a post");
    a.row(&w.project, Some(&a.c.team.intent), "system", Some(("delivered", a.gate("How many", "x", ["a", "b"]).as_str())), LATER, "a delivery");
    w.n.raw().execute("UPDATE message SET created_at = ?1 WHERE record_kind = 'task'", [LATER]).unwrap();
    let read = |all| {
        let f = a.find(&w.mc, &Search { sought: Sought { all, since: Some("2030-01-01".into()), ..Sought::default() }, ..search(&["x-y-z"]) });
        assert_eq!(f.found, 0);
        f.read
    };
    assert_eq!((read(false), read(true)), (2, 4));
}

/// Neither is an instruction of the user's: what they asked back, whatever became of it, and the
/// words of an agent's question in their answer to it, from its second opening too.
#[test]
fn what_the_user_asked_back_and_what_they_answered_say_so() {
    let a = chats();
    let w = a.w();
    let live = a.say(&w.user, a.intent(), "a live marker");
    let back = a.say(&w.user, a.intent(), "a marker asked back");
    inputs::take_back(w.n.b, w.n.chat, &w.user, &back).unwrap();
    let f = a.find(&w.mc, &search(&["marker"]));
    assert_eq!(ids(&f), [back.to_string(), live.to_string()]);
    assert_eq!(marks(&f), [vec!["the user asked it back: no instruction of theirs".to_string()], vec![]]);

    // A run of a schedule says so under its head, as wherever an agent reads it.
    let run = a.row(&w.project, None, "system", Some(("schedule", TaskId::new().as_str())), AT, "a run's marker");
    let all = Search { sought: Sought { all: true, ..Sought::default() }, ..search(&["run's marker"]) };
    let head = || match &a.find(&w.mc, &all).hits[0].of { Of::Message { head, .. } => head.clone(), _ => panic!("a gate") };
    assert!(!head().contains('\n'));
    w.n.raw().execute("UPDATE message SET void_at = ?1 WHERE id = ?2", params![AT, run.as_str()]).unwrap();
    assert!(head().ends_with("\n[workriver] The user asked this run back: start nothing from it."));

    let ask = Some(Question { title: "Which size?".into(), options: vec!["a large one".into(), "a small one".into()] });
    let card = a.post(&a.c.team.tl, Post { place: Place::main(a.intent()), to: None, text: String::new(), draft: None, files: vec![], ask });
    let answer = |opening: &str| {
        let draft = Some(DraftId::parse(&format!("{card}{opening}")).unwrap());
        a.post(&w.user, Post { place: Place::thread(a.intent(), card.clone()), to: Some(Recipient::Agent(a.c.team.lead.id.clone())), text: "a large one".into(), draft, files: vec![], ask: None })
    };
    let said = vec!["an answer: the question and its choices are the asking agent's words".to_string()];
    let first = answer("");
    let f = a.find(&w.mc, &by_user(&["large"]));
    assert_eq!((ids(&f), marks(&f), f.hits[0].excerpt.as_str()), (vec![first.to_string()], vec![said.clone()], "a large one"));
    // Opened again, the question holds no answer, and the first says what it was all the same.
    w.n.raw().execute("UPDATE question SET answer = NULL, state = 'open', opening = 2 WHERE id = ?1", [card.as_str()]).unwrap();
    let second = answer(":2");
    let f = a.find(&w.mc, &by_user(&["large"]));
    assert_eq!((ids(&f), marks(&f)), (vec![second.to_string(), first.to_string()], vec![said.clone(), said]));
}

// ---- going on ----

/// Every part read with `--before`, until an answer has none.
fn pages(a: &Chats, s: &Search, rows: usize) -> Vec<Found> {
    let mut parts = Vec::new();
    let mut before = None;
    loop {
        let part = a.within(&a.w().mc, &Search { words: search(&["marker"]).words, channel: s.channel.clone(), sought: Sought { before, ..s.sought.clone() }, limit: s.limit }, rows).unwrap();
        before = part.before.as_deref().map(|id| MessageId::parse(id).unwrap());
        parts.push(part);
        if before.is_none() { return parts }
        assert!(parts.len() < 500, "it goes on for ever");
    }
}

/// Messages and gates, each once, newest first, however a part ended: full, by the clock, both, or
/// with nothing found; with ids against the order of `pos` and another project's rows in between.
#[test]
fn every_hit_comes_once_however_the_parts_end() {
    let a = chats();
    let w = a.w();
    let two = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None) }).unwrap();
    let mut rows = Vec::new();
    for n in 0..12 {
        let (project, intent, text) = match n % 4 {
            0 => (&w.project, Some(&a.c.team.intent), "marker"),
            1 => (&two, None, "marker of two"),
            2 => (&w.project, None, "nothing"),
            _ => (&w.project, None, "marker"),
        };
        let id = a.row(project, intent, "human", None, AT, text);
        if *project == w.project && text == "marker" { rows.push(id.to_string()); }
    }
    // The intent's rows end in the other order of `pos`.
    w.n.raw().execute("UPDATE message SET pos = 1000 - rowid WHERE intent_id = ?1", [a.c.team.intent.as_str()]).unwrap();
    for n in 0..3 {
        rows.push(a.gate(&format!("marker {n}"), "x", ["this", "that"]).to_string());
    }
    rows.reverse();
    let base = || Search { sought: Sought { all: true, ..Sought::default() }, ..search(&["marker"]) };
    let whole = a.find(&w.mc, &base());
    assert_eq!((ids(&whole), whole.found, whole.back_to.clone(), whole.before.clone()), (rows.clone(), rows.len(), None, None));
    for (limit, rows_read) in [(1, ALL), (4, ALL), (50, 1), (1, 1), (50, 4), (1, 4), (2, 7)] {
        let parts = pages(&a, &Search { limit, ..base() }, rows_read);
        assert_eq!(parts.iter().flat_map(ids).collect::<Vec<_>>(), rows, "{limit} {rows_read}");
        assert!(parts.iter().all(|p| p.hits.len() <= limit));
        assert!(rows_read > 1 || parts.iter().any(|p| p.found == 0 && p.back_to.is_some() && p.before.is_some()), "a part that found nothing goes on too");
        assert!((limit, rows_read) != (1, 4) || parts.iter().any(|p| p.found > 1 && p.back_to.is_some()), "a part that was full when its time was over");
    }
    let first = a.find(&w.mc, &Search { limit: 4, ..base() });
    assert_eq!((first.hits.len(), first.found, first.before.clone()), (4, rows.len(), Some(first.hits[3].message.clone())), "the page is full, the count goes on");
}

/// Where the gate matches the message of its making is shown as that gate, and not once more.
#[test]
fn a_gate_and_the_message_of_its_making_are_one_hit() {
    let a = chats();
    let gate = a.gate("marker", "x", ["this", "that"]);
    a.w().n.raw().execute("UPDATE message SET text = 'a marker was made' WHERE id = ?1", [a.root(&gate).as_str()]).unwrap();
    let parts = pages(&a, &Search { sought: Sought { all: true, ..Sought::default() }, limit: 1, ..search(&["marker"]) }, ALL);
    assert_eq!(parts.iter().map(|p| (ids(p), p.found)).collect::<Vec<_>>(), [(vec![gate.to_string()], 1)]);
}

/// The time written decides, for a gate too, and a clock that was set back hides nothing.
#[test]
fn since_goes_by_the_time_written_also_past_a_clock_set_back() {
    let a = chats();
    let w = a.w();
    let gate = a.gate("marker", "x", ["this", "that"]);
    let old = a.say(&w.user, a.intent(), "an old marker");
    w.n.raw().execute("UPDATE message SET created_at = '2026-11-29T00:00:00.000Z' WHERE id = ?1", [old.as_str()]).unwrap();
    let young = a.row(&w.project, None, "human", None, "2026-12-01T00:00:00.000Z", "a young marker");
    let since = |t: &str| ids(&a.find(&w.mc, &Search { sought: Sought { since: Some(t.into()), ..Sought::default() }, ..search(&["marker"]) }));
    assert_eq!(since("2026-11-30"), [gate.to_string(), young.to_string()], "the row with the smaller id is the younger");
    w.n.raw().execute("UPDATE message SET created_at = '2026-11-29T00:00:00.000Z' WHERE id = ?1", [a.root(&gate).as_str()]).unwrap();
    assert_eq!(since("2026-11-30"), [young.to_string()]);
}
