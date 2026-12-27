//! What an intent's tasks and gates handed in: its numbered list (R26) and one whole (R27).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::get;
use serde::Serialize;
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, blocking};
use super::projects::Params;
use super::wire::chat::{Attachment, Names};
use super::wire::work::{OutputAnswer, OutputVersion};
use super::wire::{Items, id};
use crate::ids::{IntentId, MessageId, TaskId};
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
    files: Vec<Attachment>,
    /// How many files a blind worker is not given.
    #[serde(skip_serializing_if = "Option::is_none")]
    withheld: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    names: Option<Names>,
}

async fn one(State(e): State<Arc<Entry>>, called: Called, Path(output): Path<String>) -> Answer<OutputOne> {
    let output = id(&output, MessageId::parse, "output id")?;
    blocking(move || {
        let b = e.parts.b;
        let o = b.read(|v| views::outputs::one(b, v, e.parts.chat, &called.caller, &output))?;
        let answer = o.answer.map(|(result, picked, option)| OutputAnswer { result, picked, option });
        Ok(axum::Json(OutputOne { output: o.output.as_ref().map(Into::into), answer, text: o.text, files: o.files.iter().map(Attachment::from).collect(), withheld: Some(o.withheld).filter(|n| *n > 0), names: o.names.as_ref().map(Names::from) }))
    })
    .await
}
