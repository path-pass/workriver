//! Stand-ins for the modules not built yet, in tests only: `inputs` (a pending approval, the
//! counter of `ord`, whether an agent waits on the user), and `sync` (project state current, a
//! copy not based). `agents` is the real module; the helpers that set an agent's row up for a
//! test of another module write its table as a fixture. The stand-ins keep their records in local tables of the node's
//! own database, written in the caller's unit, so a unit that rolls back takes them with it.
//! What `work` asks of chat ([`Others::ordered_in`], [`Others::texts`]) the real chat
//! answers, as `node` will have it answer: `work` and `merges` post through the real chat
//! everywhere, so there is one record of a message.

use workriver::access::chat::{self, Place, Scope};
use workriver::access::{AgentRef, AgentRow, BlindTask, Caller, Connection, Error, Facts, Principal, Role};
use workriver::agents::{self, AccessFacts};
use workriver::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId};
use workriver::inputs::Counter;
use workriver_chat::{self as wc, Chat, Ord};
use workriver::merges::Merges;
use workriver::projects::{Here, Model};
use workriver::work::{AgentFacts, Life, Others, Work};
use workriver_store::rusqlite::{self, OptionalExtension, Result as SqlResult};
use workriver_store::{Sqlite, Unit, View, fault};
use workriver_unit::{Backend, Fault, FaultKind, Side};

use super::{Calling, Node};

/// The stand-ins' tables, local and unsynced.
pub fn v1(conn: &rusqlite::Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE stand_flag(name TEXT NOT NULL PRIMARY KEY);
         CREATE TABLE stand_order(
            id TEXT NOT NULL PRIMARY KEY, agent_id TEXT NOT NULL, generation INTEGER NOT NULL,
            turn INTEGER NOT NULL, state TEXT NOT NULL, result TEXT);
         CREATE TABLE stand_counter(k INTEGER NOT NULL PRIMARY KEY, n INTEGER NOT NULL);",
    )
}

pub struct Stand {
    pub b: &'static Sqlite,
    pub chat: &'static Chat<Sqlite>,
    /// The data directory the node's agents work under.
    pub data: std::path::PathBuf,
    /// While set, the next `agents::Others::current` panics (in the unit that asks it): a
    /// panic inside a unit of the agents' consumer.
    pub panic_once: std::sync::atomic::AtomicBool,
}

/// One message as chat stored it, for the tests' checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub id: MessageId,
    /// Which of the posts of `work` and `merges` wrote it: `task_made`, `assigned`,
    /// `delivered`, `gate_waits`, `finding`, `line_closed`, `team_finished`,
    /// `intent_ended`, `merge_requested`, `merge_turn`, `merge_returned`, `merge_result`;
    /// read from its record's kind and its recipient (a turn's text says it is one); `text`
    /// for a message with no record.
    pub kind: String,
    pub intent: Option<IntentId>,
    pub root: Option<MessageId>,
    /// `human`, `system`, or an agent's id.
    pub author: String,
    /// `manager`, `teamlead`, `user`, an agent's id, or none.
    pub recipient: Option<String>,
    pub text: String,
    /// The id of the record it is about.
    pub record: Option<String>,
}

/// Which post wrote a message, from its record's kind and its recipient as stored.
fn post_kind(record: Option<&str>, recipient: Option<&str>, text: &str) -> &'static str {
    match (record, recipient) {
        (Some("task"), None) => "task_made",
        (Some("task"), Some("teamlead")) => "delivered",
        (Some("task"), Some("human")) => "gate_waits",
        (Some("task"), Some(_)) => "assigned",
        (Some("finding"), _) => "finding",
        (Some("line"), _) => "line_closed",
        (Some("team"), _) => "team_finished",
        (Some("intent"), _) => "intent_ended",
        (Some("merge_request"), _) => "merge_requested",
        (Some("merge"), _) if text.starts_with("Your turn") => "merge_turn",
        (Some("merge"), _) => "merge_returned",
        (Some("merge_result"), _) => "merge_result",
        (Some(other), _) => panic!("a record kind no post writes: {other}"),
        (None, _) => "text",
    }
}

/// A refusal of chat, or an error of `access`, as the fault `Others` answers with.
fn fault_of(e: impl std::fmt::Display) -> Fault {
    Fault::new(FaultKind::Refused, e.to_string())
}

fn role_text(r: Role) -> &'static str {
    match r {
        Role::Manager => "manager",
        Role::Teamlead => "teamlead",
        Role::Worker => "worker",
    }
}

