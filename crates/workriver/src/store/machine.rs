//! The runtime's record of its executions (sidecar.md 6.0, B4, B5, B8; 6.4):
//! `<data>/agents/machine.sqlite`. Each `action` has a row in `beside` holding the agent,
//! the launch's deadline (for the sweep before a spawn, written when it is first asked),
//! the launch's mark `may_have_run` (written after
//! `launch.json` and before the child), and the whole launch's outcome, separate from the
//! sweep's. **The mark `possibly_issued` is written once, before
//! the first signal, with the outcome the execution has if its worker is never heard of
//! again** (B4); ending such an execution is one update of its state. One connection, one
//! writer: this daemon, under the data directory's lock.
//!
//! In the store (code.md 4.3: the store holds the machine service's `machine.sqlite`, a schema
//! of its own): the one code of the runtime's record that names SQL, a table or a column.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use rusqlite::{Connection, OptionalExtension, params};

use crate::agents::runtime::ActionId;
use crate::ids::AgentId;

/// The record's file, in `<data>/agents/`.
pub(crate) const MACHINE_FILE: &str = "machine.sqlite";

/// The action record's table (sidecar.md 4.1): one row per request and generation, in the
/// three states of inputs.md 1.3.
const ACTION_TABLE: &str = "
CREATE TABLE IF NOT EXISTS action(id TEXT NOT NULL, generation INTEGER NOT NULL,
    kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL,
    outcome TEXT, seq INTEGER, at TEXT NOT NULL, PRIMARY KEY(id, generation));
";

/// Beside the action table, keyed as one row per id (B4: an action's record is found
/// by its id alone; a launch's id names its generation).
const BESIDE: &str = "
CREATE UNIQUE INDEX IF NOT EXISTS action_id ON action(id);
CREATE TABLE IF NOT EXISTS beside(id TEXT NOT NULL PRIMARY KEY,
    agent TEXT, boot TEXT, deadline INTEGER,
    may_have_run INTEGER NOT NULL DEFAULT 0, launch_outcome TEXT);
CREATE TABLE IF NOT EXISTS stored(id TEXT NOT NULL PRIMARY KEY);
";

/// Where an execution's record stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Asked for; nothing read under the lock yet.
    Accepted,
    /// Marked before its first signal, with the outcome it has if it is never heard of
    /// again: a signal may have been sent.
    Issued,
    Done,
}

/// One execution's record as it was read: the action, whatever a later request names.
#[derive(Clone, Debug)]
pub(crate) struct Rec {
    pub stage: Stage,
    /// `marker`, `launch` or `processes`.
    pub kind: String,
    pub generation: u32,
    /// The agent of a marker sweep or a launch; none for a list's sweep.
    pub agent: Option<AgentId>,
    /// What it was first asked with (6.3: a list's entries whole).
    pub target: String,
    /// `Done`: its outcome; `Issued`: the outcome it has if it is never heard of again.
    pub outcome: Option<String>,
}

/// The launch's deadline: a boot and a time on that boot's own clock, in nanoseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Deadline {
    pub boot: String,
    pub at: u64,
}

