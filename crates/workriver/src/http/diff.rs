//! A line's code (page.md 5.2, 14.1 and 21.2's A5a row): `lines/{id}/diff`, R17, the line's
//! change against its base or one commit's (`?commit=`); its files paged in one snapshot
//! (rule 4: a position carries the two commits the reading is between). The first page also
//! lists the line's commits and the changed files' paths and states (as many as the tree
//! draws, and how many more), and names the reading; a
//! page after it does not. `lines/{id}/whole`: one changed file of a reading with every line
//! as context (page.md 5.2: show between hunks, whole file). `?patches=no`: the line's commits
//! with what each changed, and no file's patch. `lines/{id}/code`: what the copy they are read
//! from holds, what kept newer code from it, and where the line's machine is (machines.md 5.6).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use serde_json::json;
use workriver_scan::mirror::Holds;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::{Params, limit};
use super::wire::code::{CodeCopy, CodeMachine, CodeReason, Commit, CommitChanged, FilePatch, LineCode, LineDiff, MachineLink, PathChanged, WholeFile};
use super::wire::{self, Page, id};
use crate::ids::LineId;
use crate::link::server::Server;
use crate::views::diff::{self, Copies, DiffAt};

/// The machines' links; none where the machine is this service itself.
pub(super) type Link = Option<axum::Extension<Arc<Server>>>;

