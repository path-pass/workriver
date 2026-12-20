//! A complete command received from the machine service (services.md 7).
//! Only this entry builds the request extension. Nothing from the outer
//! request's headers except the content type reaches the business router.
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use axum::{Json, body::{Body, Bytes, to_bytes}, extract::{Request, State},
    http::{StatusCode as S, header::CONTENT_TYPE}, response::{IntoResponse, Response}};
use hyper::service::Service;
use hyper_util::service::TowerToHyperService;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use workriver_unit::{Backend, Fault};

use super::{Server, header};
use crate::{access, agents, projects, ids::{AgentId, MachineId, canonical_id},
    http::answer::{Refusal, POST_ROUTE, POST_BUDGET, BODY_MOST, BODY_WITHIN},
    node::Parts, store::{Sqlite, Unit, View}};

#[derive(Deserialize)]
struct Head {
    machine: String, table: String, seq: i64, mark: String, agent: String, generation: u32,
    kept: bool, method: String, path: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Recorded(Value),
    Refused { reason: String, notified: bool },
}

// No decision. A failed read is never an absent position or a business refusal.
#[derive(Clone)]
enum Stop {
    Wait,
    Identity(&'static str),
    Late(String),
    Order(String),
}

impl From<Fault> for Stop {
    fn from(_: Fault) -> Self { Self::Wait }
}

pub(crate) struct Kept {
    head: Head,
    pub(crate) agent: AgentId,
    // Published only *after* the business transaction returns. The subsequent
    // page read and even a lost handler cannot change the committed answer.
    result: OnceLock<Result<Decision, Stop>>,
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
    if h.seq <= 0 || h.generation == 0 || canonical_id("table", &h.table).is_err() || canonical_id("mark", &h.mark).is_err() {
        return S::BAD_REQUEST.into_response()
    }
    if &machine != parts.me { return (S::UNAUTHORIZED,"wrong machine").into_response() }
    let media = req.headers().get(CONTENT_TYPE).cloned();
    let (max, within) = if h.path == POST_ROUTE { POST_BUDGET } else { (BODY_MOST, BODY_WITHIN) };
    let Ok(Ok(body)) = tokio::time::timeout(within, to_bytes(req.into_body(), max)).await
        else { return S::BAD_REQUEST.into_response() };