pub(crate) struct Record {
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
        conn.execute_batch("PRAGMA journal_mode = WAL;").map_err(sql)?;
        super::database::flush_settings(&conn).map_err(sql)?;
        conn.execute_batch(ACTION_TABLE).map_err(sql)?;
        conn.execute_batch(BESIDE).map_err(sql)?;
        conn.execute("CREATE TABLE IF NOT EXISTS identity AS SELECT ?1 AS id", [workriver_unit::new_id()]).map_err(sql)?;
        Ok(Record { conn: Mutex::new(conn) })
    }

    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let mut c = self.conn.lock().unwrap_or_else(PoisonError::into_inner);
        f(&mut c).map_err(sql)
    }

    /// The identity made with the file, sent at each opening (machines.md 3.3).
    pub fn identity(&self) -> Result<String, String> {
        self.with(|c| c.query_row("SELECT id FROM identity", [], |r| r.get(0)))
    }

    /// M1 reports acts, including an interrupted Before, but no mere acceptance.
    pub fn acted(&self) -> Result<Vec<(String, u32)>, String> {
        self.with(|c| {
            c.prepare(
                "SELECT agent, MAX(generation) FROM action JOIN beside USING(id)
                 WHERE kind = 'launch' AND (state IN ('possibly_issued', 'done') OR may_have_run = 1 OR launch_outcome IS NOT NULL)
                 GROUP BY agent ORDER BY agent",
            )?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
        })
    }

    /// Only a proof for the highest possible start covers this agent.
    pub fn owed(&self) -> Result<Vec<(AgentId,u32)>, String> {
        let rows = self.with(|c| c.prepare(
            "SELECT agent, MAX(generation) FROM action JOIN beside USING(id)
             LEFT JOIN stored s USING(id) WHERE kind='launch' AND may_have_run=1
             GROUP BY agent HAVING MAX(generation) IS NOT MAX(generation) FILTER (WHERE s.id IS NOT NULL)
             ORDER BY agent"
        )?.query_map([], |r| Ok((r.get::<_,String>(0)?,r.get(1)?)))?.collect::<Result<Vec<_>,_>>())?;
        rows.into_iter().map(|(a,g)| Ok((AgentId::parse(&a).map_err(sql)?,g))).collect()
    }

    pub fn stored(&self, starts: &[(AgentId,u32)]) -> Result<(), String> {
        self.with(|c| {
            let tx = c.transaction()?;
            let mut put = tx.prepare("INSERT OR IGNORE INTO stored(id) VALUES(?1)")?;
            for (a,g) in starts { put.execute([ActionId::launch(a,*g).as_str()])?; }
            drop(put);
            tx.commit()
        })
    }

    /// The whole start's answer. The action's own outcome ends only the sweep before it.
    pub fn launch_outcome(&self, id: &str) -> Result<Option<String>, String> {
        self.with(|c| c.query_row("SELECT launch_outcome FROM beside WHERE id = ?1 AND launch_outcome IS NOT NULL", [id], |r| r.get(0)).optional())
    }

    /// Keep the first answer beside the launch, including when the answer is a failure.
    pub fn finish_launch(&self, id: &str, outcome: &str) -> Result<String, String> {
        self.with(|c| c.execute("UPDATE beside SET launch_outcome = ?2 WHERE id = ?1 AND launch_outcome IS NULL", [id, outcome]))?;
        self.launch_outcome(id)?.ok_or_else(|| format!("no launch record of {id}"))
    }

    /// The execution `id` asked for: its record made `accepted` when it has none (with what the
    /// request names: kind, generation, target, agent, deadline), and read. A record that is
    /// there is kept as it is: the request names nothing of it.
    pub fn accept(&self, id: &str, kind: &str, generation: u32, target: &str, agent: Option<&AgentId>, deadline: Option<&Deadline>) -> Result<Rec, String> {
        self.with(|c| {
            let t = c.transaction()?;
            let made = t.execute(
                "INSERT OR IGNORE INTO action(id, generation, kind, target, state, at) VALUES (?1, ?2, ?3, ?4, 'accepted', ?5)",
                params![id, generation, kind, target, now()],
            )?;
            if made == 1 {
                t.execute(
                    "INSERT INTO beside(id, agent, boot, deadline) VALUES (?1, ?2, ?3, ?4)",
                    params![id, agent.map(AgentId::as_str), deadline.map(|d| d.boot.clone()), deadline.map(|d| d.at as i64)],
                )?;
            }
            t.commit()
        })?;
        self.read(id)?.ok_or_else(|| format!("the record of {id} is not there after it was written"))
    }

    /// The record of `id`; none when there is none.
    pub fn read(&self, id: &str) -> Result<Option<Rec>, String> {
        let row = self.with(|c| {
            c.query_row(
                "SELECT a.state, a.outcome, a.target, a.kind, a.generation, b.agent FROM action a LEFT JOIN beside b ON b.id = a.id WHERE a.id = ?1",
                params![id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, Option<String>>(5)?)),
            )
            .optional()
        })?;
        let Some((s, outcome, target, kind, generation, agent)) = row else { return Ok(None) };
        let generation = u32::try_from(generation).map_err(|_| format!("the record of {id} names generation {generation}"))?;
        let agent = agent.map(|a| AgentId::parse(&a).map_err(|_| format!("the record of {id} names no agent that can be read"))).transpose()?;
        Ok(Some(Rec { stage: stage(&s)?, kind, generation, agent, target, outcome }))
    }

    /// The mark, once, before the first signal (B4): `possibly_issued`, with `interrupted`,
    /// the outcome the execution has if its worker is never heard of again.
    pub fn issued(&self, id: &str, interrupted: &str) -> Result<(), String> {
        let n = self.with(|c| c.execute("UPDATE action SET state = 'possibly_issued', outcome = ?2, at = ?3 WHERE id = ?1 AND state = 'accepted'", params![id, interrupted, now()]))?;
        if n != 1 {
            return Err(format!("the record of {id} is not accepted: it is not marked again"));
        }
        Ok(())
    }

    /// An execution marked and no worker of it running (B4): done, with the outcome written
    /// beside its mark. Nothing is read or sent.
    pub fn interrupted(&self, id: &str) -> Result<(), String> {
        let n = self.with(|c| c.execute("UPDATE action SET state = 'done', at = ?2 WHERE id = ?1 AND state = 'possibly_issued'", params![id, now()]))?;
        if n != 1 {
            return Err(format!("the record of {id} is not marked: it is not ended as interrupted"));
        }
        Ok(())
    }

    pub fn done(&self, id: &str, outcome: &str) -> Result<(), String> {
        let n = self.with(|c| c.execute("UPDATE action SET state = 'done', outcome = ?2, at = ?3 WHERE id = ?1", params![id, outcome, now()]))?;
        if n != 1 {
            return Err(format!("the record of {id} is not there to be done"));
        }
        Ok(())
    }

    /// The launch of `agent`'s `generation` may have run (2.2): written after `launch.json`,
    /// before the child.
    pub fn mark(&self, agent: &AgentId, generation: u32) -> Result<(), String> {
        let id = ActionId::launch(agent, generation).0;
        let n = self.with(|c| c.execute("UPDATE beside SET may_have_run = 1 WHERE id = ?1", params![id]))?;
        if n != 1 {
            return Err(format!("no launch record of {agent} generation {generation} to mark"));
        }
        Ok(())
    }

    /// The launch record of `agent`'s `generation`: none when there is none; else whether it
    /// is marked.
    pub fn marked(&self, agent: &AgentId, generation: u32) -> Result<Option<bool>, String> {
        let id = ActionId::launch(agent, generation).0;
        self.with(|c| c.query_row("SELECT may_have_run FROM beside WHERE id = ?1", params![id], |r| r.get::<_, i64>(0)).optional())
            .map(|m| m.map(|m| m != 0))
    }

    /// Whether any launch record of `agent` is marked (B5: no `launch.json` beside one is a
    /// file that was lost).
    pub fn any_marked(&self, agent: &AgentId) -> Result<bool, String> {
        self.with(|c| c.query_row("SELECT EXISTS(SELECT 1 FROM beside WHERE agent = ?1 AND may_have_run = 1)", params![agent.as_str()], |r| r.get::<_, bool>(0)))
    }

    /// The deadline kept with the launch of `agent`'s `generation`; none when there is no
    /// record or it has none. Its two halves are written from one value: a record with one of
    /// them is broken.
    pub fn deadline(&self, agent: &AgentId, generation: u32) -> Result<Option<Deadline>, String> {
        let id = ActionId::launch(agent, generation).0;
        let row = self.with(|c| {
            c.query_row("SELECT boot, deadline FROM beside WHERE id = ?1", params![id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<i64>>(1)?))).optional()
        })?;
        match row {
            None | Some((None, None)) => Ok(None),
            Some((Some(boot), Some(at))) => Ok(Some(Deadline { boot, at: at as u64 })),
            Some(_) => Err(format!("{}: the record of {id} keeps half a deadline", MACHINE_FILE)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Fresh;

    fn directory() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("agents")).unwrap();
        dir
    }

    #[test]
    fn the_identity_belongs_to_the_file() {
        let dir = directory();
        let identity = |dir: &Path| Record::open(dir).unwrap().identity().unwrap();
        let id = identity(dir.path());
        assert_eq!(identity(dir.path()), id);
        let other = directory();
        std::fs::rename(dir.path().join("agents").join(MACHINE_FILE), other.path().join("agents").join(MACHINE_FILE)).unwrap();
        assert_eq!(identity(other.path()), id);
        assert_ne!(identity(dir.path()), id);
    }

    #[test]
    fn a_repeated_launch_returns_the_first_outcome_without_writing() {
        let dir = directory();
        let r = Record::open(dir.path()).unwrap();
        let a = AgentId::new();
        let id = ActionId::launch(&a, 1).0;
        assert!(r.finish_launch(&id, "unasked").is_err());
        r.accept(&id, "launch", 1, a.as_str(), Some(&a), None).unwrap();
        r.done(&id, "swept").unwrap();
        assert_eq!(r.launch_outcome(&id).unwrap(), None);
        assert_eq!(r.finish_launch(&id, "started").unwrap(), "started");
        let kept: String = r.with(|c| c.query_row("SELECT launch_outcome FROM beside WHERE id = ?1", [&id], |row| row.get(0))).unwrap();
        assert_eq!(kept, "started");
        drop(r);
        let r = Record::open(dir.path()).unwrap();
        let changes = || r.with(|c| Ok(c.total_changes())).unwrap();
        let before = changes();
        let rec = r.accept(&id, "launch", 1, a.as_str(), Some(&a), None).unwrap();
        assert_eq!(rec.outcome.as_deref(), Some("swept"));
        assert_eq!(r.launch_outcome(&id).unwrap().as_deref(), Some("started"));
        assert_eq!(r.finish_launch(&id, "failed").unwrap(), "started");
        assert_eq!(r.launch_outcome(&id).unwrap().as_deref(), Some("started"));
        assert_eq!(changes(), before);
        assert_eq!(r.launch_outcome(&ActionId::launch(&a, 2).0).unwrap(), None);
    }

    #[test]
    fn only_the_highest_possible_launch_can_cover_a_file() {
        let dir = directory();
        let r = Record::open(dir.path()).unwrap();
        let a = AgentId::new();
        let start = |g| (a.clone(),g);
        let accept = |g| { r.accept(ActionId::launch(&a,g).as_str(),"launch",g,"",Some(&a),None).unwrap(); };
        accept(1);
        assert!(r.owed().unwrap().is_empty());
        r.mark(&a,1).unwrap();
        accept(2);
        assert_eq!(r.owed().unwrap(),[start(1)]);
        r.mark(&a,2).unwrap();
        r.stored(&[start(1),start(1)]).unwrap();
        assert_eq!(r.owed().unwrap(),[start(2)], "a late proof covers only its own launch");
        accept(3);
        r.mark(&a,3).unwrap();
        r.stored(&[start(3)]).unwrap();
        drop(r);
        let r = Record::open(dir.path()).unwrap();
        assert!(r.owed().unwrap().is_empty(), "do not select the unmarked older launch");
        assert_eq!(r.with(|c| c.query_row("SELECT count(*) FROM stored",[],|r|r.get::<_,usize>(0))).unwrap(),2);
    }

    #[test]
    fn machine_flush_settings() {
        let dir = directory();
        let r = Record::open(dir.path()).unwrap();
        crate::store::database::assert_flush_settings(&r.conn.lock().unwrap(), cfg!(target_os = "macos"));
    }

    #[test]
    #[ignore = "measure on an idle machine"]
    fn commit_times_with_and_without_fullfsync() {
        let dir = directory();
        let r = Record::open(dir.path()).unwrap();
        crate::store::database::measure_commits(&r.conn.lock().unwrap());
    }

    /// A deadline is kept whole or not at all: its writer gives both halves from one value, so
    /// a record with one half is broken and reads as an error, never as a launch with none.
    #[test]
    fn a_deadline_is_both_halves_or_neither() {
        let dir = directory();
        let r = Record::open(dir.path()).unwrap();
        let a = AgentId::new();
        assert_eq!(r.deadline(&a, 1).unwrap(), None, "no record");
        let id = ActionId::launch(&a, 1).0;
        r.accept(&id, "launch", 1, a.as_str(), Some(&a), Some(&Deadline { boot: "b".into(), at: 7 })).unwrap();
        assert_eq!(r.deadline(&a, 1).unwrap(), Some(Deadline { boot: "b".into(), at: 7 }));
        let set = |boot: Option<&str>, at: Option<i64>| r.with(|c| c.execute("UPDATE beside SET boot = ?1, deadline = ?2 WHERE id = ?3", params![boot, at, id])).unwrap();
        set(None, None);
        assert_eq!(r.deadline(&a, 1).unwrap(), None, "a launch with none");
        set(Some("b"), None);
        assert!(r.deadline(&a, 1).is_err(), "the boot alone");
        set(None, Some(7));
        assert!(r.deadline(&a, 1).is_err(), "the time alone");
    }
}

