//! Stand-ins for the modules not built yet, in tests only: `agents` (an agent's row, a
//! launch's claim), `inputs` (a pending approval, the counter of `ord`), and `sync` (project
//! state current, a copy not based). For the unit tests of `work` and `merges`, a stand-in
//! of their posts too (a post, a message with its order row), so that they count what was
//! posted without the chat crate's rules; the wiring's test posts through the real chat.
//! They keep their records in local tables of the node's own database, written in the
//! caller's unit, so a unit that rolls back takes them with it, and the tests count the
//! effects there.

use workriver::access::chat::{Channel, Place, Scope};
use workriver::access::{AgentRef, AgentRow, BlindTask, Caller, Connection, Error, Facts, Role};
use workriver::ids::{AgentId, Fresh, IntentId, LineId, MachineId, MessageId, ProjectId, TaskId, TeamId};
use workriver::inputs::Counter;
use workriver_chat::{Ord, Who};
use workriver::merges::{self, MergeRequest, MergeResult, Merges};
use workriver::projects::{self, Here, MachineState, Model};
use workriver::work::{self, AgentFacts, Finding, Life, Others, Posts, Work};
use workriver_store::rusqlite::{self, OptionalExtension, Result as SqlResult, params};
use workriver_store::{Sqlite, Unit, View, fault};
use workriver_unit::{Backend, Fault, Side};

use super::{Calling, Node};

/// The stand-ins' tables, local and unsynced.
pub fn v1(conn: &rusqlite::Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE stand_agent(
            id TEXT NOT NULL PRIMARY KEY, role TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT,
            generation INTEGER NOT NULL, machine_id TEXT NOT NULL, life TEXT NOT NULL,
            closed_by_human INTEGER NOT NULL DEFAULT 0, closed_try INTEGER,
            harness TEXT NOT NULL, model TEXT, runs_model TEXT);
         CREATE TABLE stand_message(
            id TEXT NOT NULL PRIMARY KEY, kind TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT,
            root TEXT, author TEXT NOT NULL, recipient TEXT, text TEXT NOT NULL, record TEXT,
            ordered INTEGER NOT NULL DEFAULT 1);
         CREATE TABLE stand_flag(name TEXT NOT NULL PRIMARY KEY);
         CREATE TABLE stand_counter(k INTEGER NOT NULL PRIMARY KEY, n INTEGER NOT NULL);",
    )
}

pub struct Stand {
    pub b: &'static Sqlite,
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

type AgentRowSql = (String, String, String, Option<String>, u32, String, String, bool, Option<i64>, String, Option<String>, Option<String>);

const AGENT: &str = "SELECT id, role, project_id, intent_id, generation, machine_id, life, closed_by_human, closed_try, harness, model, runs_model FROM stand_agent";

fn agent_row(r: &rusqlite::Row<'_>) -> SqlResult<AgentRowSql> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?))
}

fn facts(row: AgentRowSql) -> AgentFacts {
    let (id, role, project, intent, generation, machine, life, by_human, closed_try, harness, model, runs_model) = row;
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
        Ok(Others::agent(self, view, id)?.map(|a| AgentRow { closed: a.closed(), agent: a.agent }))
    }

    fn blind(&self, view: &View<'_>, agent: &AgentId) -> Result<Option<BlindTask>, Fault> {
        work::blind_task(self.b, view, agent)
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

    /// Writes an agent's row in the stand-in `agents`, running, and returns it.
    pub fn put_agent(&self, role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId, model: &Model) -> AgentRef {
        let a = super::agent(role, project, intent, machine);
        self.local(
            "INSERT INTO stand_agent(id, role, project_id, intent_id, generation, machine_id, life, harness, model) VALUES (?1, ?2, ?3, ?4, 1, ?5, 'running', ?6, ?7)",
            &[&a.id.as_str(), &role_text(role), &project.as_str(), &intent.map(|i| i.as_str()), &machine.as_str(), &model.harness.as_str(), &model.model.as_deref()],
        );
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

    /// The teamlead rows the stand-in `agents` holds for an intent: (id, generation, life).
    pub fn teamleads(&self, intent: &IntentId) -> Vec<(AgentId, u32, Life)> {
        self.b.read(|v| Others::agents_of(self.stand, v, intent)).unwrap().into_iter().filter(|a| a.agent.role == Role::Teamlead).map(|a| (a.agent.id, a.agent.generation, a.life)).collect()
    }

    /// A write to the stand-ins' local tables, in a unit of this machine.
    fn local(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) {
        self.b.write(&Side::Machine(self.me.clone()), |u| u.conn().execute(sql, args).map_err(fault)).unwrap();
    }
}
