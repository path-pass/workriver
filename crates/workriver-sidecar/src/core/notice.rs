//! Which event rows have a notice, and what it says (sidecar.md 4.3). One function serves the
//! row as it is written and the row read back from the file, so a replay sends exactly what
//! was sent live.

use serde_json::Value;

use crate::file::Row;
use crate::protocol::{Added, Choice, CloseOutcome, How, Live, Pending, Posts, Settled, ToDaemon, TurnHow};

fn s(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn de<T: serde::de::DeserializeOwned>(body: &Value, key: &str) -> Option<T> {
    serde_json::from_value(body.get(key)?.clone()).ok()
}

/// The notice of `row`, if its kind has one. A row of a kind this version does not know, or
/// whose body it cannot read, has none.
pub fn notice_of(row: &Row) -> Option<ToDaemon> {
    let b = &row.body;
    let seq = row.seq;
    Some(match row.kind.as_str() {
        "state" => ToDaemon::State {
            seq,
            state: de::<Live>(b, "state")?,
            turn: row.turn,
            session: s(b, "session"),
            runs_model: s(b, "runs_model"),
            runs_version: s(b, "runs_version"),
        },
        "stopped" => ToDaemon::Stopped { seq, reason: s(b, "reason") },
        "quota" => ToDaemon::Quota { seq, until: s(b, "until") },
        "outcome" => ToDaemon::Outcome { seq, action: s(b, "action")?, how: de::<How>(b, "how")?, again: false },
        "turn" if b.get("phase").and_then(Value::as_str) == Some("ended") => ToDaemon::TurnEnded {
            seq,
            turn: row.turn,
            how: de::<TurnHow>(b, "how")?,
            by_action: s(b, "by_action"),
            stopped_by: s(b, "stopped_by"),
            posts: de::<Posts>(b, "posts")?,
        },
        "request" => ToDaemon::PendingAdded(Added { seq, pending: pending_of(row)? }),
        "settled" => ToDaemon::PendingSettled { seq, request: b.get("request")?.as_u64()?, how: de::<Settled>(b, "how")? },
        "notice" if b.get("show").and_then(Value::as_bool) == Some(true) => ToDaemon::Notice { seq, text: s(b, "text")?, level: s(b, "level")? },
        "compacted" => ToDaemon::Compacted { seq },
        "used" => ToDaemon::Used { seq, action: s(b, "action")?, turn: b.get("turn")?.as_u64()? as u32 },
        // A body that cannot be read gives no notice: never a clean close made of a damaged
        // one (the empty lists and an unreadable list differ).
        "closed" => ToDaemon::Closed { seq, outcome: CloseOutcome::from_record(b.get("outcome")?)? },
        _ => return None,
    })
}

/// A `request` row as `pending_added` and `hello.pending` carry it (3.3).
pub fn pending_of(row: &Row) -> Option<Pending> {
    let b = &row.body;
    let options = b.get("options").and_then(Value::as_array).map(|list| {
        list.iter()
            .filter_map(|o| Some(Choice { id: o.get("id")?.as_str()?.to_owned(), label: o.get("label").and_then(Value::as_str).map(str::to_owned) }))
            .collect::<Vec<_>>()
    });
    Some(Pending {
        request: row.seq,
        turn: row.turn,
        kind: s(b, "kind")?,
        summary: s(b, "summary").unwrap_or_default(),
        why: s(b, "why"),
        why_kind: s(b, "why_kind"),
        source: s(b, "source"),
        options,
        form: b.get("form").filter(|f| !f.is_null()).cloned(),
    })
}
