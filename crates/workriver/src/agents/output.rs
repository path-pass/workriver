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

/// A page of an agent's output and where to go on from (rule 4): `older` and `newer` only
/// when more remains that way, `upto` always: where the page was read up to forward, which a
/// read to catch up goes on from. `file_changed`: the position named another file than the
/// agent's present one, which was read from its start (or, read back, from its end).
#[derive(Clone, Debug, PartialEq)]
pub struct OutputPage {
    pub items: Vec<Item>,
    pub older: Option<At>,
    pub newer: Option<At>,
    pub upto: At,
    pub file_changed: bool,
}

/// R13: whether `agent`'s output may be read by the caller here. The user; a teamlead for a
/// worker of its intent. Its file is read after the store's view is closed ([`page`]).
pub fn readable<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, me: &MachineId, agent: &AgentId) -> Result<(), Error> {
    let p = c.principal(view)?;
    let a = found("agent", agent, b.agent(O, view, agent)?)?;
    authorize(&p, Action::ReadOutput, &Target::agent(reference(&a)))?;
    here(&a, me)
}

/// A page of `agent`'s output (sidecar.md 7), `raw` only when asked, at most `limit` rows
/// (clamped by the reader), for a reader [`readable`] let through. An agent that has no file
/// yet (never started) has an empty page, read up to the start of a file of no identity: the
/// file it comes to have is another, read from its start.
pub fn page(data: &Path, agent: &AgentId, from: &Where, limit: usize, raw: bool) -> Result<OutputPage, Error> {
    let Some(r) = open(data, agent)? else {
        return Ok(OutputPage { items: Vec::new(), older: None, newer: None, upto: At { file: String::new(), seq: 0 }, file_changed: false });
    };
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
        file::Page::After(_) => OutputPage { items, older: None, newer: (through < head).then(|| at(through)), upto: at(through), file_changed },
        file::Page::Before(s) => OutputPage { items, older: older(through), newer: None, upto: at(s.saturating_sub(1)), file_changed },
        file::Page::End => OutputPage { items, older: older(through), newer: None, upto: at(head), file_changed },
    })
}

/// One row of `agent`'s present file, the one at `seq`, with its frame (sidecar.md 7), for a
/// reader [`readable`] let through; None when the file has none there.
pub fn row(data: &Path, agent: &AgentId, seq: u64) -> Result<Option<Item>, Error> {
    let Some(before) = seq.checked_sub(1) else { return Ok(None) };
    let Some(r) = open(data, agent)? else { return Ok(None) };
    let got = r.read(&Read { raw: true, ..Read::page(file::Page::After(before), 1) }).map_err(|e| unreadable(agent, e))?;
    Ok(got.items.into_iter().next().filter(|i| i.seq() == seq))
}

/// R11's read: the row `seq` of `agent`'s output file, when it is the `request` of its start
/// `generation` (sidecar.md 5.5; an approval names no file, so the row's kind and start are
/// what tie it): its body whole, one too large for a page read in pieces. None when the file
/// holds no such row.
pub fn request(data: &Path, agent: &AgentId, generation: u32, seq: u64) -> Result<Option<file::Row>, Error> {
    let Some(r) = open(data, agent)? else { return Ok(None) };
    whole(&r, agent, seq, |g, kind| g == generation && kind == "request")
}

/// The change a file request asks for (sidecar.md 5.5; page.md 8.3): the latest `tool` row of
/// its `item` in its start `generation`, one row by the file's index, whole. None when the file
/// holds none yet.
pub fn item(data: &Path, agent: &AgentId, generation: u32, item: &str) -> Result<Option<file::Row>, Error> {
    let Some(r) = open(data, agent)? else { return Ok(None) };
    let Some(seq) = r.item(generation, item).map_err(|e| unreadable(agent, e))? else { return Ok(None) };
    whole(&r, agent, seq, |g, kind| g == generation && kind == "tool")
}

