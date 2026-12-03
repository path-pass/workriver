//! The findings of the review of the chat crate's fifth fix round that a history through the
//! outward functions shows (the costs are the adapter's unit tests).

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::{Replace, Stream};
use workriver_unit::Side;

/// P3-2: the order among messages the orderer has not placed is a function of the rows (time,
/// then id), so applying the same whole content again changes nothing of it: a page shows
/// them the same way each time.
#[test]
fn p3_2_an_identical_whole_content_keeps_the_order_of_the_unplaced() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let a = x.post(&on(X), &manager(), project_main(), "A", to_manager(), AuthorTurn(None)).unwrap();
    let b = g.post(&on(G), &manager(), project_main(), "B", to_manager(), AuthorTurn(None)).unwrap();
    x.carry(&h, &Stream::machine(&mid(X)));
    g.carry(&h, &Stream::machine(&mid(G)));
    // The earlier by time, then id (one millisecond may hold both).
    let rank = |m: &MessageId| (h.full(m).created_at, m.clone());
    let (first, second) = if rank(&a) < rank(&b) { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) };
    let ids = || h.page(&user(), project_main()).messages.into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(ids(), vec![first.clone(), second.clone()]);
    for _ in 0..3 {
        let whole = x.b.read_handle().build_whole(&Stream::machine(&mid(X))).unwrap();
        h.b.apply_whole(&whole, Replace::Ordinary).unwrap();
        assert_eq!(ids(), vec![first.clone(), second.clone()], "the same rows, the same order");
    }
    let _ = Side::Project;
}
