//! The SQLite adapter of `access`'s port, in the store (code.md 4.1 rule 2): what of `access`
//! names SQL, a table or a column. It registers the account and page sessions. Other tokens are local.

use rusqlite::{Connection, OptionalExtension, Result as SqlResult, params};
use crate::store::{NOW, Sqlite, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use crate::access::{Secret, Why};
use crate::access::store::{AccessChanged, Bound, Change, Own, Port, Restart, Token};
use crate::ids::{AgentId, MachineId};

/// The tables `access` registers at schema version 1.
pub const V1: &[Table] = &[Table {
    name: "account",
    columns: &["id", "created_at", "name", "password_hash"],
    key: &["id"],
}, Table {
    name: "session",
    columns: &["id", "created_at", "used_at", "ended_at", "end_reason"],
    key: &["id"],
}];

/// Schema version 1 of `access`'s tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE account(
            id TEXT NOT NULL PRIMARY KEY CHECK(id='user'), created_at TEXT NOT NULL,
            name TEXT NOT NULL, password_hash TEXT NOT NULL);
         CREATE TABLE session(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, used_at TEXT NOT NULL,
            ended_at TEXT, end_reason TEXT);
         CREATE TABLE token(
            secret TEXT NOT NULL PRIMARY KEY,
            kind TEXT NOT NULL,
            agent_id TEXT,
            generation INTEGER,
            created_at TEXT NOT NULL,
            ended_at TEXT,
            end_reason TEXT);
         CREATE INDEX token_agent ON token(agent_id);",
    )
}

fn kind(bound: &Bound) -> (&'static str, Option<&str>, Option<u32>) {
    match bound {
        Bound::Session => unreachable!("sessions have their own rows"),
        Bound::Agent { agent, generation } => ("agent", Some(agent.as_str()), Some(*generation)),
        Bound::Sidecar { agent, generation } => ("sidecar", Some(agent.as_str()), Some(*generation)),
    }
}