/// Make the launches behind the sample files without starting any processes.
#[cfg(feature = "stand-in")]
pub fn sample_launches(data: &Path, launches: &[(AgentId, u32)]) -> Result<(), String> {
    Record::open(data)?.with(|c| {
        let tx = c.transaction()?;
        for (agent, g) in launches {
            let id = ActionId::launch(agent, *g);
            let target = serde_json::json!({"before":{"agent":agent,"generation":g}}).to_string();
            tx.prepare_cached("INSERT INTO action(id,generation,kind,target,state,at) VALUES(?1,?2,'launch',?3,'done',?4)")?
                .execute(params![id.as_str(),g,target,now()])?;
            tx.prepare_cached("INSERT INTO beside(id,agent,may_have_run) VALUES(?1,?2,1)")?
                .execute([id.as_str(),agent.as_str()])?;
        }
        tx.commit()
    })
}

/// How many rows `machine.sqlite` keeps of the action `id`, in its table and beside it: the
/// sweep's tests' look behind the record.
#[cfg(test)]
pub(crate) fn rows(data: &Path, id: &str) -> (i64, i64) {
    let c = Connection::open(data.join("agents").join(MACHINE_FILE)).unwrap();
    let n = |t: &str| c.query_row(&format!("SELECT COUNT(*) FROM {t} WHERE id = ?1"), [id], |r| r.get::<_, i64>(0)).unwrap();
    (n("action"), n("beside"))
}
