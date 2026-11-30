//! The final check's finding on the hand-over's side (the costs are the adapter's unit tests).

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::Stream;
use workriver_unit::Side;

/// P1-1: the team moved from G to X; a message for its teamlead that names G is G's to hand
/// over: X neither offers it nor waits behind it.
#[test]
fn p1_1_a_role_message_for_the_former_team_does_not_block_the_new_one() {
    let h = node_delegating(H);
    let x = node_delegating(X);
    h.delegate(INTENT, G);
    let old = Routing { recipient: Some(Recipient::Teamlead), side: Some(on(G)), ord: None };
    h.post(&Side::Project, &user(), intent_main(), "for G's lead", old, AuthorTurn(None)).unwrap();
    h.write(&Side::Project, |u| {
        u.conn().execute("UPDATE delegation SET team = ?1 WHERE id = ?2", [X, INTENT]).map_err(workriver_store::fault)?;
        Ok(())
    })
    .unwrap();
    let new = h.post(&Side::Project, &user(), intent_main(), "for X's lead", to_lead(), AuthorTurn(None)).unwrap();
    h.carry(&x, &Stream::PROJECT);
    let p = x.next(&lead()).expect("the new lead's message is offered");
    assert_eq!(p.key.message, new);
    assert_eq!(x.accept(&on(X), &p.key, &lead(), 1, Accept::NotAccepted(Reason::AgentClosed)), Ok(Taken::NotAccepted(Reason::AgentClosed)));
    assert_eq!(x.next(&lead()), None, "the former team's message is not X's to hand over");
}
