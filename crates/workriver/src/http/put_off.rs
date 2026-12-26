//! Findings put off (task-panel.md 2.11): the last group of a project's to-dos, and the user's
//! two acts on it (W37). Of the page's service alone: no machine and no command line has them.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::body;
use super::wire::{Items, id, work::Finding};
use crate::ids::{FindingId, ProjectId};
use crate::views;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects/{id}/put-off", get(list))
        .route("/api/findings/together", post(together))
        .route("/api/findings/drop", post(drop_them))
}

/// A finding put off, or picked since to be done, with the review it came from and its intent.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct PutOff {
    finding: Finding,
    /// The review's page name.
    name: String,
    intent: String,
    no: i64,
    title: String,
    /// Whether the intent has a team to do it.
    takes: bool,
}

/// `GET /api/projects/{id}/put-off` (R21): whole.
async fn list(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>) -> Answer<Items<PutOff>> {
    let project = id(&project, ProjectId::parse, "project id")?;
    blocking(move || {
        let b = e.parts.b;
        let all = b.read(|v| views::put_off::put_off(b, v, &called.caller, &project))?;
        let items = all.into_iter().map(|x| PutOff { finding: (&x.finding).into(), name: x.name, intent: x.intent.to_string(), no: x.no, title: x.title, takes: x.takes }).collect();
        Ok(axum::Json(Items { items }))
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct TogetherIn {
    findings: Vec<String>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct DropIn {
    findings: Vec<String>,
    reason: String,
}

fn ids(all: &[String]) -> Result<Vec<FindingId>, Refusal> {
    all.iter().map(|f| id(f, FindingId::parse, "finding id")).collect()
}

/// The findings asked for, and whether their teamlead was told now: not when all of them were
/// scheduled already.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct TogetherOut {
    #[ts(as = "Vec<String>")]
    items: Vec<FindingId>,
    sent: bool,
}

/// W37 done together.
async fn together(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<TogetherOut> {
    let x: TogetherIn = body(&b)?;
    let items = ids(&x.findings)?;
    blocking(move || {
        let sent = e.parts.work.together(&called.caller, &items)?;
        Ok(axum::Json(TogetherOut { items, sent }))
    })
    .await
}

/// W37 dropped, with the reason: the findings written.
async fn drop_them(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<Items<FindingId>> {
    let x: DropIn = body(&b)?;
    let items = ids(&x.findings)?;
    blocking(move || {
        e.parts.work.drop_findings(&called.caller, &items, &x.reason)?;
        Ok(axum::Json(Items { items }))
    })
    .await
}
