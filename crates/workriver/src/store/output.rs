//! The data service's copy of the agents' output (data.md 6.2).
//! Its writer and readers are independent of the main database.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use rusqlite::{Connection, OptionalExtension, params};

use super::database::Store;
use super::{ReadHandle, Result, Schema, Table, Version};
use crate::ids::AgentId;
use crate::agents::output::{At, OutputPage, Where};
use crate::agents::question;
use workriver_sidecar::file::{self, Item, PAGE_BYTES, PAGE_ROWS};

pub(super) fn schema() -> Result<Schema> {
    Schema::new(vec![Version {
        tables: vec![
            Table {
                name: "output_file",
                columns: &["agent_id", "file", "generation", "seq"],
                key: &["agent_id", "file", "generation"],
            },
            Table {
                name: "output",
                columns: &["agent_id", "file", "seq", "part", "generation", "turn", "kind", "at", "body", "item", "unreadable"],
                key: &["agent_id", "file", "generation", "seq", "part"],
            },
        ],
        step: |c| c.execute_batch("
            CREATE TABLE output_file(
                agent_id TEXT NOT NULL, file TEXT NOT NULL, generation INTEGER NOT NULL, seq INTEGER NOT NULL,
                PRIMARY KEY(agent_id, file, generation));
            CREATE TABLE output(
                agent_id TEXT NOT NULL, file TEXT NOT NULL, seq INTEGER NOT NULL, part INTEGER NOT NULL,
                generation INTEGER NOT NULL, turn INTEGER, kind TEXT, at TEXT, body TEXT, item TEXT,
                unreadable INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(agent_id, file, generation, seq, part));
            CREATE INDEX output_item ON output(agent_id, file, generation, item, seq) WHERE item IS NOT NULL;
        "),
    }])
}

struct Stop {
    file: Option<String>,
    generation: u32,
    reason: String,
}

pub struct Output {
    writer: Mutex<Store>,
    read: ReadHandle,
    stopped: Mutex<HashMap<AgentId, Vec<Stop>>>,
    pub(crate) changed: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    #[cfg(feature = "stand-in")]
    pub writer_times: std::sync::OnceLock<[std::sync::atomic::AtomicU64; 2]>,
    #[cfg(feature = "stand-in")]
    pub at_commit: std::sync::OnceLock<Box<dyn Fn(bool, &str, u64) + Send + Sync>>,
}

/// One whole event (part zero), a piece of its body, or just the number of an unreadable row.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Row {
    Event { seq: u64, part: u32, generation: u32, turn: u32, kind: String, at: String, body: String, item: Option<String> },
    Unreadable { seq: u64 },
}

/// The last complete row and the prefix already committed of its successor.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Position {
    pub seq: u64,
    pub bytes: usize,
    pub parts: u32,
}

/// A page checked at the boundary, before replay or gap handling.
#[derive(Debug)]
pub struct Page {
    after: u64,
    through: u64,
    offset: usize,
    rows: Vec<Row>,
}

impl Page {
    /// Whole rows (frames may be absent), or the last piece of the next row.
    pub fn rows(after: u64, through: u64, offset: usize, rows: Vec<Row>) -> std::result::Result<Self, String> {
        if through < after {
            return Err(format!("output page goes backwards (after {after}, through {through})"));
        }
        if offset != 0 && !matches!(rows.as_slice(), [Row::Event { part: 1.., .. }]) {
            return Err("only a piece may start at a nonzero byte offset".into());
        }
        for row in &rows {
            match *row {
                Row::Event { seq, part: 0, .. } | Row::Unreadable { seq } => {
                    if seq <= after || seq > through {
                        return Err(format!("output row {seq} outside page (after {after}, through {through})"));
                    }
                }
                Row::Event { seq, .. } => {
                    if rows.len() != 1 || Some(seq) != after.checked_add(1) || through != seq {
                        return Err("last piece must be alone on its page with seq = through = after + 1".into());
                    }
                }
            }
        }
        Ok(Self { after, through, offset, rows })
    }

    /// A non-final piece leaves the position before its row.
    pub fn piece(after: u64, offset: usize, row: Row) -> std::result::Result<Self, String> {
        if !matches!(row, Row::Event { seq, part: 1.., .. } if Some(seq) == after.checked_add(1)) {
            return Err("output piece must be an event with part >= 1 and seq = after + 1".into());
        }
        Ok(Self { after, through: after, offset, rows: vec![row] })
    }

    /// Its whole `message` rows.
    pub(crate) fn messages(&self) -> impl Iterator<Item = question::Row<'_>> {
        self.rows.iter().filter_map(|row| match row {
            Row::Event { seq, part: 0, kind, at, body, .. } if kind == "message" => Some(question::Row { seq: *seq, at, body }),
            _ => None,
        })
    }
}

fn position(c: &Connection, agent: &str, file: &str, generation: u32) -> Result<Position> {
    let stored = c.query_row(
        "SELECT f.seq, coalesce(sum(octet_length(o.body)), 0), count(o.part)
         FROM output_file f LEFT JOIN output o
           ON o.agent_id=f.agent_id AND o.file=f.file AND o.generation=f.generation AND o.seq=f.seq+1 AND o.part>0
         WHERE f.agent_id=?1 AND f.file=?2 AND f.generation=?3 GROUP BY f.seq",
        params![agent, file, generation], |r| Ok(Position { seq: r.get(0)?, bytes: r.get(1)?, parts: r.get(2)? })
    ).optional()?;
    Ok(stored.unwrap_or_default())
}

