//! Posting: the one recipient and its side, threads, scope as a rule, the text, the `ord`,
//! and one unit with the caller's own record (chat.md sections 1, 2, 4, 5).

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::{FaultKind, Side};

#[test]
fn a_post_of_the_user_has_a_recipient_which_access_resolved() {
    let n = node(X);
    assert!(matches!(refused(n.post(&Side::Project, &user(), project_main(), "to nobody", Routing::default(), AuthorTurn(None))), Refusal::Routing(_)));
    let p = n.post(&Side::Project, &user(), project_main(), "to the manager", to_manager(), AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&p).recipient, n.full(&p).recipient_side), (Some(Recipient::Manager), Some(Side::Project)));
    let i = n.post(&Side::Project, &user(), intent_main(), "to the teamlead", to_lead(), AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&i).recipient, n.full(&i).recipient_side), (Some(Recipient::Teamlead), Some(on(X))));
    let r = n.post(&Side::Project, &user(), in_thread(&i), "a reply", to_lead(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&r).recipient, Some(Recipient::Teamlead));
}

#[test]
fn the_teamlead_is_an_intent_channels_on_its_teams_machine() {
    // Code review P3-1: an explicit teamlead with the page machine's side was taken.
    let n = node(X);
    let project_side = Routing { recipient: Some(Recipient::Teamlead), side: Some(Side::Project), ord: None };
    assert!(matches!(refused(n.post(&Side::Project, &user(), intent_main(), "x", project_side, AuthorTurn(None))), Refusal::Routing(_)));
    let other_machine = Routing { recipient: Some(Recipient::Teamlead), side: Some(on(H)), ord: None };
    assert!(matches!(refused(n.post(&Side::Project, &user(), intent_main(), "x", other_machine, AuthorTurn(None))), Refusal::Routing(_)));
    assert!(matches!(refused(n.post(&Side::Project, &user(), project_main(), "x", to_lead(), AuthorTurn(None))), Refusal::Routing(_)));
}

#[test]
fn an_agent_without_an_at_prompts_nobody_and_a_name_in_the_text_is_no_at() {
    let n = node(X);
    let id = n.post(&on(X), &worker(), intent_main(), &format!("done; <@agent:{LEAD}> please look, @manager"), Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&id).recipient, n.full(&id).recipient_side), (None, None));
    assert_eq!(n.next(&lead()), None);
    assert_eq!(n.next(&manager()), None);
}

#[test]
fn at_manager_in_an_intent_channel_is_the_page_machines_side() {
    let n = node(X);
    let id = n.post(&on(X), &lead(), intent_main(), "please merge", to_manager(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&id).recipient_side, Some(Side::Project));
    let elsewhere = Routing { recipient: Some(Recipient::Manager), side: Some(on(X)), ord: None };
    assert!(matches!(refused(n.post(&on(X), &lead(), intent_main(), "x", elsewhere, AuthorTurn(None))), Refusal::Routing(_)));
}

#[test]
fn the_user_and_nobody_have_no_side_and_an_agent_recipient_has_one() {
    let n = node(X);
    let id = n.post(&on(X), &worker(), intent_main(), "a question", to_user(), AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&id).recipient, n.full(&id).recipient_side), (Some(Recipient::Human), None));
    let sided = Routing { recipient: Some(Recipient::Human), side: Some(on(X)), ord: None };
    assert!(matches!(refused(n.post(&on(X), &worker(), intent_main(), "x", sided, AuthorTurn(None))), Refusal::Routing(_)));
    let unsided = Routing { recipient: Some(Recipient::Agent(agent(LEAD))), side: None, ord: None };
    assert!(matches!(refused(n.post(&on(X), &worker(), intent_main(), "x", unsided, AuthorTurn(None))), Refusal::Routing(_)));
}

#[test]
fn a_named_agent_is_stored_as_named() {
    let n = node(X);
    let id = n.post(&Side::Project, &user(), intent_main(), "for you", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let m = n.full(&id);
    assert_eq!((m.recipient, m.author, m.kind), (Some(Recipient::Agent(agent(WORKER))), Author::Human, Kind::Text));
}

#[test]
fn the_ord_goes_with_the_side_the_unit_writes_for() {
    // Code review P2-4, robustness P2-3, architecture P3-1: a message of the page machine's
    // side without an ord was stored and lost its place before the team's messages.
    let n = node(X);
    let no_ord = n.post_as_is(&Side::Project, &user(), intent_main(), "input", to(WORKER, on(X)), AuthorTurn(None));
    assert_eq!(fault_kind(no_ord), FaultKind::Refused);
    let with_ord = n.post_as_is(&on(X), &lead(), intent_main(), "team", Routing { ord: Some(7), ..to(WORKER, on(X)) }, AuthorTurn(None));
    assert_eq!(fault_kind(with_ord), FaultKind::Refused);
    let local = n.post(&on(X), &lead(), intent_main(), "team", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let input = n.post(&Side::Project, &user(), intent_main(), "input", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&local).ord, n.full(&input).ord.is_some()), (None, true));
    assert_eq!(n.next(&worker()).unwrap().key.message, input, "an input precedes the team's messages");
}