/// The one row at `seq`, whatever it is, when `asked` takes its start and kind: compared here,
/// so that a row that is not the one asked answers at once, never by a scan of the rows after
/// it. Its body whole, one too large for a page read in pieces.
fn whole(r: &Reader, agent: &AgentId, seq: u64, asked: impl Fn(u32, &str) -> bool) -> Result<Option<file::Row>, Error> {
    let Some(before) = seq.checked_sub(1) else { return Ok(None) };
    let got = r.page(file::Page::After(before), 1).map_err(|e| unreadable(agent, e))?;
    Ok(match got.items.into_iter().next().filter(|i| i.seq() == seq) {
        None => None,
        Some(Item::Row(row)) => asked(row.generation, &row.kind).then_some(row),
        Some(Item::Large { generation: g, kind, .. }) if !asked(g, &kind) => None,
        Some(Item::Large { seq, generation, turn, kind, at, body, .. }) => {
            let mut bytes = Vec::with_capacity(body);
            while bytes.len() < body {
                let piece = r.part(seq, file::Part::Body, bytes.len(), body - bytes.len()).map_err(|e| unreadable(agent, e))?;
                if piece.is_empty() {
                    return Err(unreadable(agent, format!("row {seq} ended before its size")));
                }
                bytes.extend(piece);
            }
            let body = serde_json::from_slice(&bytes).map_err(|e| unreadable(agent, format!("row {seq}: {e}")))?;
            Some(file::Row { seq, generation, turn, kind, at, body, raw: None })
        }
        Some(Item::Unreadable { seq }) => return Err(unreadable(agent, format!("row {seq} is not of its columns' types"))),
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

/// `agent`'s output file opened for reading, as every file a harness can write in the agent's
/// directory is opened: a regular file only, never through a link (the reader's open follows
/// none either, for the moment between the look and the open). None when it has none.
fn open(data: &Path, agent: &AgentId) -> Result<Option<Reader>, Error> {
    let path = file_of(data, agent);
    match std::fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Err(unreadable(agent, "it is not a regular file")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unreadable(agent, e)),
    }
    Reader::open(&path).map(Some).map_err(|e| unreadable(agent, e))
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

#[cfg(test)]
mod tests {
    use serde_json::json;
    use workriver_sidecar::file::{Row, Tx, Writer};

    use super::{file_of, request};
    use crate::ids::{AgentId, Fresh};

    fn row(seq: u64, generation: u32, kind: &str, body: serde_json::Value) -> Row {
        Row { seq, generation, turn: 1, kind: kind.into(), at: "t".into(), body, raw: None }
    }

    /// The request is the row at its `seq` of its kind and start, a large one read whole; the
    /// row at `seq` of another kind or start is none.
    #[test]
    fn a_request_is_its_row_of_its_kind_and_start_a_large_one_read_whole() {
        let data = tempfile::tempdir().unwrap();
        let agent = AgentId::new();
        assert_eq!(request(data.path(), &agent, 1, 1).unwrap(), None, "no file yet");
        let path = file_of(data.path(), &agent);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (mut w, _) = Writer::open(&path, 1).unwrap();
        let text = "z".repeat(5 * 1024 * 1024);
        let rows = vec![row(1, 1, "message", json!({"text": "small"})), row(2, 1, "request", json!({"text": text})), row(3, 1, "request", json!({"kind": "command"})), row(4, 1, "message", json!({"text": text}))];
        w.commit(&Tx { entries: vec![], rows: rows.clone() }).unwrap();
        assert_eq!(request(data.path(), &agent, 1, 3).unwrap(), Some(rows[2].clone()));
        assert_eq!(request(data.path(), &agent, 1, 2).unwrap(), Some(rows[1].clone()), "larger than a page, read whole");
        for (what, generation, seq) in [("a row of another kind", 1, 1), ("a large row of another kind", 1, 4), ("another start", 2, 3), ("past every row", 1, 5), ("no seq", 1, 0)] {
            assert_eq!(request(data.path(), &agent, generation, seq).unwrap(), None, "{what}");
        }
    }

    /// A position in another file than the agent's present one reads the present file from
    /// its start forward, from its end back, and says so; no file yet is read up to a file of
    /// no identity, so the file that comes is another.
    #[test]
    fn a_position_in_another_file_reads_the_present_one_and_says_so() {
        use super::{At, Where, page};
        let data = tempfile::tempdir().unwrap();
        let agent = AgentId::new();
        let none = page(data.path(), &agent, &Where::End, 10, false).unwrap();
        assert_eq!((none.items.len(), none.upto.clone(), none.older, none.newer), (0, At { file: String::new(), seq: 0 }, None, None));
        let path = file_of(data.path(), &agent);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (mut w, _) = Writer::open(&path, 1).unwrap();
        w.commit(&Tx { entries: vec![], rows: (1..=3).map(|n| row(n, 1, "message", json!({"n": n}))).collect() }).unwrap();
        let forward = page(data.path(), &agent, &Where::After(none.upto), 2, false).unwrap();
        assert!(forward.file_changed && forward.items.first().map(|i| i.seq()) == Some(1), "{forward:?}");
        assert_eq!((forward.newer.as_ref().map(|a| a.seq), forward.upto.seq), (Some(2), 2), "more remains forward");
        let rest = page(data.path(), &agent, &Where::After(forward.upto.clone()), 2, false).unwrap();
        assert_eq!((rest.file_changed, rest.items.len(), rest.newer, rest.upto.seq), (false, 1, None, 3), "read to the end");
        let back = page(data.path(), &agent, &Where::Before(At { file: "another".into(), seq: 2 }), 2, false).unwrap();
        assert!(back.file_changed && back.items.last().map(|i| i.seq()) == Some(3), "read back from the end: {back:?}");
    }

    /// A page at the edge gives no position that would read nothing: one row seen from the end
    /// has no `older`; rows forward of which only frames remain have no `newer`.
    #[test]
    fn a_page_at_the_edge_gives_no_position_that_reads_nothing() {
        use super::{Where, page};
        let data = tempfile::tempdir().unwrap();
        let agent = AgentId::new();
        let path = file_of(data.path(), &agent);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let (mut w, _) = Writer::open(&path, 1).unwrap();
        w.commit(&Tx { entries: vec![], rows: vec![row(1, 1, "message", json!({"n": 1})), row(2, 1, "frame", json!({"n": 2}))] }).unwrap();
        let end = page(data.path(), &agent, &Where::End, 1, false).unwrap();
        assert_eq!((end.items.len(), end.older.clone()), (1, None), "{end:?}");
        let forward = page(data.path(), &agent, &Where::After(super::At { file: end.upto.file.clone(), seq: 0 }), 1, false).unwrap();
        assert_eq!((forward.items.len(), forward.newer.clone(), forward.upto.seq), (1, None, 2), "{forward:?}");
    }

    /// A file that is a link (to another agent's file) or a pipe is not read: it is refused
    /// as no regular file, at once.
    #[test]
    fn a_request_in_a_link_or_a_pipe_is_refused_at_once() {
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
        let e = request(data.path(), &agent, 1, 1).unwrap_err();
        assert!(e.to_string().contains("not a regular file"), "a link: {e}");
        std::fs::remove_file(&path).unwrap();
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let d = data.path().to_path_buf();
        std::thread::spawn(move || tx.send(request(&d, &agent, 1, 1).map_err(|e| e.to_string())).unwrap());
        let e = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("a pipe: no answer").unwrap_err();
        assert!(e.contains("not a regular file"), "a pipe: {e}");
    }
}
