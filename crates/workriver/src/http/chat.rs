//! Chat (page.md 14.1, 21.2's A1 and A3a rows): `chat` back from the newest, around a
//! message or forward from a position, `messages/{id}`, `messages?ids=` (R14); `unread`, the
//! user's unread messages as rows (R15 which, R14 each); and W24 mark read.
//!
//! A place is `place=project:<id>` or `place=intent:<id>`, with `root=<message id>` for a
//! thread. A page's `older`, `newer` and `upto` are positions of that conversation (rule 4),
//! `older` of the list `chat` and the two forward ones of `chat.after`: given for another
//! conversation, another thread, or the other way, it is the invalid-position refusal. A root carries `replies`, its
//! thread's replies, and for the user `replies_unread`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::multipart::MultipartError;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request, State};
use axum::http::header;
use axum::routing::{get, post};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Semaphore;
use ts_rs::TS;
use workriver_chat::{self as wc, Channel, Cursor, Place};
use workriver_unit::{Backend, Fault, FaultKind};

use super::Entry;
use super::answer::{Answer, BODY_MOST, Called, MOST_FILES, MOST_NAME, POST_ROUTE, Receipt, Refusal, TEXTS_TOO_LARGE, Written, blocking};
use super::projects::{Params, body, limit};
use super::wire::chat::{MessageItems, MessagePage, Names, Records, names};
use super::wire::{self, id};
use crate::access::chat;
use crate::access::{self, Action, Target, Why};
use crate::views;
use crate::ids::{DraftId, IntentId, MessageId, ProjectId};
use crate::files;
use crate::inputs;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/chat/read", post(mark_read))
        .route("/api/unread", get(unread))
        .route("/api/messages/{id}/take-back", post(take_back))
}

pub(super) fn reads() -> super::Operations {
    vec![
        ("/api/chat", get(read)),
        ("/api/chat/find", get(find)),
        ("/api/messages", get(beginnings)),
        ("/api/messages/{id}", get(full)),
    ]
}

