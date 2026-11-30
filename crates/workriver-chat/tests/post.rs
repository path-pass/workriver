//! Posting: the one recipient, threads, scope, the text, and one unit with the caller's own
//! record (chat.md sections 1, 2, 4, 5).

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

#[test]
fn the_user_without_an_at_goes_to_the_channels_owner() {
    let n = node(X);
    let p = n.post(&Side::Project, &user(), Some(project_main()), "to the manager", Routing::default(), AuthorTurn(None)).unwrap();
    let m = n.full(&p);
    assert_eq!((m.recipient, m.recipient_side), (Some(Recipient::Manager), Some(Side::Project)));
    let i = n.post(&Side::Project, &user(), Some(intent_main()), "to the teamlead", Routing::default(), AuthorTurn(None)).unwrap();
    let m = n.full(&i);
    assert_eq!((m.recipient, m.recipient_side), (Some(Recipient::Teamlead), Some(on(X))));
    // In a thread of an intent channel, too.
    let r = n.post(&Side::Project, &user(), Some(in_thread(&i)), "a reply", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&r).recipient, Some(Recipient::Teamlead));
}

#[test]
fn an_agent_without_an_at_prompts_nobody_and_a_name_in_the_text_is_no_at() {
    let n = node(X);
    let id = n.post(&on(X), &worker(), Some(intent_main()), "done; <@agent:a-lead> please look, @manager", Routing::default(), AuthorTurn(None)).unwrap();
    let m = n.full(&id);
    assert_eq!((m.recipient, m.recipient_side), (None, None));
    assert_eq!(n.next(&lead(), LEAD), None);
    assert_eq!(n.next(&manager(), MANAGER), None);
}

#[test]
fn at_manager_in_an_intent_channel_is_the_page_machines_side() {
    let n = node(X);
    let routing = Routing { recipient: Some(Recipient::Manager), side: Some(Side::Project), ord: None };
    let id = n.post(&on(X), &lead(), Some(intent_main()), "please merge", routing, AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&id).recipient_side, Some(Side::Project));
    // The manager is the role: answered on the page machine's side only.
    let elsewhere = Routing { recipient: Some(Recipient::Manager), side: Some(on(X)), ord: None };
    assert!(matches!(refused(n.post(&on(X), &lead(), Some(intent_main()), "x", elsewhere, AuthorTurn(None))), Refusal::Routing(_)));
}

#[test]
fn the_user_as_recipient_has_no_side_and_an_agent_recipient_needs_one() {
    let n = node(X);
    let to_user = Routing { recipient: Some(Recipient::Human), side: None, ord: None };
    let id = n.post(&on(X), &worker(), Some(intent_main()), "a question", to_user, AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&id).recipient, n.full(&id).recipient_side), (Some(Recipient::Human), None));
    let sided = Routing { recipient: Some(Recipient::Human), side: Some(on(X)), ord: None };
    assert!(matches!(refused(n.post(&on(X), &worker(), Some(intent_main()), "x", sided, AuthorTurn(None))), Refusal::Routing(_)));
    let unsided = Routing { recipient: Some(Recipient::Agent(AgentId(LEAD.into()))), side: None, ord: None };
    assert!(matches!(refused(n.post(&on(X), &worker(), Some(intent_main()), "x", unsided, AuthorTurn(None))), Refusal::Routing(_)));
    let me = Routing { recipient: Some(Recipient::Human), side: None, ord: None };
    assert!(matches!(refused(n.post(&Side::Project, &user(), Some(project_main()), "x", me, AuthorTurn(None))), Refusal::Routing(_)));
}

#[test]
fn a_named_agent_is_stored_as_named() {
    let n = node(X);
    let id = n.post(&Side::Project, &user(), Some(intent_main()), "for you", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let m = n.full(&id);
    assert_eq!(m.recipient, Some(Recipient::Agent(AgentId(WORKER.into()))));
    assert_eq!(m.author, Author::Human);
    assert_eq!(m.kind, Kind::Text);
}

#[test]
fn a_reply_lies_under_a_root_of_the_same_channel_that_is_not_a_reply() {
    let n = node(X);
    let root = n.post(&Side::Project, &user(), Some(intent_main()), "root", Routing::default(), AuthorTurn(None)).unwrap();
    let reply = n.post(&on(X), &worker(), Some(in_thread(&root)), "reply", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&reply).place, in_thread(&root));
    // No threads within threads.
    assert_eq!(refused(n.post(&on(X), &worker(), Some(in_thread(&reply)), "x", Routing::default(), AuthorTurn(None))), Refusal::RootIsReply);
    // A root of another channel.
    let other = n.post(&Side::Project, &user(), Some(project_main()), "elsewhere", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(refused(n.post(&on(X), &worker(), Some(in_thread(&other)), "x", Routing::default(), AuthorTurn(None))), Refusal::RootElsewhere);
    // A root that is not here.
    let gone = MessageId("0193a000-0000-7000-8000-000000000999".into());
    assert_eq!(refused(n.post(&on(X), &worker(), Some(in_thread(&gone)), "x", Routing::default(), AuthorTurn(None))), Refusal::RootElsewhere);
}

#[test]
fn a_tasks_thread_is_under_its_announcing_message_written_in_the_same_unit() {
    let n = node(X);
    let root = n.make_task(&on(X), &system(), "t1", false).unwrap();
    assert_eq!(n.tasks(), vec![("t1".to_string(), root.0.clone())]);
    let m = n.full(&root);
    assert_eq!((m.kind, m.author, m.recipient), (Kind::System, Author::System, None));
    assert_eq!(m.record, Some(RecordRef { kind: "task".into(), id: "t1".into() }));
    assert!(m.pos.is_some(), "the team's machine orders its channel in the same unit");
    let q = n.post(&on(X), &worker(), Some(in_thread(&root)), "a question", Routing { recipient: Some(Recipient::Teamlead), side: Some(on(X)), ord: None }, AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&q).place, in_thread(&root));
}

