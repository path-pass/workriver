//! A database that next's first schema made opens under this one (data.md 5.5): version 2 is
//! a step of its own. The fixture is that database as `sqlite3 .dump` wrote it, made by next's
//! code with a team whose teamlead assigned a task to a worker, who delivered it: two messages
//! to agents, both written by agents.

mod node;

use workriver_store::Sqlite;
use workriver_store::rusqlite::Connection;

fn tables(c: &Connection) -> Vec<String> {
    c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_database_of_next_s_first_schema_opens_at_version_two() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("workriver.sqlite");
    Connection::open(&path).unwrap().execute_batch(include_str!("__fixtures__/next_v1.sql")).unwrap();
    let before = tables(&Connection::open(&path).unwrap());
    assert!(before.iter().any(|t| t == "chat_delivery") && !before.iter().any(|t| t == "delivery"), "{before:?}");

    let b = Sqlite::open(&path, &node::mid(node::A), &node::schema()).expect("next's database opens");
    drop(b);

    let c = Connection::open(&path).unwrap();
    let version: String = c.query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |r| r.get(0)).unwrap();
    assert_eq!(version, "2");
    let after = tables(&c);
    for gone in ["chat_delivery", "chat_settled", "chat_settled_input"] {
        assert!(!after.iter().any(|t| t == gone), "{gone} goes: {after:?}");
    }
    for made in ["delivery", "counter", "delivery_seen"] {
        assert!(after.iter().any(|t| t == made), "{made} is made: {after:?}");
    }
    // A message to an agent gets the order number post writes from its writer; an agent's role
    // was never in next's records, so it is the last's.
    let to_agents: Vec<(String, Option<u32>)> = c
        .prepare("SELECT author, order_no FROM message WHERE recipient IS NOT NULL AND recipient <> 'human' ORDER BY rowid")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(to_agents.len(), 2, "{to_agents:?}");
    assert!(to_agents.iter().all(|(_, o)| *o == Some(4000)), "{to_agents:?}");
    let others: i64 = c.query_row("SELECT count(*) FROM message WHERE (recipient IS NULL OR recipient = 'human') AND order_no IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(others, 0, "a message to nobody or to the user has no order number");
}