pub(super) fn posts() -> super::Operations {
    vec![
        // The guard bounds the post's body (`answer::POST_BUDGET`), not the framework.
        (POST_ROUTE, post(write).layer(DefaultBodyLimit::disable())),
        ("/api/questions/{id}/settle", post(settle)),
    ]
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

/// The caller's scope.
fn scope(v: &<crate::store::Sqlite as Backend>::View<'_>, called: &Called) -> Result<wc::Scope, Refusal> {
    let p = called.caller.principal(v)?;
    Ok(chat::scope(&p)?)
}

/// The place a conversation's position is of: its channel and its thread.
fn conversation(at: &Place) -> String {
    let channel = match &at.channel {
        Channel::Project(p) => format!("project:{p}"),
        Channel::Intent(i) => format!("intent:{i}"),
    };
    format!("{channel}|{}", at.root.as_ref().map_or("", |r| r.as_str()))
}

/// The lists a conversation's positions are of: back (`older`) and forward (`newer`, `upto`).
const OLDER: &str = "chat";
const FORWARD: &str = "chat.after";

/// A chat cursor given back for `list` and the conversation `of`, or the invalid-position
/// refusal.
fn cursor(text: &str, list: &str, of: &str) -> Result<Cursor, Refusal> {
    Cursor::from_text(wire::text(&wire::key(text, list, of)?)?).ok_or_else(wire::bad_position)
}

/// Which way a page is read: back from the newest or from `before`, around a message, or
/// forward from `after`.
enum Way {
    Back(Option<Cursor>),
    Older(MessageId),
    Around(MessageId),
    After(Cursor),
}

/// `GET /api/chat?place=&root=&limit=` and at most one of `before=`, `older_than=<id>`, `around=<message
/// id>`, `after=` (R14): a page back from the newest (none of them), back from an `older`,
/// around a message wherever it is, or forward from a `newer` or an `upto`; 50 by default,
/// clamped to 1..200. `older` and `newer` are there only when more remains that way; `upto`,
/// where the page was read up to forward, always (rule 4): catching up reads after it.
async fn read(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer<ChatPage> {
    let at = place(q.get("place"), q.get("root"))?;
    let of = conversation(&at);
    let way = match (q.get("before"), q.get("older_than"), q.get("around"), q.get("after")) {
        (None, None, None, None) => Way::Back(None),
        (Some(c), None, None, None) => Way::Back(Some(cursor(c, OLDER, &of)?)),
        (None, Some(m), None, None) => Way::Older(id(m, MessageId::parse, "message id")?),
        (None, None, Some(m), None) => Way::Around(id(m, MessageId::parse, "message id")?),
        (None, None, None, Some(c)) => Way::After(cursor(c, FORWARD, &of)?),
        _ => return Err(Refusal::invalid("http.two_ways", "a page is read one way: at most one of `before`, `older_than`, `around` and `after`")),
    };
    let limit = if q.contains_key("limit") { limit(&q, wc::MOST_PER_PAGE)? } else { 50 };
    blocking(move || {
        let b = e.parts.b;
        let (page, parts) = b.read(|v| {
            let scope = scope(v, &called)?;
            let (c, place) = (&e.parts.chat, at.clone());
            let page = match &way {
                Way::Back(before) => c.read(v, &scope, place, before.clone(), limit)?,
                Way::Older(m) => c.read_older_than(v, &scope, place, m.clone(), limit)?,
                Way::Around(m) => c.read_around(v, &scope, place, m.clone(), limit)?,
                Way::After(from) => c.read_after(v, &scope, place, from.clone(), limit)?,
            };
            let parts = views::messages(b, v, e.parts.chat, &called.caller, page.messages.clone())?;
            Ok::<_, Refusal>((page, parts))
        })?;
        Ok(axum::Json(ChatPage {
            messages: parts.items.iter().map(wire::chat::Message::from).collect(),
            records: (&parts.records).into(),
            upto: wire::position(FORWARD, &of, json!(page.upto.to_text())),
            older: page.older.map(|older| wire::position(OLDER, &of, json!(older.to_text()))),
            newer: page.newer.map(|newer| wire::position(FORWARD, &of, json!(newer.to_text()))),
            names: names(&parts),
        }))
    })
    .await
}

/// How long a search reads before it answers with what it has, and how long the next one waits.
const READS: Duration = Duration::from_secs(10);
const WAITS: Duration = Duration::from_secs(10);
static ONE: Semaphore = Semaphore::const_new(1);

/// `GET /api/chat/find?words=&words=…` with `place=` (no `root`), `by=user` or `by=agent:<id>`,
/// `since=`, `until=`, `all`, `before=<message id>` and `limit=` (R29): the messages and the gates
/// in which every phrase stands, newest first, 10 by default, clamped to 1..50.
async fn find(State(e): State<Arc<Entry>>, called: Called, Query(q): Query<Vec<(String, String)>>) -> Answer<views::find::Found> {
    alone(&ONE, WAITS, move || {
        // The patterns are work of the search's, done before its time and its connection are taken.
        let s = search(q)?;
        let from = Instant::now();
        let time = || from.elapsed() < READS;
        Ok(axum::Json(e.parts.b.read(|v| views::find::find(e.parts.b, v, e.parts.chat, &called.caller, &s, &time))?))
    })
    .await
}

/// What is asked of a search. No refusal says the phrases again.
fn search(q: Vec<(String, String)>) -> Result<views::find::Search, Refusal> {
    let (words, q): (Vec<_>, Vec<_>) = q.into_iter().partition(|(name, _)| name == "words");
    let words = wc::Words::of(&words.into_iter().map(|(_, phrase)| phrase).collect::<Vec<_>>())
        .ok_or_else(|| Refusal::invalid("http.bad_words", "give 1 to 5 phrases of at most 100 characters, each of which shows something"))?;
    let q: HashMap<String, String> = q.into_iter().collect();
    let by = match q.get("by").map(String::as_str) {
        None => None,
        Some("user") => Some(wc::Author::Human),
        Some(s) => {
            let agent = s.strip_prefix("agent:").and_then(|a| wc::AgentId::parse(a).ok());
            Some(wc::Author::Agent(agent.ok_or_else(|| Refusal::invalid("http.bad_author", format!("{s:?} is not user or agent:<id>")))?))
        }
    };
    Ok(views::find::Search {
        words,
        channel: q.get("place").map(|at| place(Some(at), None)).transpose()?.map(|at| at.channel),
        sought: wc::Sought {
            by,
            all: q.contains_key("all"),
            since: q.get("since").map(|t| moment(t)).transpose()?,
            until: q.get("until").map(|t| moment(t)).transpose()?,
            before: q.get("before").map(|m| id(m, MessageId::parse, "message id")).transpose()?,
            ..wc::Sought::default()
        },
        limit: if q.contains_key("limit") { limit(&q, 50)? as usize } else { 10 },
    })
}

/// A day or a minute in UTC, as the command line prints times: `2027-01-02`, `2027-01-02T14:32Z`.
fn moment(s: &str) -> Result<String, Refusal> {
    let t = s.strip_suffix('Z').unwrap_or(s);
    let real = matches!(t.len(), 10 | 16) && t.parse::<jiff::civil::DateTime>().is_ok_and(|d| d.to_string().starts_with(t));
    if real { Ok(t.into()) } else { Err(Refusal::invalid("http.bad_time", format!("{s:?} is not a day or a minute in UTC: 2027-01-02 or 2027-01-02T14:32Z"))) }
}

/// One search at a time: together they hold one read connection and one processor core at most. The
/// next takes neither while it waits, for `wait` at most, and is then told. The permit ends with the
/// reading, not with the request.
async fn alone<T: Send + 'static>(one: &'static Semaphore, wait: Duration, f: impl FnOnce() -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
    let Ok(permit) = tokio::time::timeout(wait, one.acquire()).await else {
        return Err(Fault::unavailable(Why::new("chat.find_busy", "another search is running: try again in a moment")).into());
    };
    blocking(move || {
        let _permit = permit.expect("the searches' semaphore stays open");
        f()
    })
    .await
}

/// `GET /api/unread?limit=&after=` with `place=` (and `root=`) for one place, or
/// `project=<id>` for one project, or neither for every place of the open projects (R15
/// which, the user's alone; R14 each): the user's unread messages themselves, by
/// conversation and then `pos` (rule 4), 50 by default, clamped to 1..200; `next` while
/// more remains, a position of that list and that scope.
async fn unread(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer<MessagePage> {
    let (within, of) = match (q.get("place"), q.get("project")) {
        (Some(_), Some(_)) => return Err(Refusal::invalid("http.two_scopes", "name a place or a project, not both")),
        (Some(_), None) => {
            let at = place(q.get("place"), q.get("root"))?;
            let of = conversation(&at);
            (Some(wc::Within::Place(at)), format!("place:{of}"))
        }
        (None, Some(p)) => {
            let p = id(p, ProjectId::parse, "project id")?;
            let of = format!("project:{p}");
            (Some(wc::Within::Project(p)), of)
        }
        // Every place: the open projects' (decided by the user 2026-12-09), read below.
        (None, None) => (None, "all".to_string()),
    };
    let after = q.get("after").map(|a| wc::UnreadAt::from_text(wire::text(&wire::key(a, "unread", &of)?)?).ok_or_else(wire::bad_position)).transpose()?;
    let limit = if q.contains_key("limit") { limit(&q, wc::MOST_PER_PAGE)? } else { 50 };
    blocking(move || {
        let b = e.parts.b;
        let (got, parts) = b.read(|v| {
            let p = called.caller.principal(v)?;
            access::authorize(&p, Action::ReadUnread, &Target::none())?;
            let scope = scope(v, &called)?;
            let within = match within.clone() {
                Some(w) => w,
                None => wc::Within::Projects(views::needs::open(b, v, &called.caller)?),
            };
            let got = e.parts.chat.unread_messages(v, &scope, within, after.clone(), limit)?;
            let parts = views::messages(b, v, e.parts.chat, &called.caller, got.messages.clone())?;
            Ok::<_, Refusal>((got, parts))
        })?;
        Ok(axum::Json(MessagePage::of(&parts, got.next.map(|n| wire::position("unread", &of, json!(n.to_text()))))))
    })
    .await
}

/// `GET /api/messages/{id}` (R14): one message whole.
async fn full(State(e): State<Arc<Entry>>, called: Called, Path(m): Path<String>) -> Answer<MessageOne> {
    let m = id(&m, MessageId::parse, "message id")?;
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| {
            let scope = scope(v, &called)?;
            let m = e.parts.chat.full(v, &scope, m.clone())?;
            Ok::<_, Refusal>(views::messages(b, v, e.parts.chat, &called.caller, vec![m])?)
        })?;
        Ok(axum::Json(MessageOne::of(&got)))
    })
    .await
}

