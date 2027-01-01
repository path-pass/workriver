//! One start, one query and then one page or piece per call (M7).
use std::path::Path;

use workriver_sidecar::file::{Item, OpenError, PAGE_BYTES, PAGE_ROWS, Page, Part, Read, Reader};

use super::{exchange_post, json_post};
use crate::ids::{AgentId, MachineId};
use crate::link::wire::{Batch, CONFIRMED, FIELD_BYTES, Output, Stop};
use crate::store::output::{Position, Row};

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("output unavailable: {0}")]
    Unavailable(anyhow::Error),
    #[error("output refused: {0}")]
    Refused(String),
    #[error("this machine was removed")]
    Removed,
    #[error("cannot read output: {1}")]
    Source(Option<String>, anyhow::Error),
}

#[derive(Debug, Clone, Copy)]
pub enum Comparison {
    Level,
    Behind(Position),
    Refused,
}

pub struct OutputSender<'a> {
    socket: &'a Path,
    machine: &'a MachineId,
    table: &'a str,
    agent: AgentId,
    generation: u32,
    file: String,
    path: std::path::PathBuf,
    #[cfg(feature = "stand-in")]
    pub(crate) tap: Option<crate::agents::sidecars::OutputTap>,
    cursor: Cursor,
}

#[derive(Default)]
struct Cursor {
    head: u64,
    at: Position,
}

