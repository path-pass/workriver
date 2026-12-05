//! The runtime's record of its executions (sidecar.md 6.0, B4, B5, B8; 6.4):
//! `<data>/agents/machine.sqlite`. Its `action` table is the sidecar crate's, by its schema
//! text; beside each row: the agent, the launch's deadline (for the sweep before a spawn,
//! written when it is first asked), and the launch's mark `may_have_run` (written after
//! `launch.json` and before the child). **The mark `possibly_issued` is written once, before
//! the first signal, with the outcome the execution has if its worker is never heard of
//! again** (B4); ending such an execution is one update of its state. One connection, one
//! writer: this daemon, under the data directory's lock.

use std::path::Path;
use std::sync::Mutex;

use workriver_sidecar::file::ACTION_TABLE;
use workriver_store::rusqlite::{Connection, OptionalExtension, params};

use crate::agents::runtime::ActionId;
use crate::ids::AgentId;

/// The record's file, in `<data>/agents/`.
pub(super) const MACHINE_FILE: &str = "machine.sqlite";

const BESIDE: &str = "
CREATE TABLE IF NOT EXISTS beside(id TEXT NOT NULL, generation INTEGER NOT NULL,
    agent TEXT NOT NULL, boot TEXT, deadline INTEGER,
    may_have_run INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(id, generation));
";

/// Where an execution's record stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Asked for; nothing read under the lock yet.
    Accepted,
    /// Marked before its first signal, with the outcome it has if it is never heard of
    /// again: a signal may have been sent.
    Issued,
    Done,
}

/// One execution's record as it was read.
#[derive(Clone, Debug)]
pub(super) struct Rec {
    pub stage: Stage,
    /// What it was first asked with (6.3: a list's entries whole): the action.
    pub target: String,
    /// `Done`: its outcome; `Issued`: the outcome it has if it is never heard of again.
    pub outcome: Option<String>,
}

/// The launch's deadline: a boot and a time on that boot's own clock, in nanoseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Deadline {
    pub boot: String,
    pub at: u64,
}

pub(super) struct Record {
    conn: Mutex<Connection>,
}

fn stage(s: &str) -> Result<Stage, String> {
    match s {
        "accepted" => Ok(Stage::Accepted),
        "possibly_issued" => Ok(Stage::Issued),
        "done" => Ok(Stage::Done),
        other => Err(format!("an action's state {other:?} is none this daemon writes")),
    }
}

fn now() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    t.as_millis().to_string()
}

fn sql(e: impl std::fmt::Display) -> String {
    format!("{}: {e}", MACHINE_FILE)
}

