//! `workriver-next serve --data <dir> --port <n>` (page.md 21.3, A0): `node` put together with
//! the real runtime, whose sidecars run this executable with the fake adapter and the fake
//! harness, the only harness this machine has; or, for a harness given by path (`--harness
//! NAME=PATH`, the real-model acceptance), that program under its own adapter.
//!
//! Rule 2's order (page.md 21.2): the executable checks its environment first (the user's
//! marker, no agent's token: [`super::user::here`]); then the directory and its lock, the
//! store and the standing token, the token's file ([`super::user::before_listening`]),
//! and only then the port.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, anyhow};
use workriver_unit::Backend;

use crate::agents::sidecars::Sidecars;
use crate::agents::{self, Detected, Timings};
use crate::node::{Node, Opened, Settings};
use crate::projects;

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

/// The harnesses `serve` was given by path (`--harness NAME=PATH`): each names an adapter of
/// the table (`codex`, `claude`) once, with an absolute path to a file that can be read. Checked
/// before anything is touched; a wrong one is refused with one line.
pub fn harnesses(given: &[String]) -> anyhow::Result<Vec<(String, std::path::PathBuf)>> {
    let mut out: Vec<(String, std::path::PathBuf)> = Vec::new();
    for g in given {
        let Some((name, path)) = g.split_once('=') else { anyhow::bail!("--harness {g}: give it as NAME=PATH") };
        if !["codex", "claude"].contains(&name) {
            anyhow::bail!("--harness {g}: no adapter for the harness {name:?} (codex, claude)");
        }
        let path = std::path::PathBuf::from(path);
        if !path.is_absolute() {
            anyhow::bail!("--harness {g}: the path must be absolute");
        }
        let meta = std::fs::metadata(&path).with_context(|| format!("--harness {g}: {} cannot be read", path.display()))?;
        if !meta.is_file() {
            anyhow::bail!("--harness {g}: {} is not a regular file", path.display());
        }
        if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 == 0 {
            anyhow::bail!("--harness {g}: {} is not executable", path.display());
        }
        if out.iter().any(|(n, _)| n == name) {
            anyhow::bail!("--harness {g}: {name} is given twice");
        }
        out.push((name.to_owned(), path));
    }
    Ok(out)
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
pub fn open(data: &Path, port: u16, given: &[(String, std::path::PathBuf)]) -> anyhow::Result<(Opened, super::Held)> {
    // The directory, made private if it is not there, and its machine, under its lock.
    let data = &std::path::absolute(data).with_context(|| format!("{} cannot be made absolute", data.display()))?;
    super::where_seeded(data)?;
    // Its machine, named under its lock, which is let go just before `node` takes it: a
    // start that loses changes nothing in the directory.
    let super::Claim { me, tag, held, .. } = super::claim(data)?;
    super::user::earlier_start_forgotten(data)?;
    let exe = std::env::current_exe().context("this executable cannot be named")?;
    let opened = Node::open(
        Settings { data: data.to_path_buf(), port, me: me.clone(), timings: Timings::default(), before_listening: Some(super::user::before_listening(data.to_path_buf())) },
        // The sidecars are told the port `node` bound (0 included: it binds once, after the
        // user's token exists).
        |h, port| Arc::new(Sidecars::new(super::sidecar_settings(data, port, &exe, tag, crate::node::login_path()), h.clone())),
    )?;
    let b = opened.parts().b;
    // The fake harness under both names the agents are started with, but a harness given by
    // path, whose version is not read (its handshake says it).
    let path = exe.display().to_string();
    let detected: Vec<Detected> = ["codex", "claude"]
        .iter()
        .map(|h| match given.iter().find(|(n, _)| n == h) {
            Some((_, p)) => Detected { harness: (*h).into(), path: p.display().to_string(), version: None, models: None },
            None => Detected { harness: (*h).into(), path: path.clone(), version: Some("fake".into()), models: None },
        })
        .collect();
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
pub fn start(data: &Path, port: u16, given: &[(String, std::path::PathBuf)], seed_older: Option<&str>) -> anyhow::Result<Served> {
    let (opened, held) = open(data, port, given)?;
    if let Some(id) = seed_older {
        // Two facts a seed cannot leave in SQLite: this start's file went
        // back and its machine reports a later start the database lacks.
        let p = opened.parts();
        let id = crate::ids::AgentId::parse(id)?;
        let a = p.b.read(|v| agents::agent(p.b, v, &id))?.context("no such seeded agent")?;
        let machine = a.machine.context("the seeded agent has no machine")?;
        p.b.write(|u| crate::link::server::ahead(p.b, u, &machine, &id, a.generation + 1))?;
        p.agents.looks.file_older(&id, a.generation);
    }
    let node = opened.start()?;
    let mut tag = [0u8; 16];
    crate::ids::random(&mut tag);
    super::user::write_serving(&std::path::absolute(data)?, node.addr().port(), &crate::ids::hex(&tag))?;
    Ok(Served { node, _held: held })
}
