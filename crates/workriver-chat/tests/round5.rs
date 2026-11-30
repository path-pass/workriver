//! The findings of the review of the chat crate's fourth fix round that a history through
//! the outward functions shows (the bounds' costs are the adapter's unit tests; the rest is
//! the oracle's).

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::{Replace, Stream};
use workriver_unit::Side;

/// P1-1: X's ordinary whole content deletes its rows on H and inserts them again, the new
/// one first: what was derived before the replacement must not hide it.
#[test]
fn p1_1_a_message_that_comes_with_a_whole_content_is_handed_over() {
    let h = node(H);
    let x = node(X);
    x.post(&on(X), &lead(), intent_main(), "A", to_user(), AuthorTurn(None)).unwrap();
    let b = x.post(&on(X), &lead(), intent_main(), "B", to_manager(), AuthorTurn(None)).unwrap();
    x.carry(&h, &Stream::machine(&mid(X)));
    let p = h.next(&manager()).unwrap();
    assert_eq!(p.key.message, b);
    h.accept(&Side::Project, &p.key, &manager(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
    let c = x.post(&on(X), &lead(), intent_main(), "C", to_manager(), AuthorTurn(None)).unwrap();
    let whole = x.b.read_handle().build_whole(&Stream::machine(&mid(X))).unwrap();
    h.b.apply_whole(&whole, Replace::Ordinary).unwrap();
    assert_eq!(h.next(&manager()).map(|p| p.key.message), Some(c));
}
