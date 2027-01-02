//! A project's schedules: R28, and the writes W42, W43 (suggest) and W44 (answer). The user's
//! routes are on the page's service alone, and each write there answers the whole list, as R28
//! gives it; W43 is among the writes a machine passes on.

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
use crate::projects::{self, ScheduleOrder, ScheduleProposed, ScheduleRule, ScheduleState};
use crate::views;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects/{id}/schedules", get(read).post(make))
        .route("/api/projects/{id}/schedules/first", get(first))
        .route("/api/projects/{id}/schedules/{schedule}", get(suggestion))
        .route("/api/schedules/{id}/accept", post(accept))
        .route("/api/schedules/{id}/decline", post(decline))
        .route("/api/schedules/{id}/edit", post(edit))
        .route("/api/schedules/{id}/run", post(run))
        .route("/api/schedules/{id}/pause", post(pause))
        .route("/api/schedules/{id}/resume", post(resume))
        .route("/api/schedules/{id}/delete", post(delete))
}

pub(super) fn writes() -> super::Operations {
    vec![("/api/projects/{id}/schedules/propose", post(propose))]
}

/// R28: a project's schedules in the order made.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectSchedules {
    /// The active and the paused.
    items: Vec<Schedule>,
    /// The manager's suggestions that wait for the user: a few at the most.
    waiting: Vec<Schedule>,
    /// The most bytes an instruction takes, as UTF-8.
    most: usize,
}

fn schedules_of(e: &Entry, called: &Called, project: &ProjectId) -> Result<ProjectSchedules, Refusal> {
    let all = e.parts.b.read(|v| views::schedules(e.parts.b, v, e.parts.chat, &called.caller, project))?;
    let (waiting, items) = all.iter().map(Schedule::from).partition(|s| s.state == ScheduleState::Proposed);
    Ok(ProjectSchedules { items, waiting, most: projects::INSTRUCTION_MOST })
}

/// `GET /api/projects/{id}/schedules` (R28).
async fn read(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>) -> Answer<ProjectSchedules> {
    let project = id(&project, ProjectId::parse, "project id")?;
    blocking(move || schedules_of(&e, &called, &project).map(axum::Json)).await
}

/// `GET /api/projects/{id}/schedules/{schedule}` (R28): a suggestion, whatever became of it. One
/// that was accepted is the schedule as it is now.
async fn suggestion(State(e): State<Arc<Entry>>, called: Called, Path((project, schedule)): Path<(String, String)>) -> Answer<Schedule> {
    let (project, schedule) = (id(&project, ProjectId::parse, "project id")?, id(&schedule, ScheduleId::parse, "schedule id")?);
    blocking(move || {
        let s = e.parts.b.read(|v| views::suggestion(e.parts.b, v, e.parts.chat, &called.caller, &project, &schedule))?;
        Ok(axum::Json((&s).into()))
    })
    .await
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

/// A schedule as the user makes it.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct ScheduleIn {
    text: String,
    rule: ScheduleRule,
}

/// W42: the user makes a schedule.
async fn make(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer<Receipt<ProjectSchedules>> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let s: ScheduleIn = body(&b)?;
    blocking(move || {
        let made = projects::make_schedule(e.parts.b, &called.caller, &project, &s.text, s.rule)?;
        receipt(Written::of("schedule", &made), schedules_of(&e, &called, &project))
    })
    .await
}

/// What an edit changes: a field that is not sent stays as it is.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct ScheduleEditIn {
    text: Option<String>,
    /// The rule it has already keeps the next time; another counts from now.
    rule: Option<ScheduleRule>,
}

/// W42: a new text, a new rule or both.
async fn edit(state: State<Arc<Entry>>, called: Called, schedule: Path<String>, b: Bytes) -> Answer<Receipt<ProjectSchedules>> {
    let s: ScheduleEditIn = body(&b)?;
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

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct ScheduleProposeIn {
    text: String,
    rule: ScheduleRule,
    /// The text of the message to the user.
    why: String,
    /// The waiting suggestion it takes the place of; null for none.
    replaces: Option<String>,
}

/// W43 `schedule propose`. It answers what it wrote: R28 is not the manager's.
async fn propose(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer<ScheduleProposed> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let s: ScheduleProposeIn = body(&b)?;
    let replaces = s.replaces.map(|r| id(&r, ScheduleId::parse, "schedule id")).transpose()?;
    blocking(move || Ok(axum::Json(projects::propose_schedule(e.parts.b, &called.caller, &project, &s.text, s.rule, &s.why, replaces.as_ref(), e.parts.work)?))).await
}

/// W44: the user accepts a suggestion, which is in force from now.
async fn accept(state: State<Arc<Entry>>, called: Called, schedule: Path<String>) -> Answer<Receipt<ProjectSchedules>> {
    answer(state, called, schedule, true).await
}

/// W44: the user declines one.
async fn decline(state: State<Arc<Entry>>, called: Called, schedule: Path<String>) -> Answer<Receipt<ProjectSchedules>> {
    answer(state, called, schedule, false).await
}

async fn answer(State(e): State<Arc<Entry>>, called: Called, Path(schedule): Path<String>, accept: bool) -> Answer<Receipt<ProjectSchedules>> {
    let schedule = id(&schedule, ScheduleId::parse, "schedule id")?;
    blocking(move || {
        let project = projects::answer_schedule(e.parts.b, &called.caller, &schedule, accept, e.parts.work)?;
        receipt(Written::of("schedule", &schedule), schedules_of(&e, &called, &project))
    })
    .await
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
        let project = agents::order_schedule(e.parts.b, e.parts.chat, &called.caller, &schedule, &order)?;
        receipt(Written::of("schedule", &schedule), schedules_of(&e, &called, &project))
    })
    .await
}
