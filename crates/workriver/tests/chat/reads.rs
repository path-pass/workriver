//! The reads of page.md 21.2 item 1 (chat.md 4): a page around a message, forward from a
//! cursor, the user's unread messages as rows, and a root's reply count; each page with
//! `older`, `newer` and `upto`.

use crate::common;

use common::*;
use workriver_chat::*;

fn say(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&worker(), place, text, Routing::default()).unwrap()
}

/// An input of the user's to the worker, written in P.
fn input(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&user(), place, text, to(WORKER)).unwrap()
}

fn around(n: &Node, scope: &Scope, place: Place, at: &MessageId, limit: u32) -> Result<Page> {
    n.read(|v| n.chat.read_around(v, scope, place.clone(), at.clone(), limit))
}

fn after(n: &Node, scope: &Scope, place: Place, from: &Cursor, limit: u32) -> Page {
    n.read(|v| n.chat.read_after(v, scope, place.clone(), from.clone(), limit)).unwrap()
}

fn back(n: &Node, place: Place, before: Option<Cursor>, limit: u32) -> Page {
    n.read(|v| n.chat.read(v, &user(), place.clone(), before.clone(), limit)).unwrap()
}

fn texts(p: &Page) -> Vec<String> {
    p.messages.iter().map(|m| m.text.clone()).collect()
}

/// Every message older than `p`'s, oldest first.
fn all_older(n: &Node, place: Place, p: &Page) -> Vec<String> {
    let mut seen = Vec::new();
    let mut before = p.older.clone();
    while let Some(c) = before {
        let q = back(n, place.clone(), Some(c), 3);
        seen.splice(0..0, texts(&q));
        before = q.older;
    }
    seen
}

/// Every message newer than `p`'s, by its `newer`, oldest first.
fn all_newer(n: &Node, place: Place, p: &Page) -> Vec<String> {
    let mut seen = Vec::new();
    let mut from = p.newer.clone();
    while let Some(c) = from {
        let q = after(n, &user(), place.clone(), &c, 3);
        seen.extend(texts(&q));
        from = q.newer;
    }
    seen
}

#[test]
fn around_a_message_gives_both_cursors() {
    // The page goes back by `pos` from it and on past it.
    let n = node(X);
    let ids: Vec<MessageId> = (1..=10).map(|i| say(&n, intent_main(), &format!("m{i}"))).collect();
    let p = around(&n, &user(), intent_main(), &ids[4], 4).unwrap();
    assert_eq!(texts(&p), ["m4", "m5", "m6", "m7"]);
    assert!(p.older.is_some() && p.newer.is_some());
    assert_eq!(all_older(&n, intent_main(), &p), ["m1", "m2", "m3"]);
    assert_eq!(all_newer(&n, intent_main(), &p), ["m8", "m9", "m10"]);
    // The team's and the user's written in turn: in the order they were written.
    let n = node(X);
    let mut written = Vec::new();
    for i in 1..=4 {
        say(&n, intent_main(), &format!("team {i}"));
        written.push(input(&n, intent_main(), &format!("input {i}")));
    }
    let p = around(&n, &user(), intent_main(), &written[1], 4).unwrap();
    assert_eq!(texts(&p), ["team 2", "input 2", "team 3", "input 3"]);
    assert_eq!(all_older(&n, intent_main(), &p), ["team 1", "input 1"]);
    assert_eq!(all_newer(&n, intent_main(), &p), ["team 4", "input 4"]);
    // At the end there is no `newer`, and `upto` is where it was read up to.
    let p = around(&n, &user(), intent_main(), &written[3], 4).unwrap();
    assert_eq!(texts(&p), ["team 3", "input 3", "team 4", "input 4"]);
    assert_eq!(p.newer, None);
    assert!(texts(&after(&n, &user(), intent_main(), &p.upto, 3)).is_empty());
}