#[test]
fn a_reply_lies_under_a_main_line_root_of_the_same_channel() {
    let n = node(X);
    let root = n.post(&Side::Project, &user(), intent_main(), "root", to_lead(), AuthorTurn(None)).unwrap();
    let reply = n.post(&on(X), &worker(), in_thread(&root), "reply", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&reply).place, in_thread(&root));
    assert_eq!(refused(n.post(&on(X), &worker(), in_thread(&reply), "x", Routing::default(), AuthorTurn(None))), Refusal::RootIsReply);
    let other = n.post(&Side::Project, &user(), project_main(), "elsewhere", to_manager(), AuthorTurn(None)).unwrap();
    assert_eq!(refused(n.post(&on(X), &worker(), in_thread(&other), "x", Routing::default(), AuthorTurn(None))), Refusal::RootElsewhere);
    let gone = MessageId::parse("0193a000-0000-7000-8000-000000000999").unwrap();
    assert_eq!(refused(n.post(&on(X), &worker(), in_thread(&gone), "x", Routing::default(), AuthorTurn(None))), Refusal::RootElsewhere);
}

#[test]
fn a_tasks_thread_is_under_its_announcing_message_written_in_the_same_unit() {
    let n = node(X);
    let root = n.make_task(&on(X), "t1", false).unwrap();
    assert_eq!(n.tasks(), vec![("t1".to_string(), root.to_string())]);
    let m = n.full(&root);
    assert_eq!((m.kind, m.author, m.recipient), (Kind::System, Author::System, None));
    assert_eq!(m.record, Some(RecordRef { kind: "task".into(), id: "t1".into() }));
    assert!(m.pos.is_some(), "the team's machine orders its channel in the same unit");
    let q = n.post(&on(X), &worker(), in_thread(&root), "a question", to_lead(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&q).place, in_thread(&root));
}

#[test]
fn the_message_its_order_and_the_callers_row_commit_or_roll_back_together() {
    let n = node(X);
    assert!(n.make_task(&on(X), "t1", true).is_err());
    assert_eq!(n.tasks(), vec![]);
    assert!(n.page(&user(), intent_main()).messages.is_empty());
    assert_eq!(n.packets(&workriver_store::Stream::machine(&mid(X))), 0);
}

#[test]
fn a_scope_is_a_rule_over_places() {
    let n = node(X);
    assert_eq!(refused(n.post(&on(X), &worker(), project_main(), "x", Routing::default(), AuthorTurn(None))), Refusal::OutOfScope);
    assert_eq!(refused(n.post(&on(X), &lead(), main_of(OTHER_INTENT), "x", Routing::default(), AuthorTurn(None))), Refusal::OutOfScope);
    // A manager reaches every delegated intent channel of its project.
    n.post(&Side::Project, &manager(), main_of(OTHER_INTENT), "manager here", Routing::default(), AuthorTurn(None)).unwrap();
    // An intent not delegated has no usable channel, for anyone.
    assert_eq!(refused(n.post(&Side::Project, &user(), main_of(DRAFT), "x", to_lead(), AuthorTurn(None))), Refusal::OutOfScope);
    // A blind worker posts in its task's thread only.
    let root = n.make_task(&on(X), "t1", false).unwrap();
    n.post(&on(X), &blind(&root), in_thread(&root), "my review", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(refused(n.post(&on(X), &blind(&root), intent_main(), "x", Routing::default(), AuthorTurn(None))), Refusal::OutOfScope);
}

#[test]
fn the_text_is_kept_as_it_is_but_for_characters_that_hide_it() {
    let n = node(X);
    let text = "line one\n  \"quoted\" and 'single' `code`\nevil\u{202E}txt.exe\u{200B}\u{E0041}";
    let id = n.post(&on(X), &worker(), intent_main(), text, Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&id).text, "line one\n  \"quoted\" and 'single' `code`\neviltxt.exe");
    assert_eq!(refused(n.post(&on(X), &worker(), intent_main(), " \n\u{200B}", Routing::default(), AuthorTurn(None))), Refusal::EmptyText);
}

#[test]
fn the_turn_of_a_post_is_the_authors_or_none() {
    let n = node(X);
    let id = n.post(&on(X), &worker(), intent_main(), "certain", Routing::default(), certain(WORKER, 2, 5)).unwrap();
    assert_eq!(n.full(&id).author_turn, Some((2, 5)));
    let id = n.post(&on(X), &worker(), intent_main(), "uncertain", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(n.full(&id).author_turn, None);
    assert_eq!(refused(n.post(&on(X), &worker(), intent_main(), "x", Routing::default(), certain(LEAD, 1, 1))), Refusal::TurnOfAnother);
    assert_eq!(refused(n.post(&Side::Project, &user(), project_main(), "x", to_manager(), certain(LEAD, 1, 1))), Refusal::TurnOfAnother);
}

#[test]
fn an_answer_that_names_no_place_goes_where_its_bound_delivery_is() {
    let n = node(X);
    let place = |t: &Turn| n.read(|v| n.chat.answer_place(v, &worker(), t)).unwrap();
    assert_eq!(place(&turn(WORKER, 1, 3)), None);
    let root = n.make_task(&on(X), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), in_thread(&root), "please do it", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&worker()).unwrap();
    assert_eq!(p.key.message, ask);
    assert_eq!(n.accept(&on(X), &p.key, &worker(), 1, Accept::Accepted), Ok(Taken::Accepted));
    assert_eq!(place(&turn(WORKER, 1, 3)), None, "accepted, not yet bound to a turn: not certain");
    n.confirm(&on(X), &p.key, &turn(WORKER, 1, 3)).unwrap();
    assert_eq!(place(&turn(WORKER, 1, 3)), Some(in_thread(&root)));
    assert_eq!(place(&turn(WORKER, 1, 4)), None, "another turn of the same agent is not that delivery's");
    assert_eq!(refused(n.read(|v| n.chat.answer_place(v, &lead(), &turn(WORKER, 1, 3)))), Refusal::TurnOfAnother);
}
