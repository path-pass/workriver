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
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use subtle::ConstantTimeEq;
use workriver_store::Sqlite;
use workriver_unit::Backend;

use crate::access::{self, Action, Caller, Connection, Standing, Target};
use crate::agents::AccessFacts;
use crate::http::session::{CODE_LIFE, opener_name, proof_bytes};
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
/// credential. A start removes the one an earlier start left before it does anything else
/// under the directory's lock ([`forget_earlier_start`]), and writes its own whole, at once.
pub fn serving_file(data: &Path) -> PathBuf {
    data.join("serving")
}

/// What a start does first under `data`'s lock (client.md 3: a start's record is invalid until
/// that start writes it): the address file an earlier start left is removed, so that until this
/// start writes its own, `status` says a daemon is starting and names no port and no tag, never
/// the earlier one's. Called only by the holder of the lock.
pub fn forget_earlier_start(data: &Path) -> anyhow::Result<()> {
    let file = serving_file(data);
    match std::fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("{} cannot be removed", file.display())),
    }
}

/// What `serve` does first under `data`'s lock, before `node` takes the lock for its life and
/// opens the store: when no daemon holds the lock, it is taken for a moment and the earlier
/// start's address removed under it ([`forget_earlier_start`]); when one holds it, nothing is
/// touched (this start will lose, and that daemon's address is its own).
pub fn earlier_start_forgotten(data: &Path) -> anyhow::Result<()> {
    let path = data.join("lock");
    let lock = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(&path).with_context(|| format!("{} cannot be opened", path.display()))?;
    match lock.try_lock() {
        Ok(()) => forget_earlier_start(data),
        Err(std::fs::TryLockError::WouldBlock) => Ok(()),
        Err(std::fs::TryLockError::Error(e)) => Err(e).with_context(|| format!("{} cannot be locked", path.display())),
    }
}

/// Writes this start's address file, whole: its port and its tag, put in place at once, so that
/// `status` reads all of it or none.
pub fn write_serving(data: &Path, port: u16, tag: &str) -> anyhow::Result<()> {
    let file = serving_file(data);
    let part = file.with_extension("new");
    let _ = std::fs::remove_file(&part);
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&part).with_context(|| format!("{} cannot be written", part.display()))?;
    f.write_all(format!("{port}\n{tag}\n").as_bytes())?;
    std::fs::rename(&part, &file).with_context(|| format!("{} cannot be put in place", file.display()))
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
/// standing token made if the table has none; then, in one unit, L2's case checked with that
/// token's caller, the state too (a store whose page machine is another machine is refused),
/// and only when it passes every session of an earlier start ended (a session lives no longer
/// than the instance that issued it); then the token's file and this start's instance secret
/// written. Refused at L2, no session ends, nothing is written and nothing listens.
pub fn before_listening(data: PathBuf, me: MachineId) -> BeforeListening {
    Box::new(move |b: &'static Sqlite, instance: &Instance| {
        // Under the lock: an earlier start's address left by a start that won the lock between
        // `serve`'s own removal and `node`'s lock is no more this one's than the first.
        forget_earlier_start(&data)?;
        let secret = access::standing(b, &me, Standing::User).map_err(|e| anyhow!("the user's standing token cannot be made: {e}"))?;
        let facts = AccessFacts { b };
        let caller = Caller::new(access::authenticate(b, secret.expose()).map_err(|e| anyhow!("{e}"))?, Connection::default(), &facts);
        let l2 = |v: &<Sqlite as Backend>::View<'_>| {
            let p = caller.principal(v)?;
            access::authorize(&p, Action::HubServe, &Target::none())?;
            match projects::newest_hub(b, v)? {
                Some(h) if h.machine != me => Err(access::Error::NotAllowed(access::Why::new("dev.other_page_machine", format!("this store's page machine is machine {} (number {}), not this one", h.machine, h.n)))),
                _ => Ok(()),
            }
        };
        access::end_sessions(b, &me, l2).map_err(|e| match e {
            access::Error::Fault(f) => anyhow!("the sessions of an earlier start cannot be ended: {f}"),
            refused => anyhow!("L2 refuses this start: {refused}"),
        })?;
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

/// What `data` says of its daemon.
#[derive(Debug, PartialEq, Eq)]
pub enum Daemon {
    /// None holds the directory's lock.
    None,
    /// One holds it and has not written its address yet: it does not serve yet.
    Starting,
    /// One serves on `port`; `tag` is its start's, when the file holds one.
    Serving { port: u16, tag: Option<String> },
}

/// What `data` says of its daemon: the directory marked held (`super::Held`, probed with a
/// shared lock on the directory itself: never the lock a start claims), and the address file
/// its start wrote. Who listens there is not known by this: [`open`] has the listener prove it.
pub fn daemon(data: &Path) -> anyhow::Result<Daemon> {
    let held = match std::fs::File::open(data) {
        Ok(f) => match f.try_lock_shared() {
            Ok(()) => false,
            Err(std::fs::TryLockError::WouldBlock) => true,
            Err(std::fs::TryLockError::Error(e)) => return Err(e).with_context(|| format!("{} cannot be read", data.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e).with_context(|| format!("{} cannot be read", data.display())),
    };
    if !held {
        return Ok(Daemon::None);
    }
    let file = serving_file(data);
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Daemon::Starting),
        Err(e) => return Err(e).with_context(|| format!("{} cannot be read", file.display())),
    };
    let mut lines = text.lines();
    let port = lines.next().unwrap_or_default().trim().parse().with_context(|| format!("{} does not hold a port", file.display()))?;
    Ok(Daemon::Serving { port, tag: lines.next().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) })
}

