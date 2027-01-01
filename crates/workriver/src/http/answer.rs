//! What every route shares (page.md 21.2, "Conventions"): who calls (one form, a bearer
//! token, made into one `Caller` at the entry), the one shape of a refusal, and the guard
//! that is left with no credential the browser sends by itself (rule 2, "Where the page is
//! reached from").

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts as Head;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use crate::store::Sqlite;
use crate::link::server::command::Kept;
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
    params: BTreeMap<String, String>,
    message: String,
}

impl Refusal {
    /// A refusal of the entry's own (not of a module).
    pub fn new(status: StatusCode, kind: &'static str, code: &str, message: impl Into<String>) -> Refusal {
        Refusal { status, kind, code: code.to_string(), params: BTreeMap::new(), message: message.into() }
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
        let params = why.params().iter().map(|(k, v)| ((*k).to_string(), v.clone())).collect();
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
        if let Some(why) = f.reason() {
            return Refusal::of(StatusCode::SERVICE_UNAVAILABLE, "unavailable", why.code(), why);
        }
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

/// A refusal as the wire has it: what it was, a stable code, its parameters, and the
/// service's own sentence.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Refused {
    pub kind: String,
    pub code: String,
    pub params: BTreeMap<String, String>,
    pub message: String,
}

/// Every refusal's body: `{ refused }`.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct RefusalBody {
    pub refused: Refused,
}

impl Refusal {
    /// The refusal as the wire has it.
    pub fn body(&self) -> RefusalBody {
        RefusalBody { refused: Refused { kind: self.kind.to_string(), code: self.code.clone(), params: self.params.clone(), message: self.message.clone() } }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (self.status, axum::Json(self.body())).into_response()
    }
}

/// What a handler answers: its answer's type, or a refusal.
pub type Answer<T> = Result<axum::Json<T>, Refusal>;

/// What a write says it wrote, by name (the records it wrote by id, and what it says besides),
/// when its row cannot be read back: the page reads it as text by name (`Record<string,
/// unknown>`, `client.ts`).
#[derive(Serialize, Default)]
pub struct Written(BTreeMap<String, Value>);

impl Written {
    pub fn of(name: &str, value: impl Serialize) -> Written {
        Written::default().and(name, value)
    }

    pub fn and(mut self, name: &str, value: impl Serialize) -> Written {
        self.0.insert(name.to_string(), serde_json::to_value(value).expect("what a write wrote is ids, numbers and flags"));
        self
    }

    /// With the fields of `more`, an answer's extras (what a write says besides its row).
    pub fn with(mut self, more: &impl Serialize) -> Written {
        if let Ok(Value::Object(fields)) = serde_json::to_value(more) {
            self.0.extend(fields);
        }
        self
    }
}

/// A write's answer once it committed: the rows read after the commit, or that it was
/// written (the page's own `Receipt<T>` in `client.ts`; not generated, as the page holds it).
#[derive(Serialize)]
#[serde(untagged)]
pub enum Receipt<T> {
    Read(T),
    Written { written: Written, not_read: RefusalBody },
}

/// What a write answers once it committed (page.md 21.2, "Writes"): the receipt `read`, the
/// rows as read after the commit; or, when that read fails, still an answer that says the
/// write happened: `written` (what was written, by id) and `not_read` (the refusal of the
/// read). After the commit an answer is never a failure: a caller told so would write again.
pub fn receipt<T>(written: Written, read: Result<T, Refusal>) -> Answer<Receipt<T>> {
    match read {
        Ok(v) => Ok(axum::Json(Receipt::Read(v))),
        Err(r) => Ok(axum::Json(Receipt::Written { written, not_read: r.body() })),
    }
}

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

/// A caller made from the bearer token or the machine entry's kept command.
/// The module binds it in its own unit or view. Only a kept command can
/// reach a handler without a token.
pub struct Called {
    pub caller: Caller<'static, Sqlite>,
    /// The token as given: signing out names it.
    pub token: String,
}

impl FromRequestParts<Arc<Entry>> for Called {
    type Rejection = Refusal;

