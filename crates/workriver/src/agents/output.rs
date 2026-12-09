//! An agent's output for the page and the command line (sidecar.md 7; page.md 14.1, 21.2
//! rule 4): pages of its file, read by R13, with the position each read looked up to.
//!
//! Until the output is copied to the data service (services.md 11.3 step 6) the data service
//! and this machine's service are one process, so the read opens the agent's own file here,
//! read-only, through the sidecar crate's reader: a page is the reader's page, its position
//! the file's identity and the `seq` it looked up to. An agent of another machine is not read
//! here. A position in another file than the agent's present one (its file was made again)
//! reads the present file from its start, and the answer says so.

use std::path::{Path, PathBuf};

use workriver_sidecar::file::{self, Got, Item, Read, Reader};
use workriver_sidecar::launch::OUTPUT_FILE;
use workriver_unit::{Fault, FaultKind};

use super::{AgentsStore, O, found, reference};
use crate::access::{Action, Caller, Error, Target, Why, authorize};
use crate::ids::{AgentId, MachineId};

/// Where a read goes on from: a file of the agent (its identity) and a `seq` in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub file: String,
    pub seq: u64,
}

/// Which page: after a position, before one, or the last rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    After(At),
    Before(At),
    End,
}

/// A page of an agent's output and where to go on from (rule 4). `older` is absent when the
/// read reached the file's first row; `newer` when the page was read backwards from a
/// position (its newer side is the page the reader already has). `end`: the read forward
/// reached the file's last row. `file_changed`: the position named another file than the
/// agent's present one, which was read from its start.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputPage {
    pub items: Vec<Item>,
    pub older: Option<At>,
    pub newer: Option<At>,
    pub end: bool,
    pub file_changed: bool,
}

/// R13: a page of `agent`'s output (sidecar.md 7), `raw` only when asked. The user; a
/// teamlead for a worker of its intent. At most `limit` rows (clamped by the reader).
/// An agent that has no file yet (never started) has an empty page with no position.
pub fn output<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, data: &Path, me: &MachineId, agent: &AgentId, from: &Where, limit: usize, raw: bool) -> Result<OutputPage, Error> {
    let p = c.principal(view)?;
    let a = found("agent", agent, b.agent(O, view, agent)?)?;
    authorize(&p, Action::ReadOutput, &Target::agent(reference(&a)))?;
    here(&a, me)?;
    let path = file_of(data, agent);
    match std::fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(OutputPage { items: Vec::new(), older: None, newer: None, end: true, file_changed: false }),
        Err(e) => return Err(unreadable(agent, e)),
    }
    let r = Reader::open(&path).map_err(|e| unreadable(agent, e))?;
    let id = r.file().map_err(|e| unreadable(agent, e))?;
    let ours = |at: &At| at.file == id;
    let (page, file_changed) = match from {
        Where::After(at) if ours(at) => (file::Page::After(at.seq), false),
        Where::Before(at) if ours(at) => (file::Page::Before(at.seq), false),
        Where::After(_) => (file::Page::After(0), true),
        Where::Before(_) => (file::Page::End, true),
        Where::End => (file::Page::End, false),
    };
    let Got { items, through, head } = r.read(&Read { raw, ..Read::page(page, limit) }).map_err(|e| unreadable(agent, e))?;
    let at = |seq| At { file: id.clone(), seq };
    let older = |through| (through > 0).then(|| at(through));
    Ok(match page {
        file::Page::After(_) => OutputPage { items, older: None, newer: Some(at(through)), end: through >= head, file_changed },
        file::Page::Before(_) => OutputPage { items, older: older(through), newer: None, end: false, file_changed },
        file::Page::End => OutputPage { items, older: older(through), newer: Some(at(head)), end: true, file_changed },
    })
}

/// `a` is read on this machine: its machine is this one, or it has none (a role's row never
/// started, which nothing ran for).
pub fn here(a: &super::Agent, me: &MachineId) -> Result<(), Error> {
    match &a.machine {
        Some(m) if m != me => Err(elsewhere(m)),
        Some(_) | None => Ok(()),
    }
}

/// A read a machine answers, of a machine that is not this one: on one machine it is not
/// read (page.md 21.5; a machine cut off is N5's).
pub fn elsewhere(machine: &MachineId) -> Error {
    Error::Invalid(Why::new("machine.elsewhere", format!("machine {machine} is not this one: what it holds is read on it")).with("machine", machine))
}

fn file_of(data: &Path, agent: &AgentId) -> PathBuf {
    data.join("agents").join(agent.as_str()).join(OUTPUT_FILE)
}

/// This machine's output files (page.md 6.2): each agent's that has one, its size with its
/// `-wal`. A name under `agents/` that is no agent's id is not an agent's directory.
pub fn files(data: &Path) -> Result<Vec<(AgentId, u64)>, Error> {
    let dir = data.join("agents");
    let cannot = |e: std::io::Error| Error::Fault(Fault::new(FaultKind::Unavailable, format!("{} cannot be read: {e}", dir.display())));
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(cannot(e)),
    };
    let size = |path: &Path| match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(m.len())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::Fault(Fault::new(FaultKind::Unavailable, format!("{} cannot be read: {e}", path.display())))),
    };
    let mut out = Vec::new();
    for e in entries {
        let Some(agent) = e.map_err(cannot)?.file_name().to_str().and_then(|n| AgentId::parse(n).ok()) else { continue };
        let path = file_of(data, &agent);
        let Some(main) = size(&path)? else { continue };
        let mut wal = path.into_os_string();
        wal.push("-wal");
        out.push((agent, main + size(Path::new(&wal))?.unwrap_or(0)));
    }
    out.sort();
    Ok(out)
}

fn unreadable(agent: &AgentId, e: impl std::fmt::Display) -> Error {
    Error::Fault(Fault::new(FaultKind::Unavailable, format!("agent {agent}'s output file cannot be read: {e}")))
}