/// `GET /api/messages?ids=<id>,<id>…` (R14): the beginnings of up to 200 messages.
async fn beginnings(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer<MessageItems> {
    let ids = q.get("ids").ok_or_else(|| Refusal::invalid("http.no_ids", "name the messages: `ids=<id>,<id>…`"))?;
    let ids: Vec<MessageId> = ids.split(',').filter(|s| !s.is_empty()).map(|s| id(s, MessageId::parse, "message id")).collect::<Result<_, _>>()?;
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| {
            let scope = scope(v, &called)?;
            let got = e.parts.chat.beginnings(v, &scope, &ids)?;
            Ok::<_, Refusal>(views::messages(b, v, e.parts.chat, &called.caller, got)?)
        })?;
        Ok(axum::Json(MessageItems::from(&got)))
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct MarkIn {
    place: String,
    #[serde(default)]
    root: Option<String>,
    upto: i64,
}

/// W24 mark read: the place read up to `upto`, in a unit of the side chat names for read
/// positions (never one the entry picks).
/// A place marked read.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Marked {
    read: bool,
}

async fn mark_read(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<Marked> {
    let m: MarkIn = body(&b)?;
    let at = place(Some(&m.place), m.root.as_ref())?;
    blocking(move || {
        let b = e.parts.b;
        b.write(|unit| {
            let p = called.caller.principal(B::view(unit))?;
            access::authorize(&p, access::Action::ChatMarkRead, &access::Target::none())?;
            let scope = chat::scope(&p)?;
            Ok::<_, Refusal>(e.parts.chat.mark_read(unit, &scope, at.clone(), m.upto)?)
        })?;
        Ok(axum::Json(Marked { read: true }))
    })
    .await
}

/// A post's body (page.md 14.2): its place, at most one recipient (`human`, `manager`,
/// `teamlead`, `agent:<id>`), its text, and the page's draft id.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct PostIn {
    place: String,
    root: Option<String>,
    to: Option<String>,
    text: String,
    draft: Option<String>,
    /// An agent's question to the user; the text is its background.
    ask: Option<inputs::Question>,
}

