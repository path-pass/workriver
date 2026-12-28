//! Files of records (page.md 14.1, 21.2's A5b row): `attachments/{id}`, R16. A record's files
//! come with the write that makes it (`chat.rs`, `inputs.rs`, `team.rs`), never by a request of
//! their own.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Called, Refusal, blocking};
use super::wire::id;
use crate::files;
use crate::views;
use crate::ids::AttachmentId;

/// The page reads the bytes here, and an agent's own machine, which keeps its copy.
pub(super) const FILE: &str = "/api/attachments/{id}";

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route(FILE, get(attachment))
}

/// `GET /api/attachments/{id}` (R16): the bytes, when the caller may read the record it
/// belongs to. The row's type, its size; nothing a browser would sniff or run (page.md 14.1): the
/// guard sets `nosniff`, and the sandbox gives a document opened from it no origin. The
/// browser may keep the bytes, for itself alone (`private`), but never uses them without
/// asking (`no-cache`): the page reads a picture again each time it is drawn, and a right that
/// ended ends the bytes too. The tag is the bytes' hash; a read naming it is answered with no
/// body, and only after the right was checked as for the bytes.
pub(super) async fn attachment(State(e): State<Arc<Entry>>, called: Called, Path(a): Path<String>, asked: HeaderMap) -> Result<Response, Refusal> {
    let a = id(&a, AttachmentId::parse, "attachment id")?;
    blocking(move || {
        let p = &e.parts;
        let row = p.b.read(|v| Ok::<_, Refusal>(views::attachment(p.b, v, p.chat, &called.caller, &a)?))?;
        let tag = format!("\"{}\"", row.sha256);
        let kept = [(header::ETAG, HeaderValue::from_str(&tag).expect("a hash is a header")), (header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"))];
        if holds(&asked, &tag) {
            return Ok((StatusCode::NOT_MODIFIED, kept).into_response());
        }
        Ok((kept, whole(p.data, &row)?).into_response())
    })
    .await
}

/// The bytes of `row` with its type.
pub(super) fn whole(data: &std::path::Path, row: &files::Attachment) -> Result<Response, Refusal> {
    let bytes = files::bytes(&files::dir(data), row)?;
    let mime = HeaderValue::from_str(&row.mime).map_err(|_| Refusal::from(workriver_unit::Fault::new(workriver_unit::FaultKind::Broken, format!("attachment {}: its type {:?} is no header", row.id, row.mime))))?;
    Ok(([(header::CONTENT_TYPE, mime), (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"))], bytes).into_response())
}

/// Whether the reader's `If-None-Match` is `tag`, as it was given (or weak: `W/` before it). The
/// browser sends back the one tag it got; anything else gets the bytes, which is always right.
fn holds(asked: &HeaderMap, tag: &str) -> bool {
    asked.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).map(str::trim).is_some_and(|v| v == tag || v.strip_prefix("W/") == Some(tag))
}
