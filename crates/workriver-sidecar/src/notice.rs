//! Which event rows have a notice, and what it says (sidecar.md 4.3). A row is decoded here
//! and nowhere else: into the whole typed notice its kind gives, or into nothing. A body
//! that is not the record its kind writes (torn, of another type, a field missing or of the
//! wrong type, a number out of its range) is unreadable, and an unreadable row is evidence of
//! nothing (B3). The row as it is written and the row read back from the file go through the
//! same function, so a replay sends exactly what was sent live.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::file::Row;
use crate::protocol::{Added, Choice, CloseOutcome, Live, Offer, Pending, Settled, ToDaemon, TurnHow, Why};

/// The body of `row` as the record `T`, whole, or nothing. Every record is a JSON object:
/// a body of any other type is none (serde would read a record from an array).
fn body<T: DeserializeOwned>(row: &Row) -> Option<T> {
    if !row.body.is_object() {
        return None;
    }
    T::deserialize(&row.body).ok()
}

#[derive(Deserialize)]
struct StateBody {
    state: Live,
    session: Option<String>,
    runs_model: Option<String>,
    runs_version: Option<String>,
}

#[derive(Deserialize)]
struct StoppedBody {
    reason: Option<String>,
    #[serde(default)]
    no_session: bool,
}

#[derive(Deserialize)]
struct UnusableBody {
    reason: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct TurnBody {
    phase: String,
    how: Option<TurnHow>,
    why: Option<Why>,
}

#[derive(Deserialize)]
struct SettledBody {
    request: u64,
    how: Settled,
}

#[derive(Deserialize)]
struct NoticeBody {
    text: String,
    level: String,
    show: Option<bool>,
}

#[derive(Deserialize)]
struct ClosedBody {
    outcome: Value,
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
struct RequestBody {
    kind: String,
    summary: String,
    cwd: Option<String>,
    why: Option<String>,
    why_kind: Option<String>,
    source: Option<String>,
    options: Option<Vec<Choice>>,
    form: Option<Value>,
}

/// The notice of `row`, if its kind has one and its body is that kind's record, whole.
pub fn notice_of(row: &Row) -> Option<ToDaemon> {
    let seq = row.seq;
    Some(match row.kind.as_str() {
        "state" => {
            let b: StateBody = body(row)?;
            ToDaemon::State { seq, state: b.state, turn: row.turn, session: b.session, runs_model: b.runs_model, runs_version: b.runs_version }
        }
        "stopped" => {
            let b: StoppedBody = body(row)?;
            ToDaemon::Stopped { seq, reason: b.reason, no_session: b.no_session }
        }
        "unusable" => {
            let b: UnusableBody = body(row)?;
            ToDaemon::Unusable { seq, reason: b.reason, text: b.text }
        }
        "usable" => ToDaemon::Usable { seq },
        "turn" => {
            let b: TurnBody = body(row)?;
            if b.phase != "ended" {
                return None;
            }
            ToDaemon::TurnEnded { seq, turn: row.turn, how: b.how?, why: b.why }
        }
        "request" => ToDaemon::PendingAdded(Added { seq, pending: pending_of(row)? }),
        "settled" => {
            let b: SettledBody = body(row)?;
            ToDaemon::PendingSettled { seq, request: b.request, how: b.how }
        }
        "notice" => {
            let b: NoticeBody = body(row)?;
            if b.show != Some(true) {
                return None;
            }
            ToDaemon::Notice { seq, text: b.text, level: b.level }
        }
        "compacted" => {
            body::<Nothing>(row)?;
            ToDaemon::Compacted { seq }
        }
        // Never a clean close made of a damaged one (the empty lists and an unreadable list
        // differ).
        "closed" => ToDaemon::Closed { seq, outcome: CloseOutcome::from_record(&body::<ClosedBody>(row)?.outcome)? },
        _ => return None,
    })
}

/// A `request` row as `pending_added` carries it (3.3): its options, or its form (the row
/// has the other `null`); a row with neither, or both, is no request's record.
pub fn pending_of(row: &Row) -> Option<Pending> {
    let b: RequestBody = body(row)?;
    let offer = match (b.options, b.form.filter(|f| !f.is_null())) {
        (Some(options), None) => Offer::Options(options),
        (None, Some(form)) => Offer::Form(form),
        _ => return None,
    };
    Some(Pending { request: row.seq, turn: row.turn, kind: b.kind, summary: b.summary, cwd: b.cwd, why: b.why, why_kind: b.why_kind, source: b.source, offer })
}
