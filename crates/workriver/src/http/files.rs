//! Files on messages (page.md 14.1, 21.2's A5b row): `attachments/{id}`, R16. A post's files
//! come with the post (`chat.rs`), never by a request of their own.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Called, Refusal, blocking};
use super::wire::id;
use crate::files;
use crate::ids::AttachmentId;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/attachments/{id}", get(attachment))
}

/// `GET /api/attachments/{id}` (R16): the bytes, when the caller may read the file's message
/// (R14). The row's type, its size; nothing a browser would sniff or run (page.md 14.1): the
/// guard sets `nosniff`, and the sandbox gives a document opened from it no origin. A file's
/// bytes never change under its id, so the browser's own cache may keep them, for the browser
/// that read them alone (`private`): the page reads a picture again each time it is drawn.
async fn attachment(State(e): State<Arc<Entry>>, called: Called, Path(a): Path<String>) -> Result<Response, Refusal> {
    let a = id(&a, AttachmentId::parse, "attachment id")?;
    blocking(move || {
        let p = &e.parts;
        let row = p.b.read(|v| Ok::<_, Refusal>(files::read(p.b, v, p.chat, &called.caller, &a)?))?;
        let bytes = files::bytes(&files::dir(p.data), &row)?;
        let mime = HeaderValue::from_str(&row.mime).map_err(|_| Refusal::from(workriver_unit::Fault::new(workriver_unit::FaultKind::Broken, format!("attachment {a}: its type {:?} is no header", row.mime))))?;
        Ok(([(header::CONTENT_TYPE, mime), (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox")), (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"))], bytes).into_response())
    })
    .await
}
