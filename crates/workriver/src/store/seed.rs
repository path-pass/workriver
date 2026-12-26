//! The generator's SQL (page.md 21.3, A0, feature `dev`) counts what a run wrote
//! and checks it against the profile. Nothing of the product calls it.

use anyhow::bail;
use workriver_unit::Backend;

use super::Sqlite;
use crate::dev::seed::Profile;

/// The messages of the receipts' kind (the generator's `Gen::receipts`) and the notices of their ends are
/// beside the profile's messages: a message whose row ended so, and the notice whose record
/// is one. No kind before it ends a message's row so.
pub const NOT_A_RECEIPT: &str = "id NOT IN (SELECT thing_id FROM delivery WHERE state IN ('not_done', 'unknown', 'taken_back')) \
     AND NOT (record_kind IS 'delivery_failed' AND record_id IN (SELECT thing_id FROM delivery WHERE state IN ('not_done', 'unknown', 'taken_back')))";

/// The posts of the inputs' kind (`dev/seed/inputs.rs`) are beside the profile's messages: the
/// requests' cards, and the posts of the gates it makes to answer, which it never leaves
/// waiting (every gate of the kinds before waits). The notices of what did not get through
/// are [`NOT_A_RECEIPT`]'s.
pub const NOT_AN_INPUT: &str = "record_kind IS NOT 'approval' AND coalesce(record_id, '') NOT IN (SELECT id FROM task WHERE kind = 'gate' AND state <> 'waiting')";

/// The posts of the attachments' kind (`dev/seed/attachments.rs`) are beside the profile's
/// messages; a delivery with files is one of them (a post shows no record).
pub const NOT_WITH_FILES: &str = "(record_kind IS NOT NULL OR id NOT IN (SELECT owner_id FROM attachment))";

/// What is added to findings (`additions` there) tells the teamlead, beside the messages too.
pub const NOT_AN_ADDITION: &str = "record_kind IS NOT 'finding_noted'";

/// The message of findings put off that the user picked (`put_off` there), beside the messages too.
pub const NOT_PICKED: &str = "(record_kind IS NOT 'intent' OR text NOT LIKE 'The user picked %')";

/// A finding picked was done by `task`, delivered already: written here, for a task made by its
/// teamlead would be one more than the profile's.
pub fn done_by(b: &Sqlite, finding: &crate::ids::FindingId, task: &crate::ids::TaskId) -> Result<(), workriver_unit::Fault> {
    b.write(|u| {
        u.conn().execute("INSERT INTO task_cause (task_id, no, finding_id) VALUES (?1, 1, ?2)", [task.as_str(), finding.as_str()]).map_err(crate::store::fault)?;
        u.conn().execute("UPDATE finding SET state = 'done' WHERE id = ?1", [finding.as_str()]).map_err(crate::store::fault)?;
        Ok(())
    })
}

/// How many messages the store holds.
pub fn messages(b: &Sqlite) -> Result<i64, workriver_unit::Fault> {
    b.read(|v| -> Result<i64, workriver_unit::Fault> { v.conn().query_row("SELECT COUNT(*) FROM message", [], |r| r.get(0)).map_err(crate::store::fault) })
}

/// Rows per table of a store, by name.
pub fn count(b: &Sqlite) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(b.read(|v| -> Result<Vec<(String, i64)>, workriver_unit::Fault> {
        let names: Vec<String> = {
            let mut st = v.conn().prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name").map_err(crate::store::fault)?;
            st.query_map([], |r| r.get(0)).map_err(crate::store::fault)?.collect::<Result<_, _>>().map_err(crate::store::fault)?
        };
        names.into_iter().map(|n| Ok((n.clone(), v.conn().query_row(&format!("SELECT COUNT(*) FROM \"{n}\""), [], |r| r.get(0)).map_err(crate::store::fault)?))).collect()
    })?)
}

/// What the run wrote against what the profile declares exactly: a run that missed a count is
/// refused, never reported as the profile.
pub fn met(b: &Sqlite, p: &Profile) -> anyhow::Result<()> {
    let want = [
        // The profile's intents and messages are those of the kinds before the to-dos: a
        // started to-do's draft and record card come beside them.
        ("intents", "SELECT COUNT(*) FROM intent WHERE id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)".to_string(), p.intents),
        ("drafts", "SELECT COUNT(*) FROM intent WHERE state = 'draft' AND id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)".to_string(), p.drafts),
        ("live intents", "SELECT COUNT(*) FROM intent WHERE state = 'delegated'".to_string(), p.live),
        ("intents needing the user", "SELECT COUNT(DISTINCT intent_id) FROM task WHERE kind = 'gate' AND state = 'waiting'".to_string(), p.needing_you),
        ("lines", "SELECT COUNT(*) FROM line".to_string(), p.lines),
        // The gates the inputs make to answer (none of them left waiting) come beside the
        // profile's tasks.
        ("tasks", "SELECT COUNT(*) FROM task WHERE NOT (kind = 'gate' AND state <> 'waiting')".to_string(), p.tasks),
        ("findings", "SELECT COUNT(*) FROM finding".to_string(), p.findings),
        ("messages", format!("SELECT COUNT(*) FROM message WHERE record_kind IS NOT 'todo' AND {NOT_A_RECEIPT} AND {NOT_AN_INPUT} AND {NOT_WITH_FILES} AND {NOT_AN_ADDITION} AND {NOT_PICKED}"), p.messages),
        ("posts with files", format!("SELECT COUNT(*) FROM message WHERE NOT {NOT_WITH_FILES}"), p.file_posts),
        // The agents ever started: a role's row never started (start 0) is not one.
        // The receipts' kind's workers, whose harness cannot be used, are beside the profile's.
        ("agents", "SELECT COUNT(*) FROM agent WHERE generation > 0 AND unusable_reason IS NULL".to_string(), p.agents),
        ("live agents", "SELECT COUNT(*) FROM agent WHERE state <> 'closed' AND unusable_reason IS NULL".to_string(), p.live_agents),
        ("open to-dos", "SELECT COUNT(*) FROM todo WHERE state = 'open'".to_string(), p.open_todos),
        ("archived to-dos", "SELECT COUNT(*) FROM todo WHERE state = 'archived'".to_string(), p.archived_todos),
        ("started to-dos", "SELECT COUNT(*) FROM todo WHERE state = 'started'".to_string(), p.started_todos),
        ("started to-dos' drafts", "SELECT COUNT(*) FROM todo t JOIN intent i ON i.id = t.intent_id AND i.state = 'draft' WHERE t.state = 'started'".to_string(), p.started_todos),
        ("started to-dos' cards", "SELECT COUNT(*) FROM message WHERE record_kind = 'todo'".to_string(), p.started_todos),
        // Each intent that needs the user has a request waiting beside its gate.
        ("requests waiting", "SELECT COUNT(*) FROM approval WHERE state = 'pending'".to_string(), p.needing_you),
    ];
    let mut missed = Vec::new();
    for (what, sql, n) in want {
        let have: i64 = b.read(|v| v.conn().query_row(&sql, [], |r| r.get(0)).map_err(crate::store::fault))?;
        if have != n as i64 {
            missed.push(format!("{what} {have}, not {n}"));
        }
    }
    if missed.is_empty() { Ok(()) } else { bail!("profile {} cannot be met: {}", p.name, missed.join(", ")) }
}
