//! What the window shows, and how the client gets there (client.md 3): the daemon's page when a
//! daemon serves and this window signed in, else the `service` view saying why.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::core::{self, Core, Status};
use crate::login::{self, Env, Found};

/// How long a start waits for the service from the click (client.md 3) [two-way]: one deadline
/// for the whole start, every command and output within it.
pub const START_WITHIN: Duration = Duration::from_secs(30);
/// How long a look (`status`, then `open`) may take, all of it.
pub const LOOK_WITHIN: Duration = Duration::from_secs(15);
/// How often a start asks `status` again.
pub const ASK_EVERY: Duration = Duration::from_millis(250);
/// How long a `serve` that failed must have left the directory free before it counts as
/// refused, and not as one that lost to another start (whose daemon takes the directory a
/// moment later).
pub const SETTLE: Duration = Duration::from_secs(1);
/// At most one sign-in by itself in this time to one start of the daemon (the contract of the
/// sign-in path): a second refusal right after shows the `service` view instead of trying again.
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
    /// The login shell's environment could not be read: nothing was looked for, on no other
    /// PATH.
    LoginShell { said: String },
    /// No core on the login shell's PATH.
    NotInstalled { install: String },
    /// The first core on the login shell's PATH is one another account could have replaced.
    Untrusted { path: String, why: String },
    /// A setting of the stand-in is missing or wrong in the client's environment.
    Setting { name: String },
    /// No daemon runs.
    NotRunning,
    /// A daemon holds the data directory and does not serve yet.
    Starting,
    /// `status` gave an answer the client cannot read.
    Unreadable { said: String },
    /// `open` failed.
    SignInRefused { said: String },
    /// `open` printed something that is not the address that signs a window in to the daemon
    /// `status` named: it is not loaded.
    NotTheDaemons,
    /// `serve` was refused: its own words.
    Refused { words: String },
    /// The start's limit passed.
    Deadline { seconds: u64, log: String },
    /// The page lost its sign-in again right after the client signed it in.
    SignInLoop,
}

impl Why {
    /// Whether looking for the core again may find what this did not: everything but an agent's
    /// shell, which is the client's own environment.
    pub fn may_change(&self) -> bool {
        !matches!(self, Why::AgentShell)
    }
}

/// What the window shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// The daemon's page at this address (with its code), on this port.
    Page { address: String, port: u16 },
    Service(Why),
}

/// The core, found: the login shell's environment asked, the executable found on its PATH and
/// trusted. An agent's environment finds nothing and asks nothing; a login shell that cannot be
/// read finds nothing either, and no other PATH is searched.
pub fn find(own: &Env, home: &Path) -> Result<Core, Why> {
    if core::agents(own) {
        return Err(Why::AgentShell);
    }
    let shell = login::shell(own);
    let env = login::environment(&shell, own, home, login::WITHIN).map_err(|said| Why::LoginShell { said })?;
    let (named, exe) = match login::find(&env, core::EXE) {
        Found::Trusted { named, real } => (named, real),
        Found::Untrusted { path, why } => return Err(Why::Untrusted { path: path.display().to_string(), why }),
        Found::Missing => return Err(Why::NotInstalled { install: INSTALL.to_string() }),
    };
    let (data, port) = core::stand_in(own).map_err(|name| Why::Setting { name })?;
    Ok(Core::new(named, exe, &env, data, port, home.to_path_buf()))
}

/// `open --print` for the daemon on `port`, by `until`: its page, when what it printed is the
/// address that signs a window in to that daemon.
fn sign_in(core: &Core, port: u16, until: Instant) -> Shown {
    match core.open(until) {
        Ok(printed) => match core::signed_in(&printed, port) {
            Some(address) => Shown::Page { address, port },
            None => Shown::Service(Why::NotTheDaemons),
        },
        Err(said) => Shown::Service(Why::SignInRefused { said }),
    }
}

/// What the window shows now: `status`, and when a daemon serves, `open --print`, all by
/// `until`. Nothing is started.
pub fn look(core: &Core, until: Instant) -> Shown {
    match core.status(until) {
        Status::Serving { port, .. } => sign_in(core, port, until),
        Status::NotServing => Shown::Service(Why::NotRunning),
        Status::Starting => Shown::Service(Why::Starting),
        Status::Unreadable(said) => Shown::Service(Why::Unreadable { said }),
    }
}

/// "Start the service": `serve`, then `status` again and again until one of the start's ends,
/// within `limit` from now (client.md 3): one deadline for every command and its output, and a
/// page signed in after it is not shown. A `serve` that ends because another holds the
/// directory is no failure: the client goes on asking, and the winner's page is what opens.
pub fn start(core: &Core, logs: &Path, limit: Duration, every: Duration) -> Shown {
    let until = Instant::now() + limit;
    let serving = match core.serve(logs, until) {
        Ok(s) => s,
        Err(words) => return Shown::Service(Why::Refused { words }),
    };
    let late = || Shown::Service(Why::Deadline { seconds: limit.as_secs(), log: serving.log.display().to_string() });
    let mut free_since: Option<Instant> = None;
    loop {
        let ended = serving.ended();
        match core.status(until) {
            Status::Serving { port, .. } => {
                free_since = None;
                if let Shown::Page { address, port } = sign_in(core, port, until) {
                    return if Instant::now() < until { Shown::Page { address, port } } else { late() };
                }
            }
            Status::NotServing => match ended {
                Some(s) if !s.success() => {
                    let since = *free_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= SETTLE {
                        return Shown::Service(Why::Refused { words: core::log_words(&serving.log) });
                    }
                }
                _ => free_since = None,
            },
            // A daemon still starting (this start's, or the one this start lost to) is waited for.
            Status::Starting | Status::Unreadable(_) => free_since = None,
        }
        if Instant::now() >= until {
            return late();
        }
        std::thread::sleep(every.min(until.saturating_duration_since(Instant::now())));
    }
}

/// The start of the daemon the client last signed in to by itself, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Signed {
    pub port: u16,
    pub instance: Option<String>,
    pub at: Instant,
}

/// The page asked for a sign-in (it went to the sign-in path), or a navigation of it failed:
/// `status`, and when a daemon serves, `open --print` and its page, as at the start, all within
/// [`LOOK_WITHIN`]. At most once in [`AGAIN_EVERY`] to one start of the daemon (its port and the
/// tag `status` gives): the second time right after, nothing is signed in, and the `service`
/// view says why. Only a sign-in that ran is counted, against the start it ran for; a look that
/// found no daemon counts nothing. A daemon that is gone is not started.
pub fn again(core: &Core, last: &mut Option<Signed>, now: Instant) -> Shown {
    let until = now + LOOK_WITHIN;
    match core.status(until) {
        Status::Serving { port, instance } => {
            if last.as_ref().is_some_and(|l| l.port == port && l.instance == instance && now.duration_since(l.at) < AGAIN_EVERY) {
                return Shown::Service(Why::SignInLoop);
            }
            *last = Some(Signed { port, instance, at: now });
            sign_in(core, port, until)
        }
        Status::NotServing => Shown::Service(Why::NotRunning),
        Status::Starting => Shown::Service(Why::Starting),
        Status::Unreadable(said) => Shown::Service(Why::Unreadable { said }),
    }
}