#[test]
fn around_the_oldest_of_51_with_a_page_of_50_holds_it() {
    let n = node(X);
    let all: Vec<MessageId> = (1..=51).map(|i| input(&n, intent_main(), &format!("u{i}"))).collect();
    let p = around(&n, &user(), intent_main(), &all[0], 50).unwrap();
    assert_eq!(p.messages.len(), 50);
    assert_eq!(p.messages[0].id, all[0], "the message is in its page");
    assert_eq!(p.older, None);
    assert_eq!(all_newer(&n, intent_main(), &p), ["u51"]);
    // And the newest of them: the page ends with it, and says it is the end.
    let p = around(&n, &user(), intent_main(), &all[50], 50).unwrap();
    assert_eq!((p.messages.last().map(|m| m.id.clone()), p.messages.len(), p.newer.clone()), (Some(all[50].clone()), 50, None));
    assert_eq!(all_older(&n, intent_main(), &p), ["u1"]);
}

#[test]
fn around_one_elsewhere_is_not_here() {
    let n = node(X);
    let root = say(&n, intent_main(), "root");
    let reply = say(&n, in_thread(&root), "reply");
    let other = n.post(&other_lead(), main_of(OTHER_INTENT), "elsewhere", Routing::default()).unwrap();
    let in_project = n.post(&manager(), project_main(), "in the project", Routing::default()).unwrap();
    let missing = MessageId::parse("0193a000-0000-7000-8000-00000000abcd").unwrap();
    for (at, place) in [(&reply, intent_main()), (&other, intent_main()), (&in_project, intent_main()), (&missing, intent_main()), (&root, project_main())] {
        assert_eq!(refused(around(&n, &user(), place, at, 10)), Refusal::NoSuchMessage, "{at}");
    }
    // A project's channel, read around and on to its end.
    let p = around(&n, &user(), project_main(), &in_project, 10).unwrap();
    assert_eq!((texts(&p), p.newer.clone()), (vec!["in the project".to_string()], None));
    n.post(&manager(), project_main(), "later", Routing::default()).unwrap();
    assert_eq!(texts(&after(&n, &user(), project_main(), &p.upto, 10)), ["later"]);
    // A thread holds its root and its replies.
    assert_eq!(texts(&around(&n, &user(), in_thread(&root), &root, 10).unwrap()), ["root", "reply"]);
    assert_eq!(texts(&around(&n, &user(), in_thread(&root), &reply, 10).unwrap()), ["root", "reply"]);
    // A place the scope may not read is refused as `read` refuses it.
    assert_eq!(refused(around(&n, &other_lead(), intent_main(), &root, 10)), Refusal::OutOfScope);
    assert_eq!(refused(around(&n, &blind(&root), intent_main(), &root, 10)), Refusal::OutOfScope);
    assert_eq!(texts(&around(&n, &blind(&root), in_thread(&root), &reply, 10).unwrap()), ["root", "reply"]);
}

