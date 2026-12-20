//! A project's to-dos (page.md 6.1, 14.1 and 21.2's A6 row): R21's two lists (the open ones in
//! rank order with the count of archived ones; the archived ones newest first) and one to-do;
//! writes W18 (add, edit, rank, archive, restore) and W18a (start), each answering the row it
//! wrote ([`receipt`]: after the commit, never a failure).

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Receipt, Refusal, Written, blocking, receipt};
use super::projects::{Params, body};
use super::wire::id;
use super::wire::projects::Todo;
use super::wire::work::Intent;
use crate::ids::{ProjectId, TodoId};
use crate::projects::{self, NewTodo, Size, TodoEdit};
use crate::work;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects/{id}/todos", get(list))
        .route("/api/todos/{id}", get(one))
}

pub(super) fn writes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects/{id}/todos", post(add))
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

/// `GET /api/projects/{id}/todos` (R21): the open to-dos in rank order, whole, with the count
/// of the archived ones; `?state=archived`: the archived ones, newest first, whole.
async fn list(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, Query(q): Params) -> Answer<Todos> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let archived = match q.get("state").map(String::as_str) {
        None | Some("open") => false,
        Some("archived") => true,
        Some(other) => return Err(Refusal::invalid("http.bad_state", format!("{other:?} is not a list of to-dos: open or archived"))),
    };
    blocking(move || {
        let b = e.parts.b;
        if archived {
            let all = b.read(|v| projects::archived_todos(b, v, &called.caller, &project))?;
            Ok(axum::Json(Todos { items: all.iter().map(Todo::from).collect(), archived: None }))
        } else {
            let open = b.read(|v| projects::open_todos(b, v, &called.caller, &project))?;
            Ok(axum::Json(Todos { items: open.items.iter().map(Todo::from).collect(), archived: Some(open.archived) }))
        }
    })
    .await
}

/// R21's lists: the open to-dos with the count of the archived ones, or the archived ones.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Todos {
    items: Vec<Todo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    archived: Option<i64>,
}

/// One to-do (R21); after `todo start`, the draft it became and its card too.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct TodoNow {
    todo: Todo,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    intent: Option<Intent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    card: Option<String>,
}

/// `GET /api/todos/{id}` (R21): one to-do, in any state.
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<TodoNow> {
    let id = todo_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let t = b.read(|v| projects::show_todo(b, v, &called.caller, &id))?;
        Ok(axum::Json(TodoNow { todo: (&t).into(), intent: None, card: None }))
    })
    .await
}

/// The to-do as the caller reads it now (R21), after a write, or that it was written.
fn todo_now(e: &Entry, called: &Called, id: &TodoId) -> Answer<Receipt<TodoNow>> {
    let b = e.parts.b;
    let read = b.read(|v| projects::show_todo(b, v, &called.caller, id)).map_err(Refusal::from).map(|t| TodoNow { todo: (&t).into(), intent: None, card: None });
    receipt(Written::of("todo", id), read)
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct TodoIn {
    title: String,
    #[serde(default)]
    #[ts(optional = nullable)]
    text: String,
    #[serde(default)]
    size: Option<String>,
}

/// W18 `todo add`.
async fn add(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer<Receipt<TodoNow>> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let t: TodoIn = body(&b)?;
    let new = NewTodo { title: t.title, text: t.text, size: t.size.as_deref().map(size).transpose()? };
    blocking(move || {
        let made = projects::add_todo(e.parts.b, &called.caller, &project, &new)?;
        todo_now(&e, &called, &made)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "TodoEditIn", optional_fields = nullable)]
pub(super) struct EditIn {
    title: Option<String>,
    text: Option<String>,
    // Left out, or null to take the size away: the outer Option is the leaving out.
    #[serde(default, deserialize_with = "present")]
    #[ts(optional)]
    size: Option<Option<String>>,
}

/// W18 `todo edit`.
async fn edit(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TodoNow>> {
    let id = todo_id(&id)?;
    let x: EditIn = body(&b)?;
    let edit = TodoEdit { title: x.title, text: x.text, size: size_edit(x.size)? };
    blocking(move || {
        projects::edit_todo(e.parts.b, &called.caller, &id, &edit)?;
        todo_now(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "TodoRankIn", optional_fields = nullable)]
pub(super) struct RankIn {
    rank: i64,
}

/// W18 `todo rank`.
async fn rank(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TodoNow>> {
    let id = todo_id(&id)?;
    let r: RankIn = body(&b)?;
    blocking(move || {
        projects::rank_todo(e.parts.b, &called.caller, &id, r.rank)?;
        todo_now(&e, &called, &id)
    })
    .await
}

/// W18 `todo archive`.
async fn archive(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<TodoNow>> {
    let id = todo_id(&id)?;
    blocking(move || {
        projects::archive_todo(e.parts.b, &called.caller, &id)?;
        todo_now(&e, &called, &id)
    })
    .await
}

/// W18 `todo restore`.
async fn restore(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<TodoNow>> {
    let id = todo_id(&id)?;
    blocking(move || {
        projects::restore_todo(e.parts.b, &called.caller, &id)?;
        todo_now(&e, &called, &id)
    })
    .await
}

/// W18a `todo start`: one unit across `projects`, `work` and chat (`work` makes the draft and
/// posts the card). Answers the to-do, the draft it became (R4) and the card's id.
async fn start(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<TodoNow>> {
    let id = todo_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let made = projects::start_todo(b, &called.caller, &id, e.parts.work)?;
        let written = Written::of("todo", &id).and("intent", made.intent.as_str()).and("card", made.card.as_str());
        let read = b
            .read(|v| {
                let t = projects::show_todo(b, v, &called.caller, &id)?;
                let i = work::show_intent(b, v, &called.caller, &made.intent)?;
                Ok::<_, Refusal>(TodoNow { todo: (&t).into(), intent: Some((&i).into()), card: Some(made.card.to_string()) })
            });
        receipt(written, read)
    })
    .await
}