/// How long the command line waits for each answer of the daemon, from sending its request to
/// the answer's last byte: one deadline, however the answer comes.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// The largest answer the command line reads.
const MOST_ANSWER: usize = 64 * 1024;

/// One plain HTTP/1.1 connection to 127.0.0.1:`port`, opened directly: no proxy, whatever the
/// environment says, and nothing of it logged at any level (rule 2: no log carries the
/// credential or the code). One request at a time, each answered within `within`, framed one
/// way; any other answer ends the connection (it is dropped with the error).
struct Direct {
    stream: TcpStream,
    read: Vec<u8>,
    within: Duration,
}

impl Direct {
    fn open(port: u16) -> anyhow::Result<Direct> {
        Direct::with(port, ANSWER_WITHIN)
    }

    fn with(port: u16, within: Duration) -> anyhow::Result<Direct> {
        let stream = TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), within).with_context(|| format!("nothing answers on 127.0.0.1:{port}"))?;
        Ok(Direct { stream, read: Vec::new(), within })
    }

    /// What is left of the exchange's time at `until`, or the error that it is spent.
    fn left(&self, until: Instant) -> anyhow::Result<Duration> {
        match until.checked_duration_since(Instant::now()) {
            Some(d) if !d.is_zero() => Ok(d),
            _ => bail!("the daemon did not answer within {} s", self.within.as_secs_f32()),
        }
    }

    /// Sends `head` (the request line and its headers, without the blank line) and reads one
    /// answer: its status and its body. The answer is HTTP/1.1, final (not 1xx), framed by one
    /// `Content-Length` of digits alone and no `Transfer-Encoding`, and nothing follows it.
    fn ask(&mut self, head: &str, port: u16) -> anyhow::Result<(u16, Vec<u8>)> {
        let until = Instant::now() + self.within;
        if !self.read.is_empty() {
            bail!("the daemon sent what was not asked for");
        }
        let text = format!("{head}\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\n\r\n");
        self.stream.set_write_timeout(Some(self.left(until)?))?;
        self.stream.write_all(text.as_bytes()).context("the request could not be sent")?;
        loop {
            let mut headers = [httparse::EMPTY_HEADER; 32];
            let mut answer = httparse::Response::new(&mut headers);
            if let httparse::Status::Complete(at) = answer.parse(&self.read).map_err(|e| anyhow!("the daemon's answer cannot be read: {e}"))? {
                let status = answer.code.unwrap_or(0);
                if answer.version != Some(1) || !(200..=599).contains(&status) {
                    bail!("the daemon's answer is not one this command takes (version or status)");
                }
                if answer.headers.iter().any(|h| h.name.eq_ignore_ascii_case("transfer-encoding")) {
                    bail!("the daemon's answer is framed in a way this command does not take");
                }
                let lengths: Vec<&[u8]> = answer.headers.iter().filter(|h| h.name.eq_ignore_ascii_case("content-length")).map(|h| h.value).collect();
                let length = match lengths.as_slice() {
                    [v] if !v.is_empty() && v.iter().all(u8::is_ascii_digit) => std::str::from_utf8(v).ok().and_then(|v| v.parse::<usize>().ok()),
                    _ => None,
                }
                .ok_or_else(|| anyhow!("the daemon's answer has not one length"))?;
                if length > MOST_ANSWER {
                    bail!("the daemon's answer is too long");
                }
                while self.read.len() < at + length {
                    self.fill(until)?;
                }
                if self.read.len() > at + length {
                    bail!("the daemon sent more than its answer");
                }
                let body = self.read[at..].to_vec();
                self.read.clear();
                return Ok((status, body));
            }
            if self.read.len() > MOST_ANSWER {
                bail!("the daemon's answer is too long");
            }
            self.fill(until)?;
        }
    }

    /// Reads what has come, within what is left of the exchange's time at `until`.
    fn fill(&mut self, until: Instant) -> anyhow::Result<()> {
        self.stream.set_read_timeout(Some(self.left(until)?))?;
        let mut b = [0u8; 4096];
        let n = self.stream.read(&mut b).context("the daemon's answer did not come")?;
        if n == 0 {
            bail!("the daemon closed the connection before it answered");
        }
        self.read.extend_from_slice(&b[..n]);
        Ok(())
    }
}