fn body(c: &Connection, agent: &str, file: &str, generation: u32, seq: u64) -> Result<serde_json::Value> {
    let mut stmt = c.prepare_cached("SELECT body FROM output WHERE agent_id=?1 AND file=?2 AND generation=?3 AND seq=?4 ORDER BY part")?;
    let mut rows = stmt.query(params![agent, file, generation, seq])?;
    let mut text = String::new();
    while let Some(r) = rows.next()? {
        text.push_str(&r.get::<_, String>(0)?);
    }
    Ok(serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)))
}

impl Output {
    pub(crate) fn close_writer(&self) {
        self.writer.lock().unwrap_or_else(PoisonError::into_inner).close();
    }

    /// One snapshot. Walk just the headers in index order. Sum bytes of a
    /// split row before deciding whether to fetch any of its body.
    pub(crate) fn page(&self, agent: &AgentId, from: &Where, limit: usize) -> Result<OutputPage> {
        Self::page_on(&*self.read.reader()?, agent.as_str(), from, limit)
    }

    fn page_on(c: &Connection, agent: &str, from: &Where, limit: usize) -> Result<OutputPage> {
        let tx = c.unchecked_transaction()?;
        let mut head = tx.query_row("SELECT file,generation,seq FROM output_file
            WHERE agent_id=?1 ORDER BY generation DESC LIMIT 1", [agent],
            |r| Ok(At::new(r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.unwrap_or_default();
        let now = tx.query_row("SELECT coalesce(max(rowid),0) FROM output", [], |r| r.get::<_,i64>(0))?;
        let forward = matches!(from,Where::After(_));
        let (order, cmp) = if forward { ("ASC",">") } else { ("DESC","<=") };
        let at = match from { Where::End => None, Where::After(a) | Where::Before(a) => Some(a) };
        // A follow from the end needs every newly completed row, including
        // late rows behind the logical head. Rowids only mark writes in this
        // append-only database. Never use arrival order as display order.
        let seen = at.and_then(|a| a.seen);
        let through = at.and_then(|a| a.through).unwrap_or(now);
        let bound = at.filter(|a| a.seen.is_none() || a.through.is_some());
        let mut changed = HashMap::new();
        if let Some(since) = seen {
            let mut stmt = tx.prepare("SELECT generation, min(seq) FROM output NOT INDEXED
                WHERE rowid>?1 AND rowid<=?2 AND agent_id=?3 GROUP BY generation")?;
            let mut rows = stmt.query(params![since,through,agent])?;
            while let Some(r) = rows.next()? {
                changed.insert(r.get::<_,u32>(0)?,r.get::<_,u64>(1)?);
            }
        }
        let mut starts = tx.prepare(&format!(
            "SELECT file,generation,seq FROM output_file WHERE agent_id=?1 ORDER BY generation {order}"))?;
        let mut starts = starts.query([agent])?;
        let mut stmt = tx.prepare(&format!(
            "SELECT seq, turn, kind, at, unreadable, sum(octet_length(body))
             FROM output WHERE agent_id=?1 AND file=?2 AND generation=?3 AND seq<=?4 AND seq {cmp} ?5
             GROUP BY seq HAVING max(rowid)<=?6 ORDER BY seq {order}"))?;
        let mut page = OutputPage::empty();
        let mut bytes = 0;
        let limit = limit.clamp(1, PAGE_ROWS);
        let mut more = false;
        'starts: while let Some(start) = starts.next()? {
            let file: String = start.get(0)?;
            let generation: u32 = start.get(1)?;
            let end: u64 = start.get(2)?;
            let mut edge = if forward { 0 } else { end };
            if let Some(a) = bound {
                if Some(generation) == a.generation { edge = if forward { a.seq } else { a.seq.saturating_sub(1) } }
                else if (Some(generation) < a.generation) == forward { continue }
            }
            if seen.is_some() {
                let Some(first) = changed.get(&generation) else { continue };
                edge = edge.max(first - 1);
            }
            let mut rows = stmt.query(params![agent, file, generation, end, edge, through])?;
            while let Some(r) = rows.next()? {
                let size = r.get::<_, Option<usize>>(5)?.unwrap_or(0);
                if page.items.len() == limit || (size <= PAGE_BYTES && bytes + size > PAGE_BYTES) {
                    more = true;
                    break 'starts
                }
                let seq = r.get(0)?;
                let key = At::new(file.clone(),generation,seq);
                if r.get(4)? {
                    page.items.push((key,Item::Unreadable { seq, generation: Some(generation) }));
                    continue
                }
                let (turn, kind, at) = (r.get(1)?, r.get(2)?, r.get(3)?);
                if size > PAGE_BYTES {
                    bytes += 64;
                    page.items.push((key,Item::Large { seq, generation, turn, kind, at, body: size, raw: 0 }));
                } else {
                    bytes += size;
                    page.items.push((key,Item::Row(file::Row { seq, generation, turn, kind, at, body: body(&tx, agent, &file, generation, seq)?, raw: None })));
                }
            }
        }
        head.seen = Some(through);
        if !forward {
            page.items.reverse();
            if more { page.older = page.items.first().map(|(k,_)| k.clone()) }
            if matches!(from,Where::Before(_)) && let Some((last,_)) = page.items.last() { head = last.clone() }
        } else if more {
            head = page.items.last().unwrap().0.clone();
            head.seen = seen;
            head.through = Some(through);
            page.newer = Some(head.clone());
        }
        page.upto = head;
        Ok(page)
    }

    /// Legacy row-only requests must agree with every known complete copy.
    pub(crate) fn sources(&self, agent: &AgentId, seq: u64) -> Result<Vec<(String,u32)>> {
        if seq > i64::MAX as u64 { return Ok(Vec::new()) }
        let c = self.read.reader()?;
        let mut stmt = c.prepare("SELECT file,generation FROM output_file f
            WHERE agent_id=?1 AND seq>=?2 AND EXISTS (
                SELECT 1 FROM output o WHERE o.agent_id=f.agent_id AND o.file=f.file
                AND o.generation=f.generation AND o.seq=?2) LIMIT 2")?;
        Ok(stmt.query_map(params![agent.as_str(),seq],|r| Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn latest_file(&self, agent: &AgentId, file: Option<&str>) -> Result<Option<(String, u32)>> {
        Ok(self.read.reader()?.query_row("SELECT file,generation FROM output_file WHERE agent_id=?1 AND (?2 IS NULL OR file=?2)
            ORDER BY generation DESC LIMIT 1", params![agent.as_str(),file], |r| Ok((r.get(0)?,r.get(1)?))).optional()?)
    }

    /// R11 and, only for an authorized file change, R13. Select the
    /// matching headers first, then assemble just those bodies.
    pub(crate) fn request(&self, agent: &AgentId, generation: u32, seq: u64, change: bool)
        -> Result<Option<(file::Row, Option<file::Row>)>>
    {
        let agent = agent.as_str();
        let c = self.read.reader()?;
        let tx = c.unchecked_transaction()?;
        let Some((file, head)) = tx.query_row("SELECT file,seq FROM output_file WHERE agent_id=?1 AND generation=?2",
            params![agent,generation], |r| Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?))).optional()? else { return Ok(None) };
        if seq > head { return Ok(None) }
        let header = |r: &rusqlite::Row<'_>| Ok((r.get(0)?, r.get(1)?, r.get(2)?));
        let whole = |(seq, turn, at), kind: &str| -> Result<_> {
            Ok(file::Row { seq, generation, turn, at, kind: kind.into(), body: body(&tx, agent, &file, generation, seq)?, raw: None })
        };
        let found = tx.query_row("SELECT seq, turn, at FROM output
            WHERE agent_id=?1 AND file=?2 AND seq=?3 AND generation=?4 AND kind='request' ORDER BY part LIMIT 1",
            params![agent, file, seq, generation], header).optional()?;
        let Some(row) = found else { return Ok(None) };
        let request = whole(row, "request")?;
        let tool = if change && let Some(item) = request.body["item"].as_str() {
            tx.query_row("SELECT seq, turn, at FROM output
                WHERE agent_id=?1 AND file=?2 AND generation=?3 AND item=?4 AND kind='tool' AND seq<=?5
                ORDER BY seq DESC LIMIT 1", params![agent, file, generation, item, head], header)
                .optional()?.map(|row| whole(row, "tool")).transpose()?
        } else { None };
        Ok(Some((request, tool)))
    }

    #[cfg(feature = "stand-in")]
    #[inline(never)]
    fn held_at(&self, committed: bool, agent: &str, through: u64) {
        if let Some(at) = self.at_commit.get() { at(committed,agent,through) }
    }

    #[cfg(feature = "stand-in")]
    #[inline(never)]
    fn measure_writer(&self, waiting: std::time::Instant, acquired: std::time::Instant) {
        let held = acquired.elapsed();
        let [wait, hold] = self.writer_times.get().unwrap();
        wait.fetch_max((acquired - waiting).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        hold.fetch_max(held.as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(feature = "stand-in")]
    pub fn check_flush(&self) {
        self.writer.lock().unwrap().write(None, |c| {
            super::database::assert_flush_settings(c, cfg!(target_os = "macos"));
            Ok::<_, super::Error>(())
        }).unwrap();
    }

    pub(crate) fn open(data: &Path) -> Result<Self> {
        Self::at(data, true)
    }

    #[cfg(feature = "stand-in")]
    pub(crate) fn fixture(data: &Path) -> Result<Self> {
        Self::at(data, false)
    }

    fn at(data: &Path, durable: bool) -> Result<Self> {
        let store = Store::open(&data.join("output.sqlite"), &schema()?, durable)?;
        Ok(Self { read: store.read_handle(), writer: Mutex::new(store), stopped: Default::default(), changed: Default::default(),
            #[cfg(feature = "stand-in")]
            at_commit: Default::default(),
            #[cfg(feature = "stand-in")]
            writer_times: Default::default(),
        })
    }

    pub(crate) fn stop(&self, agent: &AgentId, file: Option<&str>, generation: u32, reason: String) {
        let mut stopped = self.stopped.lock().unwrap();
        let stops = stopped.entry(agent.clone()).or_default();
        if stops.last().is_some_and(|s| s.generation == generation && s.file.as_deref() == file && s.reason == reason) {
            return
        }
        stops.retain(|s| s.generation != generation || s.file.as_deref() != file);
        stops.push(Stop { file: file.map(str::to_owned), generation, reason });
        drop(stopped);
        if let Some(notify) = self.changed.get() { notify() }
    }

    pub fn stopped(&self, agent: &AgentId) -> Option<String> {
        Some(self.stopped.lock().unwrap().get(agent)?.last()?.reason.clone())
    }

    fn clear_stop(&self, agent: &AgentId, file: &str, generation: u32) -> bool {
        let mut stopped = self.stopped.lock().unwrap();
        let Some(stops) = stopped.get_mut(agent) else { return false };
        let before = stops.len();
        stops.retain(|s| s.generation != generation || s.file.as_deref().is_some_and(|f| f != file));
        let removed = stops.len() != before;
        if stops.is_empty() { stopped.remove(agent); }
        removed
    }

    /// A level comparison has no new page to announce the change.
    pub(crate) fn level(&self, agent: &AgentId, file: &str, generation: u32) {
        if self.clear_stop(agent, file, generation) && let Some(notify) = self.changed.get() { notify() }
    }

    /// One reader for the batch. A refused item has no lookup.
    pub(crate) fn positions<'a>(&self, files: impl Iterator<Item=Option<(&'a AgentId,&'a str,u32)>>)
        -> Result<Vec<Option<Position>>> {
        let reader = self.read.reader()?;
        files.map(|pair| pair.map(|(a,f,g)| position(&reader,a.as_str(),f,g)).transpose()).collect()
    }

    pub fn position(&self, agent: &AgentId, file: &str, generation: u32) -> Result<Position> {
        position(&*self.read.reader()?, agent.as_str(), file, generation)
    }

    /// Return the committed position even on a replay or a gap. The source may
    /// have passed rows that are never sent, including a whole page of frames.
    pub fn append(&self, agent: &AgentId, file: &str, generation: u32, page: &Page) -> Result<Position> {
        self.append_page(agent, file, generation, page, #[cfg(feature = "stand-in")] None)
    }

    fn append_page(&self, agent: &AgentId, file: &str, generation: u32, page: &Page, #[cfg(feature = "stand-in")] commit_us: Option<&mut u128>) -> Result<Position> {
        let Page { after, through, offset, ref rows } = *page;
        let id = agent;
        let agent = agent.as_str();
        #[cfg(feature = "stand-in")]
        let waiting = self.writer_times.get().map(|_| std::time::Instant::now());
        let writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(feature = "stand-in")]
        let times = waiting.map(|start| (start, std::time::Instant::now()));
        let ((stored, advanced), _) = writer.write(#[cfg(feature = "stand-in")] commit_us, |c| -> Result<_> {
            let current = position(c, agent, file, generation)?;
            if after != current.seq || offset != current.bytes {
                return Ok((current, false));
            }
            c.execute("INSERT INTO output_file(agent_id, file, generation, seq)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(agent_id, file, generation) DO UPDATE SET seq=excluded.seq", params![agent, file, generation, through])?;
            let mut stored = Position { seq: through, bytes: 0, parts: 0 };
            let mut insert = c.prepare("INSERT INTO output(agent_id, file, seq, part, generation, turn, kind, at, body, item)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)")?;
            for row in rows {
                match row {
                    Row::Event { seq, part, generation, turn, kind, at, body, item } => {
                        if after == through {
                            stored.bytes = offset + body.len();
                            stored.parts = current.parts + 1;
                        }
                        insert.execute(params![agent, file, seq, part, generation, turn, kind, at, body, item])?;
                    }
                    Row::Unreadable { seq } => {
                        c.execute("INSERT INTO output(agent_id, file, generation, seq, part, unreadable) VALUES (?1, ?2, ?3, ?4, 0, 1)",
                            params![agent, file, generation, seq])?;
                    }
                }
            }
            #[cfg(feature = "stand-in")]
            self.held_at(false, agent, through);
            Ok((stored, through > after))
        })?;
        if advanced { self.clear_stop(id, file, generation); }
        drop(writer);
        #[cfg(feature = "stand-in")]
        if let Some((start, acquired)) = times { self.measure_writer(start, acquired); }
        #[cfg(feature = "stand-in")]
        self.held_at(true, agent, stored.seq);
        if advanced && let Some(notify) = self.changed.get() { notify() }
        Ok(stored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Fresh;
    use crate::store::Error;
    use crate::store::database::assert_flush_settings;

    fn delta(seq: u64) -> Row {
        event(seq, 0, r#"{"text":"字"}"#)
    }

    fn event(seq: u64, part: u32, body: &str) -> Row {
        Row::Event { seq, part, generation: 2, turn: 3, kind: "delta".into(), at: "now".into(), body: body.into(), item: None }
    }

    fn rows(after: u64, through: u64, rows: Vec<Row>) -> Page {
        Page::rows(after, through, 0, rows).unwrap()
    }

    fn count(out: &Output) -> u64 {
        out.read.reader().unwrap().query_row("SELECT count(*) FROM output", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn sizing_large_rows_and_an_unfinished_piece_skips_overflow_pages() {
        use rusqlite::ffi;
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let a = AgentId::new();
        // Keep overflow pages in the WAL. A direct read from the main file can bypass the cache.
        out.writer.lock().unwrap().write(None, |c| {
            c.execute_batch("PRAGMA wal_autocheckpoint=0")?;
            Ok::<_, Error>(())
        }).unwrap();
        let piece = "x".repeat(PAGE_BYTES);
        for seq in 1..=3 {
            out.append(&a, "f", 2, &Page::piece(seq - 1, 0, event(seq, 1, &piece)).unwrap()).unwrap();
            if seq < 3 {
                out.append(&a, "f", 2, &Page::rows(seq - 1, seq, piece.len(), vec![event(seq, 2, "字")]).unwrap()).unwrap();
            }
        }
        // A fresh reader needs only the headers and indexes. Even one 4 MiB
        // piece needs more than 32 pages at SQLite's largest page size (64 KiB).
        let c = out.read.reader().unwrap();
        c.execute_batch("PRAGMA mmap_size=0; PRAGMA cache_size=32").unwrap();
        let misses = || {
            let mut n = 0;
            // SAFETY: this thread owns the connection and both counter outputs.
            let rc = unsafe { ffi::sqlite3_db_status(c.handle(), ffi::SQLITE_DBSTATUS_CACHE_MISS, &mut n, &mut 0, 1) };
            assert_eq!(rc, ffi::SQLITE_OK);
            n
        };
        let page = Output::page_on(&c, a.as_str(), &Where::End, 3).unwrap();
        assert_eq!(page.items.len(), 2);
        assert!(page.items.iter().all(|(_,i)| matches!(i, Item::Large { body, .. } if *body == PAGE_BYTES + 3)));
        let listing = misses();
        assert_eq!(position(&c, a.as_str(), "f", 2).unwrap(), Position { seq: 2, bytes: PAGE_BYTES, parts: 1 });
        let resume = misses();
        // Check that the counter sees a real body read on this connection.
        c.query_row("SELECT body FROM output WHERE seq=1 AND part=1", [], |r| r.get::<_, String>(0)).unwrap();
        let full = misses();
        assert!(listing < 32 && resume < 32 && full > 32, "page misses: listing {listing}, resume {resume}, body {full}");
    }

    #[test]
    fn reopening_keeps_keys_settings_rows_and_start_positions() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let a = AgentId::new();
        let out = Output::fixture(dir.path()).unwrap();
        out.writer.lock().unwrap().write(None, |c| {
            assert_flush_settings(c, false);
            Ok::<_, Error>(())
        }).unwrap();
        assert_eq!(out.position(&a, "f", 2).unwrap().seq, 0);
        let tool = Row::Event { seq: 1, part: 1, generation: 2, turn: 6, kind: "tool".into(),
            at: "then".into(), body: r#"{"item":"x"}"#.into(), item: Some("x".into()) };
        out.append(&a, "f", 2, &rows(0, 1, vec![tool])).unwrap();
        out.append(&a, "g", 2, &rows(0, 1, vec![delta(1)])).unwrap();
        out.append(&a, "f", 2, &rows(1, 3, vec![delta(2)])).unwrap();
        drop(out);

        let out = Output::open(dir.path()).unwrap();
        out.writer.lock().unwrap().write(None, |c| {
            assert_flush_settings(c, cfg!(target_os = "macos"));
            assert_eq!(c.pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))?, "wal");
            Ok::<_, Error>(())
        }).unwrap();
        let c = out.read.reader().unwrap();
        let key = |table| c.query_row("SELECT group_concat(name, ',' ORDER BY pk) FROM pragma_table_info(?1) WHERE pk > 0",
            [table], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(key("output"), "agent_id,file,generation,seq,part");
        assert_eq!(key("output_file"), "agent_id,file,generation");
        assert_eq!(count(&out), 3);
        assert_eq!(out.position(&a, "f", 2).unwrap().seq, 3);
        assert_eq!(out.position(&a, "g", 2).unwrap().seq, 1);
        assert_eq!(c.query_row("SELECT group_concat(file, ',' ORDER BY file) FROM output_file", [], |r| r.get::<_, String>(0)).unwrap(), "f,g");
        assert!(c.query_row("SELECT generation=2 AND turn=6 AND kind='tool' AND at='then' AND body=?1 AND item='x' AND unreadable=0
            FROM output WHERE file='f' AND seq=1 AND part=1", [r#"{"item":"x"}"#], |r| r.get::<_, bool>(0)).unwrap());
    }

    #[test]
    fn failure_mid_page_rolls_back_rows_and_position() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let a = AgentId::new();
        let out = Output::fixture(dir.path()).unwrap();
        out.append(&a, "f", 2, &rows(0, 1, vec![delta(1)])).unwrap();
        // Only this writer sees the trigger. Fail after the first insert of the new page.
        out.writer.lock().unwrap().write(None, |c| {
            c.execute_batch("CREATE TEMP TRIGGER stop BEFORE INSERT ON output
                WHEN NEW.seq=3 AND EXISTS(SELECT 1 FROM output WHERE seq=2)
                BEGIN SELECT RAISE(ABORT, 'page interrupted'); END")?;
            Ok::<_, Error>(())
        }).unwrap();
        let err = out.append(&a, "f", 2, &rows(1, 3, vec![delta(2), delta(3)])).unwrap_err();
        assert!(err.to_string().contains("page interrupted"), "{err}");
        drop(out);
        let out = Output::fixture(dir.path()).unwrap();
        assert_eq!(out.position(&a, "f", 2).unwrap().seq, 1);
        assert_eq!(count(&out), 1);
    }

    #[test]
    fn a_failed_position_read_is_not_zero() {
        use rusqlite::hooks::{AuthContext, Authorization};
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let mut c = out.read.reader().unwrap();
        let a = AgentId::new();
        out.append(&a, "f", 2, &rows(0, 1, vec![delta(1)])).unwrap();
        assert_eq!(position(&c, a.as_str(), "f", 2).unwrap().seq, 1);
        c.authorizer(Some(|_: AuthContext<'_>| Authorization::Deny)).unwrap();
        assert!(matches!(position(&c, a.as_str(), "f", 2), Err(Error::Sql(_))));
    }

    #[test]
    fn a_backwards_page_names_its_bounds_instead_of_answering_as_a_replay() {
        let err = Page::rows(17, 12, 0, vec![]).unwrap_err();
        assert!(err.contains("page") && err.contains("17") && err.contains("12"), "{err}");
    }

    #[test]
    fn rows_must_follow_the_start_and_stay_within_the_page() {
        for row in [delta(3), Row::Unreadable { seq: 5 }] {
            let err = Page::rows(3, 4, 0, vec![row]).unwrap_err();
            assert!(err.contains("outside page"), "{err}");
        }
    }

    #[test]
    fn a_piece_must_be_part_of_the_next_event() {
        for row in [delta(1), Row::Unreadable { seq: 1 }, event(2, 1, "a")] {
            let err = Page::piece(0, 0, row).unwrap_err();
            assert!(err.contains("piece"), "{err}");
        }
    }

    #[test]
    fn only_the_last_piece_can_pass_its_row_and_it_travels_alone() {
        for (through, rows) in [
            (2, vec![event(1, 2, "b")]),
            (2, vec![event(2, 2, "b")]),
            (1, vec![event(1, 1, "a"), event(1, 2, "b")]),
        ] {
            let err = Page::rows(0, through, 0, rows).unwrap_err();
            assert!(err.contains("last piece"), "{err}");
        }
    }

    #[test]
    fn resending_a_piece_keeps_one_copy_and_only_the_last_advances() {
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let a = AgentId::new();
        let first = Page::piece(0, 0, event(1, 1, "a")).unwrap();
        for _ in 0..2 {
            assert_eq!(out.append(&a, "f", 2, &first).unwrap().seq, 0);
        }
        assert_eq!(out.position(&a, "f", 2).unwrap().seq, 0);
        assert_eq!(count(&out), 1);
        let last = Page::rows(0, 1, 1, vec![event(1, 2, "b")]).unwrap();
        for _ in 0..2 {
            assert_eq!(out.append(&a, "f", 2, &last).unwrap().seq, 1);
        }
        assert_eq!(out.position(&a, "f", 2).unwrap().seq, 1);
        let c = out.read.reader().unwrap();
        assert_eq!(c.query_row("SELECT group_concat(body, '' ORDER BY part) FROM output", [], |r| r.get::<_, String>(0)).unwrap(), "ab");
    }

    #[test]
    fn a_changed_split_resumes_from_stored_bytes() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let a = AgentId::new();
        let out = Output::fixture(dir.path()).unwrap();
        out.append(&a, "f", 2, &Page::piece(0, 0, event(1, 1, "ab")).unwrap()).unwrap();
        drop(out);
        let out = Output::fixture(dir.path()).unwrap();
        let at = out.position(&a, "f", 2).unwrap();
        assert_eq!(at, Position { seq: 0, bytes: 2, parts: 1 });
        // A sender cutting at "a" would offer "bc". Neither a replay nor a gap can advance.
        for offset in [1, 3] {
            let wrong = Page::rows(0, 1, offset, vec![event(1, 2, "bc")]).unwrap();
            assert_eq!(out.append(&a, "f", 2, &wrong).unwrap(), at);
        }
        let last = Page::rows(0, 1, at.bytes, vec![event(1, at.parts + 1, &"abc"[at.bytes..])]).unwrap();
        assert_eq!(out.append(&a, "f", 2, &last).unwrap(), Position { seq: 1, bytes: 0, parts: 0 });
        let c = out.read.reader().unwrap();
        assert_eq!(c.query_row("SELECT group_concat(body, '' ORDER BY part) FROM output", [], |r| r.get::<_, String>(0)).unwrap(), "abc");
    }

    #[test]
    fn a_late_first_piece_cannot_lose_the_second_piece() {
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let a = AgentId::new();
        let first = Page::piece(0, 0, event(1, 1, "字")).unwrap();
        assert_eq!(out.append(&a, "f", 2, &first).unwrap(), Position { seq: 0, bytes: 3, parts: 1 });
        let second = Page::piece(0, 3, event(1, 2, "b")).unwrap();
        out.append(&a, "f", 2, &second).unwrap();
        assert_eq!(out.append(&a, "f", 2, &first).unwrap(), Position { seq: 0, bytes: 4, parts: 2 });
        out.append(&a, "f", 2, &Page::rows(0, 1, 4, vec![event(1, 3, "c")]).unwrap()).unwrap();
        let c = out.read.reader().unwrap();
        assert_eq!(c.query_row("SELECT group_concat(body, '' ORDER BY part) FROM output", [], |r| r.get::<_, String>(0)).unwrap(), "字bc");
    }

    #[test]
    fn replay_and_gap_answer_with_the_stored_position() {
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let a = AgentId::new();
        assert_eq!(out.append(&a, "f", 2, &rows(0, 1, vec![delta(1)])).unwrap().seq, 1);
        assert_eq!(out.append(&a, "f", 2, &rows(0, 1, vec![delta(1)])).unwrap().seq, 1);
        assert_eq!(out.append(&a, "f", 2, &rows(2, 3, vec![delta(3)])).unwrap().seq, 1);
        assert_eq!(out.position(&a, "f", 2).unwrap().seq, 1);
        assert_eq!(count(&out), 1);
        assert_eq!(out.append(&a, "f", 2, &rows(1, 2, vec![delta(2)])).unwrap().seq, 2);
        assert_eq!(out.append(&a, "f", 2, &rows(0, 1, vec![delta(1)])).unwrap().seq, 2);
        assert_eq!(count(&out), 2);
    }

    #[test]
    fn frames_and_unreadable_rows_advance_the_position() {
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let a = AgentId::new();
        assert_eq!(out.append(&a, "f", 2, &rows(0, 0, vec![])).unwrap().seq, 0);
        assert_eq!(out.append(&a, "f", 2, &rows(0, 10, vec![])).unwrap().seq, 10);
        assert_eq!(count(&out), 0);
        let empty = out.page(&a, &Where::End, 1).unwrap();
        assert!(empty.items.is_empty() && empty.upto.seq == 10);
        assert_eq!(out.append(&a, "f", 2, &rows(10, 12, vec![Row::Unreadable { seq: 11 }, delta(12)])).unwrap().seq, 12);
        assert_eq!(out.append(&a, "f", 2, &rows(12, 13, vec![delta(13)])).unwrap().seq, 13);
        assert_eq!(out.position(&a, "f", 2).unwrap().seq, 13);
        assert_eq!(count(&out), 3);
        // A trailing frame advances the cursor without leaving a page of nothing.
        out.append(&a, "f", 2, &rows(13, 14, vec![])).unwrap();
        let page = out.page(&a, &Where::After(empty.upto), 3).unwrap();
        assert!(matches!(page.items[0].1, Item::Unreadable { seq: 11, generation: Some(2) }));
        assert_eq!((page.items.len(), page.newer, page.upto.seq), (3, None, 14));
        assert_eq!(out.page(&a, &Where::End, 3).unwrap().older, None);
        let c = out.read.reader().unwrap();
        assert!(c.query_row("SELECT unreadable=1 AND body IS NULL AND kind IS NULL FROM output WHERE seq=11 AND part=0",
            [], |r| r.get::<_, bool>(0)).unwrap());
    }
}

#[cfg(test)]
mod cost {
    //! Explicit measurements only. Columns are microseconds, WAL pages and pages checkpointed.
    use super::*;
    use crate::ids::Fresh;
    use std::time::Instant;

    fn wal(c: &Connection, mode: &str) -> (usize, usize) {
        c.query_row(&format!("PRAGMA wal_checkpoint({mode})"), [], |r| {
            assert_eq!(r.get::<_, i32>(0)?, 0);
            Ok((r.get(1)?, r.get(2)?))
        }).unwrap()
    }

    fn pairs(name: &str, bytes: usize, mut measure: impl FnMut(bool) -> (u128, usize, usize)) {
        let count = if std::env::var_os("PERF_SMOKE").is_some() { 2 } else { 201 };
        let mut pairs = Vec::new();
        for i in 0..=count {
            let mut pair = [(0,0,0); 2];
            for on in [i % 2 == 0, i % 2 != 0] {
                pair[on as usize] = measure(on);
            }
            if i > 0 { pairs.push(pair); }
        }
        println!("{}", serde_json::json!({"item":name,"bytes":bytes,"os":std::env::consts::OS,"off_on":pairs}));
    }

    #[test]
    #[ignore = "measure on an idle disk"]
    fn output_commit_pairs() {
        for (name, count, bytes, part) in [("ordinary",500,128,0), ("near",1,PAGE_BYTES-128,0), ("piece",1,PAGE_BYTES,1)] {
            let dir = tempfile::tempdir().unwrap();
            let out = Output::open(dir.path()).unwrap();
            let body = format!("\"{}\"", "x".repeat(bytes-2));
            pairs(name, count * bytes, |on| {
                {
                    let writer = out.writer.lock().unwrap();
                    let c = writer.measured_connection();
                    c.pragma_update(None, "fullfsync", on).unwrap();
                    c.pragma_update(None, "checkpoint_fullfsync", on).unwrap();
                    crate::store::database::assert_flush_settings(c, on);
                }
                let mut rows = (1..=count as u64).map(|seq| Row::Event {
                    seq, part, generation: 1, turn: 1, kind: "message".into(),
                    at: "2026-01-01T00:00:00Z".into(), body: body.clone(), item: None,
                }).collect::<Vec<_>>();
                let page = if part == 0 { Page::rows(0, count as u64, 0, rows) } else { Page::piece(0, 0, rows.pop().unwrap()) }.unwrap();
                let mut us = u128::MAX;
                let pos = out.append_page(&AgentId::new(), "0123456789abcdef0123456789abcdef", 1, &page, Some(&mut us)).unwrap();
                assert_eq!((pos.seq, pos.bytes), if part == 0 { (count as u64, 0) } else { (0, bytes) });
                assert_ne!(us, u128::MAX, "missing commit timing");
                let (log, done) = wal(out.writer.lock().unwrap().measured_connection(), "NOOP");
                assert!(log > 0);
                (us, log, done)
            });
        }
    }

    #[test]
    #[ignore = "measure on an idle disk"]
    fn agent_checkpoint_pairs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        workriver_sidecar::file::Writer::open(&path, 1).unwrap();
        let c = Connection::open(path).unwrap();
        c.execute_batch("PRAGMA synchronous=FULL; PRAGMA fullfsync=OFF; PRAGMA wal_autocheckpoint=0").unwrap();
        assert_eq!(c.pragma_query_value(None, "journal_mode", |r| r.get::<_,String>(0)).unwrap(), "wal");
        let bytes = 4_096_000;
        c.execute("INSERT INTO event(generation,turn,kind,at,body) VALUES (1,1,'message','now',?1)", ["x".repeat(bytes)]).unwrap();
        wal(&c, "TRUNCATE");
        let mut flip = false;
        let mut expected = None;
        pairs("checkpoint", bytes, |on| {
            c.pragma_update(None, "checkpoint_fullfsync", on).unwrap();
            for (key, value) in [("synchronous",2), ("fullfsync",0), ("checkpoint_fullfsync",i32::from(on))] {
                assert_eq!(c.pragma_query_value(None, key, |r| r.get::<_,i32>(0)).unwrap(), value);
            }
            flip = !flip;
            assert_eq!(c.execute("UPDATE event SET body=?1 WHERE seq=1", [if flip {"y"} else {"x"}.repeat(bytes)]).unwrap(), 1);
            let (log, done) = wal(&c, "NOOP");
            assert!(log > 0 && done == 0);
            assert_eq!(*expected.get_or_insert(log), log);
            let start = Instant::now();
            let result = wal(&c, "FULL");
            let us = start.elapsed().as_micros();
            assert_eq!(result, (log,log));
            (us, log, log)
        });
    }

    #[cfg(feature = "dev")]
    #[test]
    #[ignore = "measure the year on the build machine"]
    fn output_disk() {
        use crate::dev::seed;
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let (data, profile, expected) = if let Some(base) = std::env::var_os("OUTPUT_YEAR") {
            let base = Path::new(&base);
            let report: serde_json::Value = serde_json::from_slice(&fs::read(base.join("seed.json")).unwrap()).unwrap();
            assert_eq!(report["profile"], "year");
            (base.join("data"), "year".to_owned(), report["output_files"].as_u64().unwrap() as usize)
        } else {
            let data = dir.path().join("seed");
            let profile = if std::env::var_os("PERF_SMOKE").is_none() { "year" } else { "small" };
            let local = seed::harnesses(&[], &std::env::current_exe().unwrap()).unwrap();
            let report = seed::run(&data, seed::profile::named(profile).unwrap(), 1, &local).unwrap();
            (data, report.profile, report.output_files)
        };
        let out = Output::open(&data).unwrap();
        let size = |p: &Path| match fs::metadata(p) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => panic!("{e}"),
        };
        let mut source = 0;
        let mut files = 0;
        for e in fs::read_dir(data.join("agents")).unwrap() {
            let dir = e.unwrap().path();
            let path = dir.join("output.sqlite");
            if !path.try_exists().unwrap() { continue }
            let id = AgentId::parse(dir.file_name().unwrap().to_str().unwrap()).unwrap();
            let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            let (file, g, head): (String,u32,u64) = db.query_row(
                "SELECT value,generation,seq FROM meta,event WHERE key='file' ORDER BY seq DESC LIMIT 1",
                [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
            if out.position(&id, &file, g).unwrap().seq < head { crate::link::client::seed(&path, &id, g, &out).unwrap(); }
            assert_eq!(out.position(&id, &file, g).unwrap().seq, head);
            files += 1;
            source += size(&path) + size(&dir.join("output.sqlite-wal"));
        }
        assert_eq!(files, expected);
        let database = |name: &str| {
            let path = data.join(name);
            let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            let mut st = db.prepare("SELECT name,pgsize FROM dbstat WHERE aggregate=TRUE ORDER BY name").unwrap();
            let mut pages = serde_json::Map::new();
            for row in st.query_map([], |r| Ok((r.get::<_,String>(0)?, r.get::<_,u64>(1)?))).unwrap() {
                let (table, bytes) = row.unwrap();
                let rows = if db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)", [&table], |r| r.get::<_,bool>(0)).unwrap() {
                    Some(db.query_row(&format!("SELECT count(*) FROM \"{}\"",table.replace('"',"\"\"")), [], |r| r.get::<_,u64>(0)).unwrap())
                } else { None };
                pages.insert(table, serde_json::json!({"bytes":bytes,"rows":rows}));
            }
            assert!(!pages.is_empty());
            serde_json::json!({"bytes":size(&path),"wal":size(&data.join(format!("{name}-wal"))),"objects":pages})
        };
        let db = Connection::open(data.join("workriver.sqlite")).unwrap();
        let (messages, longest, agents): (usize,usize,usize) = db.query_row(
            "SELECT (SELECT count(*) FROM message), max(n), (SELECT count(*) FROM agent WHERE generation>0)
             FROM (SELECT count(*) n FROM message WHERE thread_root IS NULL AND intent_id IS NOT NULL GROUP BY intent_id)",
            [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        if profile == "year" { assert!(messages >= 500_000 && longest >= 60_000 && agents >= 12_000); }
        let (delta, bodies): (u64,u64) = out.read.reader().unwrap().query_row(
            "SELECT sum(iif(kind='delta',octet_length(body),0)),sum(octet_length(body)) FROM output",[], |r| Ok((r.get(0)?,r.get(1)?))).unwrap();
        println!("{}", serde_json::json!({"item":18,"profile":profile,"messages":messages,"longest":longest,"started":agents,
            "source_files":files,"source_bytes":source,"delta_bytes":delta,"body_bytes":bodies,
            "main":database("workriver.sqlite"),"output":database("output.sqlite")}));
    }
}
