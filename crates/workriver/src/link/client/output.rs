//! One source file, one query and then one page or piece per call (M7).
use std::path::Path;

use workriver_sidecar::file::{Item, PAGE_BYTES, PAGE_ROWS, Page, Part, Reader};

use super::{exchange_post, json_post};
use crate::ids::{AgentId, MachineId};
use crate::link::wire::{Batch, Output};
use crate::store::output::Row;

#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    #[error("output unavailable: {0}")]
    Unavailable(anyhow::Error),
    #[error("output refused: {0}")]
    Refused(String),
    #[error("cannot read output: {0}")]
    Source(#[from] anyhow::Error),
}

pub struct OutputSender<'a> {
    socket: &'a Path,
    machine: &'a MachineId,
    table: &'a str,
    agent: &'a AgentId,
    file: String,
    reader: Reader,
    after: u64,
    part: u32,
    offset: usize,
}

impl<'a> OutputSender<'a> {
    /// Start here again after a lost answer, including between pieces.
    pub async fn open(path: &Path, agent: &'a AgentId, socket: &'a Path, machine: &'a MachineId, table: &'a str) -> Result<Self, OutputError> {
        let reader = Reader::open(path).map_err(anyhow::Error::from)?;
        let file = reader.file().map_err(anyhow::Error::from)?;
        let mut sender = Self { socket, machine, table, agent, file, reader, after: 0, part: 1, offset: 0 };
        sender.after = sender.request(None).await?;
        Ok(sender)
    }

    pub fn position(&self) -> u64 { self.after }

    async fn request(&mut self, page: Option<Batch>) -> Result<u64, OutputError> {
        let body = serde_json::to_vec(&Output { agent: self.agent.clone(), file: self.file.clone(), page })
            .expect("an output page encodes");
        let head = json_post("output", self.machine, self.table, body.len());
        let (status, answer) = exchange_post(self.socket, &head, &body).await.map_err(OutputError::Unavailable)?;
        match status {
            200 => serde_json::from_slice(&answer).map_err(|e| OutputError::Unavailable(e.into())),
            400..=499 => Err(OutputError::Refused(format!("{status}: {}", String::from_utf8_lossy(&answer)))),
            _ => Err(OutputError::Unavailable(anyhow::anyhow!("{status}: {}", String::from_utf8_lossy(&answer)))),
        }
    }

    /// False when the read found nothing left, including skipped frames.
    pub async fn send(&mut self) -> Result<bool, OutputError> {
        let Some(page) = self.page()? else { return Ok(false) };
        let next = match &page {
            Batch::Piece { row: Row::Event { body, .. }, .. } => Some(self.offset + body.len()),
            _ => None,
        };
        let stored = self.request(Some(page)).await?;
        if let Some(offset) = next.filter(|_| stored == self.after) {
            self.part += 1;
            self.offset = offset;
        } else {
            self.part = 1;
            self.offset = 0;
        }
        self.after = stored;
        Ok(true)
    }

    fn page(&self) -> anyhow::Result<Option<Batch>> {
        let after = self.after;
        let page = self.reader.page(Page::After(after), PAGE_ROWS)?;
        if page.through == after { return Ok(None) }
        let mut rows = Vec::new();
        let mut through = page.through;
        for entry in page.items {
            rows.push(match entry {
                Item::Unreadable { seq } => Row::Unreadable { seq },
                Item::Row(r) => {
                    let item = if r.kind == "tool" { r.body["item"].as_str().map(str::to_owned) } else { None };
                    Row::Event { seq: r.seq, part: 0, generation: r.generation, turn: r.turn, kind: r.kind,
                        at: r.at, body: r.body.to_string(), item }
                }
                Item::Large { seq, generation, turn, kind, at, body, .. } => {
                    // A gap before the row can be all frames.
                    if seq > after + 1 {
                        through = seq - 1;
                        break
                    }
                    let part = self.part;
                    let item = if kind == "tool" && part == 1 { self.reader.tool_item(seq)? } else { None };
                    let mut bytes = self.reader.part(seq, Part::Body, self.offset, PAGE_BYTES)?;
                    if let Err(e) = std::str::from_utf8(&bytes) {
                        if e.error_len().is_some() { return Err(e.into()) }
                        bytes.truncate(e.valid_up_to());
                    }
                    anyhow::ensure!(!bytes.is_empty(), "row {seq} ended before its size");
                    let last = self.offset + bytes.len() == body;
                    let row = Row::Event { seq, part, generation, turn, kind, at, body: String::from_utf8(bytes)?, item };
                    if !last { return Ok(Some(Batch::Piece { after, row })) }
                    return Ok(Some(Batch::Rows { after, through: seq, rows: vec![row] }))
                }
            });
        }
        Ok(Some(Batch::Rows { after, through, rows }))
    }
}
