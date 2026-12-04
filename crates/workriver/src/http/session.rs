//! The page's way in (page.md 21.2 rule 2 point 4): a one-time code for the user's command
//! line, the code's exchange for a session's token, signing out, and what the page shows
//! of its session.
//!
//! A code is held here alone, in memory: used once, good for [`CODE_LIFE`]. It is never in
//! a request line (`open` puts it in the address's fragment, which a browser does not send)
//! and never in a log; the exchange takes it in its body.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use crate::access::{self, Who, chat};
use crate::ids;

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

/// `GET /api/session`: the user, the page machine (number, machine, name), this machine, the
/// version. What the sign-in page shows is not here: it is the page's own.
async fn session(State(e): State<Arc<Entry>>, called: Called) -> Answer {
    blocking(move || {
        the_user(&e, &called)?;
        let (b, me) = (e.parts.b, e.parts.me);
        let hub = b.read(|v| chat::hub(b, v).map(Some).or_else(|e| if e.code() == "chat.no_page_machine" { Ok(None) } else { Err(e) }))?;
        let names = b.read(|v| crate::projects::machines(b, v, &called.caller))?;
        let name = |m: &crate::ids::MachineId| names.iter().find(|x| &x.id == m).map(|x| x.name.clone());
        let page = hub.map(|h| json!({"n": h.n, "machine": h.machine.as_str(), "name": name(&h.machine)}));
        Ok(axum::Json(json!({
            "user": true,
            "page_machine": page,
            "machine": {"id": me.as_str(), "name": name(me)},
            "version": env!("CARGO_PKG_VERSION"),
        })))
    })
    .await
}

/// `POST /api/codes`: a one-time code for the page, asked by the user's command line
/// (`open`, as the user by rule 2 point 3).
async fn code(State(e): State<Arc<Entry>>, called: Called) -> Answer {
    let entry = Arc::clone(&e);
    blocking(move || the_user(&entry, &called)).await?;
    Ok(axum::Json(json!({"code": e.codes.give(Instant::now()), "seconds": CODE_LIFE.as_secs()})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exchange {
    code: String,
}

/// `POST /api/sign-in` (public): a code given and not used, within its life, for a new
/// session's token, in the answer's body. Any other code is refused, and a code is used up
/// by its first exchange whatever it answers.
async fn sign_in(State(e): State<Arc<Entry>>, body: Bytes) -> Answer {
    let Ok(Exchange { code }) = serde_json::from_slice::<Exchange>(&body) else {
        return Err(Refusal::invalid("http.bad_body", "the body is not {\"code\": \"…\"}"));
    };
    if !e.codes.take(&code, Instant::now()) {
        return Err(Refusal::not_authenticated("http.bad_code", "this code is not one this service gave, is used, or is older than a minute: run `open` again"));
    }
    let (b, me) = (e.parts.b, e.parts.me);
    let token = blocking(move || Ok(access::sign_in(b, me)?)).await?;
    Ok(axum::Json(json!({"token": token.expose()})))
}

/// `POST /api/sign-out`: the session that calls ends; it is nobody after.
async fn sign_out(State(e): State<Arc<Entry>>, called: Called) -> Answer {
    blocking(move || {
        the_user(&e, &called)?;
        let ended = access::sign_out(e.parts.b, e.parts.me, &called.token)?;
        Ok(axum::Json(json!({"signed_out": ended})))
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
