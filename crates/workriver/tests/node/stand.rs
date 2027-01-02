//! The tests' helpers over the modules as `node` wires them: set an agent's row up through
//! `agents::dev`, the one writer of agents' rows in any state, and its close's row through
//! `delivery::dev`; read what chat stored.

use std::time::SystemTime;

use workriver::access::{AgentRef, Caller, Connection, Role};
use workriver::agents::{self, Agent, AgentState, By, RoleScope, Start};
use workriver::delivery;
use workriver::inputs;
use workriver::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId, ThingId};
use workriver::merges::Merges;
use workriver::projects::{Here, Model};
use workriver::work::{AgentFacts, Life, Work};
use workriver::store::rusqlite::{self, Result as SqlResult};
use workriver::store::Sqlite;
use workriver_unit::{Backend, Fault};

use super::{Calling, Node};

// A restart belongs to the first accepted hello, before the first give.
pub const RESTART: &str = "You were restarted: run `workriver brief`. workriver tried to end what your previous start left running: check what is still running and start again what you need.";

/// One message as chat stored it, for the tests' checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub id: MessageId,
    /// Which of the posts of `work` and `merges` wrote it: `task_made`, `assigned`,
    /// `delivered`, `gate_waits`, `finding`, `line_closed`, `team_finished`,
    /// `intent_ended`, `delegated`, `team_closed`, `merge_requested`, `merge_result`, `found_merged`, and
    /// `inputs`' `approval` (a request's card), and `question` (an agent's); read from its record's kind, its recipient and
    /// (an intent's notices) its sentence; `text` for a message with no record.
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

/// Which post wrote a message, from its record's kind as stored.
fn post_kind(record: Option<&str>, recipient: Option<&str>, text: &str) -> &'static str {
    match (record, recipient) {
        // An intent's three notices, told apart by their fixed sentences.
        (Some("intent"), _) if text == "This intent is delegated to you." => "delegated",
        (Some("intent"), _) if text == "The team is closed: the intent can be done." => "team_closed",
        (Some("task"), _) => "task_made",
        (Some("delivered"), _) => "delivered",
        (Some("gate"), _) => "gate_waits",
        (Some("gate_answered"), _) => "gate_answered",
        (Some("assigned"), _) => "assigned",
        (Some("finding"), _) => "finding",
        (Some("finding_noted"), _) => "finding_noted",
        (Some("finding_decided"), _) => "finding_decided",
        (Some("task_noted"), _) => "task_noted",
        (Some("task_dropped"), _) => "task_dropped",
        (Some("task_held"), _) => "task_held",
        (Some("line"), _) => "line_closed",
        (Some("team"), _) => "team_finished",
        (Some("intent"), _) => "intent_ended",
        (Some("merge_request"), _) => "merge_requested",
        (Some("merge_result"), _) => "merge_result",
        (Some("found_merged"), _) => "found_merged",
        (Some("delivery_failed"), _) => "delivery_failed",
        (Some("approval"), _) => "approval",
        (Some("question"), _) => "question",
        (Some("agent"), _) => "agent",
        (Some("rules"), _) => "rules",
        (Some("schedule"), _) => "schedule",
        (Some("schedule_suggestion"), _) => "schedule_suggestion",
        (Some(other), _) => panic!("a record kind no post writes: {other}"),
        (None, _) => "text",
    }
}

impl Node {
    /// `work` as `node` will put it together: posting through chat, the modules not built
    /// yet stood in.
    pub fn work<'a>(&'a self, here: &'a Here) -> Work<'a, Sqlite> {
        Work { b: self.b, here, others: self.others, posts: self.posts }
    }

    pub fn merges<'a>(&'a self, here: &'a Here) -> Merges<'a, Sqlite> {
        Merges { b: self.b, here, posts: self.merge_posts }
    }

    /// The user's caller, bound with `agents`' facts.
    pub fn user_of(&self) -> Calling {
        let secret = super::fixture_user(self.b).unwrap();
        Caller::new(workriver::access::authenticate(self.b, secret.expose()).unwrap(), Connection::default(), self.access)
    }

    /// Writes an agent's row, idle, through `agents::dev` (on another machine: as that
    /// machine's record would arrive), and returns it. A role whose row the product made with
    /// its project or intent is that row, started ([`Node::started_role`]).
    pub fn put_agent(&self, role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId, model: &Model) -> AgentRef {
        if role != Role::Worker && let Some(r) = self.b.read(|v| agents::role(self.b, v, project, intent)).unwrap() {
            return self.started_role(&r.id, project, intent, machine, model);
        }
        let a = super::agent(role, project, intent, machine);
        self.write_started(&a, model);
        a
    }