    async fn from_request_parts(head: &mut Head, e: &Arc<Entry>) -> Result<Called, Refusal> {
        if let Some(k) = head.extensions.get::<Arc<Kept>>() {
            return Ok(Called { caller: Caller::kept(k.clone(), e.parts.facts), token: String::new() })
        }
        let Some(token) = bearer(&head.headers).map(str::to_string) else {
            return Err(Refusal::not_authenticated("http.no_bearer", "this needs a bearer token: sign in"));
        };
        let (b, facts) = (e.parts.b, e.parts.facts);
        let given = token.clone();
        let agent = head.extensions.get::<super::AgentRead>().is_some();
        let credential = blocking(move || {
            if agent { access::authenticate(b, &given) } else { access::page_request(b, &given) }.map_err(Refusal::from)
        }).await?;
        if agent && !matches!(credential.bound(), access::Bound::Agent { .. }) {
            return Err(Refusal::not_authenticated("http.no_bearer", "this needs an agent token"));
        }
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

/// The largest body a request carries: the API's are small JSON, but a post's ([`POST_BUDGET`]).
pub const BODY_MOST: usize = crate::work::TEXTS_MOST;
/// How long a request's body may take to arrive, from its head.
pub const BODY_WITHIN: Duration = Duration::from_secs(10);
/// The route of a post, which carries its files (page.md 14.2).
pub const POST_ROUTE: &str = "/api/chat/post";
/// A post's budget, files and all: its most bytes and how long its body may take (page.md
/// 14.2). The user is asked; until answered, this one constant.
pub const POST_BUDGET: (usize, Duration) = (32 << 20, Duration::from_secs(60));

/// What a write that may carry files, a post aside, is refused with when its texts (its JSON,
/// as sent) pass [`BODY_MOST`]: a read of the task gives them whole. The command line says the
/// same before it sends.
pub const TEXTS_TOO_LARGE: &str = "the texts of one command must fit in 1 MiB; put what is longer into a file with --attach, in a list of outputs with its attachments";

pub(crate) fn command_budget(path: &str) -> (usize, Duration) {
    if files_part(path).is_some() { POST_BUDGET } else { (BODY_MOST, BODY_WITHIN) }
}

/// The most files a post has, and the most bytes of a file's name (page.md 14.2): a message's
/// files are read whole with it in every page. Provisional until the user says the numbers.
pub const MOST_FILES: usize = 20;
pub const MOST_NAME: usize = 255;

/// The one list of the writes that may carry files, a post's budget with them, here and on a
/// machine: a post, a gate's answer, a delivery, evidence and a note. Answers the name of the part that
/// holds the write itself, beside its files.
pub(crate) fn files_part(path: &str) -> Option<&'static str> {
    if path == POST_ROUTE {
        return Some("post");
    }
    let (of, rest) = path.strip_prefix("/api/")?.split_once('/')?;
    let writes: &[_] = match of {
        "tasks" => &["answer", "deliver", "evidence", "notes"],
        "findings" => &["notes"],
        _ => &[],
    };
    writes.iter().copied().find(|w| Some(*w) == rest.split_once('/').map(|(_, write)| write))
}

/// The budget of a request's body: a post's for a write with files ([`files_part`]) whose bearer token names someone (the
/// check [`Called`] makes, made here before any of the body is read), every route's for any
/// other request, one without a token included. A token that names nobody is refused as
/// [`Called`] refuses it.
async fn budget(e: &Arc<Entry>, path: &str, headers: &HeaderMap, kept: bool) -> Result<(usize, Duration), Refusal> {
    if kept && files_part(path).is_some() { return Ok(POST_BUDGET) }
    let Some(token) = bearer(headers).filter(|_| files_part(path).is_some()).map(str::to_string) else {
        return Ok((BODY_MOST, BODY_WITHIN));
    };
    let b = e.parts.b;
    blocking(move || access::authenticate(b, &token).map_err(Refusal::from)).await?;
    Ok(POST_BUDGET)
}

/// The guard every request passes: its `Host` is this machine's loopback, or it is refused
/// (the page is then never served under a name someone else controls). Its body arrives
/// within its budget ([`budget`]: [`BODY_WITHIN`] and [`BODY_MOST`], a known caller's write
/// with files [`POST_BUDGET`]), read here before any handler.
/// What goes out is never cross-origin and sets no cookie: no `Access-Control-*` header is
/// ever written, and any `Set-Cookie` a layer might add is taken off; and every refusal of an
/// API route, the framework's own included (a method, a path or a query it cannot take), has
/// the one shape. Every API answer carries [`API_POLICY`], beside any policy of its own (an
/// attachment's `sandbox`), so that one that is ever a document loads and frames nothing.
pub async fn guard(state: State<Arc<Entry>>, request: Request, next: Next) -> Response {
    let api = is_api(request.uri().path());
    let mut response = checked(state, request, next).await;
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
    if api {
        h.append(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(API_POLICY));
        // The page build this service holds: a page of another build stops (wire.md 3).
        if let Ok(build) = HeaderValue::from_str(super::shell::build()) {
            h.insert(super::shell::BUILD_HEADER, build);
        }
    }
    response
}

/// Whether `path` is the API's: `/api` itself or under it. The guard, its checks and the shell
/// ask this one question.
pub(super) fn is_api(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/")
}

pub(crate) fn require_json(headers: &HeaderMap) -> Result<(), Refusal> {
    let mut types = headers.get_all(header::CONTENT_TYPE).iter();
    let media = types.next().and_then(|v| v.to_str().ok()).and_then(|v| v.split(';').next());
    if !media.is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json")) || types.next().is_some() {
        return Err(Refusal::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "invalid", "account.json", "expected application/json"));
    }
    Ok(())
}

