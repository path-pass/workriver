//! The runtime's record of its executions (sidecar.md 6.0, B4, B5, B8; 6.4):
//! `<data>/agents/machine.sqlite`. Each `action` has a row in `beside` holding the agent,
//! the launch's deadline (for the sweep before a spawn, written when it is first asked),
//! the launch's mark `may_have_run` (written after
//! `launch.json` and before the child), and the whole launch's outcome, separate from the
//! sweep's. **The mark `possibly_issued` is written once, before
//! the first signal, with the outcome the execution has if its worker is never heard of
//! again** (B4); ending such an execution is one update of its state. One connection, one
//! writer: this daemon, under the data directory's lock. The same connection
//! keeps this machine's queue of agent commands (data.md 6.3).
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

const COMMAND: &str = "
CREATE TABLE IF NOT EXISTS command(
    seq INTEGER PRIMARY KEY, mark TEXT NOT NULL, agent_id TEXT NOT NULL, generation INTEGER NOT NULL,
    operation TEXT NOT NULL, method TEXT NOT NULL, path TEXT NOT NULL, content_type TEXT,
    size INTEGER NOT NULL, filenames TEXT NOT NULL, body BLOB, outcome TEXT);
CREATE INDEX IF NOT EXISTS command_pending ON command(seq) WHERE outcome IS NULL;
CREATE INDEX IF NOT EXISTS command_agent ON command(agent_id, seq);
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

/// Only the parts needed to send the request again and to describe it afterwards.
/// The body contains the original bytes, including any attachments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Command {
    pub agent: AgentId,
    pub generation: u32,
    pub operation: String,
    pub method: String,
    pub path: String,
    pub content_type: Option<String>,
    pub filenames: Vec<String>,
    pub body: Vec<u8>,
}

impl Record {
    #[cfg(feature = "stand-in")]
    #[inline(never)]
    pub fn observe_command(&self, at: crate::agents::sidecars::OutputTap) {
        use rusqlite::hooks::Action;
        self.with(|c| {
            c.update_hook(Some(move |action: Action, _: &str, table: &str, _: i64| {
                if table == "command" {
                    at(if action == Action::SQLITE_INSERT { "inserting" } else { "updating" });
                }
            }))
        }).unwrap();
    }

    /// SQLite assigns the integer key in the insert. No row is ever removed.
    pub fn keep(&self, cmd: &Command) -> Result<i64, String> {
        let names = serde_json::to_string(&cmd.filenames).map_err(sql)?;
        self.with(|c| {
            c.execute("INSERT INTO command(mark,agent_id,generation,operation,method,path,content_type,size,filenames,body)
                       VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![workriver_unit::new_id(), cmd.agent.as_str(), cmd.generation, cmd.operation, cmd.method, cmd.path,
                    cmd.content_type, cmd.body.len(), names, cmd.body])?;
            Ok(c.last_insert_rowid())
        })
    }

    pub(crate) fn numbers(&self, agent: &AgentId) -> Result<Vec<(i64,String)>,String> {
        self.with(|c| c.prepare("SELECT seq,operation FROM command WHERE agent_id=?1 ORDER BY seq DESC LIMIT 20")?
            .query_map([agent.as_str()],|r| Ok((r.get(0)?,r.get(1)?)))?.collect())
    }

    pub fn kept(&self, agent: &AgentId, seq: i64) -> Result<Option<serde_json::Value>, String> {
        let row = self.with(|c| c.query_row(
            "SELECT generation,operation,size,filenames,outcome FROM command WHERE agent_id=?1 AND seq=?2",
            params![agent.as_str(),seq], |r| Ok((r.get::<_,u32>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?,
                r.get::<_,String>(3)?, r.get::<_,Option<String>>(4)?))).optional())?;
        let Some((generation,operation,size,names,outcome)) = row else { return Ok(None) };
        let filenames: Vec<String> = serde_json::from_str(&names).map_err(sql)?;
        let outcome: Option<serde_json::Value> = outcome.as_deref().map(serde_json::from_str).transpose().map_err(sql)?;
        Ok(Some(serde_json::json!({ "seq":seq, "generation":generation, "operation":operation,
            "size":size, "filenames":filenames, "outcome":outcome })))
    }

    pub fn last_pending(&self) -> Result<Option<i64>, String> {
        self.with(|c| c.query_row("SELECT seq FROM command WHERE outcome IS NULL ORDER BY seq DESC LIMIT 1",
            [], |row| row.get(0)).optional())
    }