#[test]
fn forward_over_three_pages_reaches_the_end_and_says_so() {
    let n = node(X);
    let first = say(&n, intent_main(), "m1");
    for i in 2..=7 {
        say(&n, intent_main(), &format!("m{i}"));
    }
    for i in 1..=3 {
        input(&n, intent_main(), &format!("u{i}"));
    }
    let start = around(&n, &user(), intent_main(), &first, 1).unwrap();
    assert_eq!(texts(&start), ["m1"]);
    let mut pages = Vec::new();
    let mut from = start.newer.clone().expect("more remains");
    loop {
        let p = after(&n, &user(), intent_main(), &from, 3);
        pages.push(texts(&p));
        match p.newer.clone() {
            Some(c) => {
                assert_eq!(c, p.upto, "newer, when there, is where the page was read up to");
                from = c;
            }
            None => {
                // The end: nothing past its `upto`, until something comes.
                assert!(texts(&after(&n, &user(), intent_main(), &p.upto, 3)).is_empty());
                say(&n, intent_main(), "m8");
                input(&n, intent_main(), "u4");
                assert_eq!(texts(&after(&n, &user(), intent_main(), &p.upto, 3)), ["m8", "u4"]);
                break;
            }
        }
    }
    assert_eq!(pages, vec![vec!["m2", "m3", "m4"], vec!["m5", "m6", "m7"], vec!["u1", "u2", "u3"]]);
    // The page back from the newest says no `newer`; catching up goes on from its `upto`.
    let newest = back(&n, intent_main(), None, 2);
    assert_eq!((texts(&newest), newest.newer.clone()), (vec!["m8".to_string(), "u4".to_string()], None));
    say(&n, intent_main(), "m9");
    assert_eq!(texts(&after(&n, &user(), intent_main(), &newest.upto, 50)), ["m9"]);
    // An older page has a `newer`: what follows it, to the end.
    let older = back(&n, intent_main(), newest.older.clone(), 2);
    assert_eq!(texts(&older), ["u2", "u3"]);
    assert_eq!(all_newer(&n, intent_main(), &older), ["m8", "u4", "m9"]);
}

#[test]
fn a_cursor_is_read_one_way_only() {
    let n = node(X);
    for i in 1..=3 {
        say(&n, intent_main(), &format!("m{i}"));
    }
    let p = back(&n, intent_main(), None, 1);
    let older = p.older.clone().unwrap();
    assert_eq!(refused(n.read(|v| n.chat.read_after(v, &user(), intent_main(), older.clone(), 50))), Refusal::WrongWay);
    assert_eq!(refused(n.read(|v| n.chat.read(v, &user(), intent_main(), Some(p.upto.clone()), 50))), Refusal::WrongWay);
    // A forward cursor as text reads back as itself.
    for c in [p.upto.clone(), around(&n, &user(), intent_main(), &p.messages[0].id, 1).unwrap().upto] {
        assert_eq!(Cursor::from_text(&c.to_text()), Some(c));
    }
    let n = node(X);
    input(&n, intent_main(), "u");
    let upto = back(&n, intent_main(), None, 50).upto;
    assert_eq!(Cursor::from_text(&upto.to_text()), Some(upto));
}

fn unread_page(n: &Node, scope: &Scope, within: Within, after: Option<UnreadAt>, limit: u32) -> Unreads {
    n.read(|v| n.chat.unread_messages(v, scope, within.clone(), after.clone(), limit)).unwrap()
}

/// The user's every place in these tests: the one project's.
fn everywhere() -> Within {
    Within::Projects(std::collections::BTreeSet::from([project()]))
}

/// Every unread row, `limit` a page, until a page says it is the end.
fn unread_rows(n: &Node, scope: &Scope, within: Within, limit: u32) -> Vec<String> {
    unread_rows_after(n, scope, within, None, limit)
}

/// As [`unread_rows`], from `after`.
fn unread_rows_after(n: &Node, scope: &Scope, within: Within, mut after: Option<UnreadAt>, limit: u32) -> Vec<String> {
    let mut rows = Vec::new();
    loop {
        let p = unread_page(n, scope, within.clone(), after, limit);
        assert!(p.messages.len() <= limit as usize);
        rows.extend(p.messages.iter().map(|m| m.text.clone()));
        match p.next {
            Some(next) => after = Some(next),
            None => return rows,
        }
    }
}

