//! The user's standing on the development build's command line (page.md 21.2 rule 2):
//! the marker an environment must carry, the file the daemon writes the standing token to,
//! `open` (a one-time code for the page) and `status` (what the sign-in page shows).
//!
//! The file is `<data>/user/token`: a directory only this account may enter, a file only it
//! may read, written at each start after L2's case passed. The command line reads it only
//! with `WORKRIVER_USER=1` and no `WORKRIVER_TOKEN`; there is no fallback either way.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use workriver_store::Sqlite;
use workriver_unit::Backend;

use crate::access::{self, Action, Caller, Connection, Standing, Target};
use crate::agents::AccessFacts;
use crate::http::session::proof;
use crate::ids::MachineId;
use crate::node::{BeforeListening, Instance};
use crate::projects;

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

/// The instance secret's file in `data`, beside the token's (rule 2: who receives the
/// credential): written at each start under the directory's lock, before the port is
/// listened on.
pub fn instance_file(data: &Path) -> PathBuf {
    data.join("user").join("instance")
}

/// Writes `secret` to `file` in `data`'s private directory: the directory private, the file
/// the account's alone, replaced whole.
fn write_private(file: &Path, secret: &str) -> anyhow::Result<()> {
    let dir = file.parent().expect("a private file is in a directory");
    workriver_sidecar::dir::private(dir, workriver_sidecar::dir::Policy::Repair).map_err(|r| anyhow!("{} {r}", dir.display()))?;
    let part = file.with_extension("new");
    let _ = std::fs::remove_file(&part);
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&part).with_context(|| format!("{} cannot be written", part.display()))?;
    f.write_all(secret.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&part, file).with_context(|| format!("{} cannot be put in place", file.display()))?;
    Ok(())
}

/// What `serve` does after the store is open and before it listens (rule 2 point 3): the
/// standing token made if the table has none; every session of an earlier start ended (a
/// session lives no longer than the instance that issued it); L2's case checked with that
/// token's caller, the state too (a store whose page machine is another machine is refused);
/// then the token's file and this start's instance secret written. Refused at L2, nothing is
/// written and nothing listens.
pub fn before_listening(data: PathBuf, me: MachineId) -> BeforeListening {
    Box::new(move |b: &'static Sqlite, instance: &Instance| {
        let secret = access::standing(b, &me, Standing::User).map_err(|e| anyhow!("the user's standing token cannot be made: {e}"))?;
        access::end_sessions(b, &me).map_err(|e| anyhow!("the sessions of an earlier start cannot be ended: {e}"))?;
        let facts = AccessFacts { b };
        let caller = Caller::new(access::authenticate(b, secret.expose()).map_err(|e| anyhow!("{e}"))?, Connection::default(), &facts);
        b.read(|v| {
            let p = caller.principal(v)?;
            access::authorize(&p, Action::HubServe, &Target::none())?;
            match projects::newest_hub(b, v)? {
                Some(h) if h.machine != me => Err(access::Error::NotAllowed(access::Why::new("dev.other_page_machine", format!("this store's page machine is machine {} (number {}), not this one", h.machine, h.n)))),
                _ => Ok(()),
            }
        })
        .map_err(|e| anyhow!("L2 refuses this start: {e}"))?;
        write_private(&token_file(&data), secret.expose())?;
        write_private(&instance_file(&data), instance.expose())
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
/// lock held. Who listens there is not known by this: [`open`] has the listener prove it.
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

/// How long the command line waits for each answer of the daemon.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// The largest answer the command line reads.
const MOST_ANSWER: usize = 64 * 1024;

/// One plain HTTP/1.1 connection to 127.0.0.1:`port`, opened directly: no proxy, whatever the
/// environment says, and nothing of it logged at any level (rule 2: no log carries the
/// credential or the code).
struct Direct {
    stream: TcpStream,
    read: Vec<u8>,
}

impl Direct {
    fn open(port: u16) -> anyhow::Result<Direct> {
        let stream = TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), ANSWER_WITHIN).with_context(|| format!("nothing answers on 127.0.0.1:{port}"))?;
        stream.set_read_timeout(Some(ANSWER_WITHIN))?;
        stream.set_write_timeout(Some(ANSWER_WITHIN))?;
        Ok(Direct { stream, read: Vec::new() })
    }

    /// Sends `head` (the request line and its headers, without the blank line) and reads one
    /// answer: its status and its body.
    fn ask(&mut self, head: &str, port: u16) -> anyhow::Result<(u16, Vec<u8>)> {
        let text = format!("{head}\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\n\r\n");
        self.stream.write_all(text.as_bytes())?;
        loop {
            let mut headers = [httparse::EMPTY_HEADER; 32];
            let mut answer = httparse::Response::new(&mut headers);
            if let httparse::Status::Complete(at) = answer.parse(&self.read).map_err(|e| anyhow!("the daemon's answer cannot be read: {e}"))? {
                let status = answer.code.unwrap_or(0);
                let length = answer.headers.iter().find(|h| h.name.eq_ignore_ascii_case("content-length")).and_then(|h| std::str::from_utf8(h.value).ok()).and_then(|v| v.trim().parse::<usize>().ok()).ok_or_else(|| anyhow!("the daemon's answer has no length"))?;
                if length > MOST_ANSWER {
                    bail!("the daemon's answer is too long");
                }
                while self.read.len() < at + length {
                    self.fill()?;
                }
                let body = self.read[at..at + length].to_vec();
                self.read.drain(..at + length);
                return Ok((status, body));
            }
            if self.read.len() > MOST_ANSWER {
                bail!("the daemon's answer is too long");
            }
            self.fill()?;
        }
    }

    fn fill(&mut self) -> anyhow::Result<()> {
        let mut b = [0u8; 4096];
        let n = self.stream.read(&mut b).context("the daemon's answer did not come")?;
        if n == 0 {
            bail!("the daemon closed the connection before it answered");
        }
        self.read.extend_from_slice(&b[..n]);
        Ok(())
    }
}

