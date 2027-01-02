//! What an agent asks the user (chat.md 7; permissions.md W22, W23a, W23b, T18a, T18b, X9a,
//! X16a), through the modules' own functions over a real store: one answer to one opening,
//! settling by its asker alone, the bounds of `--ask`, when a question is over, who may not ask
//! again in its thread, and the cards Codex's output makes.

mod node;

use node::deliver::{Crew, Keeper, thing};
use node::world::*;
use node::*;
use workriver::access::{Error, Role};
use workriver::agents::question::{Row as Output, cards};
use workriver::delivery::{State as Delivered, Statement, prompt_id};
use workriver::ids::{AgentId, DraftId, MessageId, TaskId};
use workriver::inputs::{self, Post, Question, question};
use workriver::views::needs;
use workriver::work::{self, Kind, NewTask, Verdict};
use workriver_chat::{Channel, Place, Recipient};
use workriver_unit::Backend;

struct Asked {
    k: Keeper,
    c: Crew,
    xc: Calling,
    yc: Calling,
}

/// A team with two workers, `x` and `y`, each at generation 1.
fn asked() -> Asked {
    let k = Keeper::new();
    let c = k.crew();
    let (xc, yc) = (k.w.n.caller_of(&c.x), k.w.n.caller_of(&c.y));
    Asked { k, c, xc, yc }
}

fn of(title: &str, options: &[&str]) -> Question {
    Question { title: title.into(), options: options.iter().map(|o| o.to_string()).collect() }
}

impl Asked {
    fn w(&self) -> &World {
        &self.k.w
    }

    fn channel(&self) -> Place {
        Place::main(Channel::Intent(self.c.team.intent.clone()))
    }

    fn post(&self, by: &Calling, p: Post) -> Result<MessageId, Error> {
        inputs::post(self.w().n.b, self.w().n.chat, by, &p)
    }

    fn ask_in(&self, by: &Calling, place: Place, ask: Question) -> Result<MessageId, Error> {
        self.post(by, Post { place, to: None, text: String::new(), draft: None, files: vec![], ask: Some(ask) })
    }

    fn ask(&self, by: &Calling, title: &str) -> Result<MessageId, Error> {
        self.ask_in(by, self.channel(), of(title, &[]))
    }

    /// The user's answer, as the page posts it: in the card's thread, to who asked, under the card
    /// and the opening it was written for.
    fn answer(&self, card: &MessageId, opening: u32, text: &str) -> Result<MessageId, Error> {
        let row = self.row(card);
        let m = self.message(card);
        let draft = DraftId::parse(&if opening == 1 { card.to_string() } else { format!("{card}:{opening}") }).unwrap();
        let channel = row.intent.map_or(Channel::Project(row.project), Channel::Intent);
        let place = Place::thread(channel, m.place.root.unwrap_or_else(|| card.clone()));
        self.post(&self.w().user, Post { place, to: Some(Recipient::Agent(row.agent)), text: text.into(), draft: Some(draft), files: vec![], ask: None })
    }

    fn say(&self, by: &Calling, root: &MessageId, to: Recipient, text: &str) -> Result<MessageId, Error> {
        let place = Place::thread(Channel::Intent(self.c.team.intent.clone()), root.clone());
        self.post(by, Post { place, to: Some(to), text: text.into(), draft: None, files: vec![], ask: None })
    }

    fn settle(&self, by: &Calling, card: &MessageId) -> Result<(), Error> {
        question::settle(self.w().n.b, self.w().n.chat, by, card)
    }

    fn row(&self, card: &MessageId) -> question::Row {
        let b = self.w().n.b;
        b.read(|v| question::of_cards(b, v, std::slice::from_ref(card))).unwrap().remove(card).expect("a question's row").0
    }

    fn thread(&self, task: &TaskId) -> MessageId {
        let w = self.w();
        w.n.b.read(|v| Ok::<_, Error>(work::show_task(w.n.b, v, w.n.others, &w.user, task))).unwrap().unwrap().task.thread_root
    }

    fn message(&self, m: &MessageId) -> workriver_chat::Message {
        let n = &self.w().n;
        n.b.read(|v| Ok::<_, Error>(n.chat.given(v, m)?)).unwrap().unwrap()
    }

    /// How it stands: `open 1`, `answered 2`, `settled 1`.
    fn stands(&self, card: &MessageId) -> String {
        let row = self.row(card);
        let word = match row.state {
            question::State::Open => "open",
            question::State::Answered(_) => "answered",
            question::State::Settled => "settled",
        };
        format!("{word} {}", row.opening)
    }

