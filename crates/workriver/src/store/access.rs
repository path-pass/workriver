//! The SQLite adapter of `access`'s port, in the store (code.md 4.1 rule 2): what of `access`
//! names SQL, a table or a column. Its one table, `token` (data.md 6.1), is created here and is not
//! registered.

use rusqlite::{Connection, OptionalExtension, Result as SqlResult, params};
use crate::store::{NOW, Sqlite, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use crate::access::Secret;
use crate::access::store::{AccessChanged, Bound, Own, Port, Standing, Token};
use crate::ids::AgentId;

/// The tables `access` registers at schema version 1: none.
pub const V1: &[Table] = &[];

/// Schema version 1 of `access`'s tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE token(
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
        Bound::User => ("user", None, None),
        Bound::Session => ("session", None, None),
        Bound::Agent { agent, generation } => ("agent", Some(agent.as_str()), Some(*generation)),
        Bound::Sidecar { agent, generation } => ("sidecar", Some(agent.as_str()), Some(*generation)),
    }
}

impl Port for Sqlite {
    fn put_token(&self, _: Own, unit: &mut Unit<'_>, secret: &str, bound: &Bound) -> Result<(), Fault> {
        let (kind, agent, generation) = kind(bound);
        unit.conn()
            .execute(&format!("INSERT INTO token(secret, kind, agent_id, generation, created_at) VALUES (?1, ?2, ?3, ?4, {NOW})"), params![secret, kind, agent, generation])
            .map_err(fault)?;
        Ok(())
    }

    fn token(&self, _: Own, view: &View<'_>, secret: &str) -> Result<Option<Token>, Fault> {
        let row = view
            .conn()
            .query_row("SELECT kind, agent_id, generation, end_reason, ended_at FROM token WHERE secret = ?1", [secret], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<u32>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?))
            })
            .optional()
            .map_err(fault)?;
        let Some((kind, agent, generation, reason, ended_at)) = row else { return Ok(None) };
        let broken = || Fault::new(FaultKind::Broken, format!("a token row of kind {kind:?} that access does not write"));
        // A stored id that does not parse is damage, never an absent id.
        let agent = agent.map(|a| AgentId::parse(&a).map_err(|_| broken())).transpose()?;
        let bound = match (kind.as_str(), agent, generation) {
            ("user", None, None) => Bound::User,
            ("session", None, None) => Bound::Session,
            ("agent", Some(agent), Some(generation)) => Bound::Agent { agent, generation },
            ("sidecar", Some(agent), Some(generation)) => Bound::Sidecar { agent, generation },
            _ => return Err(broken()),
        };
        let ended = ended_at.map(|_| reason.unwrap_or_default());
        Ok(Some(Token { bound, ended }))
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

    fn standing(&self, _: Own, view: &View<'_>, kind: Standing) -> Result<Option<String>, Fault> {
        let kind = match kind {
            Standing::User => "user",
        };
        view.conn()
            .query_row("SELECT secret FROM token WHERE kind = ?1 AND ended_at IS NULL ORDER BY created_at, secret LIMIT 1", [kind], |r| r.get(0))
            .optional()
            .map_err(fault)
    }

    fn end_tokens(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, why: crate::access::End) -> Result<usize, Fault> {
        use crate::access::End;
        let (before, only) = match why {
            End::NewGeneration(g) => (Some(g), None),
            End::LaunchFailed(g) | End::MachineRestarted(g) => (None, Some(g)),
            End::Closed => (None, None),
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
            .execute(&format!("UPDATE token SET ended_at = {NOW}, end_reason = ?2 WHERE secret = ?1 AND kind = 'session' AND ended_at IS NULL"), params![secret, reason])
            .map_err(fault)?;
        Ok(n == 1)
    }

    fn end_sessions(&self, _: Own, unit: &mut Unit<'_>, reason: &str) -> Result<usize, Fault> {
        unit.conn().execute(&format!("UPDATE token SET ended_at = {NOW}, end_reason = ?1 WHERE kind = 'session' AND ended_at IS NULL"), [reason]).map_err(fault)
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
    tables.iter().any(|t| t.eq_ignore_ascii_case("token")).then_some(AccessChanged { tokens: true })
}
