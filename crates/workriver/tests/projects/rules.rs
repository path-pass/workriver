//! A project's rules over the real store.

use crate::node::{Node, A};

/// What the table of a project's rules holds by itself (data.md 6.1).
#[test]
fn the_table_of_the_rules_refuses_what_no_row_may_be() {
    let n = Node::new(A);
    let conn = n.raw();
    let mut id = 0;
    let mut add = |project: &str, audience: &str, no: i64, state: &str, agent: Option<&str>, message: Option<&str>| {
        id += 1;
        conn.execute(
            "INSERT INTO project_rules(id, created_at, updated_at, project_id, audience, no, text, state, agent_id, message_id) VALUES (?1, '', '', ?2, ?3, ?4, '', ?5, ?6, ?7)",
            workriver::store::rusqlite::params![id.to_string(), project, audience, no, state, agent, message],
        ).is_ok()
    };
    for project in ["p", "q"] {
        for audience in ["everyone", "leads", "manager"] {
            assert!(add(project, audience, 1, "in_force", None, None), "{project} {audience}");
            assert!(add(project, audience, 2, "proposed", Some("a"), Some("m")));
        }
    }
    for state in ["past", "declined", "outdated"] {
        assert!(!add("p", "leads", 2, state, None, None), "a number twice");
    }
    assert!(add("p", "leads", 3, "past", None, None) && add("p", "leads", 4, "past", None, None));
    assert!(add("p", "leads", 5, "declined", Some("a"), Some("m")) && add("p", "leads", 6, "outdated", Some("a"), Some("m")));
    for (audience, no, state, agent, message) in [
        ("leads", 7, "in_force", None, None),
        ("leads", 7, "proposed", Some("a"), Some("m")),
        ("workers", 7, "past", None, None),
        ("leads", 7, "open", None, None),
        ("leads", 7, "past", Some("a"), None),
        ("leads", 7, "past", None, Some("m")),
    ] {
        assert!(!add("p", audience, no, state, agent, message), "{audience} {state} {agent:?} {message:?}");
    }
}