/// Whether `shown` (a listener's answer, hex) is this start's proof for `port` and `nonce`:
/// decoded to its 32 bytes and compared in constant time.
fn proved(shown: Option<&str>, secret: &str, port: u16, nonce: &str) -> bool {
    let expected = proof_bytes(secret, port, nonce);
    shown.and_then(crate::ids::unhex).is_some_and(|got| got.len() == expected.len() && bool::from(got.as_slice().ct_eq(&expected)))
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
    if !proved(shown.as_deref(), secret.trim(), port, &nonce) {
        bail!("the listener on 127.0.0.1:{port} is not the daemon that holds {}: the token was not sent", data.display());
    }
    let (status, body) = c.ask(&format!("POST /api/codes HTTP/1.1\r\nAuthorization: Bearer {token}\r\nConnection: close"), port)?;
    if status != 200 {
        bail!("the daemon gave no code (status {status})");
    }
    let body: serde_json::Value = serde_json::from_slice(&body).map_err(|e| anyhow!("the daemon's answer cannot be read: {e}"))?;
    Ok(body["code"].as_str().ok_or_else(|| anyhow!("the daemon's answer has no code"))?.to_string())
}

/// What `open` got: the page's address with the code in its fragment, and the code.
pub struct Opened {
    pub address: String,
    pub code: String,
}

/// `open --data <dir> [--print] [--port N]`: asks the daemon for a one-time code as the user
/// and gives the page's address with the code in its fragment, which no request line and no
/// log carries. `port` names a forward's local port instead of the daemon's own.
pub fn open(data: &Path, port: Option<u16>) -> anyhow::Result<Opened> {
    let token = read_token(data)?;
    let own = match daemon(data)? {
        Daemon::Serving { port, .. } => port,
        Daemon::Starting => bail!("the daemon on {} is starting and does not serve yet: try again in a moment", data.display()),
        Daemon::None => bail!("no daemon serves {}: start it with `serve`", data.display()),
    };
    let code = code(data, own, &token)?;
    Ok(Opened { address: format!("http://127.0.0.1:{}/#code={code}", port.unwrap_or(own)), code })
}

/// Where the browser is sent to the address with the code (rule 2: the code is not an argument
/// of a process): a page in the private directory, the account's alone, that sends the browser
/// on to `address`. The opener's arguments name this file; its path holds no secret. Each
/// `open` has its own page, named by its code ([`opener_name`]): the daemon removes it when
/// its code is used, and each `open` removes the pages past their code's minute, never a
/// younger one, which a browser may not have read yet.
pub fn opener_page(data: &Path, address: &str, code: &str) -> anyhow::Result<PathBuf> {
    let dir = data.join("user");
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age >= CODE_LIFE);
            if e.file_name().to_string_lossy().starts_with("open-") && old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let file = dir.join(format!("open-{}.html", opener_name(code)));
    let page = format!("<!doctype html><meta charset=\"utf-8\"><meta name=\"referrer\" content=\"no-referrer\"><meta http-equiv=\"refresh\" content=\"0;url={address}\"><title>workriver</title>");
    write_private(&file, &page)?;
    Ok(file)
}