/// Takes what lets someone in out of a backup's copy of the main file: the sessions, the tokens
/// and the account. These three are the only statements that delete a row (`tests/boundaries.rs`),
/// and [`Copied`](super::jobs::Copied) is no connection to the main file, where every row stays.
pub(super) fn take_out(copy: &super::jobs::Copied) -> SqlResult<()> {
    for statement in ["DELETE FROM session", "DELETE FROM token", "DELETE FROM account"] {
        copy.conn().execute(statement, [])?;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Pause {
    proofs: Vec<(MachineId, Why)>,
    restarts: std::collections::HashMap<MachineId, Restart>,
    lifts: u64,
}

impl Pause {
    pub(super) fn committed(&mut self, changes: &super::Raised) {
        let paused = !self.proofs.is_empty();
        for change in changes.of::<Change>() {
            let proofs = &mut self.proofs;
            match change {
                Change::Ahead(id, why) if !proofs.iter().any(|(m, _)| m == id) => proofs.push((id.clone(), why.clone())),
                Change::Ahead(..) => {}
                Change::Restart(id, Some(r)) => { self.restarts.insert(id.clone(), r.clone()); }
                Change::Restart(id, None) | Change::Removed(id) => {
                    if matches!(change, Change::Removed(_)) { proofs.retain(|(m, _)| m != id); }
                    self.restarts.remove(id);
                }
            }
        }
        if paused && self.proofs.is_empty() { self.lifts += 1; }
    }

    pub(super) fn older(&self, removing: Option<&MachineId>) -> Option<Why> {
        let proofs = &self.proofs;
        if proofs.iter().any(|(id, _)| Some(id) == removing) { return None }
        proofs.first().map(|(_, why)| why.clone())
    }
}

impl Port for Sqlite {
    fn lifts(&self, _: Own) -> u64 {
        self.pause.lock().unwrap().lifts
    }

    fn pending_restarts(&self, _: Own) -> Vec<(MachineId, Restart)> {
        self.pause.lock().unwrap().restarts.iter().map(|(m, r)| (m.clone(), r.clone())).collect()
    }

    fn reaching<T, E: From<Fault>>(&self, _: Own, f: impl Fn(&mut Unit<'_>) -> Result<T, E>) -> Result<T, E> {
        self.transaction(false, f)
    }

    fn older(&self, _: Own, removing: Option<&MachineId>) -> Option<Why> {
        self.pause.lock().unwrap().older(removing)
    }

    fn change_access(&self, _: Own, unit: &mut Unit<'_>, change: Change) {
        unit.raise(change);
    }

    fn account(&self, _: Own, view: &View<'_>) -> Result<Option<(String, String)>, Fault> {
        view.conn().query_row("SELECT name, password_hash FROM account WHERE id='user'", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        }).optional().map_err(fault)
    }

    fn save_password(&self, _: Own, unit: &mut Unit<'_>, name: &str, hash: &str) -> Result<(), Fault> {
        unit.conn().execute(&format!(
            "INSERT INTO account(id, created_at, name, password_hash) VALUES ('user', {NOW}, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET password_hash=excluded.password_hash"
        ), params![name, hash]).map_err(fault)?;
        Ok(())
    }

    fn put_token(&self, _: Own, unit: &mut Unit<'_>, secret: &str, bound: &Bound) -> Result<(), Fault> {
        let (kind, agent, generation) = kind(bound);
        unit.conn()
            .execute(&format!("INSERT INTO token(secret, kind, agent_id, generation, created_at) VALUES (?1, ?2, ?3, ?4, {NOW})"), params![secret, kind, agent, generation])
            .map_err(fault)?;
        Ok(())
    }

    fn new_session(&self, _: Own, unit: &mut Unit<'_>, id: &str, now: &str) -> Result<(), Fault> {
        unit.conn().execute("INSERT INTO session(id, created_at, used_at) VALUES (?1, ?2, ?2)", [id, now]).map_err(fault)?;
        Ok(())
    }

    fn used(&self, _: Own, unit: &mut Unit<'_>, id: &str, now: &str) -> Result<(), Fault> {
        unit.conn().execute("UPDATE session SET used_at=?2 WHERE id=?1", [id, now]).map_err(fault)?;
        Ok(())
    }

    fn token(_: Own, view: &View<'_>, secret: &str, cutoff: &str) -> Result<Option<Token>, Fault> {
        let row = view
            .conn()
            .query_row("SELECT 'session', NULL, NULL, end_reason, ended_at, used_at FROM session WHERE id=?1 AND used_at > ?2
                        UNION ALL SELECT kind, agent_id, generation, end_reason, ended_at, NULL FROM token WHERE secret=?1 AND kind IN ('agent','sidecar')", [secret, cutoff], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<u32>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?))
            })
            .optional()
            .map_err(fault)?;
        let Some((kind, agent, generation, reason, ended_at, used_at)) = row else { return Ok(None) };
        let broken = || Fault::new(FaultKind::Broken, format!("a token row of kind {kind:?} that access does not write"));
        // A stored id that does not parse is damage, never an absent id.
        let agent = agent.map(|a| AgentId::parse(&a).map_err(|_| broken())).transpose()?;
        let bound = match (kind.as_str(), agent, generation) {
            ("session", None, None) => Bound::Session,
            ("agent", Some(agent), Some(generation)) => Bound::Agent { agent, generation },
            ("sidecar", Some(agent), Some(generation)) => Bound::Sidecar { agent, generation },
            _ => return Err(broken()),
        };
        let ended = ended_at.map(|_| reason.unwrap_or_default());
        Ok(Some(Token { bound, ended, used_at }))
    }

    fn launch_tokens(&self, _: Own, view: &View<'_>, agent: &AgentId, generation: u32) -> Result<Option<(Secret, Secret)>, Fault> {
        let mut query = view.conn().prepare_cached(
            "SELECT kind, secret, ended_at FROM token WHERE agent_id=?1 AND generation=?2"
        ).map_err(fault)?;
        let mut rows = query.query(params![agent.as_str(), generation]).map_err(fault)?;
        let broken = || Fault::new(FaultKind::Broken, format!("no unique live token pair for {agent} start {generation}"));
        let (mut agent_token, mut sidecar_token) = (None, None);
        while let Some(row) = rows.next().map_err(fault)? {
            if row.get::<_, Option<String>>(2).map_err(fault)?.is_some() {
                return Err(broken());
            }
            let token = match row.get::<_, String>(0).map_err(fault)?.as_str() {
                "agent" if agent_token.is_none() => &mut agent_token,
                "sidecar" if sidecar_token.is_none() => &mut sidecar_token,
                _ => return Err(broken()),
            };
            *token = Some(Secret::read(row.get(1).map_err(fault)?).ok_or_else(broken)?);
        }
        match (agent_token, sidecar_token) {
            (None, None) => Ok(None),
            (Some(a), Some(s)) => Ok(Some((a, s))),
            _ => Err(broken()),
        }
    }

    fn end_tokens(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, why: crate::access::End) -> Result<usize, Fault> {
        use crate::access::End;
        let (before, only) = match why {
            End::NewGeneration(g) => (Some(g), None),
            End::LaunchFailed(g) | End::MachineRestarted(g) => (None, Some(g)),
            End::Moved | End::Closed => (None, None),
        };
        unit.conn()
            .execute(
                &format!(
                    "UPDATE token SET ended_at = {NOW}, end_reason = ?2
                     WHERE agent_id = ?1 AND kind IN ('agent', 'sidecar') AND ended_at IS NULL
                       AND (?3 IS NULL OR generation < ?3) AND (?4 IS NULL OR generation = ?4)"
                ),
                params![agent.as_str(), why.reason(), before, only],
            )
            .map_err(fault)
    }

    fn end_session(&self, _: Own, unit: &mut Unit<'_>, secret: &str, reason: &str) -> Result<bool, Fault> {
        let n = unit
            .conn()
            .execute(&format!("UPDATE session SET ended_at = {NOW}, end_reason = ?2 WHERE id = ?1 AND ended_at IS NULL"), params![secret, reason])
            .map_err(fault)?;
        Ok(n == 1)
    }

    fn end_sessions(&self, _: Own, unit: &mut Unit<'_>, reason: &str) -> Result<usize, Fault> {
        unit.conn().execute(&format!("UPDATE session SET ended_at = {NOW}, end_reason = ?1 WHERE ended_at IS NULL"), [reason]).map_err(fault)
    }

    fn watch(&self, _: Own, f: Box<dyn Fn(AccessChanged) + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if let Some(notice) = notice(tables) {
                f(notice);
            }
        });
    }
}

/// The one mapping from changed tables to `access`'s notice.
fn notice(tables: &[&str]) -> Option<AccessChanged> {
    let changed = |name| tables.iter().any(|t| t.eq_ignore_ascii_case(name));
    let tokens = changed("token") || changed("session");
    let account = changed("account");
    (tokens || account).then_some(AccessChanged { tokens, account })
}
