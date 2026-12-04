//! `workriver-next serve --data <dir> --port <n>` (page.md 21.3, A0): `node` put together with
//! the real runtime, whose sidecars run this executable with the fake adapter and the fake
//! harness, the only harness this machine has; until A2 `node` is given the stand-ins of
//! [`super::stand`] for `inputs` and `sync`. On a new directory this machine takes the page
//! machine's role before anything starts; on one it served before, it keeps it.
//!
//! Rule 2's order (page.md 21.2): the executable checks its environment first (the user's
//! marker, no agent's token: [`super::user::here`]); then the directory and its lock, the
//! store and the standing token, L2's case and the token's file ([`super::user::before_listening`]),
//! and only then the port.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, anyhow};
use workriver_store::Sqlite;
use workriver_unit::Backend;

use super::stand::Stand;
use crate::access::{self, Caller, Connection, Standing};
use crate::agents::sidecars::Sidecars;
use crate::agents::{self, Detected, Timings};
use crate::node::{Node, Opened, Settings, Unbuilt};
use crate::projects::{self, Here, How, PageMachine};

/// What `sync` would remember of the page machine; `serve` fills it from the store.
type Remembered = Arc<Mutex<Option<PageMachine>>>;

fn here(me: &crate::ids::MachineId, remembered: &Remembered, service_runs: bool) -> Here<Sqlite> {
    let r = Arc::clone(remembered);
    Here { me: me.clone(), service_runs, remembered: Box::new(move |_| Ok(r.lock().unwrap_or_else(PoisonError::into_inner).clone())) }
}

/// What `serve` does first, as a process, before it starts a thread or another process (rule
/// 2 point 3; client.md 3): the environment checked to be the user's ([`super::user::here`]),
/// then the marker, and every other `WORKRIVER_*` it was started with, removed from its own
/// environment. The marker is consumed by the one process it was given to: nothing `serve`
/// starts (the login shell it reads PATH from, a sidecar, the harness a sidecar starts, and
/// whatever they start) inherits it, and each is given only its own `WORKRIVER_*` (a sidecar
/// its two tokens and the agent's marker; a harness its token, the marker, `WORKRIVER_HOME`
/// and `WORKRIVER_PORT`).
///
/// # Safety
///
/// No other thread of this process may run: it changes the environment.
pub unsafe fn the_users_marker_consumed() -> anyhow::Result<()> {
    super::user::here()?;
    let ours: Vec<std::ffi::OsString> = std::env::vars_os().map(|(k, _)| k).filter(|k| k.as_encoded_bytes().starts_with(b"WORKRIVER_")).collect();
    for k in ours {
        // SAFETY: the caller's: one thread.
        unsafe { std::env::remove_var(k) };
    }
    Ok(())
}

/// A daemon of the development build, started.
pub struct Served {
    pub node: Node,
    /// The directory marked held for `status` while this start runs.
    _held: super::Held,
}

/// The daemon put together on `data`, not started: [`start`] is this and its start. A seeded
/// directory that is not where it was made is refused first. The directory stays marked held
/// (for `status`) while the second value lives.
pub fn open(data: &Path, port: u16) -> anyhow::Result<(Opened, super::Held)> {
    // The directory, made private if it is not there, and its machine, under its lock.
    let data = &std::path::absolute(data).with_context(|| format!("{} cannot be made absolute", data.display()))?;
    super::where_seeded(data)?;
    // Its machine, named under its lock, which is let go just before `node` takes it: a
    // start that loses changes nothing in the directory.
    let super::Claim { me, tag, held, .. } = super::claim(data)?;
    super::user::earlier_start_forgotten(data)?;
    let exe = std::env::current_exe().context("this executable cannot be named")?;
    let remembered: Remembered = Arc::default();
    let mut stand: Option<&'static Stand> = None;
    let opened = Node::open(
        Settings { data: data.to_path_buf(), port, me: me.clone(), timings: Timings::default(), before_listening: Some(super::user::before_listening(data.to_path_buf(), me.clone())) },
        super::schema(),
        |b, chat| {
            let st: &'static Stand = Box::leak(Box::new(Stand::new(b, chat, data.to_path_buf())));
            stand = Some(st);
            Unbuilt { others: st, work: st, counter: st, here: here(&me, &remembered, true) }
        },
        // The sidecars are told the port `node` bound (0 included: it binds once, after the
        // user's token exists).
        |h, port| Arc::new(Sidecars::new(super::sidecar_settings(data, port, &exe, tag), h.clone())),
    )?;
    let (b, stand) = (opened.parts().b, stand.expect("node asked for the stand-ins"));
    // The page machine's role: taken on a new directory, kept on an old one.
    let hub = b.read(|v| projects::newest_hub(b, v)).context("the page machine cannot be read")?;
    let page = match hub {
        Some(h) => PageMachine { n: h.n, machine: h.machine },
        None => {
            let secret = access::standing(b, &me, Standing::User).map_err(|e| anyhow!("the user's standing cannot be made: {e}"))?;
            let user = Caller::new(access::authenticate(b, secret.expose()).map_err(|e| anyhow!("{e}"))?, Connection::default(), stand);
            let n = projects::take_page_machine(b, &here(&me, &remembered, false), &user, How::First).map_err(|e| anyhow!("the page machine's role cannot be taken: {e}"))?;
            PageMachine { n, machine: me.clone() }
        }
    };
    *remembered.lock().unwrap_or_else(PoisonError::into_inner) = Some(page);
    // The fake harness under both names the agents are started with.
    let path = exe.display().to_string();
    let detected: Vec<Detected> = ["codex", "claude"].iter().map(|h| Detected { harness: (*h).into(), path: path.clone(), version: Some("fake".into()), models: None }).collect();
    agents::record_harnesses(b, &me, &detected).map_err(|e| anyhow!("the harnesses cannot be recorded: {e}"))?;
    // The places its agents start in: nothing of the next model makes them yet (a start
    // runs its harness in the agent's directory, which must be there), so the daemon makes
    // them for the projects there are when it starts.
    let projects = b.read(|v| projects::open_projects_here(b, v)).context("the projects cannot be read")?;
    for p in projects {
        super::places(data, &p.id)?;
    }
    Ok((opened, held))
}

/// [`open`], then started: the consumer's thread and the listener; then its address written,
/// whole and at once, for `open` and `status` (rule 2: the token file was written before it
/// listened; client.md 3: until then `status` says it is starting), with a tag
/// of this start beside it: 16 random bytes, public, which prove nothing and tell one start
/// from another on the same port (client.md 3: the sign-in path's limit is per start).
pub fn start(data: &Path, port: u16) -> anyhow::Result<Served> {
    let (opened, held) = open(data, port)?;
    let node = opened.start()?;
    let mut tag = [0u8; 16];
    crate::ids::random(&mut tag);
    super::user::write_serving(&std::path::absolute(data)?, node.addr().port(), &crate::ids::hex(&tag))?;
    Ok(Served { node, _held: held })
}
