//! Agents (page.md 14.1, 21.2): `agents` and `agents/{id}`, R12's row and what it gives,
//! with what the agent's last close found as R19's part and the user's stops and closes as
//! R24's (rule 1); an agent's output in pages (R13); what waits for it (R24); its processes,
//! and a machine's with its output files and its sweeps not final (R19, R13, R24); a
//! machine's load (R20).

use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use serde_json::json;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::{Params, limit};
use super::wire::{self, id};
use crate::agents::output::{self, At, OutputPage, Where};
use crate::agents;
use crate::ids::{AgentId, IntentId, MachineId, ProjectId};
use crate::access::{Error, Why};
use crate::views;
use workriver_sidecar::file::{Item, PAGE_ROWS};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/agents", get(list)).route("/api/agents/{id}", get(one)).route("/api/agents/{id}/output", get(output)).route("/api/agents/{id}/waiting", get(waiting))
        .route("/api/agents/{id}/processes", get(processes))
        .route("/api/machines/{id}/processes", get(machine_processes))
        .route("/api/machines/{id}/load", get(load))
}

/// `GET /api/agents?project=&intent=&state=live|closed` (R12): a project's agents, or an
/// intent's, the live ones or the closed ones (read apart, page.md 14.1), whole, in the order
/// they were made.
async fn list(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer {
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
        Ok(axum::Json(json!({"items": all.iter().map(wire::agent_parts).collect::<Vec<_>>()})))
    })
    .await
}

/// `GET /api/agents/{id}` (R12; R19's part).
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || {
        let b = e.parts.b;
        let now = Instant::now();
        let a = b.read(|v| views::agent(b, v, &called.caller, e.parts.agents.looks, now, &agent))?;
        Ok(axum::Json(json!({"agent": wire::agent_parts(&a)})))
    })
    .await
}

/// The output's positions: read back from an `older`, forward from a `newer` or an `upto`.
const OLDER: &str = "output.older";
const FORWARD: &str = "output";