impl Output {
    async fn exchange(&self, socket: &Path, machine: &MachineId, table: &str,
        #[cfg(feature = "stand-in")] tap: Option<&crate::agents::sidecars::OutputTap>) -> Result<Vec<u8>, OutputError> {
        let body = serde_json::to_vec(self).expect("an output request encodes");
        let head = json_post("output", machine, table, body.len());
        let (status, answer) = exchange_post(socket, &head, &body, #[cfg(feature = "stand-in")] tap).await.map_err(OutputError::Unavailable)?;
        match status {
            200 => Ok(answer),
            410 => Err(OutputError::Removed),
            400..=499 => Err(OutputError::Refused(format!("{status}: {}", String::from_utf8_lossy(&answer)))),
            _ => Err(OutputError::Unavailable(anyhow::anyhow!("{status}: {}", String::from_utf8_lossy(&answer)))),
        }
    }
}

impl<'a> OutputSender<'a> {
    pub async fn compare(socket: &Path, machine: &MachineId, table: &str, items: Vec<(AgentId,String,u32,u64)>)
        -> Result<Vec<Comparison>,OutputError> {
        use crate::link::wire::Difference;
        let mut result = vec![Comparison::Level;items.len()];
        let request = Output { compare: Some(items), agent: None, generation: None, file: None, page: None, stopped: None };
        let answer = request.exchange(socket,machine,table,#[cfg(feature = "stand-in")] None).await?;
        let differences: Vec<Difference> = serde_json::from_slice(&answer).map_err(|e| OutputError::Unavailable(e.into()))?;
        let mut next = 0;
        for item in differences {
            match item {
                Difference::Behind(i,seq,bytes,parts) if (next..result.len()).contains(&i) => {
                    result[i] = Comparison::Behind(Position { seq,bytes,parts });
                    next = i+1;
                }
                Difference::Refused(i,401) if (next..result.len()).contains(&i) => {
                    result[i] = Comparison::Refused;
                    next = i+1;
                }
                _ => return Err(OutputError::Unavailable(anyhow::anyhow!("invalid comparison answer"))),
            }
        }
        Ok(result)
    }

    /// Start here again after a lost answer, including between pieces.
    /// A walk can meet the writer before the format or identity is committed.
    /// Its hello gives us the next turn.
    pub async fn open(path: &Path, agent: &AgentId, generation: u32, socket: &'a Path, machine: &'a MachineId, table: &'a str) -> Result<Option<Self>, OutputError> {
        let reader = match Reader::open(path) {
            Ok(reader) => reader,
            Err(OpenError::NotReady) => return Ok(None),
            Err(error) => return Err(OutputError::Source(None,error.into())),
        };
        let file = reader.file().map_err(|e| OutputError::Source(None,e.into()))?;
        if file.is_empty() { return Ok(None) }
        let mut sender = Self::at(path,agent,generation,socket,machine,table,file,Position::default());
        drop(reader);
        sender.cursor.at = sender.request(None).await?;
        Ok(Some(sender))
    }

    pub(crate) fn at(path: &Path, agent: &AgentId, generation: u32, socket: &'a Path, machine: &'a MachineId, table: &'a str, file: String, at: Position) -> Self {
        Self { socket, machine, table, agent: agent.clone(), generation, file, path: path.to_owned(), cursor: Cursor { head: 0, at },
            #[cfg(feature = "stand-in")]
            tap: None,
        }
    }

    pub(crate) fn confirmed(&self) -> (String,u64) {
        (self.file.clone(),self.position())
    }

    pub(crate) fn more(&self) -> bool { self.cursor.at.seq < self.cursor.head }

    pub fn position(&self) -> u64 { self.cursor.at.seq }

    pub(crate) async fn unreadable(socket: &Path, machine: &MachineId, table: &str, agent: &AgentId, generation: u32, file: Option<String>) -> Result<(), OutputError> {
        let report = Output { compare: None, agent: Some(agent.clone()), generation: Some(generation), file, page: None, stopped: Some(Stop::Source) };
        let answer = report.exchange(socket, machine, table, #[cfg(feature = "stand-in")] None).await?;
        if answer == CONFIRMED.as_bytes() { Ok(()) }
        else { Err(OutputError::Unavailable(anyhow::anyhow!("source error not confirmed"))) }
    }

    async fn request(&self, page: Option<Batch>) -> Result<Position, OutputError> {
        let request = Output { compare: None, agent: Some(self.agent.clone()), generation: Some(self.generation), file: Some(self.file.clone()), page, stopped: None };
        let answer = request.exchange(self.socket, self.machine, self.table, #[cfg(feature = "stand-in")] self.tap.as_ref()).await?;
        serde_json::from_slice(&answer).map_err(|e| OutputError::Unavailable(e.into()))
    }

    /// False when the read found nothing left, including skipped frames.
    pub async fn send(&mut self) -> Result<bool, OutputError> {
        // No open database per history waiting for its next turn.
        #[cfg(feature = "stand-in")]
        if let Some(at) = &self.tap { at("read"); }
        let source = |e| OutputError::Source(Some(self.file.clone()),e);
        let page = {
            let reader = Reader::open(&self.path).map_err(|e| source(e.into()))?;
            self.cursor.page(&reader,self.generation).map_err(source)?
        };
        let Some(page) = page else { return Ok(false) };
        #[cfg(feature = "stand-in")]
        if let Some(at) = &self.tap {
            let part = match &page {
                Batch::Piece { row: Row::Event { part, .. }, .. } => *part,
                Batch::Rows { rows, .. } => match rows.first() { Some(Row::Event {part,..}) => *part, _ => 0 },
                _ => 0,
            };
            at(&format!("send {} {} {part} {}", self.agent, self.position(), self.file));
        }
        self.cursor.at = self.request(Some(page)).await?;
        Ok(true)
    }
}

#[cfg(feature = "dev")]
pub(crate) fn seed(path: &Path, agent: &AgentId, generation: u32, out: &crate::store::output::Output) -> anyhow::Result<()> {
    let reader = Reader::open(path)?;
    let file = reader.file()?;
    let mut cursor = Cursor { head: 0, at: out.position(agent, &file, generation)? };
    while let Some(page) = cursor.page(&reader,generation)? {
        cursor.at = out.append(agent, &file, generation, &page.checked(generation).map_err(anyhow::Error::msg)?)?;
    }
    Ok(())
}

impl Cursor {
    fn page(&mut self, reader: &Reader, generation: u32) -> anyhow::Result<Option<Batch>> {
        let Position { seq: after, bytes: offset, parts } = self.at;
        let page = reader.read(&Read { generation: Some(generation), ..Read::page(Page::After(after), PAGE_ROWS) })?;
        self.head = page.head;
        if page.through == after { return Ok(None) }
        let mut rows = Vec::new();
        let mut through = page.through;
        for entry in page.items {
            rows.push(match entry {
                Item::Unreadable { seq, .. } => Row::Unreadable { seq },
                // A row begun under a smaller page limit may now fit whole.
                // Keep the stored prefix and read the original bytes after it.
                Item::Row(r) if parts > 0 => {
                    let bytes = reader.part(r.seq, Part::Body, offset, PAGE_BYTES)?;
                    let row = Row::Event { seq: r.seq, part: parts + 1, generation: r.generation, turn: r.turn,
                        kind: r.kind, at: r.at, body: String::from_utf8(bytes)?, item: None };
                    return Ok(Some(Batch::Rows { after, through: r.seq, offset, rows: vec![row] }))
                }
                Item::Row(r) => {
                    let item = if r.kind == "tool" {
                        r.body["item"].as_str().filter(|s| s.len() <= FIELD_BYTES).map(str::to_owned)
                    } else { None };
                    Row::Event { seq: r.seq, part: 0, generation: r.generation, turn: r.turn, kind: r.kind,
                        at: r.at, body: r.body.to_string(), item }
                }
                Item::Large { seq, generation, turn, kind, at, body, .. } => {
                    // A gap before the row can be all frames.
                    if seq > after + 1 {
                        through = seq - 1;
                        break
                    }
                    let part = parts + 1;
                    let item = if kind == "tool" && part == 1 { reader.tool_item(seq, FIELD_BYTES)? } else { None };
                    let mut bytes = reader.part(seq, Part::Body, offset, PAGE_BYTES)?;
                    if let Err(e) = std::str::from_utf8(&bytes) {
                        if e.error_len().is_some() { return Err(e.into()) }
                        bytes.truncate(e.valid_up_to());
                    }
                    anyhow::ensure!(!bytes.is_empty(), "row {seq} ended before its size");
                    let last = offset + bytes.len() == body;
                    let row = Row::Event { seq, part, generation, turn, kind, at, body: String::from_utf8(bytes)?, item };
                    if !last { return Ok(Some(Batch::Piece { after, offset, row })) }
                    return Ok(Some(Batch::Rows { after, through: seq, offset, rows: vec![row] }))
                }
            });
        }
        Ok(Some(Batch::Rows { after, through, offset: 0, rows }))
    }
}
