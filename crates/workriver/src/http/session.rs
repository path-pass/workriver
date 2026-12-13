//! The page's way in (page.md 21.2 rule 2 point 4): a one-time code for the user's command
//! line, the code's exchange for a session's token, signing out, and what the page shows
//! of its session.
//!
//! A code is held here alone, in memory: used once, good for [`CODE_LIFE`]. It is never in
//! a request line (`open` puts it in the address's fragment, which a browser does not send)
//! and never in a log; the exchange takes it in its body. Only the standing token issues
//! one: a page's session cannot make another session.
//!
//! **Who receives the user's credential** (rule 2): before the command line sends the
//! standing token, the listener proves it is this start of the daemon on that directory:
//! `GET /api/instance?nonce=` (public) answers [`proof`], a hash of the instance's secret
//! (made under the directory's lock at this start and written to the private directory, never
//! sent), the port the listener serves on and the command line's nonce. A listener that is not
//! this start cannot make it, and one that passes the nonce on to the daemon gets the proof of
//! the daemon's own port, not of its own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use sha2::{Digest, Sha256};
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use crate::access::{self, Bound, Who};
use crate::ids;

/// The proof of this start of the daemon (rule 2, who receives the credential): SHA-256 over
/// a fixed label, the instance's secret, the port the listener serves on and the nonce the
/// command line chose. The listener answers it in hex; the command line computes it from the
/// secret file and compares the bytes in constant time.
pub fn proof_bytes(secret: &str, port: u16, nonce: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"workriver instance proof\0");
    h.update(secret.as_bytes());
    h.update(b"\0");
    h.update(port.to_be_bytes());
    h.update(b"\0");
    h.update(nonce.as_bytes());
    h.finalize().into()
}

/// [`proof_bytes`] in hex, as the listener answers it.
pub fn proof(secret: &str, port: u16, nonce: &str) -> String {
    ids::hex(&proof_bytes(secret, port, nonce))
}

/// The name of the page `open` writes for `code` in the private directory (`open-<name>.html`):
/// a hash of the code, so that the exchange removes the page of the code it used, and the
/// name tells nothing of the code.
pub fn opener_name(code: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"workriver opener page\0");
    h.update(code.as_bytes());
    ids::hex(&h.finalize()[..16])
}

/// A nonce or a code: 64 lower-case hex digits.
pub fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// How long a code is good for.
pub const CODE_LIFE: Duration = Duration::from_secs(60);

/// The codes given and not used yet, each with when it was given. One that is used or past
/// its life is gone.
#[derive(Default)]
pub struct Codes {
    given: Mutex<HashMap<String, Instant>>,
}

impl Codes {
    /// A new code, good once for [`CODE_LIFE`] from `now`.
    pub fn give(&self, now: Instant) -> String {
        let mut b = [0u8; 32];
        ids::random(&mut b);
        let code = ids::hex(&b);
        let mut given = self.given.lock().unwrap_or_else(PoisonError::into_inner);
        given.retain(|_, at| now.duration_since(*at) < CODE_LIFE);
        given.insert(code.clone(), now);
        code
    }

    /// Whether `code` was given, is unused and is within its life at `now`; it is used up
    /// either way.
    pub fn take(&self, code: &str, now: Instant) -> bool {
        let mut given = self.given.lock().unwrap_or_else(PoisonError::into_inner);
        match given.remove(code) {
            Some(at) => now.duration_since(at) < CODE_LIFE,
            None => false,
        }
    }
}

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/session", get(session))
        .route("/api/instance", get(instance))
        .route("/api/codes", post(code))
        .route("/api/sign-in", post(sign_in))
        .route("/api/sign-out", post(sign_out))
}

/// The user alone: a caller bound to any other principal is refused. A code and a session
/// are the user's standing handed on, so only the user's own token or session may ask.
fn the_user(e: &Entry, called: &Called) -> Result<(), Refusal> {
    let b = e.parts.b;
    let who = b.read(|v| Ok::<_, access::Error>(called.caller.principal(v)?.who()))?;
    if who != Who::User {
        return Err(Refusal::from(access::Error::NotAllowed(access::Why::new("http.only_the_user", "only the user signs in and holds a session"))));
    }
    Ok(())
}

/// `GET /api/session`: the user, this machine, the version. What the sign-in page shows is
/// not here: it is the page's own.
/// This machine, by its id and name.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ThisMachine {
    id: String,
    name: Option<String>,
}

