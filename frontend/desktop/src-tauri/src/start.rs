//! What the window shows, and how the client gets there (client.md 3): the daemon's page when a
//! daemon serves and this window signed in, else the `service` view saying why.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::core::{self, Core, Status};
use crate::login::{self, Env};

/// How long a start waits for the service from the click (client.md 3) [two-way].
pub const START_WITHIN: Duration = Duration::from_secs(30);
/// How often a start asks `status` again.
pub const ASK_EVERY: Duration = Duration::from_millis(250);
/// How long a `serve` that failed must have left the directory free before it counts as
/// refused, and not as one that lost to another start (whose daemon takes the directory a
/// moment later).
pub const SETTLE: Duration = Duration::from_secs(1);
/// At most one sign-in by itself in this time (the contract of the sign-in path): a second
/// refusal right after shows the `service` view instead of trying again.
pub const AGAIN_EVERY: Duration = Duration::from_secs(30);
/// How to build the stand-in, shown when the core is not found (until the cutover's package).
pub const INSTALL: &str = "cargo build --release -p workriver --features dev --bin workriver-next\n# then put target/release on your login shell's PATH";

/// Why the `service` view is shown. Its words are the `service` document's, by `kind`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Why {
    /// The client is still asking.
    Looking,
    /// The client was started from an agent's shell: it runs nothing as the user.
    AgentShell,
    /// No core on the login shell's PATH.
    NotInstalled { install: String },
    /// A setting of the stand-in is missing or wrong in the client's environment.
    Setting { name: String },
    /// No daemon runs.
    NotRunning,
    /// `status` gave an answer the client cannot read.
    Unreadable { said: String },
    /// `open` failed.
    SignInRefused { said: String },
    /// `open` printed an address that is not the daemon's loopback page: it is not loaded.
    NotTheDaemons,
    /// `serve` was refused: its own words.
    Refused { words: String },
    /// The start's limit passed.
    Deadline { seconds: u64, log: String },
    /// The page lost its sign-in again right after the client signed it in.
    SignInLoop,
}

/// What the window shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// The daemon's page at this address (with its code), on this port.
    Page { address: String, port: u16 },
    Service(Why),
}

/// The core, found at the client's start: the login shell's environment asked once, the
/// executable found on its PATH once. An agent's environment finds nothing and asks nothing.
pub fn find(own: &Env, home: &Path) -> Result<Core, Why> {
    if core::agents(own) {
        return Err(Why::AgentShell);
    }
    let shell = login::shell(own);
    let env = login::environment(&shell, own, home, login::WITHIN).unwrap_or_else(|e| {
        eprintln!("the login shell's environment was not read ({e}): the client's own is used, without workriver's variables");
        login::without_workrivers(own.iter().cloned())
    });
    let exe = login::find(&env, core::EXE).ok_or_else(|| Why::NotInstalled { install: INSTALL.to_string() })?;
    let (data, port) = core::stand_in(own).map_err(|name| Why::Setting { name })?;
    Ok(Core::new(exe, &env, data, port, home.to_path_buf()))
}

/// `open --print` for the daemon on `port`: its page, when the address is that daemon's.
fn sign_in(core: &Core, port: u16) -> Shown {
    match core.open() {
        Ok(a) if core::loadable(&a, port) => Shown::Page { address: a, port },
        Ok(_) => Shown::Service(Why::NotTheDaemons),
        Err(said) => Shown::Service(Why::SignInRefused { said }),
    }
}

/// What the window shows now: `status`, and when a daemon serves, `open --print`. Nothing is
/// started.
pub fn look(core: &Core) -> Shown {
    match core.status() {
        Status::Serving(p) => sign_in(core, p),
        Status::NotServing => Shown::Service(Why::NotRunning),
        Status::Unreadable(said) => Shown::Service(Why::Unreadable { said }),
    }
}

/// "Start the service": `serve`, then `status` again and again until one of the start's ends,
/// within `limit` from now (client.md 3). A `serve` that ends because another holds the
/// directory is no failure: the client goes on asking, and the winner's page is what opens.
pub fn start(core: &Core, log: &Path, limit: Duration, every: Duration) -> Shown {
    let until = Instant::now() + limit;
    let serving = match core.serve(log) {
        Ok(s) => s,
        Err(words) => return Shown::Service(Why::Refused { words }),
    };
    let mut free_since: Option<Instant> = None;
    loop {
        let ended = serving.ended();
        match core.status() {
            Status::Serving(p) => {
                free_since = None;
                if let Shown::Page { address, port } = sign_in(core, p) {
                    return Shown::Page { address, port };
                }
            }
            Status::NotServing => match ended {
                Some(s) if !s.success() => {
                    let since = *free_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= SETTLE {
                        return Shown::Service(Why::Refused { words: core::log_words(log) });
                    }
                }
                _ => free_since = None,
            },
            Status::Unreadable(_) => free_since = None,
        }
        if Instant::now() >= until {
            return Shown::Service(Why::Deadline { seconds: limit.as_secs(), log: log.display().to_string() });
        }
        std::thread::sleep(every.min(until.saturating_duration_since(Instant::now())));
    }
}

/// The page asked for a sign-in (it went to the sign-in path), or a navigation of it failed:
/// `status`, and when a daemon serves, `open --print` and its page, as at the start. At most
/// once in [`AGAIN_EVERY`]: the second time right after, nothing is signed in, and the
/// `service` view says why (or that no daemon runs). A daemon that is gone is not started.
pub fn again(core: &Core, last: &mut Option<Instant>, now: Instant) -> Shown {
    if last.is_some_and(|l| now.duration_since(l) < AGAIN_EVERY) {
        return match core.status() {
            Status::NotServing => Shown::Service(Why::NotRunning),
            _ => Shown::Service(Why::SignInLoop),
        };
    }
    *last = Some(now);
    look(core)
}

/// Where a `serve` the client started writes its output: the client's own log directory.
pub fn serve_log(logs: PathBuf) -> PathBuf {
    logs.join("serve.log")
}
