//! Chat (page.md 14.1 and 21.2's A1 row): `chat` back from the newest, `messages/{id}`,
//! `messages?ids=` (R14), and W24 mark read. Every one carries the page machine the page was
//! loaded under, `hub=<number>:<machine>`; under another it is refused with
//! `chat.other_page_machine`, and the page reloads.
//!
//! A place is `place=project:<id>` or `place=intent:<id>`, with `root=<message id>` for a
//! thread. A page's `older` is a position of that conversation read under that page machine
//! (rule 4): given for another conversation, another thread or under another page machine,
//! it is the invalid-position refusal.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use workriver_chat::{self as wc, Author, Channel, Cursor, Hub, Message, Place};
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::{Params, body, limit};
use super::wire::{self, id};
use crate::access::{self, chat};
use crate::views;
use crate::ids::{IntentId, MachineId, MessageId, ProjectId};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/chat", get(read))
        .route("/api/chat/read", post(mark_read))
        .route("/api/messages", get(beginnings))
        .route("/api/messages/{id}", get(full))
}

/// A page machine as the wire gives it: `<number>:<machine>`.
fn hub(s: Option<&String>) -> Result<Hub, Refusal> {
    let s = s.ok_or_else(|| Refusal::invalid("http.no_hub", "a chat read names the page machine it was loaded under: `hub=<number>:<machine>`"))?;
    let bad = || Refusal::invalid("http.bad_hub", format!("{s:?} is not <number>:<machine>"));
    let (n, m) = s.split_once(':').ok_or_else(bad)?;
    Ok(Hub { n: n.parse().map_err(|_| bad())?, machine: MachineId::parse(m).map_err(|_| bad())? })
}

pub fn hub_json(h: &Hub) -> Value {
    json!({"n": h.n, "machine": h.machine.as_str()})
}

fn place(kind_id: Option<&String>, root: Option<&String>) -> Result<Place, Refusal> {
    let s = kind_id.ok_or_else(|| Refusal::invalid("http.no_place", "name the place: `place=project:<id>` or `place=intent:<id>`"))?;
    let channel = match s.split_once(':') {
        Some(("project", p)) => Channel::Project(id(p, ProjectId::parse, "project id")?),
        Some(("intent", i)) => Channel::Intent(id(i, IntentId::parse, "intent id")?),
        _ => return Err(Refusal::invalid("http.bad_place", format!("{s:?} is not project:<id> or intent:<id>"))),
    };
    let root = root.map(|r| id(r, MessageId::parse, "message id")).transpose()?;
    Ok(Place { channel, root })
}

fn place_json(p: &Place) -> Value {
    let channel = match &p.channel {
        Channel::Project(id) => json!({"kind": "project", "id": id.as_str()}),
        Channel::Intent(id) => json!({"kind": "intent", "id": id.as_str()}),
    };
    json!({"channel": channel, "root": p.root.as_ref().map(|r| r.as_str())})
}

/// What a message itself holds (R14): its author, its recipient, its text, and for a card
/// the kind and id of the record it shows; the record itself is a part of its own row
/// ([`wire::message`]).
pub fn message(m: &Message) -> Value {
    let author = match &m.author {
        Author::Human => json!({"kind": "user"}),
        Author::Agent(a) => json!({"kind": "agent", "agent": a.as_str()}),
        Author::System => json!({"kind": "system"}),
    };
    json!({
        "id": m.id.as_str(), "project": m.project.as_str(), "place": place_json(&m.place), "author": author,
        "kind": match m.kind { wc::Kind::Text => "text", wc::Kind::System => "system" },
        "text": m.text, "long": m.long, "record": m.record.as_ref().map(|r| json!({"kind": r.kind, "id": r.id})),
        "recipient": m.recipient.as_ref().map(|r| r.code()), "created_at": m.created_at, "pos": m.pos,
    })
}

/// The caller's scope, under the page machine `asked` or refused.
fn scope_under(e: &Entry, v: &<workriver_store::Sqlite as Backend>::View<'_>, called: &Called, asked: &Hub) -> Result<wc::Scope, Refusal> {
    let p = called.caller.principal(v)?;
    let scope = chat::scope(e.parts.b, v, &p)?;
    if &scope.hub != asked {
        return Err(Refusal::from(access::Error::from(wc::Error::Refused(wc::Refusal::OtherPageMachine))));
    }
    Ok(scope)
}

/// The place a conversation's position is of: its channel, its thread and the page machine
/// it was read under.
fn conversation(at: &Place, hub: &Hub) -> String {
    let channel = match &at.channel {
        Channel::Project(p) => format!("project:{p}"),
        Channel::Intent(i) => format!("intent:{i}"),
    };
    format!("{channel}|{}|{}:{}", at.root.as_ref().map_or("", |r| r.as_str()), hub.n, hub.machine)
}

