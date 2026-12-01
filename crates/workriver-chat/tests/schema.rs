//! Chat's share of the schema comes whole from `sqlite::part()`; a store that does not
//! register its derived tables is refused before the hand-over relies on them.

mod common;

use std::sync::Arc;

use common::*;
use tempfile::TempDir;
use workriver_chat::*;
use workriver_store::{Part, Schema, Sqlite, Version};
use workriver_unit::{Backend, FaultKind};

#[test]
fn a_store_that_does_not_register_chat_s_derived_tables_is_refused_at_the_hand_over() {
    let without = Part { derived: &[], ..sqlite::part() };
    let schema = Schema::new(vec![Version { tables: Vec::new(), step: |_| Ok(()) }]).unwrap().with_part(without).unwrap();
    let dir = TempDir::new().unwrap();
    let b = Arc::new(Sqlite::open(&dir.path().join("main.sqlite"), &mid(X), &schema).unwrap());
    let chat = Chat::<Sqlite>::new(Arc::clone(&b), team_of);
    // Posting and reading do not use them.
    b.write(&on(X), |u| chat.post(u, &lead(), intent_main(), "hello", to(WORKER, on(X)), AuthorTurn(None), None)).unwrap();
    // Finding the next delivery does: refused, saying what to register.
    let refused = b.read(|v| chat.next_for(v, &worker(), Inputs::Open));
    match refused {
        Err(Error::Fault(f)) => {
            assert_eq!(f.kind, FaultKind::Broken);
            assert!(f.detail.contains("chat_settled") && f.detail.contains("workriver_chat::sqlite::part()"), "{}", f.detail);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_whole_part_registers_them() {
    let x = node(X);
    x.post(&on(X), &lead(), intent_main(), "hello", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert!(x.next(&worker()).is_some());
}