    /// What waits for the user, of all agents or of one.
    fn waiting(&self, agent: Option<&AgentId>) -> Vec<MessageId> {
        let b = self.w().n.b;
        b.read(|v| question::waiting(b, v, agent)).unwrap().into_iter().map(|q| q.card).collect()
    }

    /// The sidecar of `to` states how the message `m` ended.
    fn ends(&self, m: &MessageId, to: &AgentId, state: Delivered) {
        let s = Statement { id: prompt_id(&thing(m), &Recipient::Agent(to.clone()).code()), state, reason: None, generation: Some(1), turn: None };
        self.k.on(|d, u| d.stated(u, to, &s).map(drop));
    }

    /// (messages, deliveries) there are.
    fn written(&self) -> (i64, i64) {
        let n = |sql: &str| self.w().n.raw().query_row(sql, [], |r| r.get(0)).unwrap();
        (n("SELECT count(*) FROM message"), n("SELECT count(*) FROM delivery"))
    }

    /// Codex's output row `seq` of `agent`'s start 1, which asks `questions` (JSON): its card.
    fn codex(&self, agent: &AgentId, seq: u64, questions: &str) -> MessageId {
        let n = &self.w().n;
        let body = format!(r#"{{"text":"Codex asks","questions":{questions}}}"#);
        cards(n.b, n.chat, agent, "0123456789abcdef0123456789abcdef", 1, std::iter::once(Output { seq, at: "2026-12-28T14:02:00.000Z", body: &body })).unwrap();
        MessageId::parse(n.messages().into_iter().rfind(|m| m.kind == "question").expect("a card").id.as_str()).unwrap()
    }
}

/// A refusal's code, and what it names.
fn refusal<T: std::fmt::Debug>(r: Result<T, Error>) -> String {
    match r {
        Err(e @ (Error::Invalid(_) | Error::Missing(_) | Error::NotAllowed(_))) => e.code().to_string(),
        other => panic!("not refused: {other:?}"),
    }
}

fn named<T: std::fmt::Debug>(r: Result<T, Error>, key: &str) -> Option<String> {
    let (Err(Error::Invalid(why)) | Err(Error::NotAllowed(why))) = r else { panic!("not refused: {r:?}") };
    why.params().iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string())
}

// ---- one answer to one opening ----

/// The user's answer and the question's state are one unit; the same post again, its reply lost, is
/// the message that stands; other words, or a window that is behind, are refused and write nothing.
#[test]
fn a_question_takes_one_answer_to_one_opening() {
    let a = asked();
    let x = &a.c.x.id;
    let card = a.ask(&a.xc, "Which colour?").unwrap();
    assert_eq!((a.stands(&card), a.waiting(None)), ("open 1".into(), vec![card.clone()]));
    let m = a.message(&card);
    assert_eq!((m.recipient, m.text.as_str()), (None, "Which colour?"), "its card is a message to nobody");
    assert_eq!(refusal(a.answer(&card, 2, "red")), "inputs.question_opening", "an opening there was not");

    let first = a.answer(&card, 1, "red").unwrap();
    assert_eq!((a.stands(&card), a.row(&card).state), ("answered 1".into(), question::State::Answered(first.clone())));
    assert!(a.waiting(None).is_empty());
    let stands = a.written();
    assert_eq!(a.answer(&card, 1, "red").unwrap(), first, "its reply was lost");
    assert_eq!(a.answer(&card, 1, "r\u{200b}ed").unwrap(), first, "compared as it is kept");
    assert_eq!(named(a.answer(&card, 1, "blue"), "message"), Some(first.to_string()));
    assert_eq!(refusal(a.answer(&card, 1, "blue")), "inputs.question_answered", "the other window");
    assert_eq!(refusal(a.answer(&card, 2, "blue")), "inputs.question_answered");
    assert_eq!(a.written(), stands, "one message, one delivery");

    // Taken back it is open once more: a window cut off hears that its opening is over.
    a.ends(&first, x, Delivered::TakenBack);
    assert_eq!((a.stands(&card), a.waiting(None)), ("open 2".into(), vec![card.clone()]));
    for late in ["red", "blue"] {
        assert_eq!(refusal(a.answer(&card, 1, late)), "inputs.question_opening", "{late}");
    }
    let second = a.answer(&card, 2, "red").unwrap();
    assert_ne!(second, first);
    // The first answer's end said twice takes nothing of the second.
    a.ends(&first, x, Delivered::TakenBack);
    assert_eq!(a.stands(&card), "answered 2");
    a.ends(&second, x, Delivered::NotDone);
    assert_eq!(a.stands(&card), "open 3");
    let third = a.answer(&card, 3, "green").unwrap();
    a.ends(&third, x, Delivered::Unknown);
    assert_eq!(a.stands(&card), "answered 3", "it may have arrived");
}

