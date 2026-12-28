//! Agents (page.md 14.1, 21.2): `agents` and `agents/{id}`, R12's row and what it gives,
//! with what the agent's last close found as R19's part and the user's stops and closes as
//! R24's (rule 1); an agent's output in pages (R13); what waits for it (R24); its processes,
//! and a machine's with its output files and its sweeps not final (R19, R13, R24); a
//! machine's load (R20).

use std::sync::Arc;
use crate::agents::reads::{self, Ask, Answer as ReadAnswer};
use std::time::Instant;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::{Params, limit};
use super::wire::agents::{Agent, Load, MachineProcesses, Output, OutputItem, OutputRow, Processes, WaitingItem};
use super::wire::{self, Items, id};
use crate::agents::output::{self, At, OutputPage, Where};
use crate::ids::{AgentId, IntentId, MachineId, ProjectId};
use crate::access::{Error, Why};
use crate::views;
use workriver_sidecar::file::PAGE_ROWS;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/agents/{id}/waiting", get(waiting))
        .route("/api/agents/{id}/processes", get(processes))
        .route("/api/machines/{id}/processes", get(machine_processes))
        .route("/api/machines/{id}/load", get(load))
}

pub(super) fn reads() -> super::Operations {
    vec![
        ("/api/agents", get(list)),
        ("/api/agents/{id}", get(one)),
        ("/api/agents/{id}/output", get(output)),
    ]
}

/// `GET /api/agents?project=&intent=&state=live|closed` (R12): a project's agents, or an
/// intent's, the live ones or the closed ones (read apart, page.md 14.1), whole, in the order
/// they were made.
async fn list(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer<Items<Agent>> {
    let project = id(q.get("project").ok_or_else(|| Refusal::invalid("http.no_project", "name the project: `project=`"))?, ProjectId::parse, "project id")?;
    let intent = q.get("intent").map(|i| id(i, IntentId::parse, "intent id")).transpose()?;
    let closed = match q.get("state").map(String::as_str) {
        Some("live") => false,
        Some("closed") => true,
        _ => return Err(Refusal::invalid("http.bad_state", "name the list: `state=live` or `state=closed`")),
    };
    blocking(move || {
        let b = e.parts.b;
        let now = Instant::now();
        let all = b.read(|v| views::agents(b, v, &called.caller, e.parts.agents.looks, now, &project, intent.as_ref(), closed))?;
        Ok(axum::Json(Items::of(&all)))
    })
    .await
}

/// `GET /api/agents/{id}` (R12; R19's part).
/// An agent (R12; R19's part).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct AgentOne {
    agent: Agent,
}

async fn one(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer<AgentOne> {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || {
        let b = e.parts.b;
        let now = Instant::now();
        let a = b.read(|v| views::agent(b, v, &called.caller, e.parts.agents.looks, now, &agent))?;
        Ok(axum::Json(AgentOne { agent: (&a).into() }))
    })
    .await
}

/// The output's positions: read back from an `older`, forward from a `newer` or an `upto`.
const OLDER: &str = "output.older";
const FORWARD: &str = "output";

/// `GET /api/agents/{id}/output?limit=&raw=1` with at most one of `before=` and `after=`, or
/// `row=<seq>&file=<file>&generation=<start>` (R13): a page of the agent's output by the page's one protocol (page.md
/// 21.2 rule 4): the last rows (neither), back from an `older`, or forward from a `newer` or
/// an `upto`; at most 500 rows, and 4 MiB of bodies. `older` and `newer` are there only when
/// more remains that way; `upto` always. `raw=1` adds each row's frame and the `frame` rows
/// (sidecar.md 7); `row=` is one row with its frame, by the source its item carries.
async fn output(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>, Query(q): Params) -> Answer<Output> {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    let of = agent.as_str().to_string();
    let read = match (q.get("before"), q.get("after"), q.get("row")) {
        (None, None, None) => Read::Page(Where::End),
        (Some(p), None, None) => Read::Page(Where::Before(position(p, OLDER, &of)?)),
        (None, Some(p), None) => Read::Page(Where::After(position(p, FORWARD, &of)?)),
        (None, None, Some(r)) => Read::Row(r.parse().map_err(|_| Refusal::invalid("http.bad_row", format!("{r:?} is not a row's seq")))?),
        _ => return Err(Refusal::invalid("http.two_ways", "one read at a time: at most one of `before`, `after` and `row`")),
    };
    let limit = limit(&q, PAGE_ROWS as u32)? as usize;
    let raw = match q.get("raw").map(String::as_str) {
        None | Some("0") => false,
        Some("1") => true,
        Some(r) => return Err(Refusal::invalid("http.bad_raw", format!("`raw=` is 1 or 0, not {r:?}"))),
    };
    blocking(move || {
        let (b, p) = (e.parts.b, &e.parts);
        let a = b.read(|v| output::readable(b, v, &called.caller, &agent))?;
        let owner = |g| b.read(|v| crate::agents::start_machine(b, v, &a, g)?.ok_or_else(output::unavailable));
        let file = q.get("file").map(String::as_str);
        let generation = q.get("generation");
        let specify = || Refusal::invalid("output.specify_source","Specify the file and start for this row.");
        Ok(axum::Json(match read {
            Read::Page(from) => {
                let rows = if raw {
                    let cursor = match &from { Where::End => None, Where::After(at) | Where::Before(at) => at.generation };
                    let latest = p.output.latest_file(&agent, file).map_err(workriver_unit::Fault::from)?;
                    let explicit = generation.map(|s| s.parse::<u32>().map_err(|_| specify())).transpose()?;
                    let g = explicit.or(cursor).or_else(|| latest.as_ref().map(|(_,g)| *g)).unwrap_or(a.generation);
                    let machine = owner(g)?;
                    let wanted = file.map(str::to_owned).or_else(|| latest.filter(|(_,n)| *n == g).map(|(f,_)| f));
                    let ask = Ask::Page { agent:agent.clone(), from, limit, file:wanted };
                    let ReadAnswer::Page { page } = p.agents.ask(&machine, ask, None)? else { return Err(reads::failed().into()) };
                    // One file can cover several starts on the same machine.
                    b.read(|v| {
                        for (at,_) in &page.items {
                            if let Some(g) = at.generation && crate::agents::start_machine(b, v, &a, g)?.as_ref() != Some(&machine) {
                                return Err(output::unavailable())
                            }
                        }
                        Ok(())
                    })?;
                    page
                } else {
                    p.output.page(&agent, &from, limit).map_err(workriver_unit::Fault::from)?
                };
                Output::Page(page(&rows, &of, p.output.stopped(&agent)))
            }
            Read::Row(seq) => {
                let wanted = match (file,generation) {
                    (Some(f),Some(g)) => Some((f,g.parse::<u32>().ok().filter(|n| *n>0).ok_or_else(specify)?)),
                    (None,None) => None,
                    _ => return Err(specify()),
                };
                let sources = if wanted.is_none() {
                    p.output.sources(&agent,seq).map_err(workriver_unit::Fault::from)?
                } else { vec![] };
                if sources.len()>1 { return Err(specify()) }
                let ask = Ask::Row { agent:agent.clone(), seq };
                let g = wanted.map(|(_,g)| g).or_else(|| sources.first().map(|(_,g)| *g)).unwrap_or(a.generation);
                let machine = owner(g)?;
                let ReadAnswer::Row { row } = p.agents.ask(&machine, ask, None)? else { return Err(reads::failed().into()) };
                let Some(item) = row.filter(|(at,i)| at.seq == seq && i.seq() == seq) else {
                    if wanted.is_some() || !sources.is_empty() { return Err(output::unavailable().into()) }
                    return Err(Error::Missing(Why::new("output.no_row", format!("agent {agent}'s output has no row {seq}")).with("seq", &seq)).into())
                };
                let actual = (item.0.file.as_str(),item.0.generation.ok_or_else(output::unavailable)?);
                if wanted.is_some_and(|w| w!=actual) || owner(actual.1)? != machine { return Err(output::unavailable().into()) }
                if sources.first().is_some_and(|(f,g)| (f.as_str(),*g)!=actual) { return Err(specify()) }
                Output::Row(OutputRow { item: (&item).into() })
            }
        }))
    })
    .await
}

