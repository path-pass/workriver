//! The page's password sign-in, current session and sign-out (page.md 21.2).
use std::sync::Arc;
use axum::{Router, body::Bytes, extract::State, routing::{get, post}};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use crate::access::{self, Who};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/session", get(session))
        .route("/api/sign-in", post(sign_in))
        .route("/api/sign-out", post(sign_out))
}

fn the_user(e: &Entry, called: &Called) -> Result<(), Refusal> {
    let b = e.parts.b;
    let who = b.read(|v| Ok::<_, access::Error>(called.caller.principal(v)?.who()))?;
    if who != Who::User {
        return Err(Refusal::from(access::Error::NotAllowed(access::Why::new("http.only_the_user", "only the user signs in and holds a session"))));
    }
    Ok(())
}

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
    name: String,
    machine: ThisMachine,
    version: String,
}

async fn session(State(e): State<Arc<Entry>>, called: Called) -> Answer<Session> {
    blocking(move || {
        the_user(&e, &called)?;
        let (b, me) = (e.parts.b, e.parts.me);
        let (account, names) = b.read(|v| {
            let names = crate::projects::machines(b, v, &called.caller)?;
            Ok::<_, access::Error>((access::password::name(b, v)?, names))
        })?;
        let name = names.iter().find(|x| &x.id == me).map(|x| x.name.clone());
        Ok(axum::Json(Session { user: true, name: account, machine: ThisMachine { id: me.to_string(), name }, version: env!("CARGO_PKG_VERSION").to_string() }))
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(crate) struct PasswordLogin {
    pub(crate) name: String,
    pub(crate) password: String,
}

/// A new session's token.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Token {
    token: String,
}

async fn sign_in(State(e): State<Arc<Entry>>, body: Bytes) -> Answer<Token> {
    let input: PasswordLogin = serde_json::from_slice(&body)
        .map_err(|_| Refusal::invalid("http.bad_body", "expected an account name and password"))?;
    let token = access::password::login(e.parts.b, input.name, input.password).await?;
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