    /// The row of a role the product made (closed, start 0), started: running at start 1 on
    /// `machine`, as a claim and its launch would leave it.
    pub fn started_role(&self, id: &AgentId, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId, model: &Model) -> AgentRef {
        let role = if intent.is_some() { Role::Teamlead } else { Role::Manager };
        let a = AgentRef { id: id.clone(), role, project: project.clone(), intent: intent.cloned(), generation: 1, machine: Some(machine.clone()) };
        if machine == &self.me {
            self.write_started(&a, model);
        } else {
            super::store::role_elsewhere(&self.raw(), a.id.as_str(), machine.as_str(), &model.harness, model.model.as_deref());
        }
        a
    }

    /// Writes `a`'s row idle at its start, made or put over the row there.
    fn write_started(&self, a: &AgentRef, model: &Model) {
        let machine = a.machine.as_ref().expect("a started agent has a machine");
        if machine == &self.me {
            // Its working directory, made here, so that a daemon that starts it again finds it
            // on every system (a fixed path such as `/srv` is there on one system and not on
            // another, and the start succeeds or fails by the machine).
            let place = self.dir.path().join("place");
            std::fs::create_dir_all(&place).unwrap();
            let row = Agent {
                id: a.id.clone(),
                machine: Some(machine.clone()),
                project: a.project.clone(),
                scope: match (a.role, a.intent.clone()) {
                    (Role::Manager, None) => RoleScope::Manager,
                    (Role::Teamlead, Some(i)) => RoleScope::Teamlead(i),
                    (Role::Worker, Some(i)) => RoleScope::Worker(i),
                    other => panic!("an agent of the stand with another's scope: {other:?}"),
                },
                name: a.id.to_string(),
                start: Some(Start { harness: model.harness.clone(), model: model.model.clone(), dir: place.display().to_string(), started_by: By::Workriver }),
                runs_model: None,
                runs_version: None,
                session: None,
                generation: 1,
                turn: 0,
                ended_turn: None,
                state: AgentState::Idle,
                // Idle since it is put, as a start leaves it: an agent of the stand is due no
                // idle reminder while a test runs (a pass sends those, X14).
                state_since: SystemTime::now(),
                unusable_reason: None,
                unusable_since: None,
                closed_generation: None,
                close_outcome: None,
                start_error: None,
                harness_error: None,
                launch_try: None,
                blind: None,
                up_since: None,
                short_runs: 0,
            };
            self.put_row(&row);
        } else {
            // Another machine's record, as that machine writes it; no place is made for it here.
            let role = match a.role {
                Role::Manager => "manager",
                Role::Teamlead => "teamlead",
                Role::Worker => "worker",
            };
            super::store::agent_elsewhere(&self.raw(), a.id.as_str(), machine.as_str(), a.project.as_str(), a.intent.as_ref().map(|i| i.as_str()), role, &model.harness, model.model.as_deref());
        }
    }

    /// The agent's whole row as `agents` holds it.
    pub fn row_of(&self, id: &AgentId) -> Agent {
        self.b.read(|v| agents::agent(self.b, v, id)).unwrap().unwrap()
    }

    /// Writes an agent's row of this machine through `agents::dev`.
    pub fn put_row(&self, a: &Agent) {
        self.b.write(|u| agents::dev::put_agent(self.b, u, a)).unwrap();
    }

    /// An agent's caller from a real token, bound with `agents`' facts (its row and
    /// blind review as they are when the call binds).
    pub fn caller_of(&self, a: &AgentRef) -> Calling {
        let row = self.stand_agent(&a.id);
        Caller::new(workriver::access::authenticate(self.b, &self.agent_token(&row)).unwrap(), Connection::default(), self.access)
    }

    /// The agent's row as `agents` holds it now.
    pub fn stand_agent(&self, id: &AgentId) -> AgentRef {
        self.facts_of(id).agent
    }

    pub fn facts_of(&self, id: &AgentId) -> AgentFacts {
        self.b.read(|v| agents::facts(self.b, v, id)).unwrap().unwrap()
    }