/// Two windows that answer one opening at the same moment: one of them is the answer, whichever it
/// is, and the other is told which message stands.
#[test]
fn two_answers_at_once_are_one_answer() {
    let a = asked();
    for round in 0..40 {
        let card = a.ask(&a.xc, &format!("Question {round}?")).unwrap();
        let (messages, deliveries) = a.written();
        let go = std::sync::Barrier::new(2);
        let answer = |text: &str| { go.wait(); a.answer(&card, 1, text) };
        let (red, blue) = std::thread::scope(|t| { let red = t.spawn(|| answer("red")); (answer("blue"), red.join().unwrap()) });
        let (stands, refused) = if red.is_ok() { (red.unwrap(), blue) } else { (blue.unwrap(), red) };
        assert_eq!(a.row(&card).state, question::State::Answered(stands.clone()), "{round}");
        assert_eq!(named(refused, "message"), Some(stands.to_string()), "{round}");
        assert_eq!(a.written(), (messages + 1, deliveries + 1), "{round}");
    }
}

/// A take-back that is only asked for, and one that came too late, leave the answer as it stands.
#[test]
fn a_take_back_opens_a_question_only_by_its_end() {
    let a = asked();
    let card = a.ask(&a.xc, "Which colour?").unwrap();
    let m = a.answer(&card, 1, "red").unwrap();
    inputs::take_back(a.w().n.b, a.w().n.chat, &a.w().user, &m).unwrap();
    assert_eq!(a.stands(&card), "answered 1");
    a.ends(&m, &a.c.x.id, Delivered::Effect);
    assert_eq!(a.stands(&card), "answered 1");
}

/// The place, the thread and the recipient of an answer are its question's own: else the one
/// answer for what is elsewhere and what is not there. What the user says elsewhere under a draft
/// of their own, and an agent's post under a card's id, answers nothing.
#[test]
fn only_the_user_answers_and_only_there() {
    let a = asked();
    let w = a.w();
    let card = a.ask(&a.xc, "Which colour?").unwrap();
    let other = a.ask(&a.yc, "Which size?").unwrap();
    let to = |id: &AgentId| Some(Recipient::Agent(id.clone()));
    let thread = |root: &MessageId| Place::thread(Channel::Intent(a.c.team.intent.clone()), root.clone());
    let draft = || Some(DraftId::parse(card.as_str()).unwrap());
    let post = |by: &Calling, place, to| a.post(by, Post { place, to, text: "red".into(), draft: draft(), files: vec![], ask: None });
    let before = a.written();
    for (place, to, what) in [
        (a.channel(), to(&a.c.x.id), "in the channel"),
        (thread(&other), to(&a.c.x.id), "in another thread"),
        (Place::main(Channel::Project(w.project.clone())), to(&a.c.x.id), "in the project"),
        (thread(&card), to(&a.c.y.id), "to another agent"),
        (thread(&card), None, "to who leads"),
    ] {
        assert_eq!(refusal(post(&w.user, place, to)), "chat.root_elsewhere", "{what}");
    }
    assert_eq!((a.written(), a.stands(&card)), (before, "open 1".into()));
    post(&a.yc, thread(&card), to(&a.c.x.id)).unwrap();
    a.say(&w.user, &card, Recipient::Agent(a.c.x.id.clone()), "可以").unwrap();
    assert_eq!(a.stands(&card), "open 1", "words in its thread settle nothing");
    let user_asks = Post { place: a.channel(), to: None, text: String::new(), draft: None, files: vec![], ask: Some(of("Me?", &[])) };
    assert_eq!(refusal(a.post(&w.user, user_asks)), "access.no_row");
}

// ---- settling ----

#[test]
fn its_asker_settles_a_question_that_waits_and_no_other() {
    let a = asked();
    let w = a.w();
    let card = a.ask(&a.xc, "Which colour?").unwrap();
    for (who, by, row) in [("another worker", &a.yc, "T18b"), ("its teamlead", &a.c.team.tl, "T18b"), ("the manager", &w.mc, "W23b")] {
        assert_eq!(named(a.settle(by, &card), "row").as_deref(), Some(row), "{who}");
    }
    assert_eq!(refusal(a.settle(&w.user, &card)), "access.no_row");
    // 「可以」 in its thread, also one that did not arrive, changes nothing.
    let said = a.say(&w.user, &card, Recipient::Agent(a.c.x.id.clone()), "可以").unwrap();
    a.ends(&said, &a.c.x.id, Delivered::NotDone);
    assert_eq!(a.stands(&card), "open 1");
    let before = a.written();
    a.settle(&a.xc, &card).unwrap();
    a.settle(&a.xc, &card).unwrap();
    assert_eq!((a.stands(&card), a.written()), ("settled 1".into(), before), "the same again, and nobody is told");
    assert!(a.waiting(None).is_empty());
    assert_eq!(refusal(a.answer(&card, 1, "red")), "inputs.question_settled");

    // Answered it is the user's, until that answer came to nothing.
    let card = a.ask(&a.xc, "Which size?").unwrap();
    let m = a.answer(&card, 1, "large").unwrap();
    assert_eq!(named(a.settle(&a.xc, &card), "message"), Some(m.to_string()));
    assert_eq!((refusal(a.settle(&a.xc, &card)), a.stands(&card)), ("inputs.question_answered".into(), "answered 1".into()));
    a.ends(&m, &a.c.x.id, Delivered::TakenBack);
    a.settle(&a.xc, &card).unwrap();
    assert_eq!(a.stands(&card), "settled 2");
}

