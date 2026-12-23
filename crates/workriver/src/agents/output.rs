//! R13 reads all starts in the data service's copy. Only an explicit frame read
//! opens the owning machine's sidecar file. Both use the same positions (page.md 21.2).

use std::path::{Path, PathBuf};

use workriver_sidecar::file::{self, Got, Item, Read, Reader};
use workriver_sidecar::launch::OUTPUT_FILE;
use workriver_unit::{Fault, FaultKind};

use super::{AgentsStore, O, found, reference};
use crate::access::{Action, Caller, Error, Target, Why, authorize};
use crate::ids::{AgentId, MachineId};

/// The identity of a row within this agent. For a forward read from the
/// end, `seen` marks the writes already read and `through` bounds a batch
/// while more pages of it remain.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct At {
    pub file: String,
    /// Unknown only when paging a raw file past an unreadable start.
    pub generation: Option<u32>,
    pub seq: u64,
    pub seen: Option<i64>,
    pub through: Option<i64>,
}

impl At {
    pub fn new(file: String, generation: u32, seq: u64) -> Self {
        Self { file, generation: Some(generation), seq, ..Self::default() }
    }
}

/// Which page: after a position, before one, or the last rows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Where {
    After(At),
    Before(At),
    End,
}

/// A page of an agent's output and where to go on from (rule 4): `older` and `newer` only
/// when more remains that way, `upto` always: where the page was read up to forward, which a
/// read to catch up goes on from. `file_changed`: the position named another file than the
/// agent's present one, which was read from its start (or, read back, from its end).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OutputPage {
    pub items: Vec<(At,Item)>,
    pub older: Option<At>,
    pub newer: Option<At>,
    pub upto: At,
    pub file_changed: bool,
}

/// R13: whether `agent`'s output may be read by the caller here. The user; a teamlead for a
/// worker of its intent. The read follows this check.
pub fn readable<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, agent: &AgentId) -> Result<super::Agent, Error> {
    let p = c.principal(view)?;
    let a = found("agent", agent, b.agent(O, view, agent)?)?;
    authorize(&p, Action::ReadOutput, &Target::agent(reference(&a)))?;
    Ok(a)
}

impl Where {
    pub(crate) fn in_file(&self, id: &str) -> (file::Page, bool) {
        match self {
            Where::After(at) if at.file == id => (file::Page::After(at.seq), false),
            Where::Before(at) if at.file == id => (file::Page::Before(at.seq), false),
            Where::After(_) => (file::Page::After(0), true),
            Where::Before(_) => (file::Page::End, true),
            Where::End => (file::Page::End, false),
        }
    }
}

impl OutputPage {
    pub(crate) fn empty() -> Self {
        Self { items: Vec::new(), older: None, newer: None, upto: At::default(), file_changed: false }
    }
}

pub fn unavailable() -> Error {
    Error::Missing(Why::new("output.unavailable","The original file or row is no longer available."))
}

fn located(id: &str, item: Item) -> (At,Item) {
    let generation = match &item {
        Item::Row(r) => Some(r.generation),
        Item::Large { generation, .. } => Some(*generation),
        Item::Unreadable { generation, .. } => *generation,
    };
    (At { file: id.into(), generation, seq: item.seq(), ..At::default() },item)
}

pub fn raw(data: &Path, agent: &AgentId, from: &Where, limit: usize, wanted: Option<&str>) -> Result<OutputPage, Error> {
    let Some(r) = open(data, agent)? else {
        return if wanted.is_some() { Err(unavailable()) } else { Ok(OutputPage::empty()) }
    };
    let id = r.file().map_err(|e| unreadable(agent, e))?;
    if wanted.is_some_and(|file| file != id) { return Err(unavailable()) }
    let (page, file_changed) = from.in_file(&id);
    let Got { items, through, head } = r.read(&Read { raw: true, ..Read::page(page, limit) }).map_err(|e| unreadable(agent, e))?;
    let items = items.into_iter().map(|i| located(&id,i)).collect::<Vec<_>>();
    let mut upto = items.last().map(|(key,_)| key.clone()).unwrap_or_else(|| match from {
        Where::After(a) if a.file == id => a.clone(),
        _ => At { file: id, ..At::default() },
    });
    let mut older = None;
    let mut newer = None;
    if matches!(page,file::Page::After(_)) {
        upto.seq = through;
        if through < head { newer = Some(upto.clone()) }
    } else if through > 0 {
        older = items.first().map(|(key,_)| key.clone());
    }
    Ok(OutputPage { items, older, newer, upto, file_changed })
}

