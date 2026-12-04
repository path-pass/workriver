//! The user's standing on the development build's command line (page.md 21.2 rule 2):
//! the marker an environment must carry, the file the daemon writes the standing token to,
//! `open` (a one-time code for the page) and `status` (what the sign-in page shows).
//!
//! The file is `<data>/user/token`: a directory only this account may enter, a file only it
//! may read, written at each start after L2's case passed. The command line reads it only
//! with `WORKRIVER_USER=1` and no `WORKRIVER_TOKEN`; there is no fallback either way.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail};
use workriver_store::Sqlite;
use workriver_unit::Backend;

use crate::access::{self, Action, Caller, Connection, Standing, Target};
use crate::agents::AccessFacts;
use crate::ids::MachineId;
use crate::node::BeforeListening;

/// The marker of the user's own shell.
pub const MARKER: &str = "WORKRIVER_USER";
/// An agent's token, which its shell carries.
pub const AGENT_TOKEN: &str = "WORKRIVER_TOKEN";

/// Whether an environment with `marker` and `agent_token` is the user's: the marker set to
/// `1` and no agent's token. With an agent's token it is that agent's, marker or not, and
/// nothing of the user's is tried.
pub fn the_users(marker: Option<OsString>, agent_token: Option<OsString>) -> anyhow::Result<()> {
    match (marker.as_deref().and_then(|m| m.to_str()), agent_token.is_some()) {
        (Some("1"), false) => Ok(()),
        (Some(_), true) => bail!("this shell is an agent's: it carries {AGENT_TOKEN}, and {MARKER} with it does not make it the user's"),
        (None, true) => bail!("this shell is an agent's ({AGENT_TOKEN} is set): it is not the user's"),
        (_, false) => bail!("this is not the user's shell: set {MARKER}=1 in your own terminal (never in an agent's)"),
    }
}

/// [`the_users`] of this process's environment.
pub fn here() -> anyhow::Result<()> {
    the_users(std::env::var_os(MARKER), std::env::var_os(AGENT_TOKEN))
}

/// The standing token's file in `data`.
pub fn token_file(data: &Path) -> PathBuf {
    data.join("user").join("token")
}

/// The daemon's address, written once it listens: what `open` and `status` read. It holds no
/// credential.
pub fn serving_file(data: &Path) -> PathBuf {
    data.join("serving")
}

/// Writes `secret` to `data`'s token file: its directory private, the file the account's
/// alone, replaced whole.
fn write_token(data: &Path, secret: &str) -> anyhow::Result<()> {
    let file = token_file(data);
    let dir = file.parent().expect("the token file is in a directory");
    workriver_sidecar::dir::private(dir, workriver_sidecar::dir::Policy::Repair).map_err(|r| anyhow!("{} {r}", dir.display()))?;
    let part = dir.join("token.new");
    let _ = std::fs::remove_file(&part);
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&part).with_context(|| format!("{} cannot be written", part.display()))?;
    f.write_all(secret.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&part, &file).with_context(|| format!("{} cannot be put in place", file.display()))?;
    Ok(())
}

/// What `serve` does after the store is open and before it listens (rule 2 point 3): the
/// standing token made if the table has none, L2's case checked with that token's caller,
/// then the file written. Refused at L2, nothing is written and nothing listens.
pub fn before_listening(data: PathBuf, me: MachineId) -> BeforeListening {
    Box::new(move |b: &'static Sqlite| {
        let secret = access::standing(b, &me, Standing::User).map_err(|e| anyhow!("the user's standing token cannot be made: {e}"))?;
        let facts = AccessFacts { b };
        let caller = Caller::new(access::authenticate(b, secret.expose()).map_err(|e| anyhow!("{e}"))?, Connection::default(), &facts);
        b.read(|v| {
            let p = caller.principal(v)?;
            access::authorize(&p, Action::HubServe, &Target::none())?;
            Ok::<_, access::Error>(())
        })
        .map_err(|e| anyhow!("L2 refuses this start: {e}"))?;
        write_token(&data, secret.expose())
    })
}

/// The standing token, read from `data`'s file, for the user's shell alone.
pub fn read_token(data: &Path) -> anyhow::Result<String> {
    here()?;
    let file = token_file(data);
    let t = std::fs::read_to_string(&file).with_context(|| format!("{} cannot be read: has `serve` started on {}?", file.display(), data.display()))?;
    Ok(t.trim().to_string())
}

/// The port the daemon on `data` listens on, if it serves now: its address file, and its
/// lock held.
pub fn serving_port(data: &Path) -> anyhow::Result<Option<u16>> {
    let lock = data.join("lock");
    let held = match std::fs::File::open(&lock) {
        Ok(f) => match f.try_lock_shared() {
            Ok(()) => false,
            Err(std::fs::TryLockError::WouldBlock) => true,
            Err(std::fs::TryLockError::Error(e)) => return Err(e).with_context(|| format!("{} cannot be read", lock.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e).with_context(|| format!("{} cannot be read", lock.display())),
    };
    if !held {
        return Ok(None);
    }
    let text = std::fs::read_to_string(serving_file(data)).with_context(|| format!("{} cannot be read", serving_file(data).display()))?;
    Ok(Some(text.trim().parse().with_context(|| format!("{} does not hold a port", serving_file(data).display()))?))
}

/// `open --data <dir> [--print] [--port N]`: asks the daemon for a one-time code as the user
/// and gives the page's address with the code in its fragment, which no request line and no
/// log carries. `port` names a forward's local port instead of the daemon's own.
pub fn open(data: &Path, port: Option<u16>) -> anyhow::Result<String> {
    let token = read_token(data)?;
    let Some(own) = serving_port(data)? else { bail!("no daemon serves {}: start it with `serve`", data.display()) };
    let agent = ureq::Agent::new_with_defaults();
    let mut answer = agent
        .post(&format!("http://127.0.0.1:{own}/api/codes"))
        .header("authorization", &format!("Bearer {token}"))
        .send_empty()
        .map_err(|e| anyhow!("the daemon gave no code: {e}"))?;
    let body: serde_json::Value = answer.body_mut().read_json().map_err(|e| anyhow!("the daemon's answer cannot be read: {e}"))?;
    let code = body["code"].as_str().ok_or_else(|| anyhow!("the daemon's answer has no code"))?;
    Ok(format!("http://127.0.0.1:{}/#code={code}", port.unwrap_or(own)))
}

/// `status --data <dir>`: what the sign-in page shows, and nothing more: whether the daemon
/// serves, its address, and the command that signs the page in. No token, no code.
pub fn status(data: &Path) -> anyhow::Result<serde_json::Value> {
    let port = serving_port(data)?;
    Ok(serde_json::json!({
        "serving": port.is_some(),
        "address": port.map(|p| format!("http://127.0.0.1:{p}/")),
        "sign_in": format!("workriver-next open --data {}", data.display()),
    }))
}
