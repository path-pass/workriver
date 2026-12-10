//! A line's code (page.md 5.2, 14.1 and 21.2's A5a row): `lines/{id}/diff`, R17, the line's
//! change against its base or one commit's (`?commit=`); its files paged in one snapshot
//! (rule 4: a position carries the two commits the reading is between). The first page also
//! lists the line's commits and every changed file's path and state; a page after it does not.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use serde_json::json;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::{Params, limit};
use super::wire::{self, id};
use crate::ids::LineId;
use crate::views::diff::{self, DiffAt};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/lines/{id}/diff", get(line))
}

/// What a position of a line's diff is of: the line, and the commit read (none for the whole
/// line), so that one is never given to the other.
fn place(line: &LineId, commit: Option<&str>) -> String {
    format!("{line}:{}", commit.unwrap_or(""))
}

fn at(a: &DiffAt) -> serde_json::Value {
    json!([a.from, a.to, a.given])
}

fn at_of(text: &str, place: &str) -> Result<DiffAt, Refusal> {
    let [from, to, given] = wire::parts(text, "diff", place)?;
    let given = u64::try_from(wire::int(&given)?).map_err(|_| wire::bad_position())?;
    Ok(DiffAt { from: wire::text(&from)?.into(), to: wire::text(&to)?.into(), given })
}

/// `commit=`: a commit named by its full id (40 hex digits, or 64 in a SHA-256 repository);
/// anything else, an empty value too, is no commit.
fn commit_id(s: &str) -> Result<String, Refusal> {
    let hex = (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit());
    if hex { Ok(s.to_string()) } else { Err(Refusal::invalid("http.bad_commit", format!("{s:?} is not a commit's full id"))) }
}

/// `GET /api/lines/{id}/diff?commit=&after=&limit=` (R17).
async fn line(State(e): State<Arc<Entry>>, called: Called, Path(line): Path<String>, Query(q): Params) -> Answer {
    let line = id(&line, LineId::parse, "line id")?;
    let commit = q.get("commit").map(|c| commit_id(c)).transpose()?;
    let place = place(&line, commit.as_deref());
    let after = q.get("after").map(|a| at_of(a, &place)).transpose()?;
    let limit = limit(&q, diff::FILES_PER_PAGE)?;
    blocking(move || {
        let p = &e.parts;
        let d = diff::line(p.b, &called.caller, p.me, p.data, &line, commit.as_deref(), after.as_ref(), limit)?;
        let files = wire::page(d.files.iter().map(wire::file_change).collect(), d.next.as_ref().map(|a| wire::position("diff", &place, at(a))));
        let mut out = json!({"line": line.as_str(), "from": d.from, "to": d.to, "files": files});
        if let Some(l) = d.listed {
            out["commits"] = json!(l.commits.iter().map(wire::named).collect::<Vec<_>>());
            out["more_commits"] = json!(l.more_commits);
            out["paths"] = json!(l.paths.into_iter().map(|(path, status)| json!({"path": path, "status": status})).collect::<Vec<_>>());
        }
        if let Some(c) = d.commit {
            out["commit"] = json!(c);
        }
        Ok(axum::Json(out))
    })
    .await
}
