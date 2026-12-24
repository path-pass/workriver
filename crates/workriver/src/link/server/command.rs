//! A complete command received from the machine service (services.md 7).
//! Only this entry builds the request extension. Nothing from the outer
//! request's headers except the content type reaches the business router.
use std::sync::{Arc, OnceLock};

use axum::{Json, body::{Body, Bytes, to_bytes}, extract::{Request, State},
    http::{StatusCode as S, header::CONTENT_TYPE}, response::{IntoResponse, Response}};
use hyper::service::Service;
use hyper_util::service::TowerToHyperService;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workriver_unit::{Backend, Fault};

use super::{Server, header};
use crate::{access, agents, projects, ids::{AgentId, MachineId, canonical_id},
    http::answer::{BODY_MOST, command_budget},
    node::Parts, store::{Sqlite, Unit, View}};

#[derive(Deserialize)]
struct Head {
    machine: String, table: String, seq: i64, mark: String, agent: String, generation: u32,
    kept: bool, method: String, path: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Decision<T = Value> {
    Recorded(T),
    Refused { reason: String, notified: bool },
}

// No decision. A failed read is never an absent position or a business refusal.
#[derive(Clone)]
enum Stop {
    Wait,
    Malformed,
    Identity(&'static str),
    Removed,
    Late(String),
    Order(access::Why),
}

impl From<Fault> for Stop {
    fn from(_: Fault) -> Self { Self::Wait }
}

pub(crate) struct Kept {
    parts: Parts,
    head: Head,
    machine: MachineId,
    agent: AgentId,
    // Published only *after* the business transaction returns. The subsequent
    // page read and even a lost handler cannot change the committed answer.
    result: OnceLock<Decision>,
    #[cfg(feature = "stand-in")]
    server: Arc<Server>,
}

pub(super) async fn receive(State(server): State<Arc<Server>>, req: Request) -> Response {
    let Some(&(parts, _)) = server.data.get() else { return S::SERVICE_UNAVAILABLE.into_response() };
    let Some(router) = server.commands.get().cloned() else { return S::SERVICE_UNAVAILABLE.into_response() };
    let Some(h) = header(req.headers(), "x-workriver-command").and_then(|s| serde_json::from_str::<Head>(s).ok())
        else { return S::BAD_REQUEST.into_response() };
    let (Ok(machine), Ok(agent)) = (MachineId::parse(&h.machine), AgentId::parse(&h.agent))
        else { return S::BAD_REQUEST.into_response() };
    let media = req.headers().get(CONTENT_TYPE).cloned();
    let (max, within) = command_budget(&h.path);
    let body = req.into_body();
    #[cfg(feature = "stand-in")]
    let body = if server.gates.command_test.get().is_some() {
        use futures_util::StreamExt;
        let watch = server.clone();
        let mut bytes = 0;
        Body::from_stream(body.into_data_stream().inspect(move |chunk| {
            if let Ok(b) = chunk {
                bytes += b.len();
                if let Ok(n) = u16::try_from(bytes) { command_at(&watch,h.seq,"body",n); }
            }
        }))
    } else { body };
    let Ok(Ok(body)) = tokio::time::timeout(within, to_bytes(body, max)).await
        else { return S::BAD_REQUEST.into_response() };

    // Once complete, losing the socket can only lose the answer.
    let task = tokio::spawn(async move {
        let k = Arc::new(Kept { parts, machine: machine.clone(), head: h, agent, result: OnceLock::new(), #[cfg(feature = "stand-in")] server: server.clone() });
        let seq = k.head.seq;
        let response = match k.handle(router, media, body).await {
            Ok(answer) => {
                let mut reply = json!({"seq":seq,"mark":k.head.mark});
                match answer {
                    Decision::Recorded(value) => reply["recorded"] = value,
                    Decision::Refused { reason, .. } => reply["refused"] = Value::String(reason),
                }
                Json(reply).into_response()
            }
            Err(Stop::Wait) => (S::SERVICE_UNAVAILABLE, "not ready").into_response(),
            Err(Stop::Malformed) => S::BAD_REQUEST.into_response(),
            Err(Stop::Identity(why)) => (S::UNAUTHORIZED, why).into_response(),
            Err(Stop::Removed) => super::gone(),
            Err(Stop::Late(reason)) => (S::CONFLICT, reason).into_response(),
            Err(Stop::Order(reason)) => {
                let text = reason.to_string();
                server.note(&server.command_refused, machine, reason);
                (S::CONFLICT, text).into_response()
            }
        };
        #[cfg(feature = "stand-in")]
        command_at(&server, seq, "end", response.status().as_u16());
        response
    });
    task.await.unwrap_or_else(|_| S::SERVICE_UNAVAILABLE.into_response())
}

impl Kept {
    fn check(&self, v: &View<'_>) -> Result<(agents::Agent, Option<Decision>), Stop> {
        let p = self.parts;
        let h = &self.head;
        let m = projects::machine(p.b, v, &self.machine)?.ok_or(Stop::Identity("unknown machine"))?;
        if m.state == projects::MachineState::Removed { return Err(Stop::Removed) }
        if h.seq <= 0 || h.generation == 0 || canonical_id("table", &h.table).is_err() || canonical_id("mark", &h.mark).is_err() {
            return Err(Stop::Malformed)
        }
        let a = agents::agent(p.b, v, &self.agent)?
            .ok_or(Stop::Identity("agent does not belong to this machine"))?;
        // A restart ends tokens for new requests. It does not cancel
        // commands this machine kept for an earlier start (services.md 7).
        if agents::start_machine(p.b, v, &a, h.generation)?.as_ref() != Some(&self.machine) { return Err(Stop::Identity("unknown agent start")) }
        if m.command_table.ok_or(Stop::Wait)? != h.table { return Err(Stop::Identity("wrong command table")) }
        let (last, mark, answer) = projects::last_command(p.b, v, &self.machine)?;
        let seq = h.seq;
        if seq < last { return Err(Stop::Late(format!("command {seq} is older than {last}"))) }
        if seq == last {
            if mark.as_ref() != Some(&h.mark) { return Err(Stop::Order(access::Why::new("link.command_mark", format!("another mark for command {seq}")).with("n", &seq))) }
            let original = serde_json::from_str(&answer.ok_or(Stop::Wait)?).map_err(|_| Stop::Wait)?;
            return Ok((a, Some(original)))
        }
        if seq != last + 1 { return Err(Stop::Order(access::Why::new("link.command_gap", format!("command gap from {last} to {seq}")).with("last", &last).with("n", &seq))) }
        Ok((a, None))
    }

    fn save(&self, u: &mut Unit<'_>, answer: &Decision<impl Serialize>) -> Result<(), Fault> {
        let body = serde_json::to_string(answer).expect("a command decision contains only JSON values");
        projects::record_command(self.parts.b, u, &self.machine, self.head.seq, &self.head.mark, &body)
    }

    // Also used when another copy won the race. Only a new refusal or
    // the first notice for a previous refusal needs to change a row.
    fn finish(&self, reason: Option<&str>) -> Result<Decision, Stop> {
        self.parts.b.write(|u| {
            let (a, previous) = self.check(Sqlite::view(u))?;
            let fresh = previous.is_none();
            let mut answer = match previous {
                Some(d) => d,
                None => Decision::Refused { reason: reason.ok_or(Stop::Wait)?.into(), notified: false },
            };
            if let Decision::Refused { notified, .. } = &mut answer
                && self.head.kept && !*notified {
                self.parts.agents.refused_command(u, &a, &self.machine, self.head.seq).map_err(|_| Stop::Wait)?;
                *notified = true;
            } else if !fresh {
                return Ok(answer)
            }
            self.save(u, &answer)?;
            Ok(answer)
        })
    }

    async fn handle(self: &Arc<Self>, router: axum::Router,
        media: Option<axum::http::HeaderValue>, body: Bytes) -> Result<Decision, Stop> {
        let k = self.clone();
        let next = tokio::task::spawn_blocking(move || {
            let next = k.parts.b.read(|v| k.check(v).map(|(_, d)| d.is_none()))?;
            #[cfg(feature = "stand-in")]
            if next { command_at(&k.server, k.head.seq, "ready", 0) }
            Ok::<_, Stop>(next)
        }).await.map_err(|_| Stop::Wait)??;
        let reason = if next {
            let k = self.clone();
            let reason = tokio::spawn(async move {
                let mut req = Request::builder().method(k.head.method.as_str()).uri(&k.head.path)
                    .header("host","localhost").extension(k.clone());
                if let Some(media) = media { req = req.header(CONTENT_TYPE, media) }
                let Ok(req) = req.body(Body::from(body)) else { return Some("invalid command request".to_owned()) };
                let response = TowerToHyperService::new(router).call(req).await.unwrap();
                let status = response.status();
                // A fault that may pass says nothing about the command itself.
                if status == S::SERVICE_UNAVAILABLE { return None }
                let bytes = to_bytes(response.into_body(), BODY_MOST).await.ok();
                let value = bytes.and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                #[cfg(feature = "stand-in")]
                if value.as_ref().is_some_and(|v| v.get("not_read").is_some()) {
                    command_at(&k.server, k.head.seq, "not_read", 0);
                }
                Some(value.and_then(|v| v["refused"]["message"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| format!("command was not applied: {status}")))
            }).await.unwrap_or_else(|_| Some("command handler stopped".into()));
            #[cfg(feature = "stand-in")]
            command_at(&self.server, self.head.seq, "handled", 0);
            if let Some(result) = self.result.get() { return Ok(result.clone()) }
            Some(reason.ok_or(Stop::Wait)?)
        } else { None };
        let k = self.clone();
        tokio::task::spawn_blocking(move || {
            #[cfg(feature = "stand-in")]
            command_at(&k.server, k.head.seq, "settling", 0);
            k.finish(reason.as_deref())
        }).await.map_err(|_| Stop::Wait)?
    }
}

impl access::Command<Sqlite> for Kept {
    fn agent(&self) -> &AgentId { &self.agent }

    fn begin(&self, view: &View<'_>) -> Result<(), access::Error> {
        match self.check(view) {
            Ok((_, None)) => Ok(()),
            Err(Stop::Wait) => Err(Fault::new(workriver_unit::FaultKind::Unavailable, "command position unavailable").into()),
            // End the handler without running the business closure. Settlement
            // checks again and gives the earlier decision or the outer error.
            _ => Err(access::Error::Invalid("command is not next".into())),
        }
    }

    fn record(&self, u: &mut Unit<'_>, result: &Value) -> Result<(), Fault> {
        #[cfg(feature = "stand-in")]
        command_at(&self.server, self.head.seq, "posted", 0);
        self.save(u, &Decision::Recorded(result))?;
        #[cfg(test)]
        if let Some(f) = self.server.gates.after_command_save.get() { f(u) }
        Ok(())
    }

    fn committed(&self, result: Value) {
        let _ = self.result.set(Decision::Recorded(result));
        #[cfg(feature = "stand-in")]
        command_at(&self.server, self.head.seq, "committed", 0);
    }
}

#[cfg(feature = "stand-in")]
#[inline(never)]
fn command_at(server: &Server, seq: i64, stage: &'static str, status: u16) {
    if let Some(f) = server.gates.command_test.get() {
        tracing::trace!(seq, stage, "kept command test point");
        f(seq, stage, status)
    }
}

// A cut test distinguishes a cancelled first copy from one that committed
// without its caller. The resend stays outside the service until then.
#[cfg(all(test, feature = "stand-in"))]
impl Drop for Kept {
    fn drop(&mut self) { command_at(&self.server,self.head.seq,"released",0); }
}
