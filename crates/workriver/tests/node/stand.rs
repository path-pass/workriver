//! Stand-ins for the modules not built yet, in tests only: `agents` (an agent's row, a
//! launch's claim), `inputs` (a pending approval, the counter of `ord`), and `sync` (project
//! state current, a copy not based). They keep their records in local tables of the node's
//! own database, written in the caller's unit, so a unit that rolls back takes them with it.
//! What `work` asks of chat ([`Others::ordered_in`], [`Others::texts`]) the real chat
//! answers, as `node` will have it answer: `work` and `merges` post through the real chat
//! everywhere, so there is one record of a message.

use workriver::access::chat::{self, Place, Scope};
use workriver::access::{AgentRef, AgentRow, BlindTask, Caller, Connection, Error, Facts, Principal, Role};
use workriver::ids::{AgentId, Fresh, IntentId, MachineId, MessageId, ProjectId, TaskId};
use workriver::inputs::Counter;
use workriver_chat::{self as wc, Chat, Ord};
use workriver::merges::Merges;
use workriver::projects::{self, Here, MachineState, Model};
use workriver::work::{self, AgentFacts, Life, Others, Work};
use workriver_store::rusqlite::{self, OptionalExtension, Result as SqlResult, params};
use workriver_store::{Sqlite, Unit, View, fault};
use workriver_unit::{Backend, Fault, FaultKind, Read, Side};

use super::{Calling, Node};

/// The stand-ins' tables, local and unsynced.
pub fn v1(conn: &rusqlite::Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE stand_agent(
            id TEXT NOT NULL PRIMARY KEY, role TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT,
            generation INTEGER NOT NULL, machine_id TEXT NOT NULL, life TEXT NOT NULL,
            closed_by_human INTEGER NOT NULL DEFAULT 0, closed_try INTEGER,
            harness TEXT NOT NULL, model TEXT, runs_model TEXT, blind_task_id TEXT);
         CREATE TABLE stand_flag(name TEXT NOT NULL PRIMARY KEY);
         CREATE TABLE stand_counter(k INTEGER NOT NULL PRIMARY KEY, n INTEGER NOT NULL);
         CREATE TABLE stand_fence(agent_id TEXT NOT NULL, generation INTEGER NOT NULL, PRIMARY KEY (agent_id, generation));",
    )
}

pub struct Stand {
    pub b: &'static Sqlite,
    pub chat: &'static Chat<Sqlite>,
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
        (Some("delivery_failed"), _) => "delivery_failed",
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

type AgentRowSql = (String, String, String, Option<String>, u32, String, String, bool, Option<i64>, String, Option<String>, Option<String>, Option<String>);

const AGENT: &str = "SELECT id, role, project_id, intent_id, generation, machine_id, life, closed_by_human, closed_try, harness, model, runs_model, blind_task_id FROM stand_agent";

fn agent_row(r: &rusqlite::Row<'_>) -> SqlResult<AgentRowSql> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?))
}

fn facts(row: AgentRowSql) -> AgentFacts {
    let (id, role, project, intent, generation, machine, life, by_human, closed_try, harness, model, runs_model, blind) = row;
    let role = match role.as_str() {
        "manager" => Role::Manager,
        "teamlead" => Role::Teamlead,
        _ => Role::Worker,
    };
    let life = match life.as_str() {
        "starting" => Life::Starting,
        "running" => Life::Running,
        "stopped" => Life::Stopped,
        "lost" => Life::Lost,
        _ => Life::Closed { by_human, at_try: closed_try },
    };
    AgentFacts {
        agent: AgentRef {
            id: AgentId::parse(&id).unwrap(),
            role,
            project: ProjectId::parse(&project).unwrap(),
            intent: intent.map(|i| IntentId::parse(&i).unwrap()),
            generation,
            machine: MachineId::parse(&machine).unwrap(),
        },
        life,
        asked: Model { harness, model },
        runs_model,
        blind: blind.map(|t| TaskId::parse(&t).unwrap()),
    }
}

impl Stand {
    fn flag(&self, view: &View<'_>, name: &str) -> Result<bool, Fault> {
        Ok(view.conn().query_row("SELECT 1 FROM stand_flag WHERE name = ?1", [name], |_| Ok(())).optional().map_err(fault)?.is_some())
    }

}

impl Facts<Sqlite> for Stand {
    fn agent(&self, view: &View<'_>, id: &AgentId) -> Result<Read<AgentRow>, Fault> {
        Ok(match Others::agent(self, view, id)? {
            Some(a) => Read::Here(AgentRow { closed: a.closed(), agent: a.agent }),
            None => Read::NotHere(format!("agent {id}")),
        })
    }

    /// From the agent's own row: the blind review it was made for, as `work` holds it. A row
    /// that names none is an ordinary agent's; one that names a task this copy does not hold
    /// yet is not here, never an ordinary agent's.
    fn blind(&self, view: &View<'_>, agent: &AgentId) -> Result<Read<Option<BlindTask>>, Fault> {
        match Others::agent(self, view, agent)? {
            None => Ok(Read::NotHere(format!("agent {agent}"))),
            Some(AgentFacts { blind: None, .. }) => Ok(Read::Here(None)),
            Some(AgentFacts { blind: Some(task), .. }) => Ok(work::blind_review(self.b, view, &task)?.map(Some)),
        }
    }