    pub fn pending(&self) -> Result<Option<(i64, String, Command)>, String> {
        let row = self.with(|c| c.query_row(
            "SELECT seq,mark,agent_id,generation,operation,method,path,content_type,filenames,body
             FROM command WHERE outcome IS NULL ORDER BY seq LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get(3)?, r.get(4)?,
                    r.get(5)?, r.get(6)?, r.get(7)?, r.get::<_, String>(8)?, r.get(9)?))
            }).optional())?;
        let Some((seq, mark, id, generation, operation, method, path, content_type, names, body)) = row else { return Ok(None) };
        let agent = AgentId::parse(&id).map_err(sql)?;
        let filenames = serde_json::from_str(&names).map_err(sql)?;
        Ok(Some((seq, mark, Command { agent, generation, operation, method, path, content_type, filenames, body })))
    }

    /// A refusal releases the body in the same statement as a success does.
    pub fn answer(&self, seq: i64, outcome: &str) -> Result<(), String> {
        let n = self.with(|c| c.execute("UPDATE command SET outcome=?2, body=NULL WHERE seq=?1 AND outcome IS NULL",
            params![seq, outcome]))?;
        if n != 1 { return Err(format!("no pending command {seq}")) }
        Ok(())
    }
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
        conn.execute_batch(COMMAND).map_err(sql)?;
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

    /// Each proof covers just the launch that supplied it.
    pub fn owed(&self) -> Result<Vec<(AgentId,u32)>, String> {
        self.owed_before(None)
    }

    pub(crate) fn owed_before(&self, start: Option<&(AgentId,u32)>) -> Result<Vec<(AgentId,u32)>, String> {
        let rows = self.with(|c| c.prepare(
            "SELECT agent, generation FROM action JOIN beside USING(id)
             LEFT JOIN stored s USING(id) WHERE kind='launch' AND may_have_run=1 AND s.id IS NULL
             AND (?1 IS NULL OR (agent=?1 AND generation<?2)) ORDER BY agent, generation"
        )?.query_map(params![start.map(|s|s.0.as_str()),start.map(|s|s.1)],
            |r| Ok((r.get::<_,String>(0)?,r.get(1)?)))?.collect::<Result<Vec<_>,_>>())?;
        rows.into_iter().map(|(a,g)| Ok((AgentId::parse(&a).map_err(sql)?,g))).collect()
    }

    pub(crate) fn later_start(&self, agent: &AgentId, generation: u32) -> Result<bool,String> {
        self.with(|c| c.query_row("SELECT EXISTS(SELECT 1 FROM action JOIN beside USING(id)
            WHERE agent=?1 AND generation>?2 AND kind='launch' AND may_have_run=1)",
            params![agent.as_str(),generation],|r|r.get(0)))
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
    fn each_possible_launch_needs_its_own_proof() {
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
        assert_eq!(r.owed().unwrap(),[start(2)], "the unmarked older launch is still owed");
        assert_eq!(r.with(|c| c.query_row("SELECT count(*) FROM stored",[],|r|r.get::<_,usize>(0))).unwrap(),2);
    }

    #[test]
    fn machine_flush_settings() {
        let dir = directory();
        let r = Record::open(dir.path()).unwrap();
        crate::store::database::assert_flush_settings(&r.conn.lock().unwrap(), cfg!(target_os = "macos"));
    }

    #[test]
    fn command_writers_exclude_a_second_process_and_reopen() {
        use crate::{ids::MachineId, node, projects, store::{Error, Sqlite}};
        use workriver_unit::Backend;

        if crate::alone::in_parent() { return }
        let locks = |data: &node::DataDir| (node::machine_lock(data).unwrap(), node::serve_lock(data).unwrap());
        if let Ok(mode) = std::env::var("COMMAND_WRITER_TEST") {
            let data = node::data_dir(&std::env::current_dir().unwrap()).unwrap();
            let p = data.path();
            if mode == "held" {
                for err in [node::machine_lock(&data).unwrap_err(), node::serve_lock(&data).unwrap_err()] {
                    assert!(err.to_string().contains("already runs") || err.to_string().contains("another daemon runs"), "{err}");
                }
                assert!(matches!(Sqlite::open_main(p), Err(Error::WriterHeld)));
            } else {
                let _locks = locks(&data);
                let record = Record::open(p).unwrap();
                assert_eq!(record.identity().unwrap(), mode);
                let (seq, mark, cmd) = record.pending().unwrap().unwrap();
                assert_eq!((seq, &cmd), (2, &request(&cmd.agent, 2)));
                let db = Sqlite::open_main(p).unwrap();
                let id = MachineId::parse(&std::env::var("COMMAND_MACHINE").unwrap()).unwrap();
                db.write(|u| projects::open_machine(&db, u, &id, &mode, "second", None, false)).unwrap();
                assert_eq!(db.read(|v| projects::last_command(&db, v, &id)).unwrap(),
                    (1, Some(command_mark(&record, 1)), Some("recorded".into())));
                db.write(|u| projects::record_command(&db, u, &id, seq, &mark, "refused")).unwrap();
                record.answer(seq, "refused").unwrap();
                assert_eq!(record.keep(&request(&cmd.agent, 3)).unwrap(), 3);
            }
            return
        }

        let dir = directory();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let data = node::data_dir(dir.path()).unwrap();
        let p = data.path();
        let id = MachineId::parse(&workriver_unit::new_id()).unwrap();
        let agent = AgentId::new();
        let other = |mode: &str| {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()]).current_dir(p)
                .env("COMMAND_WRITER_TEST", mode).env("COMMAND_MACHINE", id.as_str()).output().unwrap();
            let log = String::from_utf8(child.stdout).unwrap();
            assert!(child.status.success() && log.contains("test result: ok. 1 passed"), "{log}");
        };
        let table = workriver_unit::new_id();
        {
            let _locks = locks(&data);
            // The machine file as a build before the command table made it.
            let old = Connection::open(p.join("agents").join(MACHINE_FILE)).unwrap();
            old.execute_batch(ACTION_TABLE).unwrap();
            old.execute_batch(BESIDE).unwrap();
            old.execute("CREATE TABLE identity AS SELECT ?1 AS id", [&table]).unwrap();
            let old = Record { conn: Mutex::new(old) };
            let launch = ActionId::launch(&agent, 1);
            old.accept(launch.as_str(), "launch", 1, "", Some(&agent), None).unwrap();
            old.mark(&agent, 1).unwrap();
            old.stored(&[(agent.clone(), 1)]).unwrap();
            drop(old);
            let record = Record::open(p).unwrap();
            assert_eq!(record.identity().unwrap(), table);
            assert_eq!(record.marked(&agent, 1).unwrap(), Some(true));
            assert!(record.owed().unwrap().is_empty());
            let db = Sqlite::open_main(p).unwrap();
            projects::local_machine(&db, &id, "local").unwrap();
            db.write(|u| projects::open_machine(&db, u, &id, &table, "first", None, false)).unwrap();
            assert_eq!(record.keep(&request(&agent, 1)).unwrap(), 1);
            other("held");
            let (_, mark, _) = record.pending().unwrap().unwrap();
            db.write(|u| projects::record_command(&db, u, &id, 1, &mark, "recorded")).unwrap();
            record.answer(1, "recorded").unwrap();
            assert_eq!(record.keep(&request(&agent, 2)).unwrap(), 2);
        }
        other(&table);
        let _locks = locks(&data);
        let record = Record::open(p).unwrap();
        assert_eq!(record.identity().unwrap(), table);
        assert_eq!(record.pending().unwrap(), Some((3, command_mark(&record, 3), request(&agent, 3))));
        let db = Sqlite::open_main(p).unwrap();
        assert_eq!(db.read(|v| projects::last_command(&db, v, &id)).unwrap(),
            (2, Some(command_mark(&record, 2)), Some("refused".into())));
    }

    fn request(agent: &AgentId, n: u8) -> Command {
        Command {
            agent: agent.clone(), generation: u32::from(n), operation: "send".into(),
            method: "POST".into(), path: "/api/messages".into(),
            content_type: Some("multipart/form-data; boundary=parts".into()),
            filenames: vec!["a,b".into(), "資料".into()], body: vec![n, 0, 255],
        }
    }

    fn command_mark(record: &Record, seq: i64) -> String {
        record.with(|c| c.query_row("SELECT mark FROM command WHERE seq=?1", [seq], |r| r.get(0))).unwrap()
    }

    #[test]
    fn command_marks_survive_reopen_and_distinguish_identical_requests() {
        let dir = directory();
        let record = Record::open(dir.path()).unwrap();
        let cmd = request(&AgentId::new(), 1);
        assert_eq!(record.keep(&cmd).unwrap(), 1);
        assert_eq!(record.keep(&cmd).unwrap(), 2);
        let first = record.pending().unwrap().unwrap();
        assert_eq!((first.0, &first.2), (1, &cmd));
        assert_eq!(record.pending().unwrap().unwrap(), first);
        drop(record);
        let record = Record::open(dir.path()).unwrap();
        assert_eq!(record.pending().unwrap().unwrap(), first);
        record.answer(1, "recorded").unwrap();
        let (seq, mark, second) = record.pending().unwrap().unwrap();
        assert_ne!(mark, first.1);
        assert_eq!((seq, second), (2, cmd));
        assert_eq!(command_mark(&record, 1), first.1);
        assert_eq!(command_mark(&record, 2), mark);
    }

    #[test]
    fn command_answer_and_payload_change_together() {
        let dir = directory();
        let open = || Record::open(dir.path()).unwrap();
        let agent = AgentId::new();
        let mut record = open();
        let first = request(&agent, 1);
        let second = request(&agent, 2);
        assert_eq!(record.keep(&first).unwrap(), 1);
        assert_eq!(record.keep(&second).unwrap(), 2);
        for (seq, cmd, answer) in [(1, first, "recorded"), (2, second, "refused")] {
            let (_, mark, _) = record.pending().unwrap().unwrap();
            // Interrupt the statement after it wrote the answer but before commit.
            record.with(|c| c.execute_batch("CREATE TEMP TRIGGER stop AFTER UPDATE OF outcome ON command
                BEGIN SELECT RAISE(ROLLBACK, 'interrupted'); END")).unwrap();
            assert!(record.answer(seq, answer).unwrap_err().contains("interrupted"));
            drop(record);
            record = open();
            assert_eq!(record.pending().unwrap(), Some((seq, mark, cmd.clone())));
            record.answer(seq, answer).unwrap();
            drop(record);
            record = open();
            assert!(record.answer(seq, "replacement").is_err());
            record.with(|c| c.query_row("SELECT agent_id,generation,operation,method,path,content_type,
                    size,filenames,body IS NULL,outcome FROM command WHERE seq=?1", [seq], |r| {
                assert_eq!(r.get::<_, String>(0)?, agent.as_str());
                assert_eq!(r.get::<_, u32>(1)?, cmd.generation);
                assert_eq!(r.get::<_, String>(2)?, cmd.operation);
                assert_eq!(r.get::<_, String>(3)?, cmd.method);
                assert_eq!(r.get::<_, String>(4)?, cmd.path);
                assert_eq!(r.get::<_, Option<String>>(5)?, cmd.content_type);
                assert_eq!(r.get::<_, usize>(6)?, cmd.body.len());
                assert_eq!(r.get::<_, String>(7)?, serde_json::to_string(&cmd.filenames).unwrap());
                assert!(r.get::<_, bool>(8)?, "the attachment is still in the row");
                assert_eq!(r.get::<_, String>(9)?, answer);
                Ok(())
            })).unwrap();
        }
        assert_eq!(record.pending().unwrap(), None);
    }

    #[test]
    fn command_numbers_follow_the_committed_writes() {
        let dir = directory();
        let mut record = Record::open(dir.path()).unwrap();
        let table = record.identity().unwrap();
        let agents = [AgentId::new(), AgentId::new()];
        for round in 1..=2 {
            record.with(|c| c.execute_batch("CREATE TEMP TRIGGER undo AFTER INSERT ON command
                BEGIN SELECT RAISE(ROLLBACK, 'undo'); END")).unwrap();
            assert!(record.keep(&request(&agents[0], round)).unwrap_err().contains("undo"));
            record.with(|c| c.execute_batch("DROP TRIGGER undo")).unwrap();
            let start = std::sync::Barrier::new(2);
            let mut writes = std::thread::scope(|s| {
                let tasks = agents.each_ref().map(|agent| s.spawn(|| {
                    let cmd = request(agent, round);
                    start.wait();
                    (record.keep(&cmd).unwrap(), cmd)
                }));
                tasks.map(|task| task.join().unwrap())
            });
            writes.sort_by_key(|w| w.0);
            drop(record);
            record = Record::open(dir.path()).unwrap();
            assert_eq!(record.identity().unwrap(), table);
            for (i, (seq, cmd)) in writes.into_iter().enumerate() {
                assert_eq!(seq, 2 * i64::from(round) - 1 + i as i64);
                assert_eq!(record.pending().unwrap(), Some((seq, command_mark(&record, seq), cmd)));
                record.answer(seq, "recorded").unwrap();
            }
            assert!(record.pending().unwrap().is_none());
        }
    }

    #[test]
    fn command_full_keeps_the_unsent_head() {
        let dir = directory();
        let open = || Record::open(dir.path()).unwrap();
        let mut cmd = request(&AgentId::new(), 1);
        cmd.body.resize(128 * 1024, 255);
        let record = open();
        let full = record.with(|c| Ok(crate::store::database::limit_pages(c))).unwrap();
        assert_eq!(record.keep(&cmd).unwrap_err(), sql(&full));
        drop(record);
        let record = open();
        assert_eq!(record.pending().unwrap(), None);
        assert_eq!(record.keep(&cmd).unwrap(), 1);
        assert_eq!(record.keep(&request(&cmd.agent, 2)).unwrap(), 2);
        let mark = command_mark(&record, 1);
        let answer = "x".repeat(256 * 1024);
        record.with(|c| Ok(crate::store::database::limit_pages(c))).unwrap();
        assert_eq!(record.answer(1, &answer).unwrap_err(), sql(full));
        drop(record);
        let record = open();
        assert_eq!(record.pending().unwrap(), Some((1, mark, cmd)));
        record.answer(1, &answer).unwrap();
        assert_eq!(record.pending().unwrap().unwrap().0, 2);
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
