//! A project's to-dos (page.md 6.1, 14.1 and 21.2's A6 row): R21's two lists (the open ones in
//! rank order with the count of archived ones; the archived ones newest first) and one to-do;
//! writes W18 (add, edit, rank, archive, restore) and W18a (start), each answering the row it
//! wrote ([`receipt`]: after the commit, never a failure).

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking, receipt};
use super::projects::{Params, body, limit};
use super::wire::{self, id};
use crate::ids::{ProjectId, TodoId};
use crate::projects::{self, NewTodo, Size, TodoEdit};
use crate::work;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects/{id}/todos", get(list).post(add))
        .route("/api/todos/{id}", get(one))
        .route("/api/todos/{id}/edit", post(edit))
        .route("/api/todos/{id}/rank", post(rank))
        .route("/api/todos/{id}/archive", post(archive))
        .route("/api/todos/{id}/restore", post(restore))
        .route("/api/todos/{id}/start", post(start))
}

fn todo_id(s: &str) -> Result<TodoId, Refusal> {
    id(s, TodoId::parse, "to-do id")
}

/// A size as the wire writes it, `S`, `M` or `L`, or the refusal.
pub fn size(s: &str) -> Result<Size, Refusal> {
    Size::parse(s).ok_or_else(|| Refusal::invalid("http.bad_size", format!("{s:?} is not a size: S, M or L")))
}

/// A field that may be left out, given, or given as null: `None`, `Some(Some(_))`,
/// `Some(None)` (an edit that takes a size away).
pub fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// An edit's size: left out, taken away (null), or a size.
pub fn size_edit(s: Option<Option<String>>) -> Result<Option<Option<Size>>, Refusal> {
    s.map(|s| s.as_deref().map(size).transpose()).transpose()
}

/// `GET /api/projects/{id}/todos` (R21): the open to-dos in rank order, 50 a page, with the
/// count of the archived ones; `?state=archived`: the archived ones, newest first, 50 a page.
async fn list(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, Query(q): Params) -> Answer {
    let project = id(&project, ProjectId::parse, "project id")?;
    let archived = match q.get("state").map(String::as_str) {
        None | Some("open") => false,
        Some("archived") => true,
        Some(other) => return Err(Refusal::invalid("http.bad_state", format!("{other:?} is not a list of to-dos: open or archived"))),
    };
    let limit = limit(&q, projects::TODOS_PER_PAGE)?;
    blocking(move || {
        let b = e.parts.b;
        if archived {
            let at = q.get("after").map(|a| wire::archived_at_of(a, &project)).transpose()?;
            let page = b.read(|v| projects::archived_todos(b, v, &called.caller, &project, at.as_ref(), limit))?;
            let next = page.next.as_ref().map(|a| wire::archived_at(&project, a));
            Ok(axum::Json(wire::page(page.items.iter().map(wire::todo).collect(), next)))
        } else {
            let at = q.get("after").map(|a| wire::todo_at_of(a, &project)).transpose()?;
            let open = b.read(|v| projects::open_todos(b, v, &called.caller, &project, at.as_ref(), limit))?;
            let next = open.page.next.as_ref().map(|a| wire::todo_at(&project, a));
            let mut out = wire::page(open.page.items.iter().map(wire::todo).collect(), next);
            out["archived"] = json!(open.archived);
            Ok(axum::Json(out))
        }
    })
    .await
}

/// `GET /api/todos/{id}` (R21): one to-do, in any state.
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = todo_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let t = b.read(|v| projects::show_todo(b, v, &called.caller, &id))?;
        Ok(axum::Json(json!({"todo": wire::todo(&t)})))
    })
    .await
}

/// The to-do as the caller reads it now (R21), after a write, or that it was written.
fn todo_now(e: &Entry, called: &Called, id: &TodoId) -> Answer {
    let b = e.parts.b;
    let read = b.read(|v| projects::show_todo(b, v, &called.caller, id)).map_err(Refusal::from).map(|t| json!({"todo": wire::todo(&t)}));
    receipt(json!({"todo": id.as_str()}), read)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TodoIn {
    title: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    size: Option<String>,
}

/// W18 `todo add`.
async fn add(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer {
    let project = id(&project, ProjectId::parse, "project id")?;
    let t: TodoIn = body(&b)?;
    let new = NewTodo { title: t.title, text: t.text, size: t.size.as_deref().map(size).transpose()? };
    blocking(move || {
        let made = projects::add_todo(e.parts.b, e.parts.here, &called.caller, &project, &new)?;
        todo_now(&e, &called, &made)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditIn {
    title: Option<String>,
    text: Option<String>,
    #[serde(default, deserialize_with = "present")]
    size: Option<Option<String>>,
}

/// W18 `todo edit`.
async fn edit(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = todo_id(&id)?;
    let x: EditIn = body(&b)?;
    let edit = TodoEdit { title: x.title, text: x.text, size: size_edit(x.size)? };
    blocking(move || {
        projects::edit_todo(e.parts.b, e.parts.here, &called.caller, &id, &edit)?;
        todo_now(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RankIn {
    rank: i64,
}

/// W18 `todo rank`.
async fn rank(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = todo_id(&id)?;
    let r: RankIn = body(&b)?;
    blocking(move || {
        projects::rank_todo(e.parts.b, e.parts.here, &called.caller, &id, r.rank)?;
        todo_now(&e, &called, &id)
    })
    .await
}

/// W18 `todo archive`.
async fn archive(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = todo_id(&id)?;
    blocking(move || {
        projects::archive_todo(e.parts.b, e.parts.here, &called.caller, &id)?;
        todo_now(&e, &called, &id)
    })
    .await
}

/// W18 `todo restore`.
async fn restore(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = todo_id(&id)?;
    blocking(move || {
        projects::restore_todo(e.parts.b, e.parts.here, &called.caller, &id)?;
        todo_now(&e, &called, &id)
    })
    .await
}

/// W18a `todo start`: one unit across `projects`, `work` and chat (`work` makes the draft and
/// posts the card). Answers the to-do, the draft it became (R4) and the card's id.
async fn start(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = todo_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let made = projects::start_todo(b, e.parts.here, &called.caller, &id, e.parts.work)?;
        let written = json!({"todo": id.as_str(), "intent": made.intent.as_str(), "card": made.card.as_str()});
        let read = b
            .read(|v| {
                let t = projects::show_todo(b, v, &called.caller, &id)?;
                let i = work::show_intent(b, v, &called.caller, &made.intent)?;
                Ok::<_, Refusal>(json!({"todo": wire::todo(&t), "intent": wire::intent(&i), "card": made.card.as_str()}))
            });
        receipt(written, read)
    })
    .await
}
