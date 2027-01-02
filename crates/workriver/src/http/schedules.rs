//! A project's schedules, on the page's service alone: R28 and the writes W42. Each write answers
//! the whole list, as R28 gives it.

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
use super::wire::projects::Schedule;
use super::wire::{id, ms};
use crate::agents;
use crate::ids::{MessageId, ProjectId, ScheduleId, now};
use crate::projects::{self, ScheduleOrder, ScheduleRule};
use crate::views;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects/{id}/schedules", get(read).post(make))
        .route("/api/projects/{id}/schedules/first", get(first))
        .route("/api/schedules/{id}/edit", post(edit))
        .route("/api/schedules/{id}/run", post(run))
        .route("/api/schedules/{id}/pause", post(pause))
        .route("/api/schedules/{id}/resume", post(resume))
        .route("/api/schedules/{id}/delete", post(delete))
}

/// R28: a project's schedules, active and paused, in the order made.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectSchedules {
    items: Vec<Schedule>,
    /// The most bytes an instruction takes, as UTF-8.
    most: usize,
}

fn schedules_of(e: &Entry, called: &Called, project: &ProjectId) -> Result<ProjectSchedules, Refusal> {
    let all = e.parts.b.read(|v| views::schedules(e.parts.b, v, e.parts.chat, &called.caller, project))?;
    Ok(ProjectSchedules { items: all.iter().map(Schedule::from).collect(), most: projects::INSTRUCTION_MOST })
}

/// `GET /api/projects/{id}/schedules` (R28).
async fn read(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>) -> Answer<ProjectSchedules> {
    let project = id(&project, ProjectId::parse, "project id")?;
    blocking(move || schedules_of(&e, &called, &project).map(axum::Json)).await
}

/// When a daily rule's first run is, were it put in force now.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct FirstRun {
    at_ms: u64,
}

/// `GET /api/projects/{id}/schedules/first?at=HH:MM&zone=ZONE` (R28).
async fn first(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, Query(q): Params) -> Answer<FirstRun> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let given = |name: &str| q.get(name).cloned().unwrap_or_default();
    let rule = ScheduleRule::Daily { at: given("at"), zone: given("zone") };
    blocking(move || {
        let at = e.parts.b.read(|v| projects::first_run(e.parts.b, v, &called.caller, &project, rule.clone(), now()))?;
        Ok(axum::Json(FirstRun { at_ms: ms(&at) }))
    })
    .await
}

/// A schedule as the user puts it in force: one made, or one changed.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct ScheduleIn {
    text: String,
    /// The rule it has already keeps the next time; another counts from now.
    rule: ScheduleRule,
}

/// W42: the user makes a schedule.
async fn make(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer<Receipt<ProjectSchedules>> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let s: ScheduleIn = body(&b)?;
    blocking(move || {
        let made = projects::make_schedule(e.parts.b, &called.caller, &project, &s.text, s.rule, now())?;
        receipt(Written::of("schedule", &made), schedules_of(&e, &called, &project))
    })
    .await
}

/// W42: a new text, a new rule or both.
async fn edit(state: State<Arc<Entry>>, called: Called, schedule: Path<String>, b: Bytes) -> Answer<Receipt<ProjectSchedules>> {
    let s: ScheduleIn = body(&b)?;
    order(state, called, schedule, ScheduleOrder::Change { text: s.text, rule: s.rule }).await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct RunNowIn {
    /// The message of the last run that the page shows; null when it shows none.
    last: Option<String>,
}

/// W42: due at once, unless there is a newer run than the page shows or one that has not ended.
async fn run(state: State<Arc<Entry>>, called: Called, schedule: Path<String>, b: Bytes) -> Answer<Receipt<ProjectSchedules>> {
    let r: RunNowIn = body(&b)?;
    let last = r.last.map(|m| id(&m, MessageId::parse, "message id")).transpose()?;
    order(state, called, schedule, ScheduleOrder::RunNow { last }).await
}

async fn pause(state: State<Arc<Entry>>, called: Called, schedule: Path<String>) -> Answer<Receipt<ProjectSchedules>> {
    order(state, called, schedule, ScheduleOrder::Pause).await
}

async fn resume(state: State<Arc<Entry>>, called: Called, schedule: Path<String>) -> Answer<Receipt<ProjectSchedules>> {
    order(state, called, schedule, ScheduleOrder::Resume).await
}

async fn delete(state: State<Arc<Entry>>, called: Called, schedule: Path<String>) -> Answer<Receipt<ProjectSchedules>> {
    order(state, called, schedule, ScheduleOrder::Delete).await
}

async fn order(State(e): State<Arc<Entry>>, called: Called, Path(schedule): Path<String>, order: ScheduleOrder) -> Answer<Receipt<ProjectSchedules>> {
    let schedule = id(&schedule, ScheduleId::parse, "schedule id")?;
    blocking(move || {
        let project = agents::order_schedule(e.parts.b, e.parts.chat, &called.caller, &schedule, &order, now())?;
        receipt(Written::of("schedule", &schedule), schedules_of(&e, &called, &project))
    })
    .await
}
