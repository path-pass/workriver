//! The development data service. Its machine runs in another process.

use std::path::Path;

use anyhow::Context;
use workriver_unit::Backend;

use crate::agents;
use crate::node::{Node, Opened};

/// The time a test holds the clock of the machines' notice at, in milliseconds
/// (`ids::machine_now`; every other time stays the system's). The service removes the file
/// once it has taken it.
const CLOCK: &str = "clock";

fn take_clock(data: &Path) -> anyhow::Result<bool> {
    let file = data.join(CLOCK);
    let ms = match std::fs::read_to_string(&file) {
        Ok(ms) => ms.trim().parse()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    crate::ids::machine_clock::hold(ms);
    Ok(true)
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
    let given = std::path::absolute(data)?;
    let data = &crate::node::data_dir(&given)?;
    super::where_seeded(data.path())?;
    let lock = crate::node::serve_lock(data)?;
    super::user::forget_earlier_start(data.path())?;
    let held = super::held(data.path())?;
    if take_clock(data.path())? { std::fs::remove_file(data.path().join(CLOCK))?; }
    let opened = Node::data(data, &given, lock, port)?;
    super::measure::service(opened.parts());
    opened.on_opening(|machine, result| match result {
        Ok(()) => println!("bound {machine}"),
        Err(code) => println!("refused {machine}: {code}"),
    });
    Ok((opened, held))
}

/// Publish the address and a fresh public tag for status after starting.
pub fn start(data: &Path, port: Option<u16>, seed_older: Option<&str>) -> anyhow::Result<Served> {
    let (opened, held) = open(data, port)?;
    listen(opened, held, seed_older)
}

#[inline(never)]
pub fn seed_pause(db: &crate::store::Sqlite, machine: &crate::ids::MachineId, id: &crate::ids::AgentId, generation: u32) -> anyhow::Result<()> {
    db.write(|u| crate::link::server::ahead(db,u,machine,id,generation))?;
    Ok(())
}

pub fn listen(opened: Opened, held: super::Held, seed_older: Option<&str>) -> anyhow::Result<Served> {
    if let Some(id) = seed_older {
        // Two facts a seed cannot leave in SQLite: this start's file went
        // back and its machine reports a later start the database lacks.
        let p = opened.parts();
        let id = crate::ids::AgentId::parse(id)?;
        let a = p.b.read(|v| agents::agent(p.b, v, &id))?.context("no such seeded agent")?;
        let machine = a.machine.context("the seeded agent has no machine")?;
        seed_pause(p.b, &machine, &id, a.generation + 1)?;
        p.agents.looks.file_older(&id, a.generation);
    }
    let node = opened.start()?;
    let mut tag = [0u8; 16];
    crate::ids::random(&mut tag);
    super::user::write_serving(node.parts().data, node.addr().port(), &crate::ids::hex(&tag))?;
    let data = node.parts().data;
    let changes = std::sync::Arc::clone(&node.changes);
    std::thread::spawn(move || loop {
        match take_clock(data) {
            // Only the timer hears of it: what the page is told is the service's own doing.
            Ok(true) => {
                changes.look_again();
                std::fs::remove_file(data.join(CLOCK)).expect("the clock's file is this service's to remove");
            }
            Ok(false) => {}
            Err(e) => eprintln!("the clock cannot be set: {e:#}"),
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    });
    Ok(Served { node, _held: held })
}
