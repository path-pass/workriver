//! A line's code (page.md 5.2, 14.1 and 21.2's A5a row): `lines/{id}/diff`, R17, the line's
//! change against its base or one commit's (`?commit=`); its files paged in one snapshot
//! (rule 4: a position carries the two commits the reading is between). The first page also
//! lists the line's commits and the changed files' paths and states (as many as the tree
//! draws, and how many more), and names the reading; a
//! page after it does not. `lines/{id}/whole`: one changed file of a reading with every line
//! as context (page.md 5.2: show between hunks, whole file).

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
    Router::new().route("/api/lines/{id}/diff", get(line)).route("/api/lines/{id}/whole", get(whole))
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
        let files = wire::page(d.files.iter().map(wire::file_patch).collect(), d.next.as_ref().map(|a| wire::position("diff", &place, at(a))));
        // Where this reading is, for a file read whole in it (`whole`): its two commits.
        let reading = wire::position("diff", &place, at(&DiffAt { from: d.from.clone(), to: d.to.clone(), given: 0 }));
        let mut out = json!({"line": line.as_str(), "from": d.from, "to": d.to, "reading": reading, "files": files});
        if let Some(l) = d.listed {
            out["commits"] = json!(l.commits.iter().map(wire::named).collect::<Vec<_>>());
            out["more_commits"] = json!(l.more_commits);
            out["paths"] = json!(l.paths.into_iter().map(|(path, status)| json!({"path": path, "status": status})).collect::<Vec<_>>());
            out["more_paths"] = json!(l.more_paths);
        }
        if let Some(c) = d.commit {
            out["commit"] = json!(c);
        }
        Ok(axum::Json(out))
    })
    .await
}

/// `GET /api/lines/{id}/whole?commit=&reading=&path=` (R17): the one changed file `path` of the
/// reading `reading` names (the first page's), with every line as context.
async fn whole(State(e): State<Arc<Entry>>, called: Called, Path(line): Path<String>, Query(q): Params) -> Answer {
    let line = id(&line, LineId::parse, "line id")?;
    let commit = q.get("commit").map(|c| commit_id(c)).transpose()?;
    let place = place(&line, commit.as_deref());
    let reading = at_of(q.get("reading").ok_or_else(|| Refusal::invalid("http.no_reading", "name the reading: `reading=`, as its first page gave it"))?, &place)?;
    let path = q.get("path").ok_or_else(|| Refusal::invalid("http.no_path", "name the file: `path=`"))?.clone();
    blocking(move || {
        let p = &e.parts;
        let f = diff::whole(p.b, &called.caller, p.me, p.data, &line, commit.as_deref(), &reading, &path)?;
        let mut out = json!({"line": line.as_str(), "from": reading.from, "to": reading.to, "file": wire::file_patch(&f)});
        if let Some(c) = commit {
            out["commit"] = json!(c);
        }
        Ok(axum::Json(out))
    })
    .await
}