/// What is in another intent or project, what asks nothing and what is not there: one answer.
#[test]
fn a_settling_tells_nothing_of_what_its_caller_may_not_read() {
    let a = asked();
    let w = a.w();
    let far = w.team("another");
    let theirs = a.ask_in(&far.tl, Place::main(Channel::Intent(far.intent.clone())), of("Theirs?", &[])).unwrap();
    let in_project = a.ask_in(&w.mc, Place::main(Channel::Project(w.project.clone())), of("The manager's?", &[])).unwrap();
    let plain = a.say(&a.c.team.tl, &a.ask(&a.xc, "Mine?").unwrap(), Recipient::Human, "no question").unwrap();
    for (card, what) in [(&theirs, "another intent's"), (&in_project, "the project's"), (&plain, "no question"), (&message_id(), "nothing")] {
        assert_eq!(refusal(a.settle(&a.xc, card)), "chat.root_elsewhere", "{what}");
    }
    a.settle(&w.mc, &in_project).unwrap();
    assert_eq!(named(a.settle(&w.mc, &theirs), "row").as_deref(), Some("W23b"), "the manager reads it, and did not ask it");
}

// ---- `--ask` ----

#[test]
fn a_question_is_one_line_with_no_option_or_two_to_eight_that_differ() {
    let a = asked();
    let long = "x".repeat(201);
    let nine: Vec<String> = (0..9).map(|n| n.to_string()).collect();
    let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
    let thread = a.thread(&a.w().task(&a.c.team, Kind::Implement, None));
    let before = a.written();
    for (title, options) in [
        ("", &[][..]), ("  \u{200b}", &[]), ("two\nlines", &[]), ("two\u{2028}lines", &[]), (&long, &[]),
        ("one option", &["yes"]), ("nine", &nine), ("twice", &["yes", "no", "yes"]), ("twice, hidden", &["yes", "y\u{200b}es"]),
        ("an empty one", &["yes", " "]), ("one of two lines", &["yes", "n\no"]), ("a long one", &["yes", &long]),
    ] {
        assert_eq!(refusal(a.ask_in(&a.xc, a.channel(), of(title, options))), "inputs.question_invalid", "{title:?} {options:?}");
    }
    let root = Place::thread(Channel::Intent(a.c.team.intent.clone()), thread);
    let post = |place: Place, to: Option<Recipient>| Post { place, to, text: "why".into(), draft: None, files: vec![], ask: Some(of("Which?", &[])) };
    assert_eq!(refusal(a.post(&a.xc, post(root, None))), "inputs.question_invalid", "in a thread");
    assert_eq!(refusal(a.post(&a.xc, post(a.channel(), Some(Recipient::Teamlead)))), "inputs.question_invalid", "to somebody");
    assert_eq!(a.written(), before);

    let most: Vec<String> = (0..8).map(|n| n.to_string() + &"界".repeat(199)).collect();
    a.ask_in(&a.xc, a.channel(), of(&"界".repeat(200), &most.iter().map(String::as_str).collect::<Vec<_>>())).expect("the most that is allowed");
    let card = a.post(&a.xc, Post { ask: Some(of("Wh\u{200b}ich?", &["red", "blue"])), ..post(a.channel(), None) }).unwrap();
    let m = a.message(&card);
    assert_eq!(m.text, "Which?\n\nwhy", "whoever reads the chat has it whole");
    let said: inputs::Asked = serde_json::from_str(&m.record.unwrap().said.unwrap()).unwrap();
    assert_eq!(said.questions, [of("Which?", &["red", "blue"])]);
}