/// The session: it is the user's, on this machine, of this version.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Session {
    user: bool,
    machine: ThisMachine,
    version: String,
}

async fn session(State(e): State<Arc<Entry>>, called: Called) -> Answer<Session> {
    blocking(move || {
        the_user(&e, &called)?;
        let (b, me) = (e.parts.b, e.parts.me);
        let names = b.read(|v| crate::projects::machines(b, v, &called.caller))?;
        let name = names.iter().find(|x| &x.id == me).map(|x| x.name.clone());
        Ok(axum::Json(Session { user: true, machine: ThisMachine { id: me.to_string(), name }, version: env!("CARGO_PKG_VERSION").to_string() }))
    })
    .await
}

/// `GET /api/instance?nonce=<64 hex>` (public): this start's [`proof`] for the nonce, at the
/// port this listener serves on. It carries no secret.
/// This start's proof for a nonce.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Proof {
    proof: String,
}

async fn instance(State(e): State<Arc<Entry>>, Query(q): super::projects::Params) -> Answer<Proof> {
    let nonce = q.get("nonce").filter(|n| is_hex64(n)).ok_or_else(|| Refusal::invalid("http.bad_nonce", "a nonce is 64 lower-case hex digits"))?;
    Ok(axum::Json(Proof { proof: proof(&e.instance, e.port, nonce) }))
}

/// `POST /api/codes`: a one-time code for the page, asked by the user's command line
/// (`open`, as the user by rule 2 point 3), with the standing token alone: a page's session
/// cannot make another.
/// A one-time code and how many seconds it lives.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Code {
    code: String,
    seconds: u64,
}

async fn code(State(e): State<Arc<Entry>>, called: Called) -> Answer<Code> {
    if called.caller.bound() != Some(&Bound::User) {
        return Err(Refusal::new(StatusCode::FORBIDDEN, "not_allowed", "http.only_the_standing_token", "only the user's command line issues a code; a page's session cannot"));
    }
    let entry = Arc::clone(&e);
    blocking(move || the_user(&entry, &called)).await?;
    Ok(axum::Json(Code { code: e.codes.give(Instant::now()), seconds: CODE_LIFE.as_secs() }))
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct Exchange {
    code: String,
}

/// `POST /api/sign-in` (public): a code given and not used, within its life, for a new
/// session's token, in the answer's body. Any other code is refused, and a code is used up
/// by its first exchange whatever it answers.
/// A new session's token.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Token {
    token: String,
}

async fn sign_in(State(e): State<Arc<Entry>>, body: Bytes) -> Answer<Token> {
    let Ok(Exchange { code }) = serde_json::from_slice::<Exchange>(&body) else {
        return Err(Refusal::invalid("http.bad_body", "the body is not {\"code\": \"…\"}"));
    };
    let good = e.codes.take(&code, Instant::now());
    // The page `open` wrote for this code has had its use (or never had one): it goes now,
    // whatever the exchange answers.
    if is_hex64(&code) {
        let _ = std::fs::remove_file(e.parts.data.join("user").join(format!("open-{}.html", opener_name(&code))));
    }
    if !good {
        return Err(Refusal::not_authenticated("http.bad_code", "this code is not one this service gave, is used, or is older than a minute: run `open` again"));
    }
    let b = e.parts.b;
    let token = blocking(move || Ok(access::sign_in(b)?)).await?;
    Ok(axum::Json(Token { token: token.expose().to_string() }))
}

/// `POST /api/sign-out`: the session that calls ends; it is nobody after, and its change
/// streams end.
/// Whether a session ended.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct SignedOut {
    signed_out: bool,
}

async fn sign_out(State(e): State<Arc<Entry>>, called: Called) -> Answer<SignedOut> {
    blocking(move || {
        the_user(&e, &called)?;
        let ended = access::sign_out(e.parts.b, &called.token)?;
        e.changes.end_session(&called.token);
        Ok(axum::Json(SignedOut { signed_out: ended }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_used_once_and_ends_in_a_minute() {
        let codes = Codes::default();
        let t = Instant::now();
        let a = codes.give(t);
        assert_eq!(a.len(), 64);
        assert!(codes.take(&a, t + Duration::from_secs(59)));
        assert!(!codes.take(&a, t + Duration::from_secs(59)), "used once");
        let b = codes.give(t);
        assert!(!codes.take(&b, t + CODE_LIFE), "ended at a minute");
        assert!(!codes.take("not given", t));
    }
}