impl Record {
    /// The record of the data directory `data`, made when it is not there.
    pub fn open(data: &Path) -> Result<Record, String> {
        let path = data.join("agents").join(MACHINE_FILE);
        let conn = Connection::open(&path).map_err(sql)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;").map_err(sql)?;
        conn.execute_batch(ACTION_TABLE).map_err(sql)?;
        conn.execute_batch(BESIDE).map_err(sql)?;
        Ok(Record { conn: Mutex::new(conn) })
    }

    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> workriver_store::rusqlite::Result<T>) -> Result<T, String> {
        let mut c = super::lock(&self.conn);
        f(&mut c).map_err(sql)
    }

    /// The execution `id` of `generation` asked for: its record made `accepted` when it has
    /// none (with `deadline`, which a record that is there keeps as it is), and read.
    pub fn accept(&self, id: &str, generation: u32, kind: &str, target: &str, agent: &AgentId, deadline: Option<&Deadline>) -> Result<Rec, String> {
        self.with(|c| {
            let t = c.transaction()?;
            t.execute(
                "INSERT OR IGNORE INTO action(id, generation, kind, target, state, at) VALUES (?1, ?2, ?3, ?4, 'accepted', ?5)",
                params![id, generation, kind, target, now()],
            )?;
            t.execute(
                "INSERT OR IGNORE INTO beside(id, generation, agent, boot, deadline) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, generation, agent.as_str(), deadline.map(|d| d.boot.clone()), deadline.map(|d| d.at as i64)],
            )?;
            t.commit()
        })?;
        self.read(id, generation)?.ok_or_else(|| format!("the record of {id} is not there after it was written"))
    }

    /// The record of `id` of `generation`; none when there is none.
    pub fn read(&self, id: &str, generation: u32) -> Result<Option<Rec>, String> {
        let row = self.with(|c| {
            c.query_row(
                "SELECT state, outcome, target FROM action WHERE id = ?1 AND generation = ?2",
                params![id, generation],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?)),
            )
            .optional()
        })?;
        let Some((s, outcome, target)) = row else { return Ok(None) };
        Ok(Some(Rec { stage: stage(&s)?, target, outcome }))
    }

    /// The mark, once, before the first signal (B4): `possibly_issued`, with `interrupted`,
    /// the outcome the execution has if its worker is never heard of again.
    pub fn issued(&self, id: &str, generation: u32, interrupted: &str) -> Result<(), String> {
        let n = self.with(|c| c.execute("UPDATE action SET state = 'possibly_issued', outcome = ?3, at = ?4 WHERE id = ?1 AND generation = ?2 AND state = 'accepted'", params![id, generation, interrupted, now()]))?;
        if n != 1 {
            return Err(format!("the record of {id} is not accepted: it is not marked again"));
        }
        Ok(())
    }

    /// An execution marked and no worker of it running (B4): done, with the outcome written
    /// beside its mark. Nothing is read or sent.
    pub fn interrupted(&self, id: &str, generation: u32) -> Result<(), String> {
        let n = self.with(|c| c.execute("UPDATE action SET state = 'done', at = ?3 WHERE id = ?1 AND generation = ?2 AND state = 'possibly_issued'", params![id, generation, now()]))?;
        if n != 1 {
            return Err(format!("the record of {id} is not marked: it is not ended as interrupted"));
        }
        Ok(())
    }

    pub fn done(&self, id: &str, generation: u32, outcome: &str) -> Result<(), String> {
        let n = self.with(|c| c.execute("UPDATE action SET state = 'done', outcome = ?3, at = ?4 WHERE id = ?1 AND generation = ?2", params![id, generation, outcome, now()]))?;
        if n != 1 {
            return Err(format!("the record of {id} is not there to be done"));
        }
        Ok(())
    }

    /// The launch of `agent`'s `generation` may have run (2.2): written after `launch.json`,
    /// before the child.
    pub fn mark(&self, agent: &AgentId, generation: u32) -> Result<(), String> {
        let id = ActionId::launch(agent, generation).0;
        let n = self.with(|c| c.execute("UPDATE beside SET may_have_run = 1 WHERE id = ?1 AND generation = ?2", params![id, generation]))?;
        if n != 1 {
            return Err(format!("no launch record of {agent} generation {generation} to mark"));
        }
        Ok(())
    }

    /// The launch record of `agent`'s `generation`: none when there is none; else whether it
    /// is marked.
    pub fn marked(&self, agent: &AgentId, generation: u32) -> Result<Option<bool>, String> {
        let id = ActionId::launch(agent, generation).0;
        self.with(|c| c.query_row("SELECT may_have_run FROM beside WHERE id = ?1 AND generation = ?2", params![id, generation], |r| r.get::<_, i64>(0)).optional())
            .map(|m| m.map(|m| m != 0))
    }

    /// Whether any launch record of `agent` is marked (B5: no `launch.json` beside one is a
    /// file that was lost).
    pub fn any_marked(&self, agent: &AgentId) -> Result<bool, String> {
        self.with(|c| c.query_row("SELECT EXISTS(SELECT 1 FROM beside WHERE agent = ?1 AND may_have_run = 1)", params![agent.as_str()], |r| r.get::<_, bool>(0)))
    }

    /// The deadline kept with the launch of `agent`'s `generation`; none when its record has
    /// none.
    pub fn deadline(&self, agent: &AgentId, generation: u32) -> Result<Option<Deadline>, String> {
        let id = ActionId::launch(agent, generation).0;
        let row = self.with(|c| {
            c.query_row("SELECT boot, deadline FROM beside WHERE id = ?1 AND generation = ?2", params![id, generation], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<i64>>(1)?))).optional()
        })?;
        Ok(match row {
            Some((Some(boot), Some(at))) => Some(Deadline { boot, at: at as u64 }),
            _ => None,
        })
    }
}
