//! What every route shares (page.md 21.2, "Conventions"): who calls (one form, a bearer
//! token, made into one `Caller` at the entry), the one shape of a refusal, and the guard
//! that is left with no credential the browser sends by itself (rule 2, "Where the page is
//! reached from").

use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts as Head;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};
use workriver_store::Sqlite;
use workriver_unit::{Fault, FaultKind};

use super::Entry;
use crate::access::{self, Caller, Connection, Why};

/// A refusal, as every route answers one: what it was (its status and kind), a stable code,
/// its parameters, and the service's own English sentence. The page shows its dictionaries'
/// text for the code, and the sentence when they have none.
#[derive(Debug)]
pub struct Refusal {
    status: StatusCode,
    kind: &'static str,
    code: String,
    params: Map<String, Value>,
    message: String,
}

impl Refusal {
    /// A refusal of the entry's own (not of a module).
    pub fn new(status: StatusCode, kind: &'static str, code: &str, message: impl Into<String>) -> Refusal {
        Refusal { status, kind, code: code.to_string(), params: Map::new(), message: message.into() }
    }

    pub fn not_authenticated(code: &str, message: impl Into<String>) -> Refusal {
        Refusal::new(StatusCode::UNAUTHORIZED, "not_authenticated", code, message)
    }

    pub fn invalid(code: &str, message: impl Into<String>) -> Refusal {
        Refusal::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid", code, message)
    }

    pub fn missing(code: &str, message: impl Into<String>) -> Refusal {
        Refusal::new(StatusCode::NOT_FOUND, "missing", code, message)
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    fn of(status: StatusCode, kind: &'static str, code: &str, why: &Why) -> Refusal {
        let params = why.params().iter().map(|(k, v)| ((*k).to_string(), Value::String(v.clone()))).collect();
        Refusal { status, kind, code: code.to_string(), params, message: why.text().to_string() }
    }
}

impl From<access::Error> for Refusal {
    fn from(e: access::Error) -> Refusal {
        let code = e.code().to_string();
        match &e {
            access::Error::NotAuthenticated(w) => Refusal::of(StatusCode::UNAUTHORIZED, "not_authenticated", &code, w),
            access::Error::NotAllowed(w) => Refusal::of(StatusCode::FORBIDDEN, "not_allowed", &code, w),
            access::Error::Invalid(w) => Refusal::of(StatusCode::UNPROCESSABLE_ENTITY, "invalid", &code, w),
            access::Error::Missing(w) => Refusal::of(StatusCode::NOT_FOUND, "missing", &code, w),
            access::Error::Fault(f) => Refusal::from(f.clone()),
        }
    }
}

/// A fault is not a refusal: one that may pass is 503, a broken store (or a store's refusal
/// of what the code asked) is 500. Its detail goes to the log, not to the answer.
impl From<Fault> for Refusal {
    fn from(f: Fault) -> Refusal {
        let (status, kind) = match f.kind {
            FaultKind::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
            FaultKind::Broken | FaultKind::Refused => (StatusCode::INTERNAL_SERVER_ERROR, "broken"),
        };
        tracing::warn!(fault = %f, "a request ended on a fault");
        let message = match f.kind {
            FaultKind::Unavailable => "the store cannot be read or written now; try again",
            _ => "the store is not in a state this service can use",
        };
        Refusal::new(status, kind, kind, message)
    }
}

impl From<workriver_chat::Error> for Refusal {
    fn from(e: workriver_chat::Error) -> Refusal {
        Refusal::from(access::Error::from(e))
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let body = json!({"refused": {"kind": self.kind, "code": self.code, "params": self.params, "message": self.message}});
        (self.status, axum::Json(body)).into_response()
    }
}

/// What a handler answers: a JSON value, or a refusal.
pub type Answer = Result<axum::Json<Value>, Refusal>;

/// Runs a module's call, which reads or writes the store and may wait for it, off the
/// listener's threads.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
    match tokio::task::spawn_blocking(f).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "a request's work ended without an answer");
            Err(Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, "broken", "broken", "the request's work ended without an answer"))
        }
    }
}

/// The bearer token of a request, from its `Authorization` header and nowhere else: never a
/// cookie, a query or a body (rule 2).
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::trim)
}

/// Who calls: a caller made from the request's bearer token at the entry, not yet bound; the
/// module function it is handed binds it in its own unit or view. A request with no token, or
/// a token that is nobody, is refused here.
pub struct Called {
    pub caller: Caller<'static, Sqlite>,
    /// The token as given: signing out names it.
    pub token: String,
}

impl FromRequestParts<Arc<Entry>> for Called {
    type Rejection = Refusal;

    async fn from_request_parts(head: &mut Head, e: &Arc<Entry>) -> Result<Called, Refusal> {
        let Some(token) = bearer(&head.headers).map(str::to_string) else {
            return Err(Refusal::not_authenticated("http.no_bearer", "this needs a bearer token: sign in"));
        };
        let (b, facts) = (e.parts.b, e.parts.facts);
        let given = token.clone();
        let credential = blocking(move || access::authenticate(b, &given).map_err(Refusal::from)).await?;
        Ok(Called { caller: Caller::new(credential, Connection::default(), facts), token })
    }
}

/// Whether `host` (a `Host` header's value) names this machine's loopback: `127.0.0.1`,
/// `localhost` or `[::1]`, with any port or none.
pub fn loopback(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((name, port)) if port.is_empty() || port.strip_prefix(':').is_some_and(|p| p.parse::<u16>().is_ok()) => return name == "::1",
            _ => return false,
        },
        None => match host.split_once(':') {
            Some((name, port)) if port.parse::<u16>().is_ok() => name,
            Some(_) => return false,
            None => host,
        },
    };
    name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
}

/// The guard every request passes: its `Host` is this machine's loopback, or it is refused
/// (the page is then never served under a name someone else controls). What goes out is
/// never cross-origin and sets no cookie: no `Access-Control-*` header is ever written, and
/// any `Set-Cookie` a layer might add is taken off.
pub async fn guard(State(_): State<Arc<Entry>>, request: Request, next: Next) -> Response {
    let host = request.headers().get(header::HOST).and_then(|v| v.to_str().ok()).or_else(|| request.uri().authority().map(|a| a.as_str()));
    if !host.is_some_and(loopback) {
        return Refusal::new(StatusCode::FORBIDDEN, "not_allowed", "http.host_not_loopback", "this service answers only to 127.0.0.1, localhost or [::1]").into_response();
    }
    let api = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    let h = response.headers_mut();
    h.remove(header::SET_COOKIE);
    let cross: Vec<_> = h.keys().filter(|k| k.as_str().starts_with("access-control-")).cloned().collect();
    for k in cross {
        h.remove(k);
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    if api && !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::loopback;

    #[test]
    fn only_loopback_names_pass() {
        for h in ["127.0.0.1", "127.0.0.1:47000", "localhost", "LOCALHOST:1", "[::1]", "[::1]:8080"] {
            assert!(loopback(h), "{h}");
        }
        for h in ["", "127.0.0.2", "example.org", "evil.localhost", "127.0.0.1.nip.io:80", "[::2]:80", "localhost:x", "[::1]x", "0.0.0.0:1"] {
            assert!(!loopback(h), "{h}");
        }
    }
}
