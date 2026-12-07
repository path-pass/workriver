//! README 9.1 item 6 and data.md 5.5: a schema change is one transaction; a step that ends
//! it leaves the store at the version before.

mod common;

use common::*;
use workriver_store::{Error, Schema, Sqlite, Version};

#[test]
fn a_cancelled_migration_keeps_the_previous_version() {
    let a = Db::new();
    a.sql("INSERT INTO note VALUES ('n1', 'hub', 'one')").unwrap();
    let notes = a.notes();
    let v2 = Schema::new(vec![
        Version { tables: vec![NOTE, COUNTER], step: create_v1 },
        Version { tables: vec![NOTE, COUNTER], step: |c| c.execute_batch("ROLLBACK") },
    ])
    .unwrap();
    let (dir, result) = a.reopen("", &v2);
    assert!(matches!(result, Err(Error::TransactionLost)), "{:?}", result.err());
    let b = Sqlite::open(&db(dir.path()), &schema()).unwrap();
    assert_eq!(b.schema_version(), 1);
    assert_eq!(common::notes(&b), notes);
}

#[test]
fn a_replacement_transaction_cannot_finish_a_rolled_back_backfill() {
    let a = Db::new();
    a.sql("INSERT INTO note VALUES ('n1', 'hub', 'before')").unwrap();
    let notes = a.notes();
    let v2 = Schema::new(vec![
        Version { tables: vec![NOTE, COUNTER], step: create_v1 },
        Version { tables: vec![NOTE, COUNTER], step: |c| c.execute_batch("UPDATE note SET text = 'after'; ROLLBACK; BEGIN") },
    ])
    .unwrap();
    let (dir, result) = a.reopen("", &v2);
    assert!(matches!(result, Err(Error::TransactionLost)), "expected a lost transaction, got {:?}", result.err());
    let b = Sqlite::open(&db(dir.path()), &schema()).unwrap();
    assert_eq!(b.schema_version(), 1);
    assert_eq!(common::notes(&b), notes);
}
