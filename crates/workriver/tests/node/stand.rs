//! The tests' helpers over the stand-ins for the modules not built yet
//! (`workriver::dev::stand`, moved there so the development daemon has them too): set an
//! agent's row up through `agents::dev`, the one writer of agents' rows in any state, and
//! its close's row through `delivery::dev`; set the stand-ins' flags; read what chat stored.

use std::time::{Duration, UNIX_EPOCH};

use workriver::access::{AgentRef, Caller, Connection, Role};
use workriver::agents::{self, Agent, AgentState, By};
use workriver::delivery;
use workriver::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId, TaskId};
use workriver::merges::Merges;
use workriver::projects::{Here, Model};
use workriver::work::{AgentFacts, Life, Work};
use workriver_store::rusqlite::{self, Result as SqlResult};
use workriver_store::{Sqlite, fault};
use workriver_unit::{Backend, Fault, Side};

use super::{Calling, Node};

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

    /// Writes an agent's row, idle, through `agents::dev` (on another machine: as that
    /// machine's record would arrive), and returns it.
    pub fn put_agent(&self, role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId, model: &Model) -> AgentRef {
        self.put_agent_for(role, project, intent, machine, model, None)
    }

    /// [`Self::put_agent`], made for blind review `blind` when it names one: a row names the
    /// review it was made for from its first write, for its whole life.
    fn put_agent_for(&self, role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId, model: &Model, blind: Option<&TaskId>) -> AgentRef {
        let a = super::agent(role, project, intent, machine);
        if machine == &self.me {
            // Its working directory, made here, so that a daemon that starts it again finds it
            // on every system (a fixed path such as `/srv` is there on one system and not on
            // another, and the start succeeds or fails by the machine).
            let place = self.dir.path().join("place");
            std::fs::create_dir_all(&place).unwrap();
            let row = Agent {
                id: a.id.clone(),
                machine: machine.clone(),
                project: project.clone(),
                intent: intent.cloned(),
                role,
                name: a.id.to_string(),
                harness: model.harness.clone(),
                model: model.model.clone(),
                dir: place.display().to_string(),
                runs_model: None,
                runs_version: None,
                session: None,
                generation: 1,
                turn: 0,
                ended_turn: None,
                state: AgentState::Idle,
                state_since: UNIX_EPOCH + Duration::from_secs(1_767_225_600),
                quota_until: None,
                started_by: By::Workriver,
                closed_generation: None,
                close_outcome: None,
                start_error: None,
                launch_try: None,
                blind: blind.cloned(),
            };
            self.put_row(&row);
        } else {
            // Another machine's record: this store writes only its own machine's stream (and
            // P), so `agents::dev` cannot write it here; it is put as its packet would arrive.
            let sql = "INSERT INTO agent(id, owner, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, generation, turn, state, state_since, started_by)
                       VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?3, ?4, ?5, ?6, ?7, ?8, '/srv', 1, 0, 'idle', '2026-01-01T00:00:00.000000Z', 'workriver')";
            let args: [&dyn rusqlite::ToSql; 8] = [&a.id.as_str(), &machine.as_str(), &project.as_str(), &intent.map(|i| i.as_str()), &match role {
                Role::Manager => "manager",
                Role::Teamlead => "teamlead",
                Role::Worker => "worker",
            }, &a.id.as_str(), &model.harness.as_str(), &model.model.as_deref()];
            assert!(blind.is_none(), "a blind worker is made on this machine");
            self.raw().execute(sql, args.as_slice()).unwrap();
        }
        a
    }

    /// The agent's whole row as `agents` holds it.
    pub fn row_of(&self, id: &AgentId) -> Agent {
        self.b.read(|v| agents::agent(self.b, v, id)).unwrap().unwrap()
    }

    /// Writes an agent's row of this machine through `agents::dev`.
    pub fn put_row(&self, a: &Agent) {
        self.b.write(&Side::Machine(a.machine.clone()), |u| agents::dev::put_agent(self.b, u, a)).unwrap();
    }

    /// T6a's part that is `agents`': a worker's row made for a blind review, which names it
    /// for the row's whole life.
    pub fn put_blind_worker(&self, project: &ProjectId, intent: &IntentId, task: &TaskId, model: &Model) -> AgentRef {
        self.put_agent_for(Role::Worker, project, Some(intent), &self.me.clone(), model, Some(task))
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

    /// Sets an agent's life through `agents::dev`: `running` (idle), `starting`, `stopped`,
    /// `lost`, or `closed` (by the user or by workriver, at a try), with the close's own row
    /// through `delivery::dev`.
    pub fn set_life(&self, id: &AgentId, life: &str, by_human: bool, closed_try: Option<i64>) {
        let state = match life {
            "running" => AgentState::Idle,
            "starting" => AgentState::Starting,
            "stopped" => AgentState::Stopped,
            "lost" => AgentState::Lost,
            "closed" => AgentState::Closed,
            other => panic!("no life {other}"),
        };
        let mut a = self.row_of(id);
        let closed = life == "closed";
        // A close found nothing: the three lists empty, as a close records it (never `{}`,
        // which is no record a close makes, and which a reader takes for a broken store).
        (a.state, a.closed_generation, a.close_outcome) = (state, closed.then_some(a.generation), closed.then(|| agents::CloseOutcome::default().json()));
        // The row and the close are two units, on two sides. A reader never sees a closed row
        // without its close, or the close taken back under a closed row (X12 would take either
        // for a close of workriver's and start the manager again): a close is written before its
        // row, any other life after its row.
        if !closed {
            self.put_row(&a);
        }
        // Who closed it and at which try are the close's own row, carried out (there is no
        // other record of a close), on the side that keeps the agent's deliveries (a manager's
        // on P); an earlier one counts no more (withdrawn: rows only grow).
        let keeper = agents::keeper(&a);
        self.b
            .write(&keeper, |u| {
                for d in delivery::dev::closes(self.b, Sqlite::view(u), &keeper, id, a.generation)? {
                    delivery::dev::put_delivery(self.b, u, &delivery::Delivery { state: delivery::State::TakenBack, ..d })?;
                }
                if closed {
                    let d = delivery::Delivery {
                        kind: delivery::Kind::Close,
                        thing: workriver::ids::ThingId::new(),
                        side: keeper.clone(),
                        origin: delivery::Origin::Local,
                        by: if by_human { delivery::Sender::User } else { delivery::Sender::System },
                        recipient: None,
                        project: a.project.clone(),
                        intent: a.intent.clone(),
                        agent: Some(a.id.clone()),
                        generation: Some(a.generation),
                        turn: None,
                        request: None,
                        at: None,
                        order_no: 0,
                        arrival_no: 0,
                        state: delivery::State::Effect,
                        reason: None,
                        handed_to: None,
                        not_made: 0,
                        reply: None,
                        taken_in: None,
                        closed_try,
                    };
                    delivery::dev::put_delivery(self.b, u, &d)?;
                }
                Ok::<_, Fault>(())
            })
            .unwrap();
        if closed {
            self.put_row(&a);
        }
    }

    pub fn set_runs_model(&self, id: &AgentId, runs: Option<&str>) {
        self.put_row(&Agent { runs_model: runs.map(str::to_string), ..self.row_of(id) });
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

    /// A write to the stand-ins' local tables, in a unit of this machine.
    fn local(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) {
        self.b.write(&Side::Machine(self.me.clone()), |u| u.conn().execute(sql, args).map_err(fault)).unwrap();
    }
}