impl Stand {
    fn flag(&self, view: &View<'_>, name: &str) -> Result<bool, Fault> {
        Ok(view.conn().query_row("SELECT 1 FROM stand_flag WHERE name = ?1", [name], |_| Ok(())).optional().map_err(fault)?.is_some())
    }

}

impl Facts<Sqlite> for Stand {
    fn agent(&self, view: &View<'_>, id: &AgentId) -> Result<Option<AgentRow>, Fault> {
        AccessFacts { b: self.b }.agent(view, id)
    }

    fn blind(&self, view: &View<'_>, agent: &AgentId) -> Result<Option<BlindTask>, Fault> {
        AccessFacts { b: self.b }.blind(view, agent)
    }

    fn registered(&self, view: &View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        AccessFacts { b: self.b }.registered(view, machine)
    }
}

impl agents::Others<Sqlite> for Stand {
    fn current(&self, view: &View<'_>) -> Result<bool, Fault> {
        if self.panic_once.swap(false, std::sync::atomic::Ordering::SeqCst) {
            panic!("the stand was told to panic in a unit");
        }
        Ok(!self.flag(view, "gate_closed")?)
    }

    fn waits_on_user(&self, view: &View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        self.flag(view, &format!("waits:{agent}"))
    }

    /// The stand-in `inputs`' stops in progress for that generation: owed to its sidecar.
    fn owed(&self, view: &View<'_>, agent: &AgentId, generation: u32) -> Result<Vec<agents::Request>, Fault> {
        let mut st = view.conn().prepare("SELECT id, turn FROM stand_order WHERE agent_id = ?1 AND generation = ?2 AND state = 'accepted' ORDER BY rowid").map_err(fault)?;
        let rows = st.query_map(rusqlite::params![agent.as_str(), generation], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?))).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        Ok(rows.into_iter().map(|(id, turn)| agents::Request { action: agents::ActionId::order(&id), generation, what: agents::Asked::Stop { turn } }).collect())
    }

    /// The stand-in `inputs`' local `order_receipt` of a teamlead's stop, `accepted`.
    fn accept_stop(&self, unit: &mut Unit<'_>, agent: &AgentId, generation: u32, turn: u32) -> Result<agents::ActionId, Fault> {
        let id = workriver_unit::new_id();
        unit.conn()
            .execute("INSERT INTO stand_order(id, agent_id, generation, turn, state) VALUES (?1, ?2, ?3, ?4, 'accepted')", rusqlite::params![id, agent.as_str(), generation, turn])
            .map_err(fault)?;
        Ok(agents::ActionId::order(&id))
    }

    /// The stand-in `inputs` takes a stop's outcome: no longer owed, with the outcome as said;
    /// a turn's end that names the stop says it stopped the turn.
    fn evidence(&self, unit: &mut Unit<'_>, _: &AgentId, _: u32, notice: &agents::Notice) -> Result<(), Fault> {
        let (action, result) = match notice {
            agents::Notice::Outcome { action, how } => (action, format!("{how:?}")),
            agents::Notice::TurnEnded { stopped_by: Some(action), .. } => (action, "stopped".to_string()),
            _ => return Ok(()),
        };
        let Some(id) = action.as_str().strip_prefix("order:") else { return Ok(()) };
        unit.conn().execute("UPDATE stand_order SET state = 'done', result = coalesce(result, ?2) WHERE id = ?1", rusqlite::params![id, result]).map_err(fault)?;
        Ok(())
    }
}