#[test]
fn the_message_its_order_and_the_callers_row_commit_or_roll_back_together() {
    let n = node(X);
    assert!(n.make_task(&on(X), &system(), "t1", true).is_err());
    assert_eq!(n.tasks(), vec![]);
    let page = n.page(&user(), intent_main());
    assert!(page.messages.is_empty() && page.unplaced.is_empty());
    assert_eq!(n.packets(&workriver_store::Stream::machine(&mid(X))), 0);
}

#[test]
fn a_post_outside_the_scope_is_refused() {
    let n = node(X);
    assert_eq!(refused(n.post(&on(X), &worker(), Some(project_main()), "x", Routing::default(), AuthorTurn(None))), Refusal::OutOfScope);
    let other = Place::main(Channel::Intent(OTHER_INTENT.into()));
    assert_eq!(refused(n.post(&on(X), &lead(), Some(other), "x", Routing::default(), AuthorTurn(None))), Refusal::OutOfScope);
    // A blind worker posts in its task's thread only.
    let root = n.make_task(&on(X), &system(), "t1", false).unwrap();
    n.post(&on(X), &blind(&root), Some(in_thread(&root)), "my review", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(refused(n.post(&on(X), &blind(&root), Some(intent_main()), "x", Routing::default(), AuthorTurn(None))), Refusal::OutOfScope);
}

#[test]
fn the_text_is_kept_as_it_is_but_for_characters_that_hide_it() {
    let n = node(X);
    let text = "line one\n  \"quoted\" and 'single' `code`\nevil\u{202E}txt.exe\u{200B}\u{E0041}";
    let id = n.post(&on(X), &worker(), Some(intent_main()), text, Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&id).text, "line one\n  \"quoted\" and 'single' `code`\neviltxt.exe");
    assert_eq!(refused(n.post(&on(X), &worker(), Some(intent_main()), " \n\u{200B}", Routing::default(), AuthorTurn(None))), Refusal::EmptyText);
}

#[test]
fn the_turn_of_a_post_is_the_authors_or_none() {
    let n = node(X);
    let id = n.post(&on(X), &worker(), Some(intent_main()), "certain", Routing::default(), certain(WORKER, 2, 5)).unwrap();
    assert_eq!(n.full(&id).author_turn, Some((2, 5)));
    let id = n.post(&on(X), &worker(), Some(intent_main()), "uncertain", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&id).author_turn, None);
    assert_eq!(refused(n.post(&on(X), &worker(), Some(intent_main()), "x", Routing::default(), certain(LEAD, 1, 1))), Refusal::TurnOfAnother);
    assert_eq!(refused(n.post(&Side::Project, &user(), Some(project_main()), "x", Routing::default(), certain(LEAD, 1, 1))), Refusal::TurnOfAnother);
}

#[test]
fn a_post_with_no_place_is_refused_unless_its_turn_is_bound_to_a_delivery() {
    let n = node(X);
    assert_eq!(refused(n.post(&on(X), &worker(), None, "where?", Routing::default(), AuthorTurn(None))), Refusal::NoPlace);
    assert_eq!(refused(n.post(&on(X), &worker(), None, "where?", Routing::default(), certain(WORKER, 1, 1))), Refusal::NoPlace);
    let root = n.make_task(&on(X), &system(), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), Some(in_thread(&root)), "please do it", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&worker(), WORKER).unwrap();
    assert_eq!(p.key.message, ask);
    n.accept(&on(X), &worker(), &p.key, WORKER, 1, Accept::Accepted).unwrap();
    // Accepted, not yet bound to a turn: still not certain.
    assert_eq!(refused(n.post(&on(X), &worker(), None, "where?", Routing::default(), certain(WORKER, 1, 3))), Refusal::NoPlace);
    n.confirm(&on(X), &p.key, &turn(WORKER, 1, 3)).unwrap();
    let answer = n.post(&on(X), &worker(), None, "on it", Routing::default(), certain(WORKER, 1, 3)).unwrap();
    assert_eq!(n.full(&answer).place, in_thread(&root));
    // Another turn of the same agent is not that delivery's.
    assert_eq!(refused(n.post(&on(X), &worker(), None, "x", Routing::default(), certain(WORKER, 1, 4))), Refusal::NoPlace);
}
