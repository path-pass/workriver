//! The agent's local requests.
use std::sync::Arc;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json, Router, body::{Body, to_bytes}, extract::{MatchedPath, Path, Request, State},
    http::{Method, StatusCode as S, Uri, header}, routing::{get,post}};
use serde_json::Value;
use crate::{access::Secret, machine::{Machine, command::Unkept, files::{self, Failed}}, store::machine::Command};

pub(super) fn agent(m: Arc<Machine>) -> Router {
    let reads = super::queries().fold(Router::new(), |r,(path,_)| r.route(path,get(query)));
    super::operations().fold(reads, |r,(path,_)| r.route(path,post(keep)))
        .route(super::outputs::FILE,get(file)).route(super::files::FILE,get(file))
        .route_layer(axum::middleware::map_request_with_state(m.clone(),still_here))
        .route("/api/kept",get(numbers))
        .route("/api/kept/{seq}",get(kept))
        .route_layer(axum::middleware::map_request(checked))
        .layer(axum::extract::DefaultBodyLimit::disable()).with_state(m)
}

async fn checked(mut req: Request) -> Result<Request,S> {
    let h = req.headers();
    let token = super::sidecar::bearer(h).ok_or(S::UNAUTHORIZED)?;
    let mut hosts = h.get_all(header::HOST).iter();
    let local = hosts.next().and_then(|v| v.to_str().ok()).is_some_and(super::answer::loopback);
    if !local || hosts.next().is_some() || req.uri().authority().is_some() { return Err(S::BAD_REQUEST) }
    match *req.method() {
        Method::POST if req.uri().query().is_none() => {}
        Method::GET if !h.contains_key(header::TRANSFER_ENCODING)
            && h.get_all(header::CONTENT_LENGTH).iter().all(|n| n.as_bytes().iter().all(|&b| b == b'0')) => {}
        _ => return Err(S::BAD_REQUEST),
    }
    req.extensions_mut().insert(token);
    Ok(req)
}

/// What was kept before can still be read. Nothing more is kept or asked.
async fn still_here(State(m): State<Arc<Machine>>, req: Request) -> Result<Request,super::answer::Refusal> {
    if m.is_removed() { return Err(gone()) }
    Ok(req)
}

fn gone() -> super::answer::Refusal {
    super::answer::Refusal::new(S::GONE,"invalid","projects.machine_removed",crate::projects::REMOVED)
}

fn storage(error: String) -> S { tracing::warn!(%error, "cannot access the local command record"); S::SERVICE_UNAVAILABLE }

async fn numbers(State(m): State<Arc<Machine>>, Extension(token): Extension<Secret>) -> Result<Json<Vec<(i64,String)>>,S> {
    tokio::task::spawn_blocking(move || {
        m.sidecars.sender(&token,|a,_| m.sidecars.record()?.numbers(a))
            .ok_or(S::UNAUTHORIZED)?.map(Json).map_err(storage)
    }).await.map_err(|_| S::INTERNAL_SERVER_ERROR)?
}

async fn kept(State(m): State<Arc<Machine>>, Path(seq): Path<i64>, Extension(token): Extension<Secret>) -> Result<Response,S> {
    tokio::task::spawn_blocking(move || {
        let Some(mut row) = m.sidecars.sender(&token,|a,_| m.sidecars.record()?.kept(a,seq))
            .ok_or(S::UNAUTHORIZED)?.map_err(storage)? else {
            return Ok(super::answer::Refusal::new(S::NOT_FOUND,"not_found","kept.unknown",
                format!("no command {seq} of yours is kept on this machine")).into_response())
        };
        if row["outcome"].is_null() && let Some(reason) = m.blocked() { row["blocked"] = Value::String(reason); }
        Ok(Json(row).into_response())
    }).await.map_err(|_| S::INTERNAL_SERVER_ERROR)?
}