/// A conversation's page (R14): its messages, where it was read up to forward, the positions
/// of more each way while more remains, and the names its texts use.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ChatPage {
    messages: Vec<wire::chat::Message>,
    records: Records,
    upto: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    older: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    newer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    names: Option<Names>,
}

/// One message whole (R14), and the names its text uses.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct MessageOne {
    message: wire::chat::Message,
    records: Records,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    names: Option<Names>,
}

impl MessageOne {
    fn of(got: &views::Messages) -> MessageOne {
        MessageOne { message: (&got.items[0]).into(), records: (&got.records).into(), names: names(got) }
    }
}

/// The message as the caller reads it now, or, when that read fails, that it was written.
fn message_now(e: &Entry, called: &Called, m: &MessageId) -> Answer<Receipt<MessageOne>> {
    let b = e.parts.b;
    let read = b
        .read(|v| {
            let scope = scope(v, called)?;
            let got = e.parts.chat.full(v, &scope, m.clone())?;
            Ok::<_, Refusal>(views::messages(b, v, e.parts.chat, &called.caller, vec![got])?)
        })
        .map(|got| MessageOne::of(&got));
    super::answer::receipt(Written::of("message", m.as_str()), read)
}

/// A post's files as they came, each its name and its bytes, in the order sent.
pub(super) type Sent = Vec<(String, Bytes)>;

