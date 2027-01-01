//! Posting: the one recipient, threads, scope as a rule, the text, and one unit
//! with the caller's own record (chat.md sections 1, 2, 4, 5).

use crate::common;

use common::*;
use workriver_chat::*;

#[test]
fn a_post_of_the_user_has_a_recipient_which_access_resolved() {
    let n = node(X);
    assert!(matches!(refused(n.post(&user(), project_main(), "to nobody", Routing::default())), Refusal::Routing(_)));
    let p = n.posted(&user(), project_main(), "to the manager", to_manager()).unwrap();
    assert_eq!((n.full(&p.0).recipient, p.1.map(|a| a.recipient)), (Some(Recipient::Manager), Some(Recipient::Manager)));
    let i = n.posted(&user(), intent_main(), "to the teamlead", to_lead()).unwrap();
    assert_eq!((n.full(&i.0).recipient, i.1.map(|a| a.recipient)), (Some(Recipient::Teamlead), Some(Recipient::Teamlead)));
    let r = n.post(&user(), in_thread(&i.0), "a reply", to_lead()).unwrap();
    assert_eq!(n.full(&r).recipient, Some(Recipient::Teamlead));
}

#[test]
fn the_teamlead_is_an_intent_channels() {
    let n = node(X);
    assert!(matches!(refused(n.post(&user(), project_main(), "x", to_lead())), Refusal::Routing(_)));
}

#[test]
fn an_agent_without_an_at_prompts_nobody_and_a_name_in_the_text_is_no_at() {
    let n = node(X);
    let p = n.posted(&worker(), intent_main(), &format!("done; <@agent:{LEAD}> please look, @manager"), Routing::default()).unwrap();
    assert_eq!((n.full(&p.0).recipient, p.1), (None, None));
}

#[test]
fn at_manager_in_an_intent_channel_is_addressed_to_the_manager() {
    let n = node(X);
    let p = n.posted(&lead(), intent_main(), "please merge", to_manager()).unwrap();
    assert_eq!(p.1.map(|a| a.recipient), Some(Recipient::Manager));
}

#[test]
fn a_post_to_the_user_has_no_delivery_row() {
    let n = node(X);
    let p = n.posted(&worker(), intent_main(), "a question", to_user()).unwrap();
    assert_eq!((n.full(&p.0).recipient, p.1), (Some(Recipient::Human), None));
}

#[test]
fn a_named_agent_is_stored_as_named() {
    let n = node(X);
    let id = n.post(&user(), intent_main(), "for you", to(WORKER)).unwrap();
    let m = n.full(&id);
    assert_eq!((m.recipient, m.author, m.kind), (Some(Recipient::Agent(agent(WORKER))), Author::Human, Kind::Text));
}

#[test]
fn a_reply_lies_under_a_main_line_root_of_the_same_channel() {
    let n = node(X);
    let root = n.post(&user(), intent_main(), "root", to_lead()).unwrap();
    let reply = n.post(&worker(), in_thread(&root), "reply", Routing::default()).unwrap();
    assert_eq!(n.full(&reply).place, in_thread(&root));
    assert_eq!(refused(n.post(&worker(), in_thread(&reply), "x", Routing::default())), Refusal::RootIsReply);
    let other = n.post(&user(), project_main(), "elsewhere", to_manager()).unwrap();
    assert_eq!(refused(n.post(&worker(), in_thread(&other), "x", Routing::default())), Refusal::RootElsewhere);
    let gone = MessageId::parse("0193a000-0000-7000-8000-000000000999").unwrap();
    assert_eq!(refused(n.post(&worker(), in_thread(&gone), "x", Routing::default())), Refusal::RootElsewhere);
}

#[test]
fn a_tasks_thread_is_under_its_announcing_message_written_in_the_same_unit() {
    let n = node(X);
    let root = n.make_task("t1", false).unwrap();
    assert_eq!(n.tasks(), vec![("t1".to_string(), root.to_string())]);
    let m = n.full(&root);
    assert_eq!((m.kind, m.author, m.recipient), (Kind::System, Author::System, None));
    assert_eq!(m.record, Some(RecordRef { kind: "task".into(), id: "t1".into(), said: None }));
    assert_eq!(m.pos, 1, "its pos given in the same unit");
    let q = n.post(&worker(), in_thread(&root), "a question", to_lead()).unwrap();
    assert_eq!(n.full(&q).place, in_thread(&root));
}

#[test]
fn the_message_its_pos_and_the_callers_row_commit_or_roll_back_together() {
    let n = node(X);
    assert!(n.make_task("t1", true).is_err());
    assert_eq!(n.tasks(), vec![]);
    assert!(n.page(&user(), intent_main()).messages.is_empty());
    let root = n.make_task("t2", false).unwrap();
    assert_eq!(n.full(&root).pos, 1, "a rolled-back post gave no pos away");
}

/// Each post is one above its channel's highest `pos`, threads included, whoever writes it;
/// another channel counts on its own.
#[test]
fn a_post_takes_the_next_pos_of_its_channel() {
    let n = node(X);
    let a = n.post(&lead(), intent_main(), "a", Routing::default()).unwrap();
    let r = n.post(&lead(), in_thread(&a), "reply", Routing::default()).unwrap();
    let i = n.post(&user(), intent_main(), "input", to_lead()).unwrap();
    let p = n.post(&user(), project_main(), "elsewhere", to_manager()).unwrap();
    let o = n.post(&other_lead(), main_of(OTHER_INTENT), "other", Routing::default()).unwrap();
    assert_eq!([a, r, i, p, o].map(|m| n.full(&m).pos), [1, 2, 3, 1, 1]);
}

#[test]
fn a_scope_is_a_rule_over_places() {
    let n = node(X);
    assert_eq!(refused(n.post(&worker(), project_main(), "x", Routing::default())), Refusal::OutOfScope);
    assert_eq!(refused(n.post(&lead(), main_of(OTHER_INTENT), "x", Routing::default())), Refusal::OutOfScope);
    // A manager reaches every delegated intent channel of its project.
    n.post(&manager(), main_of(OTHER_INTENT), "manager here", Routing::default()).unwrap();
    // An intent not delegated has no usable channel, for anyone.
    assert_eq!(refused(n.post(&user(), main_of(DRAFT), "x", to_lead())), Refusal::OutOfScope);
    // A blind worker posts in its task's thread only.
    let root = n.make_task("t1", false).unwrap();
    n.post(&blind(&root), in_thread(&root), "my review", Routing::default()).unwrap();
    assert_eq!(refused(n.post(&blind(&root), intent_main(), "x", Routing::default())), Refusal::OutOfScope);
}

#[test]
fn the_text_is_kept_as_it_is_but_for_characters_that_hide_it() {
    let n = node(X);
    let text = "line one\n  \"quoted\" and 'single' `code`\nevil\u{202E}txt.exe\u{200B}\u{E0041}";
    let id = n.post(&worker(), intent_main(), text, Routing::default()).unwrap();
    assert_eq!(n.full(&id).text, "line one\n  \"quoted\" and 'single' `code`\neviltxt.exe");
    assert_eq!(refused(n.post(&worker(), intent_main(), " \n\u{200B}", Routing::default())), Refusal::EmptyText);
    assert_eq!(refused(n.post(&worker(), intent_main(), "\u{200D}\u{1b}", Routing::default())), Refusal::EmptyText);
}

