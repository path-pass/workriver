//! Stand-ins for the modules not built yet, in tests only: `inputs` (a pending approval, the
//! counter of `ord`, whether an agent waits on the user), and `sync` (project state current, a
//! copy not based). `agents` is the real module; the helpers that set an agent's row up for a
//! test of another module write its table as a fixture. For the unit tests of `work` and `merges`, a stand-in
//! of their posts too (a post, a message with its order row), so that they count what was
//! posted without the chat crate's rules; the wiring's test posts through the real chat.
//! They keep their records in local tables of the node's own database, written in the
//! caller's unit, so a unit that rolls back takes them with it, and the tests count the
//! effects there.

use workriver::access::chat::{Channel, Place, Scope};
use workriver::access::{AgentRef, AgentRow, BlindTask, Caller, Connection, Error, Facts, Role};
use workriver::agents::{self, AccessFacts};
use workriver::ids::{AgentId, Fresh, IntentId, LineId, MachineId, MessageId, ProjectId, TaskId, TeamId};
use workriver::inputs::Counter;
use workriver_chat::{Ord, Who};
use workriver::merges::{self, MergeRequest, MergeResult, Merges};
use workriver::projects::{Here, Model};
use workriver::work::{self, AgentFacts, Finding, Life, Others, Posts, Work};
use workriver_store::rusqlite::{self, OptionalExtension, Result as SqlResult, params};
use workriver_store::{Sqlite, Unit, View, fault};
use workriver_unit::{Backend, Fault, Side};

use super::{Calling, Node};

/// The stand-ins' tables, local and unsynced.
pub fn v1(conn: &rusqlite::Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE stand_message(
            id TEXT NOT NULL PRIMARY KEY, kind TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT,
            root TEXT, author TEXT NOT NULL, recipient TEXT, text TEXT NOT NULL, record TEXT,
            ordered INTEGER NOT NULL DEFAULT 1);
         CREATE TABLE stand_flag(name TEXT NOT NULL PRIMARY KEY);
         CREATE TABLE stand_counter(k INTEGER NOT NULL PRIMARY KEY, n INTEGER NOT NULL);",
    )
}

pub struct Stand {
    pub b: &'static Sqlite,
    /// The data directory the node's agents work under.
    pub data: std::path::PathBuf,
}

/// One message as the stand-in chat keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub id: MessageId,
    pub kind: String,
    pub intent: Option<IntentId>,
    pub root: Option<MessageId>,
    pub author: String,
    /// `manager`, `teamlead`, `user`, an agent's id, or none.
    pub recipient: Option<String>,
    pub text: String,
    /// The id of the record it is about.
    pub record: Option<String>,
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

    #[allow(clippy::too_many_arguments)]
    fn post(&self, unit: &mut Unit<'_>, kind: &str, place: &Place, by: &Scope, recipient: Option<&str>, text: &str, record: &str) -> Result<MessageId, Error> {
        let id = MessageId::new();
        let author = match &by.who {
            Who::Human => "human".to_string(),
            Who::System => "system".to_string(),
            Who::Agent { id, .. } => id.to_string(),
        };
        let (project, intent) = match &place.channel {
            Channel::Project(p) => (p.clone(), None),
            Channel::Intent(i) => (work::team_of(self.b, Sqlite::view(unit), i)?.expect("a post in a delegated intent's channel").0, Some(i.clone())),
        };
        unit.conn()
            .execute(
                "INSERT INTO stand_message(id, kind, project_id, intent_id, root, author, recipient, text, record) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id.as_str(), kind, project.as_str(), intent.as_ref().map(|i| i.as_str()), place.root.as_ref().map(|r| r.as_str()), author, recipient, text, record],
            )
            .map_err(fault)?;
        Ok(id)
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
        Ok(!self.flag(view, "gate_closed")?)
    }

    fn waits_on_user(&self, view: &View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        self.flag(view, &format!("waits:{agent}"))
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
        let Channel::Intent(intent) = &channel.channel else { return Ok(false) };
        let here = view
            .conn()
            .query_row(
                "SELECT 1 FROM stand_message WHERE id = ?1 AND intent_id = ?2 AND root IS NULL AND ordered = 1",
                params![message.as_str(), intent.as_str()],
                |_| Ok(()),
            )
            .optional()
            .map_err(fault)?;
        Ok(here.is_some())
    }

    fn texts(&self, view: &View<'_>, messages: &[MessageId]) -> Result<Vec<(MessageId, String)>, Fault> {
        let mut out = Vec::new();
        for m in messages {
            let text: Option<String> = view.conn().query_row("SELECT text FROM stand_message WHERE id = ?1", [m.as_str()], |r| r.get(0)).optional().map_err(fault)?;
            out.extend(text.map(|t| (m.clone(), t)));
        }
        Ok(out)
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

impl Posts<Sqlite> for Stand {
    fn task_made(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, task: &TaskId, title: &str) -> Result<MessageId, Error> {
        self.post(unit, "task_made", channel, by, None, title, task.as_str())
    }

    fn assigned(&self, unit: &mut Unit<'_>, by: &Scope, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error> {
        self.post(unit, "assigned", thread, by, Some(agent.id.as_str()), "assigned to you", task.as_str())
    }

    fn delivered(&self, unit: &mut Unit<'_>, by: &Scope, thread: &Place, task: &TaskId, note: &str) -> Result<MessageId, Error> {
        self.post(unit, "delivered", thread, by, Some("teamlead"), note, task.as_str())
    }

    fn finding(&self, unit: &mut Unit<'_>, by: &Scope, thread: &Place, _: &TaskId, finding: &Finding) -> Result<MessageId, Error> {
        self.post(unit, "finding", thread, by, None, &finding.text, finding.id.as_str())
    }

    fn line_closed(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, line: &LineId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, "line_closed", channel, by, Some("manager"), handoff, line.as_str())
    }

    fn team_finished(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, team: &TeamId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, "team_finished", channel, by, Some("manager"), handoff, team.as_str())
    }

    fn gate_waits(&self, unit: &mut Unit<'_>, by: &Scope, thread: &Place, task: &TaskId) -> Result<MessageId, Error> {
        self.post(unit, "gate_waits", thread, by, Some("user"), "a gate waits", task.as_str())
    }

    fn intent_ended(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<MessageId, Error> {
        let text = superseded_by.map_or("abandoned".to_string(), |n| format!("superseded by {n}"));
        self.post(unit, "intent_ended", channel, by, Some("teamlead"), &text, intent.as_str())
    }
}

