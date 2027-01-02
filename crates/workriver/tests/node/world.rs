//! A machine that is also its own team's machine, with one project of three
//! repositories and its manager: the setting of `work`'s and `merges`' tests.

use workriver::access::{AgentRef, Error, Role};
use workriver::ids::{AgentId, IntentId, LineId, ProjectId, RepositoryId, TaskId};
use workriver::projects::{self, Here, MergeYes, Model, NewProject, ProjectEdit, Source};
use std::sync::OnceLock;
use std::time::Instant;

use workriver::agents::looks::Looks;
use workriver::agents::{AgentThings, Agents, Conn, Consumer, Detected, Event, MachineOrder, Runtime};
use workriver::delivery::{self, Deliveries};
use workriver_sidecar::protocol::FromDaemon;
use workriver::work::{self, Delivery, Kind, NewIntent, NewLine, NewTask, NewWorker, Verdict};
use workriver::store::Sqlite;
use workriver_unit::Backend;

use super::{B, Calling, Node};

pub fn sha(label: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(label).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn model(harness: &str, model: Option<&str>) -> Model {
    Model { harness: harness.into(), model: model.map(str::to_string) }
}

pub fn new_intent(title: &str) -> NewIntent {
    NewIntent { title: title.into(), goal: format!("the goal of {title}"), lead: None, size: None }
}

/// A line in `repository`, from `main`.
pub fn new_line(repository: &RepositoryId, branch: &str) -> NewLine {
    NewLine { title: "a line".into(), purpose: None, repository: Some(repository.clone()), branch: branch.into(), base: "main".into(), worktree: None }
}

/// A task on `line`: a gate put before a task alone has none.
pub fn new_task_on(line: Option<LineId>, kind: Kind, title: &str) -> NewTask {
    let subkind = (kind == Kind::Gate).then(|| "test".to_string());
    NewTask { kind, subkind, title: title.into(), text: format!("do {title}"), line, blind: false, after: Vec::new(), reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: None }
}

/// `--findings` as a review writes it: each a level and a problem, with what else it needs.
pub fn findings(of: &[(&str, &str)]) -> String {
    serde_json::Value::from(of.iter().map(|(level, text)| serde_json::json!({"severity": level, "problem": text, "impact": "it stays so", "where": ["src/a.rs:3"]})).collect::<Vec<_>>()).to_string()
}

/// A finding with all it needs.
pub fn finding(level: work::Level, text: &str) -> work::NewFinding {
    work::NewFinding { level, text: text.into(), impact: format!("{text}, still"), places: vec!["src/a.rs:3".into()], suggestion: None, external: None }
}

pub fn note(text: &str) -> Delivery {
    Delivery { outputs: vec![text.into()], ..Delivery::default() }
}

pub struct World {
    pub n: Node,
    pub here: Here,
    pub user: Calling,
    pub project: ProjectId,
    /// A remote repository: any machine works in it.
    pub remote: RepositoryId,
    /// A local path on this machine.
    pub local_here: RepositoryId,
    /// A local path on machine B.
    pub local_b: RepositoryId,
    pub manager: AgentRef,
    pub mc: Calling,
}

/// A team of this machine, working: its intent, its teamlead and the teamlead's caller.
pub struct Team {
    pub intent: IntentId,
    pub lead: AgentRef,
    pub tl: Calling,
    /// [`World::own_line`]'s.
    line: OnceLock<LineId>,
}

impl Team {
    pub fn new(intent: IntentId, lead: AgentRef, tl: Calling) -> Team {
        Team { intent, lead, tl, line: OnceLock::new() }
    }
}

impl World {
    pub fn new() -> World {
        World::on(Node::new(super::A))
    }

    /// The same setting over a node the caller made.
    pub fn on(n: Node) -> World {
        let here = n.here();
        let user = n.user_of();
        let new = NewProject { title: "one".into(), manager: model("claude", None), lead: model("codex", Some("gpt-lead")) };
        let project = projects::add_project(n.b, &here, &user, &workriver::agents::RoleRows(n.b), &new).unwrap();
        projects::local_machine(n.b, &n.me, "here").unwrap();
        projects::add_machine(n.b, &user, &super::mid(B), "b").unwrap();
        let remote = projects::add_repository(n.b, &user, &project, "app", &Source::Remote { url: "https://example.org/app.git".into() }).unwrap();
        let local_here = projects::add_repository(n.b, &user, &project, "tools", &Source::Local { path: "/srv/tools".into(), machine: n.me.clone() }).unwrap();
        let local_b = projects::add_repository(n.b, &user, &project, "infra", &Source::Local { path: "/srv/infra".into(), machine: super::mid(B) }).unwrap();
        let manager = n.put_agent(Role::Manager, &project, None, &n.me, &model("claude", None));
        let mc = n.caller_of(&manager);
        World { n, here, user, project, remote, local_here, local_b, manager, mc }
    }

    pub fn work(&self) -> work::Work<'_, Sqlite> {
        self.n.work(&self.here)
    }

    pub fn merges(&self) -> workriver::merges::Merges<'_, Sqlite> {
        self.n.merges(&self.here)
    }

    /// A draft intent the manager made.
    pub fn intent(&self, title: &str) -> IntentId {
        self.work().add_intent(&self.mc, &self.project, &new_intent(title)).unwrap()
    }

    /// X11's team part, as `agents` will call it.
    pub fn launched(&self, intent: &IntentId, outcome: Result<(), &str>) {
        let me = self.n.me.clone();
        self.n.b.write(|u| work::launched(self.n.b, u, &me, intent, outcome)).unwrap();
    }

    /// An intent delegated here, its team started by X1 in a pass and its teamlead's launch
    /// complete.
    pub fn team(&self, title: &str) -> Team {
        let intent = self.intent(title);
        self.work().delegate(&self.mc, &intent, &self.n.me, None, None).unwrap();
        self.pass();
        let lead = self.n.b.read(|v| workriver::agents::role(self.n.b, v, &self.project, Some(&intent))).unwrap().expect("the teamlead's row, made with the intent").id;
        assert_eq!(self.n.row_of(&lead).state, workriver::agents::AgentState::Starting, "X1 claimed the teamlead");
        self.launched(&intent, Ok(()));
        self.n.set_life(&lead, "running", false);
        let lead = self.n.stand_agent(&lead);
        let tl = self.n.caller_of(&lead);
        Team::new(intent, lead, tl)
    }

    /// One pass of the daemon's one consumer over this world, as "rows changed" runs it
    /// (runtime.md 12.1 item 4): `work`'s and `agents`' reactions, then each agent's step,
    /// with a runtime that starts nothing (a claim stays `starting`) and that the pass, which
    /// observes nothing, never asks what it shows. Every reaction succeeds.
    pub fn pass(&self) {
        self.pass_on(&self.here);
    }

    /// [`World::pass`] by the daemon of machine `here`, over the same store.
    pub fn pass_on(&self, here: &Here) {
        let failures = self.pass_failing(here);
        assert!(failures.is_empty(), "the pass failed: {failures:?}");
    }

    /// [`World::pass_on`], and what it reported failed.
    pub fn pass_failing(&self, here: &Here) -> Vec<String> {
        let n = &self.n;
        let things = AgentThings { b: n.b };
        let notices = delivery::ChatNotices { b: n.b, chat: n.chat, facts: n.access, things: &things };
        let deliveries = Deliveries { b: n.b, chat: n.chat, things: &things, notices: &notices, facts: n.access };
        let (looks, failing) = (Looks::default(), workriver::agents::failing::Failing::default());
        let work = n.work(here);
        let ag = Agents { b: n.b, here, data: n.dir.path(), runtime: &Quiet, chat: n.chat, delivery: &deliveries, looks: &looks, failing: &failing, work: &work };
        let mut consumer = Consumer::default();
        let mut queue = std::collections::VecDeque::from([Event::Changed]);
        let mut failures = Vec::new();
        while let Some(event) = queue.pop_front() {
            let handled = consumer.handle(&ag, event, Instant::now());
            failures.extend(handled.failures);
            queue.extend(handled.reports);
        }
        failures
    }

    /// A worker of the team, running on this machine.
    pub fn worker(&self, t: &Team, m: &Model) -> (AgentRef, Calling) {
        let a = self.n.put_agent(Role::Worker, &self.project, Some(&t.intent), &self.n.me, m);
        let c = self.n.caller_of(&a);
        (a, c)
    }

    /// Add these harnesses on this machine through X13.
    pub fn installed(&self, names: &[&str]) {
        let found: Vec<Detected> = names.iter().map(|h| Detected { harness: h.to_string(), path: "/bin/echo".into(), version: Some("1.0".into()), models: None }).collect();
        workriver::agents::record_harnesses(self.n.b, &self.n.me, &found).unwrap();
    }

    /// T6a by the team's teamlead: a new worker made for the blind review `task`, with `m`
    /// installed here, its launch complete (running, as [`World::team`] leaves a teamlead).
    pub fn blind_worker(&self, t: &Team, task: &TaskId, m: &Model) -> (AgentRef, Calling) {
        let registered = self.n.b.read(|v| workriver::agents::harnesses(self.n.b, v, &self.user, &self.n.me)).unwrap();
        if !registered.iter().any(|h| h.harness == m.harness) {
            self.installed(&[&m.harness]);
        }
        // Its working directory made here, so that a daemon that starts it finds it.
        let place = self.n.dir.path().join("place");
        std::fs::create_dir_all(&place).unwrap();
        let new = NewWorker { name: format!("reviewer-{task}"), harness: m.harness.clone(), model: m.model.clone(), dir: Some(place.display().to_string()) };
        let id = self.work().assign_new(&t.tl, task, &new).unwrap();
        self.n.set_life(&id, "running", false);
        let a = self.n.stand_agent(&id);
        let c = self.n.caller_of(&a);
        (a, c)
    }

    /// An open line of the team in `repository`.
    pub fn line(&self, t: &Team, repository: &RepositoryId) -> LineId {
        self.work().add_line(&t.tl, &t.intent, &new_line(repository, "feat/x")).unwrap()
    }

    /// The line of the team's tasks that a test does not put on one: made when first asked for.
    pub fn own_line(&self, t: &Team) -> LineId {
        t.line.get_or_init(|| self.line(t, &self.remote)).clone()
    }

    /// A task on the team's own line, to add.
    pub fn new_task(&self, t: &Team, kind: Kind, title: &str) -> NewTask {
        new_task_on(Some(self.own_line(t)), kind, title)
    }

    /// The user says whether a merge in the project needs their yes.
    pub fn merges_need(&self, yes: MergeYes) {
        projects::edit_project(self.n.b, &self.user, &self.project, &ProjectEdit { merge_yes: Some(yes), ..ProjectEdit::default() }).unwrap();
    }

    /// A merge gate of `line` for `commit`, made by the team's teamlead.
    pub fn ask_to_merge(&self, t: &Team, line: &LineId, commit: &str) -> Result<TaskId, Error> {
        let new = NewTask { subkind: Some("merge".into()), commit: Some(commit.into()), ..new_task_on(Some(line.clone()), Kind::Gate, "merge it?") };
        self.work().add_task(&t.tl, &t.intent, &new)
    }

    /// The user's answer to a gate, once a pass made it wait.
    pub fn answer(&self, gate: &TaskId, verdict: Verdict) {
        self.pass();
        workriver::inputs::answer_gate(self.n.b, &self.work(), &self.user, gate, verdict, Ok(&[])).unwrap().receipt.unwrap();
    }

    /// A task of the team, made by its teamlead: on `line`, or on the team's own.
    pub fn task(&self, t: &Team, kind: Kind, line: Option<&LineId>) -> TaskId {
        let line = line.cloned().unwrap_or_else(|| self.own_line(t));
        let new = new_task_on(Some(line), kind, "a task");
        self.work().add_task(&t.tl, &t.intent, &new).unwrap()
    }

    /// A task assigned to `agent`, started and delivered by it.
    pub fn delivered(&self, t: &Team, kind: Kind, line: Option<&LineId>, agent: &AgentId, by: &Calling, sha: Option<&str>) -> TaskId {
        let task = self.task(t, kind, line);
        let _ = self.work().assign(&t.tl, &task, agent).unwrap();
        let _ = self.work().start_task(by, &task).unwrap();
        let _ = self.work().deliver(by, &task, &Delivery { outputs: vec!["done".into()], findings: Vec::new(), reviewed_sha: sha.map(str::to_string) }).unwrap();
        task
    }
}

/// The user's sweep of one process the manager left on `machine`, written and not answered.
pub fn sweep(w: &World, machine: &workriver::ids::MachineId) -> workriver::inputs::Sweep {
    use workriver::agents::{Entry, Found, Listed, ListedAs};
    let entry = Entry {
        pid: 4242, start: 1_700_000_000, boot: "boot-1".into(), found: Found::Record,
        agent: w.manager.id.clone(), sidecar: false, fence: Some(1), command: "codex".into(),
    };
    workriver::inputs::sweep(w.n.b, &w.user, machine, vec![Listed { machine: machine.clone(), entry, listed: ListedAs::HarnessLeft }]).unwrap()
}

/// A pass can order work, but this machine sends no reports.
struct Quiet;

impl Runtime for Quiet {
    fn order(&'static self, _: MachineOrder, _: &mut Vec<Event>) {}

    fn publish(&self, _: Conn, _: FromDaemon) -> bool {
        false
    }

    fn hang_up(&self, _: Conn) {}

    fn hang_up_all(&self) {}

    fn processes(&self) -> Result<workriver::agents::Seen, String> {
        Err("this runtime lists no processes".into())
    }
}