/// The guard's checks and the route: every answer, the guard's own refusals included, then
/// leaves through [`guard`]'s headers.
async fn checked(State(e): State<Arc<Entry>>, request: Request, next: Next) -> Response {
    let host = request.headers().get(header::HOST).and_then(|v| v.to_str().ok()).or_else(|| request.uri().authority().map(|a| a.as_str()));
    if !host.is_some_and(loopback) {
        return Refusal::new(StatusCode::FORBIDDEN, "not_allowed", "http.host_not_loopback", "this service answers only to 127.0.0.1, localhost or [::1]").into_response();
    }
    let api = is_api(request.uri().path());
    // A simple cross-origin POST must fail before the body is read.
    if request.uri().path() == "/api/sign-in" && request.method() == axum::http::Method::POST
        && let Err(refusal) = require_json(request.headers()) {
        return refusal.into_response();
    }
    let (most, within) = match budget(&e, request.uri().path(), request.headers(), request.extensions().get::<Arc<Kept>>().is_some()).await {
        Ok(b) => b,
        Err(refused) => return refused.into_response(),
    };
    let too_large = || Refusal::new(StatusCode::PAYLOAD_TOO_LARGE, "invalid", "http.body_too_large", format!("a body holds at most {most} bytes")).into_response();
    let declared = request.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > most as u64) {
        return too_large();
    }
    let (head, body) = request.into_parts();
    let bytes = match tokio::time::timeout(within, axum::body::to_bytes(body, most)).await {
        Err(_) => return Refusal::new(StatusCode::REQUEST_TIMEOUT, "invalid", "http.body_too_slow", format!("the body did not arrive within {} s", within.as_secs())).into_response(),
        Ok(Err(e)) if is_limit(&e) => return too_large(),
        Ok(Err(_)) => return Refusal::new(StatusCode::BAD_REQUEST, "invalid", "http.bad_body", "the body could not be read").into_response(),
        Ok(Ok(b)) => b,
    };
    let request = Request::from_parts(head, axum::body::Body::from(bytes));
    let response = next.run(request).await;
    if api { in_shape(response) } else { response }
}

/// The content policy of every API answer: nothing loads in it, nothing frames it. A second
/// policy beside one of the answer's own is enforced with it (each must allow).
const API_POLICY: &str = "default-src 'none'; frame-ancestors 'none'";

/// Whether reading a body failed on its size.
fn is_limit(e: &axum::Error) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(s) = source {
        if s.is::<http_body_util::LengthLimitError>() {
            return true;
        }
        source = s.source();
    }
    false
}

/// A refusal of an API route that has not the one shape (the framework's own: a method not
/// routed, a path or a query that does not parse, a body too large) in that shape, its status
/// and its protocol headers (`Allow`) kept.
fn in_shape(response: Response) -> Response {
    let status = response.status();
    let json = response.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json") || v.starts_with("text/event-stream"));
    if !(status.is_client_error() || status.is_server_error()) || json {
        return response;
    }
    let (kind, code, message) = match status {
        StatusCode::METHOD_NOT_ALLOWED => ("invalid", "http.method_not_allowed", "this route does not take this method".to_string()),
        StatusCode::NOT_FOUND => ("missing", "http.no_route", "no such route".to_string()),
        StatusCode::PAYLOAD_TOO_LARGE => ("invalid", "http.body_too_large", format!("a body holds at most {BODY_MOST} bytes")),
        StatusCode::UNAUTHORIZED => ("not_authenticated", "http.not_authenticated", "this needs a bearer token: sign in".to_string()),
        StatusCode::FORBIDDEN => ("not_allowed", "http.not_allowed", "refused".to_string()),
        // A fault that may pass (a store read that failed now): never a broken store.
        StatusCode::SERVICE_UNAVAILABLE => ("unavailable", "unavailable", "the store cannot be read or written now; try again".to_string()),
        s if s.is_server_error() => ("broken", "broken", "the request ended without an answer".to_string()),
        _ => ("invalid", "http.bad_request", "this request's path, query or body cannot be read".to_string()),
    };
    let keep: Vec<(header::HeaderName, HeaderValue)> = response.headers().iter().filter(|(k, _)| *k == header::ALLOW || *k == header::RETRY_AFTER).map(|(k, v)| (k.clone(), v.clone())).collect();
    let mut out = Refusal::new(status, kind, code, message).into_response();
    for (k, v) in keep {
        out.headers_mut().insert(k, v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain 503 (a read that may pass, as the sidecar's route answers one) keeps its kind:
    /// a fault that may pass, never a broken store.
    #[tokio::test]
    async fn a_transient_plain_response_keeps_its_kind() {
        let response = in_shape((StatusCode::SERVICE_UNAVAILABLE, "temporarily unavailable").into_response());
        let status = response.status().as_u16();
        let raw = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!((status, v["refused"]["kind"].as_str(), v["refused"]["code"].as_str()), (503, Some("unavailable"), Some("unavailable")));
        let response = in_shape((StatusCode::INTERNAL_SERVER_ERROR, "no").into_response());
        let raw = axum::body::to_bytes(response.into_body(), 4096).await.unwrap();
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["refused"]["kind"].as_str(), Some("broken"));
    }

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