/// The same title waits once, and eight of an agent at most; what Codex asks and what opens again
/// are always there, and count for nothing.
#[test]
fn an_agent_has_eight_different_questions_that_wait_at_most() {
    let a = asked();
    let x = &a.c.x.id;
    a.codex(x, 1, r#"[{"title":"Question 1?"}]"#);
    let asked: Vec<_> = (1..=8).map(|n| a.ask(&a.xc, &format!("Question {n}?")).unwrap()).collect();
    assert_eq!(named(a.ask(&a.xc, "Question 3?"), "question"), Some(asked[2].to_string()));
    assert_eq!(refusal(a.ask(&a.xc, "Question 3?")), "inputs.question_open");
    let full = a.ask(&a.xc, "Question 9?");
    assert!(full.as_ref().unwrap_err().to_string().contains(asked[7].as_str()), "{full:?}");
    assert_eq!(refusal(full), "inputs.questions_full");
    a.ask(&a.yc, "Question 3?").expect("another agent's own");
    a.codex(x, 2, r#"[{"title":"And this?"}]"#);
    // One that was answered makes room; taken back it is the ninth, and is there.
    let m = a.answer(&asked[0], 1, "yes").unwrap();
    a.ask(&a.xc, "Question 9?").unwrap();
    a.ends(&m, x, Delivered::TakenBack);
    assert_eq!(a.stands(&asked[0]), "open 2");
    assert_eq!(a.waiting(Some(x)).len(), 11);
    a.settle(&a.xc, &asked[2]).unwrap();
    assert_eq!(refusal(a.ask(&a.xc, "Question 3?")), "inputs.questions_full", "nine of them, still");
}

/// The caller's right to the place comes first, then whether it is a place: with the id of another
/// intent, another project and nothing.
#[test]
fn asking_is_authorized_at_its_place_before_it_is_looked_at() {
    let a = asked();
    let w = a.w();
    let far = w.team("another");
    let bad = || of("", &["one"]);
    let intent = |i: &workriver::ids::IntentId| Place::main(Channel::Intent(i.clone()));
    assert_eq!(named(a.ask_in(&a.xc, intent(&far.intent), bad()), "row").as_deref(), Some("T18a"));
    assert_eq!(named(a.ask_in(&a.xc, Place::main(Channel::Project(w.project.clone())), bad()), "row").as_deref(), Some("T18a"));
    let p2 = workriver::projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &workriver::projects::NewProject { title: "another".into(), manager: model("claude", None), lead: model("codex", None) }).unwrap();
    assert_eq!(named(a.ask_in(&w.mc, Place::main(Channel::Project(p2)), bad()), "row").as_deref(), Some("W23a"));
    let review = w.work().add_task(&a.c.team.tl, &a.c.team.intent, &NewTask { blind: true, reviews: Some(w.task(&a.c.team, Kind::Implement, None)), ..w.new_task(&a.c.team, Kind::Review, "blind review") }).unwrap();
    let (_, blind) = w.blind_worker(&a.c.team, &review, &model("claude", None));
    let thread = a.thread(&review);
    assert_eq!(refusal(a.ask_in(&blind, Place::thread(Channel::Intent(a.c.team.intent.clone()), thread), of("Me?", &[]))), "access.no_row", "a blind worker asks nobody");
    a.ask(&a.c.team.tl, "The teamlead's?").unwrap();
    a.ask_in(&w.mc, a.channel(), of("The manager's, in an intent?", &[])).unwrap();
}

// ---- whether it still waits ----

/// Nothing is written when what a question is about ends: it is gone from what waits and takes no
/// answer, no settling and no other question beside it; and it waits again when that is back.
#[test]
fn a_question_is_over_with_its_agent_its_intent_or_its_project() {
    let a = asked();
    let w = a.w();
    let mine = a.ask(&a.xc, "The worker's?").unwrap();
    let lead = a.ask(&a.c.team.tl, "The teamlead's?").unwrap();
    let here = a.ask_in(&w.mc, a.channel(), of("The manager's, in an intent?", &[])).unwrap();
    let project = a.ask_in(&w.mc, Place::main(Channel::Project(w.project.clone())), of("The manager's?", &[])).unwrap();
    let all = [&mine, &lead, &here, &project].map(Clone::clone);
    assert_eq!(a.waiting(None), all);

    for life in ["lost", "stopped", "starting", "running"] {
        w.n.set_life(&a.c.x.id, life, false);
        assert_eq!(a.waiting(Some(&a.c.x.id)), [mine.clone()], "{life}");
    }
    w.n.set_life(&a.c.x.id, "closed", true);
    assert_eq!(a.waiting(None), all[1..], "its agent is closed");
    assert_eq!(refusal(a.answer(&mine, 1, "yes")), "inputs.question_over");
    w.n.set_life(&a.c.x.id, "running", false);

    let late = a.answer(&mine, 1, "yes").unwrap();
    let state = |sql: &str| assert_eq!(w.n.raw().execute(sql, []).unwrap(), 1);
    for ended in ["state = 'abandoned'", "state = 'done'"] {
        state(&format!("UPDATE intent SET {ended} WHERE id = '{}'", a.c.team.intent));
        assert_eq!(a.waiting(None), [project.clone()], "{ended}");
        assert_eq!(refusal(a.answer(&lead, 1, "yes")), "inputs.question_over", "{ended}");
        assert_eq!(refusal(a.settle(&a.c.team.tl, &lead)), "inputs.question_over", "{ended}");
        assert_eq!(refusal(a.ask(&a.c.team.tl, "Another?")), "inputs.question_over", "{ended}");
        // What arrives after the end is written as ever, and is over too.
        a.codex(&a.c.y.id, 1 + ended.len() as u64, r#"[{"title":"Late?"}]"#);
        assert_eq!(a.waiting(None), [project.clone()], "{ended}");
    }
    a.ends(&late, &a.c.x.id, Delivered::NotDone);
    assert_eq!((a.stands(&mine), a.waiting(None)), ("open 2".into(), vec![project.clone()]));
    state(&format!("UPDATE intent SET state = 'delegated' WHERE id = '{}'", a.c.team.intent));
    assert_eq!(a.waiting(None).len(), 6, "it goes on");
    workriver::projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    assert!(a.waiting(None).is_empty());
    assert_eq!(refusal(a.answer(&project, 1, "yes")), "inputs.question_over");
}

/// A question whose agent or intent is not in the store is a broken store, not a question that is over.
#[test]
fn a_question_whose_owner_is_missing_is_a_fault() {
    let a = asked();
    let b = a.w().n.b;
    let card = a.ask(&a.xc, "Which colour?").unwrap();
    for column in ["agent_id", "intent_id"] {
        let gone = workriver_unit::new_id();
        let was: String = a.w().n.raw().query_row(&format!("SELECT {column} FROM question"), [], |r| r.get(0)).unwrap();
        let set = |to: &str| assert_eq!(a.w().n.raw().execute(&format!("UPDATE question SET {column} = ?1"), [to]).unwrap(), 1);
        set(&gone);
        for read in [b.read(|v| question::waiting(b, v, None)).map(drop), b.read(|v| question::of_cards(b, v, std::slice::from_ref(&card))).map(drop)] {
            assert!(read.as_ref().is_err_and(|f| f.to_string().contains(&gone)), "{column}: {read:?}");
        }
        set(&was);
    }
    assert_eq!(a.waiting(None), [card]);
}

/// One row for each card, oldest first, with who asks and the task they are doing, and one of its
/// project's and its intent's number; never an unread message. It is there until it is answered or
/// settled, read or not.
#[test]
fn what_waits_is_one_row_and_one_number() {
    let a = asked();
    let w = a.w();
    let (project, intent) = (&w.project, &a.c.team.intent);
    let task = w.task(&a.c.team, Kind::Implement, None);
    w.work().assign(&a.c.team.tl, &task, &a.c.x.id).unwrap();
    w.work().start_task(&a.xc, &task).unwrap();
    let waits = || {
        w.n.b.read(|v| {
            let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &needs::open(w.n.b, v, &w.user)?)?;
            let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
            assert!(list.messages.items.is_empty(), "no card is an unread message");
            let rows = list.questions.into_iter().map(|q| (q.row.card, q.agent.name, q.title, q.more, q.row.intent.is_some(), q.task.map(|t| t.0))).collect::<Vec<_>>();
            Ok::<_, Error>((rows, counts.of_project(project), counts.of_intent(intent)))
        }).unwrap()
    };
    assert_eq!(waits(), (vec![], 0, 0));
    let one = a.ask(&a.xc, "Which colour?").unwrap();
    let two = a.codex(&a.c.y.id, 1, r#"[{"title":"Which size?"},{"title":"Which shape?"},{"title":"How many?"}]"#);
    let three = a.ask_in(&w.mc, Place::main(Channel::Project(project.clone())), of("The manager's?", &[])).unwrap();
    let name = |id: &AgentId| w.n.row_of(id).name;
    let rows = vec![
        (one.clone(), name(&a.c.x.id), "Which colour?".to_string(), 0, true, Some(task)),
        (two.clone(), name(&a.c.y.id), "Which size?".to_string(), 2, true, None),
        (three, name(&w.manager.id), "The manager's?".to_string(), 0, false, None),
    ];
    assert_eq!(waits(), (rows.clone(), 3, 2));
    let last = a.message(&two);
    w.n.b.write(|u| Ok::<_, Error>(w.n.chat.mark_read(u, &workriver::access::chat::scope(&w.user.principal(workriver::store::Sqlite::view(u))?)?, last.place.clone(), last.pos)?)).unwrap();
    assert_eq!(waits().0, rows, "read, and not answered");
    a.answer(&two, 1, "large, round, two").unwrap();
    a.settle(&a.xc, &one).unwrap();
    assert_eq!(waits(), (rows[2..].to_vec(), 1, 0));
    workriver::projects::archive_project(w.n.b, &w.user, project).unwrap();
    assert!(waits().0.is_empty());
}

// ---- who may not ask again in its thread ----

/// While a question or a gate waits, whoever put it there writes no second message to the user
/// beside it; everybody else may, and after the user wrote there so may they: after by its place in
/// the channel, whatever the clock says.
#[test]
fn nobody_asks_twice_in_the_thread_of_what_waits() {
    let a = asked();
    let w = a.w();
    let (x, tl) = (&a.xc, &a.c.team.tl);
    let dated = |m: MessageId, at: &str| assert_eq!(w.n.raw().execute("UPDATE message SET created_at = ?1 WHERE id = ?2", [at, m.as_str()]).unwrap(), 1);
    let (long_ago, some_day) = ("2020-01-01T00:00:00.000Z", "2100-01-01T00:00:00.000Z");
    let card = a.ask(x, "Which colour?").unwrap();
    let again = || a.say(x, &card, Recipient::Human, "And which size?");
    assert_eq!((refusal(again()), named(again(), "question")), ("inputs.waits_in_thread".into(), Some(card.to_string())));
    a.say(x, &card, Recipient::Teamlead, "I asked the user").unwrap();
    for (by, who) in [(&a.yc, "another worker"), (tl, "the teamlead"), (&w.mc, "the manager")] {
        a.say(by, &card, Recipient::Human, who).unwrap();
    }
    assert_eq!(refusal(again()), "inputs.waits_in_thread", "the user wrote nothing yet");
    dated(a.say(&w.user, &card, Recipient::Agent(a.c.x.id.clone()), "Of what?").unwrap(), long_ago);
    again().expect("the user wrote there");
    let settled = a.ask(x, "Which size?").unwrap();
    a.settle(x, &settled).unwrap();
    a.say(x, &settled, Recipient::Human, "I took the large one").unwrap();

    // A gate of the teamlead's and one of a worker's, each in a thread where the user wrote before.
    let task = w.task(&a.c.team, Kind::Implement, None);
    w.work().assign(tl, &task, &a.c.x.id).unwrap();
    w.work().start_task(x, &task).unwrap();
    for (by, other, new) in [(tl, x, w.new_task(&a.c.team, Kind::Gate, "Merge it?")), (x, tl, NewTask { blocks: Some(task), ..new_task_on(None, Kind::Gate, "Sign in") })] {
        let gate = w.work().add_task(by, &a.c.team.intent, &new).unwrap();
        let root = a.thread(&gate);
        dated(a.say(&w.user, &root, Recipient::Teamlead, "before").unwrap(), some_day);
        w.pass();
        let beside = |by: &Calling| a.say(by, &root, Recipient::Human, "It is ready");
        assert_eq!((refusal(beside(by)), named(beside(by), "gate")), ("inputs.waits_in_thread".into(), Some(gate.to_string())), "written before it waited");
        // The way each is told is one it may go.
        let (told, note) = (beside(by).unwrap_err().to_string(), w.work().add_note(by, &gate, "It is ready"));
        if note.is_ok() {
            assert!(told.ends_with("Add to it with: workriver task note"), "{told}");
        } else {
            assert_eq!(named(note, "row").as_deref(), Some("T10"));
            assert!(told.ends_with("To add to it, write to the teamlead here: --to teamlead"), "{told}");
            a.say(by, &root, Recipient::Teamlead, "It is ready").unwrap();
        }
        beside(other).expect("who did not make it");
        dated(a.say(&w.user, &root, Recipient::Teamlead, "What changed?").unwrap(), long_ago);
        beside(by).expect("the user wrote there");
        w.answer(&gate, Verdict::Done(None));
        beside(by).unwrap();
    }
}

/// A thread that is in another channel is answered as one that is not there: nothing says that a
/// question or a gate waits in it, or how to end it.
#[test]
fn a_thread_of_another_channel_tells_nothing_of_what_waits_in_it() {
    let a = asked();
    let w = a.w();
    let question = a.ask_in(&w.mc, Place::main(Channel::Project(w.project.clone())), of("Which colour?", &[])).unwrap();
    let here = a.ask_in(&w.mc, a.channel(), of("Which size?", &[])).unwrap();
    let gate = w.work().add_task(&a.c.team.tl, &a.c.team.intent, &w.new_task(&a.c.team, Kind::Gate, "Merge it?")).unwrap();
    w.pass();
    let second = w.team("another");
    let post = |by: &Calling, channel: Channel, root: &MessageId| a.post(by, Post { place: Place::thread(channel, root.clone()), to: Some(Recipient::Human), text: "And?".into(), draft: None, files: vec![], ask: None });
    let (project, intent) = (|| Channel::Project(w.project.clone()), || Channel::Intent(a.c.team.intent.clone()));
    for (root, what) in [(&question, "the project's question"), (&message_id(), "nothing")] {
        assert_eq!(refusal(post(&w.mc, intent(), root)), "chat.root_elsewhere", "{what}");
    }
    for (root, what) in [(&here, "the intent's question"), (&a.thread(&gate), "the intent's gate")] {
        assert_eq!(refusal(post(&w.mc, project(), root)), "chat.root_elsewhere", "{what}");
        assert_eq!(refusal(post(&second.tl, Channel::Intent(second.intent.clone()), root)), "chat.root_elsewhere", "{what}");
    }
}

// ---- Codex's own ----

/// It keeps all it may do: one option, the same title twice, a blind worker, a card in its task's
/// thread. Its words are one line each, its card is made once for each output row, and nobody
/// settles it.
#[test]
fn what_codex_asks_has_its_state_and_is_settled_by_nobody() {
    let a = asked();
    let w = a.w();
    let x = &a.c.x.id;
    let asks = r#"[{"title":"Which\r\n\tcolour?","options":["re\u2028d"]},{"title":"Which\r\n\tcolour?"}]"#;
    let card = a.codex(x, 1, asks);
    assert_eq!(a.codex(x, 1, asks), card, "the same output row");
    assert_eq!((a.stands(&card), a.waiting(Some(x)), a.message(&card).recipient), ("open 1".into(), vec![card.clone()], None));
    let said: inputs::Asked = serde_json::from_str(&a.message(&card).record.unwrap().said.unwrap()).unwrap();
    assert_eq!(said.questions, [of("Which colour?", &["re d"]), of("Which colour?", &[])]);
    assert_eq!(named(a.settle(&a.xc, &card), "row").as_deref(), Some("T18b"));
    a.say(&a.xc, &card, Recipient::Human, "Codex may add to it").unwrap();
    a.answer(&card, 1, "red").unwrap();
    assert_eq!(a.stands(&card), "answered 1");

    let (tl, intent) = (&a.c.team.tl, &a.c.team.intent);
    let task = w.task(&a.c.team, Kind::Implement, None);
    let review = w.work().add_task(tl, intent, &NewTask { blind: true, reviews: Some(task), ..w.new_task(&a.c.team, Kind::Review, "blind review") }).unwrap();
    let (blind, by) = w.blind_worker(&a.c.team, &review, &model("codex", None));
    let card = a.codex(&blind.id, 1, r#"[{"title":"Which colour?"}]"#);
    let root = a.message(&card).place.root.expect("in its task's thread");
    assert_eq!(a.say(&a.xc, &root, Recipient::Human, "there").map(drop).map_err(|e| e.to_string()), Ok(()));
    assert_eq!(refusal(a.settle(&by, &card)), "access.no_row");
    // Its review delivered, it reads its thread still: the answer waits for it, as for any asker.
    w.work().start_task(&by, &review).unwrap();
    let _ = w.work().deliver(&by, &review, &work::Delivery { outputs: vec!["n".into()], findings: vec![], reviewed_sha: Some("a".repeat(40)) }).unwrap();
    let m = a.answer(&card, 1, "red").unwrap();
    assert_eq!((a.stands(&card).as_str(), a.k.row(&thing(&m)).state), ("answered 1", Delivered::Waiting));
}

/// A change of a question's state is heard as any change of `inputs`.
#[test]
fn a_change_of_a_questions_state_is_heard() {
    let a = asked();
    let card = a.ask(&a.xc, "Which colour?").unwrap();
    let heard = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let h = heard.clone();
    inputs::watch(a.w().n.b, Box::new(move || { h.fetch_add(1, std::sync::atomic::Ordering::SeqCst); }));
    a.settle(&a.xc, &card).unwrap();
    assert_eq!(heard.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// A team's agents as the tests name them.
#[test]
fn a_question_names_who_asked_and_where() {
    let a = asked();
    let w = a.w();
    let card = a.ask_in(&w.mc, a.channel(), of("Which colour?", &[])).unwrap();
    let row = a.row(&card);
    assert_eq!((row.agent, row.project, row.intent), (w.manager.id.clone(), w.project.clone(), Some(a.c.team.intent.clone())));
    assert_eq!(a.w().n.row_of(&w.manager.id).role(), Role::Manager);
}