/// A one-time code from the daemon on `data` at `port`, for the standing `token`: on one
/// connection, the listener first proves it is this start (the instance secret the lock's
/// present holder wrote, hashed with the port and a nonce of ours); only then is the token
/// sent. An old address file, or another listener on that port, gets the nonce and nothing
/// else.
fn code(data: &Path, port: u16, token: &str) -> anyhow::Result<String> {
    let secret = std::fs::read_to_string(instance_file(data)).with_context(|| format!("{} cannot be read", instance_file(data).display()))?;
    let mut n = [0u8; 32];
    crate::ids::random(&mut n);
    let nonce = crate::ids::hex(&n);
    let mut c = Direct::open(port)?;
    let (status, body) = c.ask(&format!("GET /api/instance?nonce={nonce} HTTP/1.1"), port)?;
    let shown: Option<String> = (status == 200).then(|| serde_json::from_slice::<serde_json::Value>(&body).ok()).flatten().and_then(|v| v["proof"].as_str().map(str::to_string));
    if shown.as_deref() != Some(proof(secret.trim(), port, &nonce).as_str()) {
        bail!("the listener on 127.0.0.1:{port} is not the daemon that holds {}: the token was not sent", data.display());
    }
    let (status, body) = c.ask(&format!("POST /api/codes HTTP/1.1\r\nAuthorization: Bearer {token}\r\nConnection: close"), port)?;
    if status != 200 {
        bail!("the daemon gave no code (status {status})");
    }
    let body: serde_json::Value = serde_json::from_slice(&body).map_err(|e| anyhow!("the daemon's answer cannot be read: {e}"))?;
    Ok(body["code"].as_str().ok_or_else(|| anyhow!("the daemon's answer has no code"))?.to_string())
}

/// `open --data <dir> [--print] [--port N]`: asks the daemon for a one-time code as the user
/// and gives the page's address with the code in its fragment, which no request line and no
/// log carries. `port` names a forward's local port instead of the daemon's own.
pub fn open(data: &Path, port: Option<u16>) -> anyhow::Result<String> {
    let token = read_token(data)?;
    let Some(own) = serving_port(data)? else { bail!("no daemon serves {}: start it with `serve`", data.display()) };
    let code = code(data, own, &token)?;
    Ok(format!("http://127.0.0.1:{}/#code={code}", port.unwrap_or(own)))
}

/// Where the browser is sent to the address with the code (rule 2: the code is not an argument
/// of a process): a page in the private directory, the account's alone, that sends the browser
/// on to `address`. The opener's arguments name this file; its path holds no secret. Each
/// `open` removes the pages of the ones before; a page left is worthless once the code is used
/// or a minute old.
pub fn opener_page(data: &Path, address: &str) -> anyhow::Result<PathBuf> {
    let dir = data.join("user");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("open-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let mut n = [0u8; 16];
    crate::ids::random(&mut n);
    let file = dir.join(format!("open-{}.html", crate::ids::hex(&n)));
    let page = format!("<!doctype html><meta charset=\"utf-8\"><meta name=\"referrer\" content=\"no-referrer\"><meta http-equiv=\"refresh\" content=\"0;url={address}\"><title>workriver</title>");
    write_private(&file, &page)?;
    Ok(file)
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
