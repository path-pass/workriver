//! A project's rules: R2b, and the writes W2b (save), W2c (suggest) and W2d (answer). The user's
//! routes are on the page's service alone; W2c is among the writes a machine passes on.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Receipt, Refusal, Written, blocking, receipt};
use super::projects::body;
use super::wire::id;
use super::wire::projects::Rules;
use crate::ids::{ProjectId, RulesId};
use crate::projects::{self, Audience, Proposed};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects/{id}/rules", get(read).post(save))
        .route("/api/rules/{id}/accept", post(accept))
        .route("/api/rules/{id}/decline", post(decline))
}

pub(super) fn writes() -> super::Operations {
    vec![("/api/projects/{id}/rules/propose", post(propose))]
}

/// R2b: a project's three texts of rules, for everyone, for running the work, for the manager.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectRules {
    items: Vec<Rules>,
    /// The most bytes a text takes as JSON, its quotes and escapes counted.
    most: usize,
}

fn rules_of(e: &Entry, called: &Called, project: &ProjectId) -> Result<ProjectRules, Refusal> {
    let b = e.parts.b;
    let all = b.read(|v| projects::project_rules(b, v, &called.caller, project))?;
    Ok(ProjectRules { items: all.iter().map(Rules::from).collect(), most: projects::BRIEF_TEXT_MOST })
}

/// `GET /api/projects/{id}/rules` (R2b).
async fn read(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>) -> Answer<ProjectRules> {
    let project = id(&project, ProjectId::parse, "project id")?;
    blocking(move || rules_of(&e, &called, &project).map(axum::Json)).await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct RulesIn {
    audience: Audience,
    /// The version the user started from, 0 for none.
    on: i64,
    /// The whole text. An empty one takes the rules away.
    text: String,
}

/// W2b: the user puts a text in force.
async fn save(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer<Receipt<ProjectRules>> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let r: RulesIn = body(&b)?;
    blocking(move || {
        projects::save_rules(e.parts.b, &called.caller, &project, r.audience, r.on, &r.text, e.parts.work)?;
        receipt(Written::of("project", &project), rules_of(&e, &called, &project))
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct RulesProposeIn {
    audience: Audience,
    /// The newest number of that text the manager knows of, a suggestion's too; 0 for none.
    after: i64,
    text: String,
    /// The text of the message to the user.
    why: String,
}

/// W2c `rules propose`. It answers what it wrote: R2b is not the manager's.
async fn propose(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer<Proposed> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let r: RulesProposeIn = body(&b)?;
    blocking(move || Ok(axum::Json(projects::propose_rules(e.parts.b, &called.caller, &project, r.audience, r.after, &r.text, &r.why, e.parts.work)?))).await
}

/// W2d: the user accepts a suggestion.
async fn accept(state: State<Arc<Entry>>, called: Called, rules: Path<String>) -> Answer<Receipt<ProjectRules>> {
    answer(state, called, rules, true).await
}

/// W2d: the user declines one.
async fn decline(state: State<Arc<Entry>>, called: Called, rules: Path<String>) -> Answer<Receipt<ProjectRules>> {
    answer(state, called, rules, false).await
}

async fn answer(State(e): State<Arc<Entry>>, called: Called, Path(rules): Path<String>, accept: bool) -> Answer<Receipt<ProjectRules>> {
    let rules = id(&rules, RulesId::parse, "rules id")?;
    blocking(move || {
        let project = projects::answer_rules(e.parts.b, &called.caller, &rules, accept, e.parts.work)?;
        receipt(Written::of("rules", &rules), rules_of(&e, &called, &project))
    })
    .await
}