impl merges::Posts<Sqlite> for Stand {
    fn requested(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error> {
        self.post(unit, "merge_requested", channel, by, Some("manager"), "requested", request.id.as_str())
    }

    fn turn(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error> {
        self.post(unit, "merge_turn", channel, by, Some("teamlead"), "your turn", request.id.as_str())
    }

    fn returned(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest, note: &str) -> Result<MessageId, Error> {
        self.post(unit, "merge_returned", channel, by, Some("teamlead"), note, request.id.as_str())
    }

    fn result(&self, unit: &mut Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest, _: &MergeResult) -> Result<MessageId, Error> {
        self.post(unit, "merge_result", channel, by, Some("manager"), "result", request.id.as_str())
    }
}

impl Counter<Sqlite> for Stand {
    fn next_ord(&self, unit: &mut Unit<'_>) -> Result<Ord, Fault> {
        unit.conn().query_row("INSERT INTO stand_counter(k, n) VALUES (1, 1) ON CONFLICT(k) DO UPDATE SET n = n + 1 RETURNING n", [], |r| r.get(0)).map_err(fault)
    }
}

impl Node {
    /// `work` as `node` will put it together, with the stand-ins.
    pub fn work<'a>(&'a self, here: &'a Here<Sqlite>) -> Work<'a, Sqlite> {
        Work { b: self.b, here, others: self.stand, posts: self.stand }
    }

    pub fn merges<'a>(&'a self, here: &'a Here<Sqlite>) -> Merges<'a, Sqlite> {
        Merges { b: self.b, here, posts: self.stand }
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

    /// Marks a message as having no order row here (or having one again).
    pub fn set_ordered(&self, id: &MessageId, ordered: bool) {
        self.local("UPDATE stand_message SET ordered = ?2 WHERE id = ?1", &[&id.as_str(), &ordered]);
    }

    /// Every message the stand-in chat holds, in the order posted.
    pub fn messages(&self) -> Vec<Msg> {
        self.b
            .read(|v| {
                let mut st = v.conn().prepare("SELECT id, kind, intent_id, root, author, recipient, text, record FROM stand_message ORDER BY rowid").map_err(fault)?;
                let rows = st
                    .query_map([], |r| {
                        Ok(Msg {
                            id: MessageId::parse(&r.get::<_, String>(0)?).unwrap(),
                            kind: r.get(1)?,
                            intent: r.get::<_, Option<String>>(2)?.map(|i: String| IntentId::parse(&i).unwrap()),
                            root: r.get::<_, Option<String>>(3)?.map(|i: String| MessageId::parse(&i).unwrap()),
                            author: r.get(4)?,
                            recipient: r.get(5)?,
                            text: r.get(6)?,
                            record: r.get(7)?,
                        })
                    })
                    .map_err(fault)?
                    .collect::<SqlResult<Vec<_>>>()
                    .map_err(fault)?;
                Ok::<_, Fault>(rows)
            })
            .unwrap()
    }

    /// The messages of one kind.
    pub fn posted(&self, kind: &str) -> Vec<Msg> {
        self.messages().into_iter().filter(|m| m.kind == kind).collect()
    }

    /// The teamlead rows `agents` holds for an intent: (id, generation, life).
    pub fn teamleads(&self, intent: &IntentId) -> Vec<(AgentId, u32, Life)> {
        self.b.read(|v| agents::facts_of(self.b, v, intent)).unwrap().into_iter().filter(|a| a.agent.role == Role::Teamlead).map(|a| (a.agent.id, a.agent.generation, a.life)).collect()
    }

    /// A write to the stand-ins' local tables, in a unit of this machine.
    fn local(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) {
        self.b.write(&Side::Machine(self.me.clone()), |u| u.conn().execute(sql, args).map_err(fault)).unwrap();
    }
}