    fn registered(&self, view: &View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        Ok(projects::machine(self.b, view, machine)?.is_some_and(|m| m.state == MachineState::Active))
    }
}

impl Others<Sqlite> for Stand {
    fn agent(&self, view: &View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault> {
        let row = view.conn().query_row(&format!("{AGENT} WHERE id = ?1"), [id.as_str()], agent_row).optional().map_err(fault)?;
        Ok(row.map(facts))
    }

    fn agents_of(&self, view: &View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault> {
        let mut st = view.conn().prepare(&format!("{AGENT} WHERE intent_id = ?1 ORDER BY rowid")).map_err(fault)?;
        let rows = st.query_map([intent.as_str()], agent_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        Ok(rows.into_iter().map(facts).collect())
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
        match agent {
            Some(a) => {
                unit.conn().execute("UPDATE stand_agent SET generation = generation + 1, life = 'starting' WHERE id = ?1", [a.as_str()]).map_err(fault)?;
                Ok(a.clone())
            }
            None => {
                let id = AgentId::new();
                unit.conn()
                    .execute(
                        "INSERT INTO stand_agent(id, role, project_id, intent_id, generation, machine_id, life, harness, model) VALUES (?1, 'teamlead', ?2, ?3, 1, ?4, 'starting', ?5, ?6)",
                        params![id.as_str(), project.as_str(), intent.as_str(), machine.as_str(), lead.harness, lead.model],
                    )
                    .map_err(fault)?;
                Ok(id)
            }
        }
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

    /// Writes an agent's row in the stand-in `agents`, running, and returns it.
    pub fn put_agent(&self, role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId, model: &Model) -> AgentRef {
        let a = super::agent(role, project, intent, machine);
        self.local(
            "INSERT INTO stand_agent(id, role, project_id, intent_id, generation, machine_id, life, harness, model) VALUES (?1, ?2, ?3, ?4, 1, ?5, 'running', ?6, ?7)",
            &[&a.id.as_str(), &role_text(role), &project.as_str(), &intent.map(|i| i.as_str()), &machine.as_str(), &model.harness.as_str(), &model.model.as_deref()],
        );
        a
    }

    /// T6a's part that is the stand-in `agents`': a worker's row made for a blind review, which
    /// names it for the row's whole life.
    pub fn put_blind_worker(&self, project: &ProjectId, intent: &IntentId, task: &TaskId, model: &Model) -> AgentRef {
        let a = self.put_agent(Role::Worker, project, Some(intent), &self.me.clone(), model);
        self.local("UPDATE stand_agent SET blind_task_id = ?2 WHERE id = ?1", &[&a.id.as_str(), &task.as_str()]);
        a
    }

    /// An agent's caller from a real token, bound with the stand-ins' facts (its row and
    /// blind review as they are when the call binds).
    pub fn caller_of(&self, a: &AgentRef) -> Calling {
        let row = self.stand_agent(&a.id);
        Caller::new(workriver::access::authenticate(self.b, &self.agent_token(&row)).unwrap(), Connection::default(), self.stand)
    }

    /// The agent's row as the stand-in holds it now.
    pub fn stand_agent(&self, id: &AgentId) -> AgentRef {
        self.facts_of(id).agent
    }

    pub fn facts_of(&self, id: &AgentId) -> AgentFacts {
        self.b.read(|v| Others::agent(self.stand, v, id)).unwrap().unwrap()
    }

    /// Sets an agent's life: `running`, `starting`, `stopped`, `lost`, or `closed` (by the
    /// user or not, at a try).
    pub fn set_life(&self, id: &AgentId, life: &str, by_human: bool, closed_try: Option<i64>) {
        self.local("UPDATE stand_agent SET life = ?2, closed_by_human = ?3, closed_try = ?4 WHERE id = ?1", &[&id.as_str(), &life, &by_human, &closed_try]);
    }

    pub fn set_runs_model(&self, id: &AgentId, runs: Option<&str>) {
        self.local("UPDATE stand_agent SET runs_model = ?2 WHERE id = ?1", &[&id.as_str(), &runs]);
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

    /// The teamlead rows the stand-in `agents` holds for an intent: (id, generation, life).
    pub fn teamleads(&self, intent: &IntentId) -> Vec<(AgentId, u32, Life)> {
        self.b.read(|v| Others::agents_of(self.stand, v, intent)).unwrap().into_iter().filter(|a| a.agent.role == Role::Teamlead).map(|a| (a.agent.id, a.agent.generation, a.life)).collect()
    }

    /// A write to the stand-ins' local tables, in a unit of this machine.
    fn local(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) {
        self.b.write(&Side::Machine(self.me.clone()), |u| u.conn().execute(sql, args).map_err(fault)).unwrap();
    }
}
