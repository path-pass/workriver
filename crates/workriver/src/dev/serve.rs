//! The development data service. Its machine runs in another process.
//!
//! Rule 2's order (page.md 21.2): the executable checks its environment first (the user's
//! marker, no agent's token: [`super::user::here`]); then the directory and its lock, the
//! store and the standing token, the token's file ([`super::user::before_listening`]),
//! and only then the port.

use std::path::Path;

use anyhow::Context;
use workriver_unit::Backend;

use crate::agents::{self, Timings};
use crate::node::{Node, Opened, Settings};
use crate::projects;

/// What `serve` does first, as a process, before it starts a thread or another process (rule
/// 2 point 3; client.md 3): the environment checked to be the user's ([`super::user::here`]),
/// then the marker, and every other `WORKRIVER_*` it was started with, removed from its own
/// environment. The marker is consumed by the one process it was given to: nothing either service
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
pub fn open(data: &Path, port: Option<u16>) -> anyhow::Result<(Opened, super::Held)> {
    let data = &std::path::absolute(data)?;
    super::where_seeded(data)?;
    let lock = crate::node::serve_lock(data)?;
    let file = crate::settings::for_serve(data)?;
    let port = port.unwrap_or(file.page_port);
    let me = file.machine_id;
    super::user::forget_earlier_start(data)?;
    let held = super::held(data)?;
    let before = super::user::before_listening(data.clone());
    let check = me.clone();
    let opened = Node::data(Settings {
        data: data.clone(), port, me, timings: Timings::default(),
        before_listening: Some(Box::new(move |b, instance| {
            if !b.read(|v| projects::machine(b, v, &check))?.is_some_and(|m| m.state == projects::MachineState::Active) {
                anyhow::bail!("the machine is not registered in this directory");
            }
            before(b, instance)
        })),
    }, lock)?;
    opened.on_opening(|machine, result| match result {
        Ok(()) => println!("bound {machine}"),
        Err(code) => println!("refused {machine}: {code}"),
    });
    let b = opened.parts().b;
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
pub fn start(data: &Path, port: Option<u16>, seed_older: Option<&str>) -> anyhow::Result<Served> {
    let (opened, held) = open(data, port)?;
    listen(opened, held, seed_older)
}

pub fn listen(opened: Opened, held: super::Held, seed_older: Option<&str>) -> anyhow::Result<Served> {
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
    super::user::write_serving(node.parts().data, node.addr().port(), &crate::ids::hex(&tag))?;
    Ok(Served { node, _held: held })
}