/// A body with files (page.md 14.2): a part `of` (`answer::files_part`), the JSON it is
/// without files, and a part `file` per file, named by its `filename`.
async fn with_files<T: DeserializeOwned>(mut m: Multipart, of: &str) -> Result<(T, Sent), Refusal> {
    let bad = |e: MultipartError| Refusal::invalid("http.bad_body", format!("the post's parts cannot be read: {e}"));
    let (mut post, mut files) = (None, Vec::new());
    while let Some(f) = m.next_field().await.map_err(bad)? {
        match f.name() {
            Some(n) if n == of && post.is_none() => post = Some(texts::<T>(&f.bytes().await.map_err(bad)?, of)?),
            Some(n) if n == of => return Err(Refusal::invalid("http.two_posts", format!("a post has one part `{of}`"))),
            Some("file") if files.len() == MOST_FILES => return Err(Refusal::invalid("http.too_many_files", format!("a post has at most {MOST_FILES} files"))),
            Some("file") => {
                let name = f.file_name().filter(|n| !n.trim().is_empty()).map(str::to_string).ok_or_else(|| Refusal::invalid("http.file_without_name", "a part `file` names its file (`filename`)"))?;
                if name.len() > MOST_NAME {
                    return Err(Refusal::invalid("http.name_too_long", format!("a file's name has at most {MOST_NAME} bytes")));
                }
                files.push((name, f.bytes().await.map_err(bad)?));
            }
            other => return Err(Refusal::invalid("http.bad_part", format!("{other:?} is not a part of a post: `{of}` or `file`"))),
        }
    }
    let post = post.ok_or_else(|| Refusal::invalid("http.no_post", format!("a post with files has a part `{of}`")))?;
    Ok((post, files))
}

fn multipart(headers: &axum::http::HeaderMap) -> bool {
    headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.split(';').next().is_some_and(|m| m.trim().eq_ignore_ascii_case("multipart/form-data")))
}

pub(super) async fn filenames(part: &str, request: Request) -> Result<Vec<String>, Refusal> {
    if !multipart(request.headers()) { return Ok(vec![]) }
    let m = Multipart::from_request(request, &()).await.map_err(|r| Refusal::invalid("http.bad_body", r.to_string()))?;
    Ok(with_files::<serde::de::IgnoredAny>(m, part).await?.1.into_iter().map(|(name,_)| name).collect())
}

/// A write that may carry files, as JSON or, with files, as [`with_files`] reads it.
pub(super) async fn sent<T: DeserializeOwned>(request: Request, of: &str) -> Result<(T, Sent), Refusal> {
    if multipart(request.headers()) {
        let m = Multipart::from_request(request, &()).await.map_err(|r| Refusal::invalid("http.bad_body", format!("the post's parts cannot be read: {r}")))?;
        return with_files(m, of).await;
    }
    let b = Bytes::from_request(request, &()).await.map_err(|r| Refusal::invalid("http.bad_body", format!("the body could not be read: {r}")))?;
    Ok((texts::<T>(&b, of)?, Vec::new()))
}

/// The JSON of a write that may carry files, a post's aside within [`BODY_MOST`].
fn texts<T: DeserializeOwned>(b: &Bytes, of: &str) -> Result<T, Refusal> {
    if of != "post" && b.len() > BODY_MOST {
        return Err(Refusal::invalid("http.texts_too_large", TEXTS_TOO_LARGE));
    }
    body(b)
}

/// The bytes of a write's files, stored before its unit.
pub(super) fn stored(e: &Entry, sent: &Sent) -> Result<Vec<files::Posted>, Fault> {
    let dir = files::dir(e.parts.data);
    sent.iter()
        .map(|(name, bytes)| {
            let stored = files::store(&dir, bytes).map_err(|err| Fault::new(FaultKind::Unavailable, format!("a file of the post cannot be stored in {}: {err}", dir.display())))?;
            Ok(files::Posted { name: name.clone(), stored })
        })
        .collect()
}