/// `GET /api/chat?place=&root=&before=&limit=&hub=` (R14): a page back from the newest, or
/// from `before`, 50 by default, clamped to 1..200. `older` is where the next older page
/// starts; none when nothing older remains.
async fn read(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer {
    let asked = hub(q.get("hub"))?;
    let at = place(q.get("place"), q.get("root"))?;
    let of = conversation(&at, &asked);
    let before = q.get("before").map(|c| Cursor::from_text(wire::text(&wire::key(c, "chat", &of)?)?).ok_or_else(wire::bad_position)).transpose()?;
    let limit = if q.contains_key("limit") { limit(&q, wc::MOST_PER_PAGE)? } else { 50 };
    blocking(move || {
        let b = e.parts.b;
        let (page, parts) = b.read(|v| {
            let scope = scope_under(&e, v, &called, &asked)?;
            let page = e.parts.chat.read(v, &scope, at.clone(), before.clone(), limit, asked.clone())?;
            let parts = views::messages(b, v, e.parts.work.others, &called.caller, page.messages.clone())?;
            Ok::<_, Refusal>((page, parts))
        })?;
        let mut out = json!({"messages": parts.iter().map(wire::message).collect::<Vec<_>>(), "hub": hub_json(&page.hub)});
        if let Some(older) = page.older {
            out["older"] = json!(wire::position("chat", &of, json!(older.to_text())));
        }
        Ok(axum::Json(out))
    })
    .await
}

/// `GET /api/messages/{id}?hub=` (R14): one message whole.
async fn full(State(e): State<Arc<Entry>>, called: Called, Path(m): Path<String>, Query(q): Params) -> Answer {
    let asked = hub(q.get("hub"))?;
    let m = id(&m, MessageId::parse, "message id")?;
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| {
            let scope = scope_under(&e, v, &called, &asked)?;
            let m = e.parts.chat.full(v, &scope, m.clone())?;
            Ok::<_, Refusal>(views::messages(b, v, e.parts.work.others, &called.caller, vec![m])?.remove(0))
        })?;
        Ok(axum::Json(json!({"message": wire::message(&got)})))
    })
    .await
}

/// `GET /api/messages?ids=<id>,<id>…&hub=` (R14): the beginnings of up to 200 messages.
async fn beginnings(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer {
    let asked = hub(q.get("hub"))?;
    let ids = q.get("ids").ok_or_else(|| Refusal::invalid("http.no_ids", "name the messages: `ids=<id>,<id>…`"))?;
    let ids: Vec<MessageId> = ids.split(',').filter(|s| !s.is_empty()).map(|s| id(s, MessageId::parse, "message id")).collect::<Result<_, _>>()?;
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| {
            let scope = scope_under(&e, v, &called, &asked)?;
            let got = e.parts.chat.beginnings(v, &scope, &ids)?;
            Ok::<_, Refusal>(views::messages(b, v, e.parts.work.others, &called.caller, got)?)
        })?;
        Ok(axum::Json(json!({"items": got.iter().map(wire::message).collect::<Vec<_>>()})))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkIn {
    place: String,
    #[serde(default)]
    root: Option<String>,
    upto: i64,
    hub: String,
}

/// W24 mark read: the place read up to `upto`, under the page machine given, in a unit of the
/// side chat names for read positions (never one the entry picks). The row's shared state is
/// read in that unit too: this daemon is the serving page machine (`projects::require_serving`),
/// so a daemon that was the page machine and is no longer writes nothing, even when the request
/// names the page machine the store now records.
async fn mark_read(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer {
    let m: MarkIn = body(&b)?;
    let asked = hub(Some(&m.hub))?;
    let at = place(Some(&m.place), m.root.as_ref())?;
    blocking(move || {
        let b = e.parts.b;
        b.write(&e.parts.chat.read_positions_side(), |unit| {
            let p = called.caller.principal(B::view(unit))?;
            let row = access::authorize(&p, access::Action::ChatMarkRead, &access::Target::none())?;
            crate::projects::require_serving(b, B::view(unit), e.parts.here, row)?;
            let scope = chat::scope(b, B::view(unit), &p)?;
            Ok::<_, Refusal>(e.parts.chat.mark_read(unit, &scope, at.clone(), m.upto, asked.clone())?)
        })?;
        Ok(axum::Json(json!({"read": true})))
    })
    .await
}

type B = workriver_store::Sqlite;