    // Once complete, losing the socket can only lose the answer.
    let task = tokio::spawn(async move {
        let k = Arc::new(Kept { head: h, agent, result: OnceLock::new(), #[cfg(feature = "stand-in")] server: server.clone() });
        let seq = k.head.seq;
        let response = match k.handle(parts, router, media, body).await {
            Ok(answer) => {
                let mut reply = json!({"seq":seq,"mark":k.head.mark});
                match answer {
                    Decision::Recorded(value) => reply["recorded"] = value,
                    Decision::Refused { reason, .. } => reply["refused"] = Value::String(reason),
                }
                Json(reply).into_response()
            }
            Err(Stop::Wait) => (S::SERVICE_UNAVAILABLE, "not ready").into_response(),
            Err(Stop::Identity(why)) => (S::UNAUTHORIZED, why).into_response(),
            Err(Stop::Late(reason)) => (S::CONFLICT, reason).into_response(),
            Err(Stop::Order(reason)) => {
                server.refused.lock().unwrap().insert(machine, super::Refusal { at: SystemTime::now(), reason: reason.clone() });
                (S::CONFLICT, reason).into_response()
            }
        };
        #[cfg(feature = "stand-in")]
        command_at(&server, seq, "end", response.status().as_u16());
        response
    });
    task.await.unwrap_or_else(|_| S::SERVICE_UNAVAILABLE.into_response())
}

impl Kept {
    fn check(&self, p: Parts, v: &View<'_>) -> Result<(agents::Agent, Option<Decision>), Stop> {
        let h = &self.head;
        let m = projects::machine(p.b, v, p.me)?.filter(|m| m.state == projects::MachineState::Active)
            .ok_or(Stop::Identity("unknown or removed machine"))?;
        if m.command_table.ok_or(Stop::Wait)? != h.table { return Err(Stop::Identity("wrong command table")) }
        let a = agents::agent(p.b, v, &self.agent)?.filter(|a| a.machine.as_ref() == Some(p.me))
            .ok_or(Stop::Identity("agent does not belong to this machine"))?;
        let (last, mark, answer) = projects::last_command(p.b, v, p.me)?;
        let seq = h.seq;
        if seq < last { return Err(Stop::Late(format!("command {seq} is older than {last}"))) }
        if seq == last {
            if mark.as_ref() != Some(&h.mark) { return Err(Stop::Order(format!("another mark for command {seq}"))) }
            let original = serde_json::from_str(&answer.ok_or(Stop::Wait)?).map_err(|_| Stop::Wait)?;
            return Ok((a, Some(original)))
        }
        if seq != last + 1 { return Err(Stop::Order(format!("command gap from {last} to {seq}"))) }
        Ok((a, None))
    }

    fn save(&self, p: Parts, u: &mut Unit<'_>, answer: &Decision) -> Result<(), Fault> {
        let body = serde_json::to_string(answer).expect("a command decision contains only JSON values");
        projects::record_command(p.b, u, p.me, self.head.seq, &self.head.mark, &body)
    }

    /// The business result is the closure's return value, before the page read.
    pub(crate) fn write<T: Serialize>(&self, p: Parts,
        f: impl Fn(&mut Unit<'_>) -> Result<T, access::Error>) -> Result<T, Refusal> {
        let written = p.b.write(|u| {
            match self.check(p, Sqlite::view(u)) {
                Err(stop) => return Ok((None, Err(stop))),
                Ok((_, Some(_))) => return Err(access::Error::Invalid("already decided".into())),
                Ok((a, None)) if a.state == agents::AgentState::Closed =>
                    return Err(access::Error::NotAuthenticated("the agent is closed".into())),
                Ok(_) => {}
            }
            let value = f(u)?;
            #[cfg(feature = "stand-in")]
            command_at(&self.server, self.head.seq, "posted", 0);
            let answer = Decision::Recorded(serde_json::to_value(&value).expect("a post returns a message id"));
            self.save(p, u, &answer)?;
            Ok((Some(value), Ok(answer)))
        });
        // A pause refused entry to the writer. Even if lifted immediately,
        // it says nothing about whether the command itself can be applied.
        if let Err(access::Error::Fault(f)) = &written && f.reason().is_some() {
            let _ = self.result.set(Err(Stop::Wait));
        }
        let (value, answer) = written?;
        let _ = self.result.set(answer);
        #[cfg(feature = "stand-in")]
        if value.is_some() { command_at(&self.server, self.head.seq, "committed", 0) }
        value.ok_or_else(|| Refusal::invalid("command.stopped","command stopped"))
    }

    // Also used when another copy won the race. Only a new refusal or
    // the first notice for a previous refusal needs to change a row.
    fn finish(&self, p: Parts, reason: Option<&str>) -> Result<Decision, Stop> {
        p.b.write(|u| {
            let (a, previous) = self.check(p, Sqlite::view(u))?;
            let fresh = previous.is_none();
            let mut answer = match previous {
                Some(d) => d,
                None => Decision::Refused { reason: reason.ok_or(Stop::Wait)?.into(), notified: false },
            };
            if let Decision::Refused { notified, .. } = &mut answer
                && self.head.kept && !*notified {
                p.agents.refused_command(u, &a, self.head.seq).map_err(|_| Stop::Wait)?;
                *notified = true;
            } else if !fresh {
                return Ok(answer)
            }
            self.save(p, u, &answer)?;
            Ok(answer)
        })
    }

    async fn handle(self: &Arc<Self>, p: Parts, router: axum::Router,
        media: Option<axum::http::HeaderValue>, body: Bytes) -> Result<Decision, Stop> {
        let k = self.clone();
        let next = tokio::task::spawn_blocking(move || {
            let next = p.b.read(|v| k.check(p, v).map(|(_, d)| d.is_none()))?;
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
                let Ok(req) = req.body(Body::from(body)) else { return "invalid command request".to_owned() };
                let response = TowerToHyperService::new(router).call(req).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(), BODY_MOST).await.ok();
                let value = bytes.and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                #[cfg(feature = "stand-in")]
                if value.as_ref().is_some_and(|v| v.get("not_read").is_some()) {
                    command_at(&k.server, k.head.seq, "not_read", 0);
                }
                value.and_then(|v| v["refused"]["message"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| format!("command was not applied: {status}"))
            }).await.unwrap_or_else(|_| "command handler stopped".into());
            #[cfg(feature = "stand-in")]
            command_at(&self.server, self.head.seq, "handled", 0);
            if let Some(result) = self.result.get() { return result.clone() }
            Some(reason)
        } else { None };
        let k = self.clone();
        tokio::task::spawn_blocking(move || {
            #[cfg(feature = "stand-in")]
            command_at(&k.server, k.head.seq, "settling", 0);
            k.finish(p, reason.as_deref())
        }).await.map_err(|_| Stop::Wait)?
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