async fn keep(State(m): State<Arc<Machine>>, route: MatchedPath, Extension(token): Extension<Secret>, req: Request) -> axum::response::Result<Json<Value>> {
    m.sidecars.sender(&token, |_,_| ()).ok_or(S::UNAUTHORIZED)?;
    let (head,body) = req.into_parts();
    let path = head.uri.path().to_owned();
    if let Some((prefix,_)) = route.as_str().split_once("{id}") {
        let id = path[prefix.len()..].split('/').next().ok_or(S::BAD_REQUEST)?;
        crate::ids::canonical_id("target",id).map_err(|_| S::BAD_REQUEST)?;
    }
    let mut media = head.headers.get_all(header::CONTENT_TYPE).iter();
    let content_type = media.next().map(|v| v.to_str().map(str::to_owned)).transpose().map_err(|_| S::BAD_REQUEST)?;
    if media.next().is_some() { return Err(S::BAD_REQUEST.into()) }
    let (max,within) = super::answer::command_budget(&path);
    let bytes = tokio::time::timeout(within,to_bytes(body,max)).await.map_err(|_| S::REQUEST_TIMEOUT)?
        .map_err(|_| S::PAYLOAD_TOO_LARGE)?;
    #[cfg(feature = "stand-in")]
    if let Some(at) = m.sidecars.gates().output { at("body-received"); }
    let filenames = if let Some(part) = super::answer::files_part(&path) {
        super::chat::filenames(part, Request::from_parts(head,Body::from(bytes.clone()))).await.map_err(|e| e.status())?
    } else { vec![] };
    let receipt = tokio::task::spawn_blocking(move || {
        m.sidecars.sender(&token, |a,g| m.keep(&Command {
            agent:a.clone(), generation:g, operation:route.as_str().to_owned(), method:"POST".into(),
            path, content_type, filenames, body:bytes.to_vec(),
        })).ok_or(S::UNAUTHORIZED.into_response())?.map_err(|e| match e {
            Unkept::Removed => gone().into_response(),
            Unkept::Storage(why) => storage(why).into_response(),
        })
    }).await.map_err(|_| S::INTERNAL_SERVER_ERROR)??;
    Ok(Json(receipt.answer().await))
}

async fn query(State(m): State<Arc<Machine>>, Extension(token): Extension<Secret>, uri: Uri) -> Result<Response,S> {
    let mut link = m.link.subscribe();
    if link.borrow_and_update().is_none() { return Err(S::SERVICE_UNAVAILABLE) }
    m.sidecars.sender(&token, |_,_| ()).ok_or(S::UNAUTHORIZED)?;
    tokio::select! {
        biased;
        _ = link.changed() => Err(S::SERVICE_UNAVAILABLE),
        answer = crate::link::client::query(&m.socket,&uri,&token) => answer.map_err(|_| S::BAD_GATEWAY),
    }
}

/// The path of the agent's own copy, never the bytes.
async fn file(State(m): State<Arc<Machine>>, Extension(token): Extension<Secret>, uri: Uri) -> axum::response::Result<Json<Value>> {
    let mut link = m.link.subscribe();
    if link.borrow_and_update().is_none() { return Err(S::SERVICE_UNAVAILABLE.into()) }
    let agent = m.sidecars.sender(&token, |a,_| a.clone()).ok_or(S::UNAUTHORIZED)?;
    let got = tokio::select! {
        biased;
        _ = link.changed() => Err(Failed::Cut(anyhow::anyhow!("the link ended"))),
        got = files::fetch(&m.socket,&m.data,&agent,&uri,&token) => got,
    };
    let failed = |status, code, why: String| super::answer::Refusal::new(status,"unavailable",code,why).into_response();
    match got {
        Ok(path) => Ok(Json(serde_json::json!({"path":path.to_string_lossy()}))),
        Err(Failed::Answer(answer)) => Err(answer.into()),
        Err(Failed::Cut(error)) => {
            tracing::warn!(%error, %agent, "a file did not arrive");
            Err(failed(S::BAD_GATEWAY,"files.cut","the file did not arrive whole".into()).into())
        }
        Err(Failed::Kept(error)) => {
            tracing::warn!(%error, %agent, "a file cannot be kept");
            Err(failed(S::SERVICE_UNAVAILABLE,"files.not_kept",format!("this machine cannot keep the file: {error}")).into())
        }
    }
}