/// `status --data <dir>`: what the sign-in page shows, and nothing more: whether the daemon
/// serves, or holds the directory and does not serve yet (`starting`), its address, the tag of
/// its start (public: it tells one start from another and proves nothing), and the command that
/// signs the page in. No token, no code. A start that does not serve yet names no address and
/// no tag: never an earlier start's.
pub fn status(data: &Path) -> anyhow::Result<serde_json::Value> {
    let d = daemon(data)?;
    let (port, instance) = match &d {
        Daemon::Serving { port, tag } => (Some(*port), tag.clone()),
        Daemon::None | Daemon::Starting => (None, None),
    };
    Ok(serde_json::json!({
        "serving": port.is_some(),
        "starting": d == Daemon::Starting,
        "address": port.map(|p| format!("http://127.0.0.1:{p}/")),
        "instance": instance,
        "sign_in": format!("workriver-next open --data {}", data.display()),
    }))
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// A listener on a free port that answers one request on one connection with `answer`,
    /// a piece at a time with `gap` between pieces.
    fn answering(answer: Vec<Vec<u8>>, gap: Duration) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut got = Vec::new();
            let mut b = [0u8; 1024];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = c.read(&mut b).unwrap();
                if n == 0 {
                    return;
                }
                got.extend_from_slice(&b[..n]);
            }
            for piece in answer {
                if c.write_all(&piece).is_err() {
                    return;
                }
                std::thread::sleep(gap);
            }
            std::thread::sleep(Duration::from_millis(300));
        });
        port
    }

    fn ask(answer: &[u8]) -> anyhow::Result<(u16, Vec<u8>)> {
        let port = answering(vec![answer.to_vec()], Duration::ZERO);
        Direct::with(port, Duration::from_secs(5))?.ask("GET / HTTP/1.1", port)
    }

    /// One answer, framed one way: a single `Content-Length`. Anything else is refused, so
    /// that the command line and the sender never disagree where an answer ends.
    #[test]
    fn an_answer_framed_more_than_one_way_is_refused() {
        assert_eq!(ask(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap(), (200, b"ok".to_vec()));
        for bad in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nok"[..],
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: +2\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nContent-Length: 2, 2\r\n\r\nok",
            b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok",
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nokHTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
        ] {
            assert!(ask(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }

    /// One deadline for the whole answer: an answer that keeps coming a byte at a time does
    /// not hold the command line past it.
    #[test]
    fn a_slow_answer_ends_at_one_deadline() {
        let mut pieces = vec![b"HTTP/1.1 200 OK\r\n".to_vec()];
        pieces.extend((0..30).map(|_| b"X".to_vec()));
        pieces.push(b": y\r\nContent-Length: 0\r\n\r\n".to_vec());
        let port = answering(pieces, Duration::from_millis(100));
        let t = Instant::now();
        let got = Direct::with(port, Duration::from_secs(1)).unwrap().ask("GET / HTTP/1.1", port);
        assert!(got.is_err(), "answered past its deadline: {got:?}");
        assert!(t.elapsed() < Duration::from_millis(1800), "{:?}", t.elapsed());
    }

    /// The proof is taken only as its 32 bytes, this start's for this port and nonce.
    #[test]
    fn only_this_starts_proof_is_taken() {
        let nonce = "ab".repeat(32);
        let good = crate::http::session::proof("s", 7, &nonce);
        assert!(proved(Some(&good), "s", 7, &nonce));
        for bad in [crate::http::session::proof("s", 8, &nonce), crate::http::session::proof("t", 7, &nonce), good.to_uppercase(), good[..62].to_string(), format!("{good}00"), String::new()] {
            assert!(!proved(Some(&bad), "s", 7, &nonce), "{bad}");
        }
        assert!(!proved(None, "s", 7, &nonce));
    }

    /// Each `open` has its own page, kept for its code's minute: a second `open` leaves the
    /// first's page; a page older than a minute is removed at the next.
    #[test]
    fn each_open_keeps_its_own_page_for_its_minute() {
        let dir = tempfile::TempDir::new().unwrap();
        let data = dir.path();
        let first = opener_page(data, "http://127.0.0.1:1/#code=a", "a").unwrap();
        let second = opener_page(data, "http://127.0.0.1:1/#code=b", "b").unwrap();
        assert!(first.exists() && second.exists() && first != second);
        let old = std::time::SystemTime::now() - Duration::from_secs(61);
        std::fs::File::options().write(true).open(&first).unwrap().set_modified(old).unwrap();
        let third = opener_page(data, "http://127.0.0.1:1/#code=c", "c").unwrap();
        assert!(!first.exists(), "a page past its minute is removed");
        assert!(second.exists() && third.exists());
    }
}
