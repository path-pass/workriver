//! Names typed (page.md 3.4 (b), 14.1): `GET /api/names?project=<id>&names=i14,i14#5`, the
//! names in the input box or in "go to", each resolved to what it names now in the project
//! (R4, R7): its id, kind and title, or "not here". The page sends ids; agents never see a
//! name.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::Params;
use super::wire::chat::Resolution;
use super::wire::{Items, id};
use crate::ids::ProjectId;
use crate::views::names::{self, Typed};

/// The most names one read resolves: one box's, with room (page.md 14.1, "all the names of
/// one box, in one read").
const MOST: usize = 100;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/names", get(resolve))
}

async fn resolve(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer<Items<Resolution>> {
    let project = id(q.get("project").ok_or_else(|| Refusal::invalid("http.no_project", "name the project: `project=<id>`"))?, ProjectId::parse, "project id")?;
    let given: Vec<String> = q.get("names").map(|n| n.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default();
    if given.len() > MOST {
        return Err(Refusal::invalid("http.too_many_names", format!("at most {MOST} names in one read")));
    }
    let typed: Vec<Typed> = given.iter().map(|n| Typed::parse(n).ok_or_else(|| Refusal::invalid("http.bad_name", format!("{n:?} is not i<n> or i<n>#<m>")))).collect::<Result<_, _>>()?;
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| Ok::<_, Refusal>(names::typed(b, v, &called.caller, &project, &typed)?))?;
        Ok(axum::Json(Items { items: given.iter().zip(&got).map(|(n, r)| Resolution::of(n, r.as_ref())).collect() }))
    })
    .await
}