/// `GET /api/agents/{id}/output?limit=&raw=1` with at most one of `before=` and `after=`, or
/// `row=<seq>` alone (R13): a page of the agent's output by the page's one protocol (page.md
/// 21.2 rule 4): the last rows (neither), back from an `older`, or forward from a `newer` or
/// an `upto`; at most 500 rows, and 4 MiB of bodies. `older` and `newer` are there only when
/// more remains that way; `upto` always. `raw=1` adds each row's frame and the `frame` rows
/// (sidecar.md 7); `row=` is one row with its frame, by the `seq` its item carries.
async fn output(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>, Query(q): Params) -> Answer {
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
        b.read(|v| output::readable(b, v, &called.caller, p.me, &agent))?;
        Ok(axum::Json(match read {
            Read::Page(from) => page_json(&output::page(p.data, &agent, &from, limit, raw)?, &of),
            Read::Row(seq) => {
                let item = output::row(p.data, &agent, seq)?.ok_or_else(|| Refusal::from(Error::Missing(Why::new("output.no_row", format!("agent {agent}'s output has no row {seq}")).with("seq", &seq))))?;
                json!({"item": item_json(&item)})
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

/// A position this service gave for `list` of agent `of`, as the file and `seq` it holds.
fn position(text: &str, list: &str, of: &str) -> Result<At, Refusal> {
    let [file, seq] = wire::parts::<2>(text, list, of)?;
    Ok(At { file: wire::text(&file)?.to_string(), seq: u64::try_from(wire::int(&seq)?).map_err(|_| wire::bad_position())? })
}

/// `GET /api/agents/{id}/waiting` (R12, R24 widened): everything that waits for the agent, in
/// the order its sidecar takes it in (page.md 5.3), whole; no place number.
async fn waiting(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || {
        let (b, chat) = (e.parts.b, e.parts.chat);
        let rows = b.read(|v| views::agent::waiting(b, v, chat, &called.caller, &agent))?;
        let items: Vec<_> = rows
            .iter()
            .map(|w| {
                let d = &w.row.row;
                json!({
                    "id": d.thing.as_str(), "kind": d.kind.code(), "sender": w.sender, "state": d.state.code(),
                    "message": w.message.as_ref().map(|m| m.as_str()), "first_line": w.first_line,
                    "generation": d.generation, "turn": d.turn, "created_at": w.row.created_at, "begun_at": w.row.begun_at,
                    "take_back": w.take_back.map(|t| wire::word(&t)),
                })
            })
            .collect();
        Ok(axum::Json(json!({"items": items})))
    })
    .await
}

/// `GET /api/agents/{id}/processes` (R19): its live processes, read from its machine now.
async fn processes(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || Ok(axum::Json(listing(&views::machine::of_agent(&e.parts.agents, &called.caller, &agent)?)))).await
}

/// `GET /api/machines/{id}/processes` (R19): its agents' processes and leftovers, its output
/// files' sizes and their total (R13, per agent), its sweeps not final (R24), and the name of
/// each agent it lists.
async fn machine_processes(State(e): State<Arc<Entry>>, called: Called, Path(machine): Path<String>) -> Answer {
    let machine = id(&machine, MachineId::parse, "machine id")?;
    blocking(move || {
        let m = views::machine::of_machine(&e.parts.agents, &called.caller, &machine)?;
        let mut out = listing(&m.listing);
        out["files"] = m.files.iter().map(|(a, size)| json!({"agent": a.as_str(), "size": size})).collect();
        out["total"] = json!(m.files.iter().map(|(_, size)| size).sum::<u64>());
        out["names"] = m.names.iter().map(|(a, name)| (a.as_str().to_string(), json!(name))).collect::<serde_json::Map<_, _>>().into();
        if let Some(sweeps) = &m.sweeps {
            out["sweeps"] = sweeps.iter().map(wire::sweep).collect();
        }
        Ok(axum::Json(out))
    })
    .await
}

/// `GET /api/machines/{id}/load` (R20): its samples of the last hour, oldest first, how often
/// it is read, and why its last reading failed when it did.
async fn load(State(e): State<Arc<Entry>>, called: Called, Path(machine): Path<String>) -> Answer {
    let machine = id(&machine, MachineId::parse, "machine id")?;
    blocking(move || {
        let (samples, error) = views::machine::load(e.parts.b, &called.caller, e.parts.me, &machine, &e.load)?;
        Ok(axum::Json(json!({"step_seconds": crate::metrics::STEP.as_secs(), "samples": samples, "error": error})))
    })
    .await
}

/// A list of processes: each entry whole, as a sweep takes it back (inputs.md 2.4), whether the
/// read was complete, and for the user what it could not read.
fn listing(l: &views::machine::Shown) -> serde_json::Value {
    let mut o = json!({"items": l.entries.iter().map(agents::Listed::value).collect::<Vec<_>>(), "complete": l.complete});
    if let Some(lines) = &l.incomplete {
        o["incomplete"] = json!(lines);
    }
    o
}

fn page_json(p: &OutputPage, of: &str) -> serde_json::Value {
    let pos = |list: &str, a: &At| wire::position(list, of, json!([a.file, a.seq]));
    let mut o = json!({"items": p.items.iter().map(item_json).collect::<Vec<_>>(), "upto": pos(FORWARD, &p.upto)});
    if let Some(a) = &p.older {
        o["older"] = json!(pos(OLDER, a));
    }
    if let Some(a) = &p.newer {
        o["newer"] = json!(pos(FORWARD, a));
    }
    if p.file_changed {
        o["file_changed"] = json!(true);
    }
    o
}

/// A row as the page draws it; its frame as text when asked (page.md 5.3: "shown as text").
fn item_json(i: &Item) -> serde_json::Value {
    match i {
        Item::Row(r) => {
            let mut o = json!({"seq": r.seq, "generation": r.generation, "turn": r.turn, "kind": r.kind, "at": r.at, "body": r.body});
            if let Some(raw) = &r.raw {
                o["raw"] = json!(String::from_utf8_lossy(raw));
            }
            o
        }
        Item::Large { seq, generation, turn, kind, at, body, raw } => json!({"seq": seq, "generation": generation, "turn": turn, "kind": kind, "at": at, "large": {"body": body, "raw": raw}}),
        Item::Unreadable { seq } => json!({"seq": seq, "unreadable": true}),
    }
}