/// Runs `read` on the copies. One it finds missing is told to the machines' links.
pub(super) fn on_copies<T>(e: &Entry, link: &Link, read: impl FnOnce(&Copies<'_>) -> T) -> T {
    read(&Copies { disk: &e.mirrors, missing: &|repository| if let Some(link) = link { link.mirror_lost(repository) } })
}

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/lines/{id}/diff", get(line)).route("/api/lines/{id}/whole", get(whole)).route("/api/lines/{id}/code", get(code))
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

/// `commit=`: a commit named by its full id (40 lowercase hex digits, or 64 in a SHA-256 repository);
/// anything else, an empty value too, is no commit.
fn commit_id(s: &str) -> Result<String, Refusal> {
    if crate::work::is_commit_id(s) {
        Ok(s.to_string())
    } else {
        Err(Refusal::invalid("http.bad_commit", format!("{s:?} is not a commit's full id (40 or 64 lowercase hex digits)")))
    }
}

/// `?patches=no` (R17).
async fn commits(e: Arc<Entry>, called: Called, link: Link, line: LineId) -> Answer<LineDiff> {
    blocking(move || {
        let d = on_copies(&e, &link, |copies| diff::commits(e.parts.b, &called.caller, copies, &line))?;
        let reading = wire::position("diff", &place(&line, None), at(&d.at));
        let commits = d.commits.iter().map(|(n, did)| Commit { changed: Some(CommitChanged { merge: n.merge, files: did.files, add: did.add, del: did.del, paths: did.paths.clone() }), ..Commit::from(n) }).collect();
        Ok(axum::Json(LineDiff { line, from: d.at.from, to: d.at.to, reading, files: Page { items: Vec::new(), next: None }, pair: Some(d.pair), commits: Some(commits), more_commits: Some(d.more_commits), paths: None, more_paths: None, commit: None }))
    })
    .await
}

/// `GET /api/lines/{id}/diff?commit=&after=&limit=`, or `?patches=no` (R17).
async fn line(State(e): State<Arc<Entry>>, called: Called, link: Link, Path(line): Path<String>, Query(q): Params) -> Answer<LineDiff> {
    let line = id(&line, LineId::parse, "line id")?;
    if let Some(patches) = q.get("patches") {
        if patches != "no" || q.len() > 1 {
            return Err(Refusal::invalid("http.bad_patches", "`patches=no`, alone, is the line's commits with what each changed"));
        }
        return commits(e, called, link, line).await;
    }
    let commit = q.get("commit").map(|c| commit_id(c)).transpose()?;
    let place = place(&line, commit.as_deref());
    let after = q.get("after").map(|a| at_of(a, &place)).transpose()?;
    let limit = limit(&q, diff::FILES_PER_PAGE)?;
    blocking(move || {
        let p = &e.parts;
        let d = on_copies(&e, &link, |copies| diff::line(p.b, &called.caller, copies, &line, commit.as_deref(), after.as_ref(), limit))?;
        let files = Page { items: d.files.iter().map(FilePatch::from).collect(), next: d.next.as_ref().map(|a| wire::position("diff", &place, at(a))) };
        // Where this reading is, for a file read whole in it (`whole`): its two commits.
        let reading = wire::position("diff", &place, at(&DiffAt { from: d.from.clone(), to: d.to.clone(), given: 0 }));
        let mut out = LineDiff { line, from: d.from, to: d.to, reading, files, pair: None, commits: None, more_commits: None, paths: None, more_paths: None, commit: d.commit };
        if let Some(l) = d.listed {
            out.commits = Some(l.commits.iter().map(Commit::from).collect());
            out.paths = Some(l.paths.into_iter().map(|(path, status)| PathChanged { path, status }).collect());
            (out.pair, out.more_commits, out.more_paths) = (Some(l.pair), Some(l.more_commits), Some(l.more_paths));
        }
        Ok(axum::Json(out))
    })
    .await
}

/// `GET /api/lines/{id}/whole?commit=&reading=&path=` (R17): the one changed file `path` of the
/// reading `reading` names (the first page's), with every line as context.
async fn whole(State(e): State<Arc<Entry>>, called: Called, link: Link, Path(line): Path<String>, Query(q): Params) -> Answer<WholeFile> {
    let line = id(&line, LineId::parse, "line id")?;
    let commit = q.get("commit").map(|c| commit_id(c)).transpose()?;
    let place = place(&line, commit.as_deref());
    let reading = at_of(q.get("reading").ok_or_else(|| Refusal::invalid("http.no_reading", "name the reading: `reading=`, as its first page gave it"))?, &place)?;
    let path = q.get("path").ok_or_else(|| Refusal::invalid("http.no_path", "name the file: `path=`"))?.clone();
    blocking(move || {
        let p = &e.parts;
        let f = on_copies(&e, &link, |copies| diff::whole(p.b, &called.caller, copies, &line, commit.as_deref(), &reading, &path))?;
        Ok(axum::Json(WholeFile { line, from: reading.from, to: reading.to, file: (&f).into(), commit }))
    })
    .await
}

/// `GET /api/lines/{id}/code` (R17): facts alone, and none before the caller may read the code.
/// Which of them are said, and in what words, is the page's.
async fn code(State(e): State<Arc<Entry>>, called: Called, link: Link, Path(line): Path<String>) -> Answer<LineCode> {
    let line = id(&line, LineId::parse, "line id")?;
    blocking(move || {
        let c = on_copies(&e, &link, |copies| diff::copied(e.parts.b, &called.caller, copies, &line))?;
        let reason = |why, machine: &str| CodeReason::of(why, machine, c.user);
        let copy = match c.holds {
            Ok(Holds::Nothing) => CodeCopy::None,
            Ok(Holds::Pair(held)) => CodeCopy::Held { current: held.pair.of == c.of, pair: held.id },
            Ok(Holds::Unreadable { .. }) => CodeCopy::Unreadable { reason: None },
            Err(why) => CodeCopy::Unreadable { reason: Some(reason(why, &c.here)) },
        };
        let mut failed = None;
        let machine = c.machine.map(|m| {
            let opening = link.as_ref().and_then(|link| link.bound(&m.id));
            let at = MachineLink::of(&m, opening.map(|o| o.lines));
            if let (MachineLink::Connected, Some(link)) = (&at, &link) {
                failed = link.copied(&m.id, &line).and_then(Result::err).map(|why| reason(why.reason, if why.here { &c.here } else { &m.name }));
            }
            CodeMachine { id: m.id.to_string(), name: m.name, link: at }
        });
        Ok(axum::Json(LineCode { line, copy, failed, machine }))
    })
    .await
}