#[test]
fn unread_rows_are_by_conversation_then_pos_with_two_threads_written_in_turn() {
    let n = node(X);
    let a = say(&n, intent_main(), "root a");
    let b = say(&n, intent_main(), "root b");
    let (first, second) = if a.as_str() < b.as_str() { (a, b) } else { (b, a) };
    for i in 1..=3 {
        n.post(&worker(), in_thread(&second), &format!("second {i}"), to_user()).unwrap();
        n.post(&worker(), in_thread(&first), &format!("first {i}"), to_user()).unwrap();
    }
    n.post(&lead(), intent_main(), "main", to_user()).unwrap();
    n.post(&lead(), intent_main(), "not for the user", Routing::default()).unwrap();
    n.post(&manager(), project_main(), "project", to_user()).unwrap();
    // The mention index's key: the project's channel ('' intent) first, then the intent's main
    // line ('' root), then its threads by root; oldest first inside each.
    let want = ["project", "main", "first 1", "first 2", "first 3", "second 1", "second 2", "second 3"];
    for limit in [1, 2, 3, 50] {
        assert_eq!(unread_rows(&n, &user(), everywhere(), limit), want, "pages of {limit}");
    }
    assert_eq!(unread_rows(&n, &user(), Within::Project(project()), 2), want);
    assert_eq!(unread_rows(&n, &user(), Within::Place(in_thread(&second)), 2), ["second 1", "second 2", "second 3"]);
    assert_eq!(unread_rows(&n, &user(), Within::Place(intent_main()), 2), ["main"]);
    // The read position is where each place's rows start.
    let pos = n.page(&user(), in_thread(&first)).messages.iter().find(|m| m.text == "first 2").unwrap().pos;
    n.write(|u| n.chat.mark_read(u, &user(), in_thread(&first), pos)).unwrap();
    assert_eq!(unread_rows(&n, &user(), everywhere(), 2), ["project", "main", "first 3", "second 1", "second 2", "second 3"]);
    // A project with none, and an agent: nothing, and refused.
    assert!(unread_rows(&n, &user(), Within::Project(ProjectId::parse("0193a000-0000-7000-8000-0000000000d9").unwrap()), 5).is_empty());
    assert_eq!(refused(n.read(|v| n.chat.unread_messages(v, &lead(), everywhere(), None, 50))), Refusal::NotTheUser);
}

/// The user's every place is a set of projects (the open ones, page.md 7.2): another
/// project's rows are neither listed nor counted, and a position in a project left out
/// since goes on after it, with no row lost or given twice.
#[test]
fn unread_rows_and_counts_are_those_of_the_projects_asked() {
    use std::collections::BTreeSet;
    let n = node(X);
    let other = ProjectId::parse("0193a000-0000-7000-8000-0000000000d9").unwrap();
    assert!(project() < other, "the index's order: this project first");
    for k in 1..=2 {
        n.post(&manager(), project_main(), &format!("here {k}"), to_user()).unwrap();
        n.post(&system(), Place::main(Channel::Project(other.clone())), &format!("there {k}"), to_user()).unwrap();
    }
    let both = Within::Projects(BTreeSet::from([project(), other.clone()]));
    let only_other = Within::Projects(BTreeSet::from([other.clone()]));
    assert_eq!(unread_rows(&n, &user(), both.clone(), 1), ["here 1", "here 2", "there 1", "there 2"]);
    assert_eq!(unread_rows(&n, &user(), only_other.clone(), 1), ["there 1", "there 2"]);
    assert!(unread_rows(&n, &user(), Within::Projects(BTreeSet::new()), 1).is_empty());
    let counts = |set: BTreeSet<ProjectId>| n.read(|v| n.chat.unread(v, &user(), &set)).unwrap().into_iter().map(|u| (u.place, u.count)).collect::<Vec<_>>();
    assert_eq!(counts(BTreeSet::from([other.clone()])), [(Place::main(Channel::Project(other.clone())), 2)]);
    assert_eq!(counts(BTreeSet::from([project(), other.clone()])).len(), 2);
    // A first page ends inside this project; then this project is left out: the rest is the
    // other project's, whole and once.
    let first = unread_page(&n, &user(), both.clone(), None, 1);
    assert_eq!(first.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["here 1"]);
    assert_eq!(unread_rows_after(&n, &user(), only_other, first.next.clone(), 1), ["there 1", "there 2"]);
    assert_eq!(unread_rows_after(&n, &user(), both, first.next, 1), ["here 2", "there 1", "there 2"], "kept, it goes on in it");
}