/// `POST /api/chat/post` (W22, W23, T18, T19; W32, T20 as its files): the one post function,
/// the post as JSON, or with files as `multipart/form-data` (page.md 14.2), under the post's
/// own budget (`answer::POST_BUDGET`). The files' bytes are stored before the post's unit;
/// answers the message as the caller reads it.
async fn write(State(e): State<Arc<Entry>>, called: Called, request: Request) -> Answer<Receipt<MessageOne>> {
    let (p, sent) = sent::<PostIn>(request, "post").await?;
    let place = place(Some(&p.place), p.root.as_ref())?;
    let to = p.to.map(|t| wc::Recipient::from_code(&t).ok_or_else(|| Refusal::invalid("http.bad_recipient", format!("{t:?} is not human, manager, teamlead or agent:<id>")))).transpose()?;
    let draft = p.draft.map(|d| id(&d, DraftId::parse, "draft id")).transpose()?;
    blocking(move || {
        let post = inputs::Post { place, to, text: p.text, draft, files: stored(&e, &sent)?, ask: p.ask };
        let m = inputs::post(e.parts.b, e.parts.chat, &called.caller, &post)?;
        message_now(&e, &called, &m)
    })
    .await
}

/// `POST /api/questions/{id}/settle` (W23b, T18b): answers the question's card as its asker reads
/// it now.
async fn settle(State(e): State<Arc<Entry>>, called: Called, Path(m): Path<String>) -> Answer<Receipt<MessageOne>> {
    let m = id(&m, MessageId::parse, "question id")?;
    blocking(move || {
        inputs::question::settle(e.parts.b, e.parts.chat, &called.caller, &m)?;
        message_now(&e, &called, &m)
    })
    .await
}

/// `POST /api/messages/{id}/take-back` (W25): answers the message as the user reads it now.
async fn take_back(State(e): State<Arc<Entry>>, called: Called, Path(m): Path<String>) -> Answer<Receipt<MessageOne>> {
    let m = id(&m, MessageId::parse, "message id")?;
    blocking(move || {
        inputs::take_back(e.parts.b, e.parts.chat, &called.caller, &m)?;
        message_now(&e, &called, &m)
    })
    .await
}