/// The file identity and actual row header come from the same open reader.
/// A missing row never falls through to the one after it.
pub fn row(data: &Path, agent: &AgentId, seq: u64) -> Result<Option<(At,Item)>, Error> {
    let Some(before) = seq.checked_sub(1) else { return Ok(None) };
    let Some(r) = open(data, agent)? else { return Ok(None) };
    let id = r.file().map_err(|e| unreadable(agent, e))?;
    let got = r.read(&Read { raw: true, ..Read::page(file::Page::After(before), 1) }).map_err(|e| unreadable(agent, e))?;
    Ok(got.items.into_iter().next().filter(|i| i.seq() == seq).map(|i| located(&id,i)))
}

/// Before moves, all starts of an agent have the same owner. Resolve an
/// original only after R13, never from a machine named by the caller.
pub fn owner(a: &super::Agent) -> Result<&MachineId, Error> {
    a.machine.as_ref().ok_or_else(unavailable)
}

fn file_of(data: &Path, agent: &AgentId) -> PathBuf {
    data.join("agents").join(agent.as_str()).join(OUTPUT_FILE)
}

fn metadata(path: &Path, directory: bool) -> Result<Option<u64>, Error> {
    let failed = |why| Error::Fault(Fault::new(FaultKind::Unavailable, why));
    match std::fs::symlink_metadata(path) {
        Ok(m) if (directory && m.is_dir()) || (!directory && m.is_file()) => Ok(Some(m.len())),
        Ok(_) => Err(failed("output is not a regular file or its parent is not a directory".into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(failed(format!("output metadata cannot be read: {e}"))),
    }
}

pub(super) fn directory(path: &Path) -> Result<bool, Error> {
    Ok(metadata(path, true)?.is_some())
}

/// Check the components as well as the final file. SQLite may open
/// its journal and shared memory beside a read-only database.
fn sizes(data: &Path, agent: &AgentId) -> Result<Option<u64>, Error> {
    let dir = data.join("agents").join(agent.as_str());
    if !directory(&dir)? { return Ok(None) }
    let Some(bytes) = metadata(&dir.join(OUTPUT_FILE), false)? else { return Ok(None) };
    let wal = metadata(&dir.join(format!("{OUTPUT_FILE}-wal")), false)?.unwrap_or(0);
    metadata(&dir.join(format!("{OUTPUT_FILE}-shm")), false)?;
    metadata(&dir.join(format!("{OUTPUT_FILE}-journal")), false)?;
    Ok(Some(bytes + wal))
}

/// `agent`'s output file opened for reading, as every file a harness can write in the agent's
/// directory is opened: a regular file only, never through a link (the reader's open follows
/// none either, for the moment between the look and the open). None when it has none.
fn open(data: &Path, agent: &AgentId) -> Result<Option<Reader>, Error> {
    if !directory(&data.join("agents"))? || sizes(data,agent)?.is_none() { return Ok(None) }
    let path = file_of(data, agent);
    Reader::open(&path).map(Some).map_err(|e| unreadable(agent, e))
}

/// This machine's output files (page.md 6.2): each agent's that has one, its size with its
/// `-wal`. A name under `agents/` that is no agent's id is not an agent's directory.
pub fn files(data: &Path) -> Result<Vec<(AgentId, u64)>, Error> {
    let dir = data.join("agents");
    let cannot = |e: std::io::Error| Error::Fault(Fault::new(FaultKind::Unavailable, format!("{} cannot be read: {e}", dir.display())));
    if !directory(&dir)? { return Ok(Vec::new()) }
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(cannot(e)),
    };
    let mut out = Vec::new();
    for e in entries {
        let Some(agent) = e.map_err(cannot)?.file_name().to_str().and_then(|n| AgentId::parse(n).ok()) else { continue };
        if let Some(bytes) = sizes(data,&agent)? { out.push((agent,bytes)); }
    }
    out.sort();
    Ok(out)
}

fn unreadable(agent: &AgentId, e: impl std::fmt::Display) -> Error {
    Error::Fault(Fault::new(FaultKind::Unavailable, format!("agent {agent}'s output file cannot be read: {e}")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use workriver_sidecar::file::{Row, Tx, Writer};

    use super::{file_of, row as frame};
    use crate::ids::{AgentId, Fresh};

    fn row(seq: u64, generation: u32, kind: &str, body: serde_json::Value) -> Row {
        Row { seq, generation, turn: 1, kind: kind.into(), at: "t".into(), body, raw: None }
    }

    /// A position in another file than the agent's present one reads the present file from
    /// its start forward, from its end back, and says so; no file yet is read up to a file of
    /// no identity, so the file that comes is another.
    #[test]
    fn a_position_in_another_file_reads_the_present_one_and_says_so() {
        use super::{At, Where, raw};
        let data = workriver_sidecar::testing::output_dir();
        let agent = AgentId::new();
        let none = raw(data.path(), &agent, &Where::End, 10, None).unwrap();
        assert_eq!((none.items.len(), none.upto.clone(), none.older, none.newer), (0, At::default(), None, None));
        let path = file_of(data.path(), &agent);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (mut w, _) = Writer::open(&path, 1).unwrap();
        w.commit(&Tx { entries: vec![], rows: (1..=3).map(|n| row(n, 1, "message", json!({"n": n}))).collect() }).unwrap();
        let forward = raw(data.path(), &agent, &Where::After(none.upto), 2, None).unwrap();
        assert!(forward.file_changed && forward.items.first().map(|(_,i)| i.seq()) == Some(1), "{forward:?}");
        assert_eq!((forward.newer.as_ref().map(|a| a.seq), forward.upto.seq), (Some(2), 2), "more remains forward");
        let rest = raw(data.path(), &agent, &Where::After(forward.upto.clone()), 2, None).unwrap();
        assert_eq!((rest.file_changed, rest.items.len(), rest.newer, rest.upto.seq), (false, 1, None, 3), "read to the end");
        let back = raw(data.path(), &agent, &Where::Before(At::new("another".into(),1,2)), 2, None).unwrap();
        assert!(back.file_changed && back.items.last().map(|(_,i)| i.seq()) == Some(3), "read back from the end: {back:?}");
    }

    /// A file that is a link (to another agent's file) or a pipe is not read: it is refused
    /// as no regular file, at once.
    #[test]
    fn a_frame_in_a_link_or_a_pipe_is_refused_at_once() {
        use std::os::unix::ffi::OsStrExt;
        let data = tempfile::tempdir().unwrap();
        let (agent, other) = (AgentId::new(), AgentId::new());
        let theirs = file_of(data.path(), &other);
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        let (mut w, _) = Writer::open(&theirs, 1).unwrap();
        w.commit(&Tx { entries: vec![], rows: vec![row(1, 1, "request", json!({"kind": "command"}))] }).unwrap();
        let path = file_of(data.path(), &agent);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&theirs, &path).unwrap();
        let e = frame(data.path(), &agent, 1).unwrap_err();
        assert!(e.to_string().contains("not a regular file"), "a link: {e}");
        std::fs::remove_file(&path).unwrap();
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let d = data.path().to_path_buf();
        std::thread::spawn(move || tx.send(frame(&d, &agent, 1).map_err(|e| e.to_string())).unwrap());
        let e = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("a pipe: no answer").unwrap_err();
        assert!(e.contains("not a regular file"), "a pipe: {e}");
    }
}

#[test]
fn read_the_right_machine_rejects_links_above_the_file_and_in_its_journal() {
    use crate::ids::Fresh;
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let agents = root.join("agents");
    let elsewhere = root.join("other");
    let agent = AgentId::new();
    let dir = agents.join(agent.as_str());
    std::fs::create_dir(&agents).unwrap();
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join(OUTPUT_FILE), b"private").unwrap();
    symlink(&elsewhere, &dir).unwrap();
    assert!(files(root).is_err(), "listed a linked directory");
    assert!(row(root,&agent,1).is_err());
    std::fs::remove_file(&dir).unwrap();
    std::fs::create_dir(&dir).unwrap();
    let db = dir.join(OUTPUT_FILE);
    symlink(elsewhere.join(OUTPUT_FILE),&db).unwrap();
    assert!(files(root).is_err());
    std::fs::remove_file(&db).unwrap();
    std::fs::write(&db, b"abc").unwrap();
    let wal = dir.join(format!("{OUTPUT_FILE}-wal"));
    symlink(elsewhere.join(OUTPUT_FILE),&wal).unwrap();
    assert!(files(root).is_err());
    assert!(row(root,&agent,1).is_err());
    std::fs::remove_file(&wal).unwrap();
    std::fs::write(&wal,b"abcd").unwrap();
    assert_eq!(files(root).unwrap(), [(agent,7)]);
}
