//! The agent's local requests. The listener changes only at the CLI cutover.
use std::sync::Arc;
use axum::{Router, extract::State, http::{HeaderMap,header}, routing::get};
use super::sidecar::bearer;
use crate::machine::Machine;
use axum::{Json, body::{Body, to_bytes}, extract::{MatchedPath, Path, Request}, http::StatusCode as S, routing::post};
use serde_json::Value;
use crate::store::machine::Command;

// Built separately until the agent port moves to the machine.
pub fn agent(m: Arc<Machine>) -> Router {
    let reads = super::queries().fold(Router::new(), |r,(path,_)| r.route(path,get(query)));
    super::operations().fold(reads, |r,(path,_)| r.route(path,post(keep)))
        .route("/api/kept/{seq}",get(kept))
        .layer(axum::extract::DefaultBodyLimit::disable()).with_state(m)
}

async fn kept(State(m): State<Arc<Machine>>, Path(seq): Path<i64>, headers: HeaderMap) -> Result<Json<Value>,S> {
    let token = bearer(&headers).ok_or(S::UNAUTHORIZED)?;
    tokio::task::spawn_blocking(move || {
        let row = m.sidecars.sender(&token,|a,_| m.sidecars.record()?.kept(a,seq))
            .ok_or(S::UNAUTHORIZED)?.map_err(|_| S::SERVICE_UNAVAILABLE)?;
        let mut row = row.ok_or(S::NOT_FOUND)?;
        if row["outcome"].is_null() && let Some(reason) = m.blocked() {
            row["blocked"] = Value::String(reason);
        }
        Ok(Json(row))
    }).await.map_err(|_| S::INTERNAL_SERVER_ERROR)?
}

async fn keep(State(m): State<Arc<Machine>>, route: MatchedPath, req: Request) -> Result<Json<Value>,S> {
    let token = bearer(req.headers()).ok_or(S::UNAUTHORIZED)?;
    m.sidecars.sender(&token, |_,_| ()).ok_or(S::UNAUTHORIZED)?;
    let (head,body) = req.into_parts();
    if head.uri.query().is_some() || head.uri.authority().is_some() { return Err(S::BAD_REQUEST) }
    let path = head.uri.path().to_owned();
    if let Some((prefix,_)) = route.as_str().split_once("{id}") {
        let id = path[prefix.len()..].split('/').next().ok_or(S::BAD_REQUEST)?;
        crate::ids::canonical_id("target",id).map_err(|_| S::BAD_REQUEST)?;
    }
    let mut media = head.headers.get_all(header::CONTENT_TYPE).iter();
    let content_type = media.next().map(|v| v.to_str().map(str::to_owned)).transpose().map_err(|_| S::BAD_REQUEST)?;
    if media.next().is_some() { return Err(S::BAD_REQUEST) }
    let (max,within) = super::answer::command_budget(&path);
    let bytes = tokio::time::timeout(within,to_bytes(body,max)).await.map_err(|_| S::REQUEST_TIMEOUT)?
        .map_err(|_| S::PAYLOAD_TOO_LARGE)?;
    let filenames = if path == super::answer::POST_ROUTE {
        super::chat::filenames(Request::from_parts(head,Body::from(bytes.clone()))).await.map_err(|e| e.status())?
    } else { vec![] };
    let receipt = tokio::task::spawn_blocking(move || {
        m.sidecars.sender(&token, |a,g| m.keep(&Command {
            agent:a.clone(), generation:g, operation:route.as_str().to_owned(), method:"POST".into(),
            path, content_type, filenames, body:bytes.to_vec(),
        })).ok_or(S::UNAUTHORIZED)?.map_err(|_| S::SERVICE_UNAVAILABLE)
    }).await.map_err(|_| S::INTERNAL_SERVER_ERROR)??;
    Ok(Json(receipt.answer().await))
}

async fn query(State(m): State<Arc<Machine>>, req: Request) -> Result<axum::response::Response,S> {
    use tokio::time::timeout;
    use super::answer::{BODY_MOST,BODY_WITHIN,loopback};
    let token = bearer(req.headers()).ok_or(S::UNAUTHORIZED)?;
    if req.method() != axum::http::Method::GET || req.uri().authority().is_some()
        || !req.headers().get(header::HOST).and_then(|v| v.to_str().ok()).is_some_and(loopback) {
        return Err(S::BAD_REQUEST)
    }
    let mut link = m.link.subscribe();
    if link.borrow_and_update().is_none() { return Err(S::SERVICE_UNAVAILABLE) }
    let (head,body) = req.into_parts();
    let bytes = timeout(BODY_WITHIN,to_bytes(body,BODY_MOST)).await.map_err(|_| S::REQUEST_TIMEOUT)?
        .map_err(|_| S::PAYLOAD_TOO_LARGE)?;
    m.sidecars.sender(&token, |_,_| ()).ok_or(S::UNAUTHORIZED)?;
    tokio::select! {
        biased;
        _ = link.changed() => Err(S::SERVICE_UNAVAILABLE),
        answer = crate::link::client::query(&m.socket,&head.uri,&token,&bytes) => answer.map_err(|_| S::BAD_GATEWAY),
    }
}
