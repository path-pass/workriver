//! What an intent's tasks and gates handed in: its numbered list (R26), one whole and each of its
//! files (R27).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Serialize;
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::Params;
use super::wire::chat::{Attachment, Names};
use super::wire::work::{OutputAnswer, OutputVersion};
use super::wire::{Items, id};
use crate::ids::{AttachmentId, IntentId, MessageId, TaskId};
use crate::{views, work};

pub(super) fn reads() -> super::Operations {
    vec![("/api/intents/{id}/outputs", get(list)), ("/api/outputs/{id}", get(one))]
}

/// `GET /api/intents/{id}/outputs`, of one task with `task=<id>`: by document, then version.
async fn list(State(e): State<Arc<Entry>>, called: Called, Path(intent): Path<String>, Query(q): Params) -> Answer<Items<OutputVersion>> {
    let intent = id(&intent, IntentId::parse, "intent id")?;
    let task = q.get("task").map(|t| id(t, TaskId::parse, "task id")).transpose()?;
    blocking(move || {
        let b = e.parts.b;
        let all = b.read(|v| work::outputs(b, v, &called.caller, &intent, task.as_ref()))?;
        Ok(axum::Json(Items::of(&all)))
    })
    .await
}

/// One output whole. `text`: a delivery's, or what the user wrote with an answer, if anything.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts", optional_fields)]
pub(super) struct OutputOne {
    /// Absent for a blind worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<OutputVersion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<OutputAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[ts(as = "Vec<Attachment>")]
    files: Vec<OutputFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    names: Option<Names>,
}

/// A file as the page has it. A blind worker, which never reads the page, is not told its id.
#[derive(Serialize)]
struct OutputFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<AttachmentId>,
    name: String,
    mime: String,
    size: u64,
}

async fn one(State(e): State<Arc<Entry>>, called: Called, Path(output): Path<String>) -> Answer<OutputOne> {
    let output = id(&output, MessageId::parse, "output id")?;
    blocking(move || {
        let b = e.parts.b;
        let o = b.read(|v| views::outputs::one(b, v, e.parts.chat, &called.caller, &output))?;
        let files = o.files.into_iter().map(|f| OutputFile { id: o.output.is_some().then_some(f.id), name: f.name, mime: f.mime, size: f.size }).collect();
        let answer = o.answer.map(|(result, picked, option)| OutputAnswer { result, picked, option });
        Ok(axum::Json(OutputOne { output: o.output.as_ref().map(Into::into), answer, text: o.text, files, names: o.names.as_ref().map(Names::from) }))
    })
    .await
}

pub(super) const FILE: &str = "/api/outputs/{id}/files/{n}";

/// `GET /api/outputs/{id}/files/{n}`, from 1: the bytes for the agent's own machine, which keeps
/// the copy (machines.md section 6), under their hash. Only an agent's reads have this route.
pub(super) async fn file(State(e): State<Arc<Entry>>, called: Called, Path((output, n)): Path<(String, String)>) -> Result<Response, Refusal> {
    let output = id(&output, MessageId::parse, "output id")?;
    blocking(move || {
        let p = &e.parts;
        let row = p.b.read(|v| views::outputs::file(p.b, v, p.chat, &called.caller, &output, &n))?;
        Ok(([(header::ETAG, format!("\"{}\"", row.sha256))], super::files::whole(p.data, &row)?).into_response())
    })
    .await
}