    /// Sets an agent's life through `agents::dev`: `running` (idle), `starting`, `stopped`,
    /// `lost`, or `closed` (by the user or by workriver), with the close's own row through
    /// `delivery::dev`. The user's close takes the mark up to the request, as the unit that
    /// writes it does (`agents::close_by_user`), and is ended as the unit that accounts for
    /// the start ends it.
    pub fn set_life(&self, id: &AgentId, life: &str, by_human: bool) {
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
        // A reader never sees a closed row without its close (X12 would take it for a close of
        // workriver's and start the manager again): a closed row is written in the unit of its
        // close, carried out. The stand forgets the closes of that start written before: the
        // life it sets is the start's whole story (no command removes a close: rows only grow,
        // and a close is never taken back).
        super::store::closes_forgotten(&self.raw(), id.as_str(), a.generation);
        if !closed {
            self.put_row(&a);
            return;
        }
        let broken = |e: String| Fault::new(workriver_unit::FaultKind::Broken, e);
        self.b
            .write(|u| {
                if !by_human {
                    agents::dev::put_agent(self.b, u, &a)?;
                    delivery::dev::closed(self.b, u, id, a.generation, delivery::Sender::System)?;
                    return Ok::<_, Fault>(());
                }
                // The one writer of a user's close, its mark with it, writes it of the start
                // before it is accounted for; then the row accounts for it, and that unit ends
                // the close `effect` (delivery.md R8).
                agents::dev::put_agent(self.b, u, &Agent { closed_generation: None, close_outcome: None, ..a.clone() })?;
                agents::close_by_user(self.b, u, workriver::ids::ThingId::new(), id, a.generation).map_err(|e| broken(e.to_string()))?;
                let marked = agents::agent(self.b, Sqlite::view(u), id)?.ok_or_else(|| broken(format!("agent {id} is not here")))?;
                agents::dev::put_agent(self.b, u, &Agent { closed_generation: a.closed_generation, close_outcome: a.close_outcome.clone(), ..marked })?;
                delivery::start_over(self.b, u, id, a.generation).map_err(|e| broken(format!("{e:?}")))?;
                Ok(())
            })
            .unwrap();
    }

    pub fn set_runs_model(&self, id: &AgentId, runs: Option<&str>) {
        self.put_row(&Agent { runs_model: runs.map(str::to_string), ..self.row_of(id) });
    }

    /// Request `request` of `agent`'s present start, stated as S3 states one: X19 opens it,
    /// with its card (X9).
    pub fn ask(&self, agent: &AgentId, request: u64) {
        self.ask_at(agent, self.row_of(agent).generation, request);
    }

    /// The same for start `g`; stated again, it adds nothing.
    pub fn ask_at(&self, agent: &AgentId, g: u32, request: u64) {
        self.ask_offer(agent, g, request, inputs::Offer::Options(vec![inputs::Choice { id: "accept".into(), label: None }, inputs::Choice { id: "decline".into(), label: None }]));
    }

    /// The same, offering `offer`. Returns the request's id.
    pub fn ask_offer(&self, agent: &AgentId, g: u32, request: u64, offer: inputs::Offer) -> workriver::ids::ApprovalId {
        let r = inputs::Request {
            request,
            turn: 1,
            source: None,
            kind: "command".into(),
            summary: format!("run request {request}"),
            cwd: None,
            why: None,
            why_kind: None,
            offer,
        };
        self.b.write(|u| inputs::raise(self.b, u, agent, g, r.clone(), |u, id, text| agents::card(self.b, self.chat, u, agent, id, text))).unwrap();
        self.approval_id(agent, g, request)
    }

    /// The id of request `request` of `agent`'s start `g`.
    pub fn approval_id(&self, agent: &AgentId, g: u32, request: u64) -> workriver::ids::ApprovalId {
        let id: String = self.raw().query_row("SELECT id FROM approval WHERE agent_id = ?1 AND generation = ?2 AND request = ?3", rusqlite::params![agent.as_str(), g, request as i64], |r| r.get(0)).unwrap();
        workriver::ids::ApprovalId::parse(&id).unwrap()
    }

    /// The user's answer `option` to request `request` of `agent`'s start `g`, through W27 as
    /// the page gives it; the request is stated first if it was not. Returns the answer's
    /// thing, its delivery's.
    pub fn answer(&self, agent: &AgentId, g: u32, request: u64, option: &str) -> ThingId {
        self.ask_at(agent, g, request);
        let id = self.approval_id(agent, g, request);
        inputs::answer_approval(self.b, &self.user_caller(), &id, workriver::delivery::Answer::Option(option.into())).unwrap()
    }

    /// The same request settled, as S4 settles it.
    pub fn settle(&self, agent: &AgentId, request: u64) {
        let g = self.row_of(agent).generation;
        self.b.write(|u| inputs::settle(self.b, u, agent, g, request, inputs::Settled::Answered)).unwrap();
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

    /// The agent's restart notices in posting order (sidecar.md 9).
    pub fn restarts(&self, agent: &AgentId) -> Vec<Msg> {
        self.messages().into_iter()
            .filter(|m| m.author == "system" && m.recipient.as_deref() == Some(agent.as_str()) && m.text == RESTART)
            .collect()
    }

    /// The messages one kind of post wrote.
    pub fn posted(&self, kind: &str) -> Vec<Msg> {
        self.messages().into_iter().filter(|m| m.kind == kind).collect()
    }

    /// The teamlead rows `agents` holds for an intent: (id, generation, life).
    pub fn teamleads(&self, intent: &IntentId) -> Vec<(AgentId, u32, Life)> {
        self.b.read(|v| agents::facts_of(self.b, v, intent)).unwrap().into_iter().filter(|a| a.agent.role == Role::Teamlead).map(|a| (a.agent.id, a.agent.generation, a.life)).collect()
    }

}