#[test]
fn an_unread_row_is_read_by_r14() {
    let n = node(X);
    n.post(&lead(), intent_main(), "in the intent", to_user()).unwrap();
    n.post(&other_lead(), main_of(OTHER_INTENT), "in the other intent", to_user()).unwrap();
    n.post(&manager(), project_main(), "in the project", to_user()).unwrap();
    assert_eq!(unread_rows(&n, &user(), everywhere(), 50).len(), 3);
    // The user's rows, read under a scope that reads one intent: the others are not among
    // them, whichever way they are asked for.
    let narrow = Scope { read: Places::Intent(intent(INTENT)), ..user() };
    assert_eq!(unread_rows(&n, &narrow, everywhere(), 1), ["in the intent"]);
    assert_eq!(unread_rows(&n, &narrow, Within::Project(project()), 50), ["in the intent"]);
    assert!(unread_rows(&n, &narrow, Within::Place(main_of(OTHER_INTENT)), 50).is_empty());
    // A row whose message is not here is not shown.
    n.raw().execute("DELETE FROM message WHERE text = 'in the intent'", []).unwrap();
    assert_eq!(unread_rows(&n, &user(), everywhere(), 50), ["in the project", "in the other intent"]);
}

#[test]
fn reply_counts_are_right_at_zero_and_at_800() {
    let n = node(X);
    let lonely = say(&n, intent_main(), "no replies");
    let busy = say(&n, intent_main(), "800 replies");
    n.write(|u| {
        for i in 0..800 {
            n.chat.post_quiet(u, &worker(), in_thread(&busy), &format!("r{i}"), Quiet::Nobody, None, None)?;
        }
        Ok(())
    })
    .unwrap();
    // The user's reply counts as well.
    input(&n, in_thread(&busy), "the user's reply");
    let count = |p: &Page, id: &MessageId| p.messages.iter().find(|m| &m.id == id).map(|m| m.replies.map(|r| r.all));
    let main = back(&n, intent_main(), None, 50);
    assert_eq!((count(&main, &lonely), count(&main, &busy)), (Some(Some(0)), Some(Some(801))));
    let main = around(&n, &user(), intent_main(), &busy, 50).unwrap();
    assert_eq!((count(&main, &lonely), count(&main, &busy)), (Some(Some(0)), Some(Some(801))));
    let first = around(&n, &user(), intent_main(), &lonely, 1).unwrap();
    assert_eq!(count(&after(&n, &user(), intent_main(), &first.upto, 50), &busy), Some(Some(801)));
    // In the thread: the root has its count, a reply none.
    let thread = back(&n, in_thread(&busy), None, 50);
    assert!(thread.messages.iter().all(|m| m.replies.is_none()), "the newest 50 are replies");
    let top = around(&n, &user(), in_thread(&busy), &busy, 5).unwrap();
    assert_eq!(top.messages.iter().map(|m| m.replies.map(|r| r.all)).collect::<Vec<_>>(), [Some(801), None, None, None, None]);
    // By `beginnings` as by a page (the page reads the rows it shows again by id); not by `full`.
    assert_eq!(n.full(&busy).replies, None);
    let again = n.read(|v| n.chat.beginnings(v, &user(), &[lonely.clone(), busy.clone()])).unwrap();
    assert_eq!(again.iter().map(|m| m.replies.map(|r| r.all)).collect::<Vec<_>>(), [Some(0), Some(801)]);
}