impl Others<Sqlite> for Stand {
    fn agent(&self, view: &View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault> {
        agents::facts(self.b, view, id)
    }

    fn agents_of(&self, view: &View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault> {
        agents::facts_of(self.b, view, intent)
    }

    fn pending_approval(&self, view: &View<'_>, intent: &IntentId) -> Result<bool, Fault> {
        self.flag(view, &format!("pending:{intent}"))
    }

    fn ordered_in(&self, view: &View<'_>, message: &MessageId, channel: &Place) -> Result<bool, Fault> {
        // A storage fault keeps its kind; only a refusal of `access` becomes a refused read.
        let scope = chat::scope(self.b, view, &Principal::workriver()).map_err(|e| match e {
            Error::Fault(f) => f,
            other => fault_of(other),
        })?;
        match self.chat.full(view, &scope, message.clone()) {
            Ok(m) => Ok(&m.place == channel && m.pos.is_some()),
            Err(wc::Error::Refused(wc::Refusal::NoSuchMessage | wc::Refusal::OutOfScope)) => Ok(false),
            Err(wc::Error::Refused(r)) => Err(fault_of(r)),
            Err(wc::Error::Fault(f)) => Err(f),
        }
    }

    fn texts(&self, view: &View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<(MessageId, String)>, Fault> {
        match self.chat.beginnings(view, scope, messages) {
            Ok(got) => Ok(got.into_iter().map(|m| (m.id, m.text)).collect()),
            Err(wc::Error::Refused(r)) => Err(fault_of(r)),
            Err(wc::Error::Fault(f)) => Err(f),
        }
    }

    fn current(&self, view: &View<'_>) -> Result<bool, Fault> {
        Ok(!self.flag(view, "gate_closed")?)
    }

    fn stale(&self, view: &View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        self.flag(view, &format!("stale:{machine}"))
    }

    fn claim_teamlead(&self, unit: &mut Unit<'_>, project: &ProjectId, intent: &IntentId, lead: &Model, agent: Option<&AgentId>) -> Result<AgentId, Fault> {
        let Side::Machine(machine) = unit.side().clone() else { panic!("a teamlead is claimed in its machine's unit") };
        agents::claim_teamlead(self.b, unit, &machine, &self.data, project, intent, lead, agent)
    }
}

impl Counter<Sqlite> for Stand {
    fn next_ord(&self, unit: &mut Unit<'_>) -> Result<Ord, Fault> {
        unit.conn().query_row("INSERT INTO stand_counter(k, n) VALUES (1, 1) ON CONFLICT(k) DO UPDATE SET n = n + 1 RETURNING n", [], |r| r.get(0)).map_err(fault)
    }
}

impl Node {
    /// `work` as `node` will put it together: posting through chat, the modules not built
    /// yet stood in.
    pub fn work<'a>(&'a self, here: &'a Here<Sqlite>) -> Work<'a, Sqlite> {
        Work { b: self.b, here, others: self.stand, posts: self.posts }
    }

    pub fn merges<'a>(&'a self, here: &'a Here<Sqlite>) -> Merges<'a, Sqlite> {
        Merges { b: self.b, here, posts: self.merge_posts }
    }

    /// The user's caller, bound with the stand-ins' facts.
    pub fn user_of(&self) -> Calling {
        let secret = workriver::access::standing(self.b, &self.me, workriver::access::Standing::User).unwrap();
        Caller::new(workriver::access::authenticate(self.b, secret.expose()).unwrap(), Connection::default(), self.stand)
    }

    /// Writes an agent's row, idle, as a fixture of `agents`' table (on another machine:
    /// as that machine's record would arrive), and returns it.
    pub fn put_agent(&self, role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId, model: &Model) -> AgentRef {
        let a = super::agent(role, project, intent, machine);
        let sql = "INSERT INTO agent(id, owner, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, generation, turn, state, state_since, started_by)
                   VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?3, ?4, ?5, ?6, ?7, ?8, '/srv', 1, 0, 'idle', '2026-01-01T00:00:00.000000Z', 'workriver')";
        let args: [&dyn rusqlite::ToSql; 8] = [&a.id.as_str(), &machine.as_str(), &project.as_str(), &intent.map(|i| i.as_str()), &role_text(role), &a.id.as_str(), &model.harness.as_str(), &model.model.as_deref()];
        if machine == &self.me {
            self.local(sql, &args);
        } else {
            self.raw().execute(sql, args.as_slice()).unwrap();
        }
        a
    }

    /// An agent's caller from a real token, bound with the stand-ins' facts (its row and
    /// blind review as they are when the call binds).
    pub fn caller_of(&self, a: &AgentRef) -> Calling {
        let row = self.stand_agent(&a.id);
        Caller::new(workriver::access::authenticate(self.b, &self.agent_token(&row)).unwrap(), Connection::default(), self.stand)
    }

    /// The agent's row as `agents` holds it now.
    pub fn stand_agent(&self, id: &AgentId) -> AgentRef {
        self.facts_of(id).agent
    }

    pub fn facts_of(&self, id: &AgentId) -> AgentFacts {
        self.b.read(|v| agents::facts(self.b, v, id)).unwrap().unwrap()
    }

    /// Sets an agent's life, as a fixture of `agents`' table: `running` (idle), `starting`,
    /// `stopped`, `lost`, or `closed` (by the user or by workriver, at a try).
    pub fn set_life(&self, id: &AgentId, life: &str, by_human: bool, closed_try: Option<i64>) {
        let state = if life == "running" { "idle" } else { life };
        let (by, generation, outcome) = if life == "closed" { (Some(if by_human { "human" } else { "workriver" }), Some(self.stand_agent(id).generation), Some("{}")) } else { (None, None, None) };
        self.local(
            "UPDATE agent SET state = ?2, closed_by = ?3, closed_try = ?4, closed_generation = ?5, close_outcome = ?6 WHERE id = ?1",
            &[&id.as_str(), &state, &by, &closed_try, &generation, &outcome],
        );
    }

    pub fn set_runs_model(&self, id: &AgentId, runs: Option<&str>) {
        self.local("UPDATE agent SET runs_model = ?2 WHERE id = ?1", &[&id.as_str(), &runs]);
    }

    /// Sets or clears a stand-in flag: `gate_closed`, `pending:<intent>`, `stale:<machine>`.
    pub fn flag(&self, name: &str, on: bool) {
        if on {
            self.local("INSERT OR IGNORE INTO stand_flag(name) VALUES (?1)", &[&name]);
        } else {
            self.local("DELETE FROM stand_flag WHERE name = ?1", &[&name]);
        }
    }

    /// Takes a message's order rows away behind the store's back (damage, as a test makes
    /// it), or puts them back.
    pub fn set_ordered(&self, id: &MessageId, ordered: bool) {
        let raw = self.raw();
        raw.execute("CREATE TABLE IF NOT EXISTS stand_unordered AS SELECT * FROM chat_order WHERE 0", []).unwrap();
        let (from, to) = if ordered { ("stand_unordered", "chat_order") } else { ("chat_order", "stand_unordered") };
        raw.execute(&format!("INSERT INTO {to} SELECT * FROM {from} WHERE message_id = ?1"), [id.as_str()]).unwrap();
        raw.execute(&format!("DELETE FROM {from} WHERE message_id = ?1"), [id.as_str()]).unwrap();
    }

    /// Every message chat holds, in the order written.
    pub fn messages(&self) -> Vec<Msg> {
        let raw = self.raw();
        let mut st = raw.prepare("SELECT id, record_kind, intent_id, thread_root, author, recipient, text, record_id FROM message ORDER BY rowid").unwrap();
        st.query_map([], |r| {
                let record_kind: Option<String> = r.get(1)?;
                let recipient: Option<String> = r.get(5)?;
                let text: String = r.get(6)?;
                Ok(Msg {
                    id: MessageId::parse(&r.get::<_, String>(0)?).unwrap(),
                    kind: post_kind(record_kind.as_deref(), recipient.as_deref(), &text).to_string(),
                    intent: r.get::<_, Option<String>>(2)?.map(|i: String| IntentId::parse(&i).unwrap()),
                    root: r.get::<_, Option<String>>(3)?.map(|i: String| MessageId::parse(&i).unwrap()),
                    author: r.get(4)?,
                    recipient: recipient.map(|r| match r.as_str() {
                        "human" => "user".to_string(),
                        other => other.strip_prefix("agent:").unwrap_or(other).to_string(),
                    }),
                    text,
                    record: r.get(7)?,
                })
            })
            .unwrap()
            .collect::<SqlResult<Vec<_>>>()
            .unwrap()
    }

    /// The messages one kind of post wrote.
    pub fn posted(&self, kind: &str) -> Vec<Msg> {
        self.messages().into_iter().filter(|m| m.kind == kind).collect()
    }

    /// The teamlead rows `agents` holds for an intent: (id, generation, life).
    pub fn teamleads(&self, intent: &IntentId) -> Vec<(AgentId, u32, Life)> {
        self.b.read(|v| agents::facts_of(self.b, v, intent)).unwrap().into_iter().filter(|a| a.agent.role == Role::Teamlead).map(|a| (a.agent.id, a.agent.generation, a.life)).collect()
    }

    /// The stand-in `inputs`' stops: (action, state, result, agent, generation).
    pub fn orders(&self) -> Vec<(agents::ActionId, String, Option<String>, AgentId, u32)> {
        let raw = self.raw();
        let mut st = raw.prepare("SELECT id, state, result, agent_id, generation FROM stand_order ORDER BY rowid").unwrap();
        st.query_map([], |r| Ok((agents::ActionId::order(&r.get::<_, String>(0)?), r.get(1)?, r.get(2)?, AgentId::parse(&r.get::<_, String>(3)?).unwrap(), r.get(4)?)))
            .unwrap()
            .collect::<SqlResult<Vec<_>>>()
            .unwrap()
    }

    /// A write to the stand-ins' local tables, in a unit of this machine.
    fn local(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) {
        self.b.write(&Side::Machine(self.me.clone()), |u| u.conn().execute(sql, args).map_err(fault)).unwrap();
    }
}