/// What `output` reads: a page, or one row with its frame.
enum Read {
    Page(Where),
    Row(u64),
}

/// A position this service gave for `list` of agent `of`, with the row identity and read bounds it holds.
fn position(text: &str, list: &str, of: &str) -> Result<At, Refusal> {
    let [key] = wire::parts::<1>(text, list, of)?;
    serde_json::from_value(key).map_err(|_| wire::bad_position())
}

/// `GET /api/agents/{id}/waiting` (R12, R24 widened): everything that waits for the agent, in
/// the order its sidecar takes it in (page.md 5.3), whole; no place number.
async fn waiting(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer<Items<WaitingItem>> {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || {
        let (b, chat) = (e.parts.b, e.parts.chat);
        let rows = b.read(|v| views::agent::waiting(b, v, chat, &called.caller, &agent))?;
        Ok(axum::Json(Items::of(&rows)))
    })
    .await
}

/// `GET /api/agents/{id}/processes` (R19): its live processes, read from its machine now.
async fn processes(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer<Processes> {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || Ok(axum::Json(Processes::from(&views::machine::of_agent(&e.parts.agents, &called.caller, &agent)?)))).await
}

/// `GET /api/machines/{id}/processes` (R19): its agents' processes and leftovers, its output
/// files' sizes and their total (R13, per agent), its sweeps not final (R24), and the name of
/// each agent it lists; for the user, its git and, of the always-on machine, what the copies of
/// the code take, measured by this read and by nothing else.
async fn machine_processes(State(e): State<Arc<Entry>>, called: Called, Path(machine): Path<String>) -> Answer<MachineProcesses> {
    let machine = id(&machine, MachineId::parse, "machine id")?;
    blocking(move || {
        let m = views::machine::of_machine(&e.parts.agents, &called.caller, &machine)?;
        let copies = m.shows_copies.then(|| e.mirrors.taken());
        Ok(axum::Json(MachineProcesses { copies, ..MachineProcesses::from(&m) }))
    })
    .await
}

/// `GET /api/machines/{id}/load` (R20): its samples of the last hour, oldest first, how often
/// it is read, and why its last reading failed when it did.
async fn load(State(e): State<Arc<Entry>>, called: Called, Path(machine): Path<String>) -> Answer<Load> {
    let machine = id(&machine, MachineId::parse, "machine id")?;
    blocking(move || {
        let (samples, error) = views::machine::load(&e.parts.agents, &called.caller, &machine, &e.load)?;
        Ok(axum::Json(Load { step_seconds: crate::metrics::STEP.as_secs(), samples, error }))
    })
    .await
}

fn page(p: &OutputPage, of: &str, stopped: Option<String>) -> wire::agents::OutputPage {
    let pos = |list: &str, a: &At| wire::position(list, of, json!([a]));
    wire::agents::OutputPage {
        items: p.items.iter().map(OutputItem::from).collect(),
        upto: pos(FORWARD, &p.upto),
        older: p.older.as_ref().map(|a| pos(OLDER, a)),
        newer: p.newer.as_ref().map(|a| pos(FORWARD, a)),
        file_changed: p.file_changed.then_some(true),
        stopped,
    }
}