type B = crate::store::Sqlite;

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(q: &[(&str, &str)]) -> Result<views::find::Search, Refusal> {
        search(q.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    /// One search reads at a time. The next waits, then is told; what is no search reads meanwhile;
    /// and the first holds its place until it has read, also when nobody waits for its answer.
    #[tokio::test]
    async fn a_second_search_waits_and_is_told_so_and_nothing_else_does() {
        // Its own: the searches through the route have theirs.
        static ONE: Semaphore = Semaphore::const_new(1);
        let dir = tempfile::tempdir().unwrap();
        let b: &'static B = Box::leak(Box::new(B::open_main(dir.path()).unwrap()));
        let (reached, mut reads) = tokio::sync::mpsc::unbounded_channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let first = tokio::spawn(alone(&ONE, Duration::ZERO, move || {
            b.read(|_| {
                reached.send(()).unwrap();
                let _ = held.recv();
                Ok(())
            })
        }));
        reads.recv().await.unwrap();
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());

        let told = alone(&ONE, Duration::ZERO, || Ok(())).await.expect_err("two at once").body().refused;
        assert_eq!((told.kind.as_str(), told.code.as_str()), ("unavailable", "chat.find_busy"));
        blocking(move || b.read(|_| Ok(()))).await.unwrap();

        let next = alone(&ONE, Duration::from_secs(600), || Ok(()));
        tokio::pin!(next);
        tokio::select! {
            biased;
            _ = &mut next => panic!("two at once"),
            _ = std::future::ready(()) => release.send(()).unwrap(),
        }
        next.await.unwrap();
    }

    /// Through the routes: while another search reads, one waits its time, is told so, and has made
    /// no pattern by then, for a phrase that is none is not refused before; `chat read` answers
    /// meanwhile. The clock stands still, and goes on by itself when all there is waits for it.
    #[test]
    fn the_route_lets_one_search_read_and_chat_read_beside_it() {
        use hyper::service::Service;
        let r = crate::commands::Rig::new();
        let app = hyper_util::service::TowerToHyperService::new(crate::http::agent_reads(r.entry.clone()));
        let token = r.w.n.agent_token(&r.w.manager);
        let get = async |path: &str| {
            let asked = axum::http::Request::builder().uri(path).header("host", "localhost").header("authorization", format!("Bearer {token}")).body(axum::body::Body::empty()).unwrap();
            let answer = app.call(asked).await.unwrap();
            let status = answer.status().as_u16();
            let body: serde_json::Value = serde_json::from_slice(&axum::body::to_bytes(answer.into_body(), usize::MAX).await.unwrap()).unwrap();
            (status, body["refused"]["code"].as_str().unwrap_or_default().to_string())
        };
        let (busy, read) = ((503, "chat.find_busy".to_string()), (200, String::new()));
        let channel = format!("/api/chat?place=project:{}", r.w.project);
        tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap().block_on(async {
            let another = ONE.acquire().await.unwrap();
            let from = tokio::time::Instant::now();
            assert_eq!(tokio::join!(get("/api/chat/find?words=a"), get(&channel)), (busy.clone(), read.clone()));
            assert!((WAITS..2 * WAITS).contains(&from.elapsed()), "{:?}", from.elapsed());
            assert_eq!(get("/api/chat/find?words=").await, busy);
            drop(another);
            assert_eq!(get("/api/chat/find?words=a").await, read);
            assert_eq!(get("/api/chat/find?words=").await, (422, "http.bad_words".into()));
        });
    }

    #[test]
    fn a_search_is_asked_by_day_or_minute_and_by_whom() {
        let agent = "0193a000-0000-7000-8000-000000000001";
        let s = asked(&[("words", "a b"), ("words", "备份"), ("place", &format!("intent:{agent}")), ("by", &format!("agent:{agent}")), ("since", "2026-12-31"), ("until", "2027-01-02T14:32Z"), ("before", agent), ("limit", "500"), ("all", "")]).unwrap();
        assert!(s.words.stand_in(&["备 份, a **b**"]) && !s.words.stand_in(&["备份"]));
        assert_eq!(s.channel.unwrap(), Channel::Intent(IntentId::parse(agent).unwrap()));
        assert_eq!((s.sought.since.as_deref(), s.sought.until.as_deref(), s.sought.all, s.limit), (Some("2026-12-31"), Some("2027-01-02T14:32"), true, 50));
        assert_eq!((s.sought.by.unwrap(), s.sought.before.unwrap().as_str()), (wc::Author::Agent(workriver_chat::AgentId::parse(agent).unwrap()), agent));
        let plain = asked(&[("words", "a"), ("by", "user")]).unwrap();
        assert!(plain.channel.is_none() && plain.sought.by == Some(wc::Author::Human) && !plain.sought.all && plain.limit == 10);
    }

    /// What was looked for is in no refusal: a refusal is printed and may be kept.
    #[test]
    fn what_cannot_be_searched_is_refused_without_the_words() {
        let long = "secret".repeat(20);
        let refused = |q: &[(&str, &str)]| {
            let r = asked(q).err().unwrap_or_else(|| panic!("{q:?}")).body().refused;
            assert!(!r.message.contains("secret") && r.params.values().all(|v| !v.contains("secret")), "{}", r.message);
            r.code
        };
        for q in [&[][..], &[("words", " \u{200b}")], &[("words", "secret"), ("words", "")], &[("words", &long)], &[("words", "secret"); 6]] {
            assert_eq!(refused(q), "http.bad_words");
        }
        for when in ["yesterday", "2026-02-30", "2026-1-02", "2026-12-31T25:00", "2026-12-31T14", "2026-12-31 14:32", "2026-12-31T14:32:10", "", "Z"] {
            assert_eq!(refused(&[("words", "secret"), ("since", when)]), "http.bad_time", "{when}");
            assert_eq!(refused(&[("words", "secret"), ("until", when)]), "http.bad_time", "{when}");
        }
        for by in ["human", "manager", "agent:me", ""] {
            assert_eq!(refused(&[("words", "secret"), ("by", by)]), "http.bad_author", "{by}");
        }
    }
}