/// A root says how many of its thread's replies are not between agents (chat.md 3.4), by a page
/// and by `beginnings`, as the rule read of each message says it: whoever writes, to whomever.
#[test]
fn a_root_counts_apart_the_replies_that_are_not_between_agents() {
    let n = node(X);
    let folded = say(&n, intent_main(), "only agents wrote here");
    let mixed = say(&n, intent_main(), "everybody wrote here");
    let count = |id: &MessageId| {
        let paged = back(&n, intent_main(), None, 50).messages.into_iter().find(|m| &m.id == id).unwrap().replies.unwrap();
        assert_eq!(n.read(|v| n.chat.beginnings(v, &user(), std::slice::from_ref(id))).unwrap()[0].replies, Some(paged));
        (paged.all, paged.shown)
    };
    for who in [&worker(), &lead(), &system()] {
        for whom in [to(WORKER), to_lead(), to_manager()] {
            n.post(who, in_thread(&folded), "between agents", whom.clone()).unwrap();
            n.post(who, in_thread(&mixed), "between agents", whom).unwrap();
        }
    }
    assert_eq!((count(&folded), count(&mixed)), ((9, 0), (9, 0)));
    let mut shown = 0;
    for (who, whom) in [(user(), to(WORKER)), (user(), to_lead()), (user(), to_manager()), (worker(), to_user()), (system(), to_user()), (worker(), Routing::default()), (system(), Routing::default())] {
        n.post(&who, in_thread(&mixed), "shown", whom).unwrap();
        shown += 1;
        assert_eq!(count(&mixed), (9 + shown, shown));
    }
    let thread = back(&n, in_thread(&mixed), None, 50).messages;
    assert_eq!(thread.iter().filter(|m| m.place.root.is_some() && !m.between_agents()).count() as u32, shown);
    assert_eq!(count(&folded), (9, 0));
}

/// A root tells the user whether its thread has replies to the user after the user's read
/// position there (chat.md 3.3), by a page and by `beginnings`; what is between agents, or to
/// nobody, is never unread. No agent is told it.
#[test]
fn a_root_tells_the_user_alone_that_its_thread_has_unread_replies() {
    let n = node(X);
    let folded = say(&n, intent_main(), "only agents wrote here");
    let asked = say(&n, intent_main(), "the user is asked here");
    let by = |scope: &Scope, id: &MessageId| {
        let paged = n.read(|v| n.chat.read(v, scope, intent_main(), None, 50)).unwrap().messages.into_iter().find(|m| &m.id == id).unwrap().replies.unwrap().unread;
        assert_eq!(n.read(|v| n.chat.beginnings(v, scope, std::slice::from_ref(id))).unwrap()[0].replies.unwrap().unread, paged);
        paged
    };
    let unread = || (by(&user(), &folded), by(&user(), &asked));
    for whom in [to(WORKER), to_lead(), Routing::default()] {
        n.post(&worker(), in_thread(&folded), "not to the user", whom.clone()).unwrap();
        n.post(&worker(), in_thread(&asked), "not to the user", whom).unwrap();
    }
    // One to the user on the main line is that line's, no thread's.
    n.post(&lead(), intent_main(), "to the user, in the channel", to_user()).unwrap();
    assert_eq!(unread(), (false, false));
    let first = n.post(&worker(), in_thread(&asked), "a question", to_user()).unwrap();
    n.post(&worker(), in_thread(&asked), "another", to_user()).unwrap();
    assert_eq!(unread(), (false, true));
    for agent in [&worker(), &lead(), &manager()] {
        assert!(!by(agent, &asked), "an agent has no read position");
    }
    // Read up to the first of them, one is left; read to the end, none; a new one is unread.
    let read_to = |id: &MessageId| {
        let upto = n.full(id).pos;
        n.write(|u| n.chat.mark_read(u, &user(), in_thread(&asked), upto)).unwrap();
    };
    read_to(&first);
    assert_eq!(unread(), (false, true));
    let last = n.post(&worker(), in_thread(&asked), "the last", to_user()).unwrap();
    read_to(&last);
    assert_eq!(unread(), (false, false));
    n.post(&system(), in_thread(&asked), "one more", to_user()).unwrap();
    assert_eq!(unread(), (false, true));
}
