//! A page machine that is also its own team's machine, with one project of three
//! repositories and its manager: the setting of `work`'s and `merges`' tests.

use workriver::access::{AgentRef, Principal, Role};
use workriver::ids::{AgentId, IntentId, LineId, ProjectId, RepositoryId, TaskId};
use workriver::projects::{self, Approvals, Here, Model, NewProject, Source};
use workriver::agents::Detected;
use workriver::work::{self, Delivery, Kind, NewIntent, NewLine, NewTask, NewWorker};
use workriver_store::Sqlite;
use workriver_unit::{Backend, Side};

use super::{B, Calling, Node};

pub fn model(harness: &str, model: Option<&str>) -> Model {
    Model { harness: harness.into(), model: model.map(str::to_string) }
}

pub fn new_intent(title: &str) -> NewIntent {
    NewIntent { title: title.into(), goal: format!("the goal of {title}"), lead: None, size: None }
}

pub fn new_task(kind: Kind, title: &str) -> NewTask {
    NewTask { kind, title: title.into(), text: format!("do {title}"), line: None, blind: false, after: Vec::new(), reviews: None, cause: None }
}

pub fn note(text: &str) -> Delivery {
    Delivery { note: text.into(), ..Delivery::default() }
}

pub struct World {
    pub n: Node,
    pub here: Here<Sqlite>,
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
}

impl World {
    pub fn new() -> World {
        World::on(Node::new(super::A))
    }

    /// The same setting over a node the caller made.
    pub fn on(n: Node) -> World {
        let here = n.serving();
        let user = n.user_of();
        let new = NewProject { title: "one".into(), manager: model("claude", None), lead: model("codex", Some("gpt-lead")), approvals: Approvals::Ask };
        let project = projects::add_project(n.b, &here, &user, &new).unwrap();
        projects::add_machine(n.b, &here, &user, &n.me, "here").unwrap();
        projects::add_machine(n.b, &here, &user, &super::mid(B), "b").unwrap();
        let remote = projects::add_repository(n.b, &here, &user, &project, "app", &Source::Remote { url: "https://example.org/app.git".into() }).unwrap();
        let local_here = projects::add_repository(n.b, &here, &user, &project, "tools", &Source::Local { path: "/srv/tools".into(), machine: n.me.clone() }).unwrap();
        let local_b = projects::add_repository(n.b, &here, &user, &project, "infra", &Source::Local { path: "/srv/infra".into(), machine: super::mid(B) }).unwrap();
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
        self.n.b.write(&Side::Machine(me.clone()), |u| work::launched(self.n.b, u, &Principal::workriver(), &me, intent, outcome)).unwrap();
    }

    /// An intent delegated here, its team started by X1 and its teamlead's launch complete.
    pub fn team(&self, title: &str) -> Team {
        let intent = self.intent(title);
        self.work().delegate(&self.mc, &intent, &self.n.me, None, None).unwrap();
        let lead = self.work().start_team(&super::Caller::workriver(), &intent).unwrap().expect("X1 starts the team");
        self.launched(&intent, Ok(()));
        self.n.set_life(&lead, "running", false, None);
        let lead = self.n.stand_agent(&lead);
        let tl = self.n.caller_of(&lead);
        Team { intent, lead, tl }
    }

    /// A worker of the team, running on this machine.
    pub fn worker(&self, t: &Team, m: &Model) -> (AgentRef, Calling) {
        let a = self.n.put_agent(Role::Worker, &self.project, Some(&t.intent), &self.n.me, m);
        let c = self.n.caller_of(&a);
        (a, c)
    }

    /// The harnesses installed on this machine, as X13 records them: exactly `names`.
    pub fn installed(&self, names: &[&str]) {
        let found: Vec<Detected> = names.iter().map(|h| Detected { harness: h.to_string(), path: "/bin/echo".into(), version: Some("1.0".into()), models: None }).collect();
        workriver::agents::record_harnesses(self.n.b, &self.n.me, &found).unwrap();
    }

    /// T6a by the team's teamlead: a new worker made for the blind review `task`, with `m`
    /// installed here, its launch complete (running, as [`World::team`] leaves a teamlead).
    pub fn blind_worker(&self, t: &Team, task: &TaskId, m: &Model) -> (AgentRef, Calling) {
        let installed = self.n.b.read(|v| workriver::agents::harnesses(self.n.b, v, &self.user, &self.n.me)).unwrap();
        let mut names: Vec<&str> = installed.iter().filter(|h| h.installed()).map(|h| h.harness.as_str()).collect();
        if !names.contains(&m.harness.as_str()) {
            names.push(&m.harness);
            self.installed(&names);
        }
        // Its working directory made here, so that a daemon that starts it finds it.
        let place = self.n.dir.path().join("place");
        std::fs::create_dir_all(&place).unwrap();
        let new = NewWorker { name: format!("reviewer-{task}"), harness: m.harness.clone(), model: m.model.clone(), dir: Some(place.display().to_string()) };
        let id = self.work().assign_new(&t.tl, task, &new).unwrap();
        self.n.set_life(&id, "running", false, None);
        let a = self.n.stand_agent(&id);
        let c = self.n.caller_of(&a);
        (a, c)
    }

    /// An open line of the team in `repository`.
    pub fn line(&self, t: &Team, repository: Option<&RepositoryId>) -> LineId {
        let branch = repository.map(|_| "feat/x".to_string());
        self.work().add_line(&t.tl, &t.intent, &NewLine { title: "a line".into(), repository: repository.cloned(), branch, ..NewLine::default() }).unwrap()
    }

    /// A task of the team, made by its teamlead.
    pub fn task(&self, t: &Team, kind: Kind, line: Option<&LineId>) -> TaskId {
        let new = NewTask { line: line.cloned(), ..new_task(kind, "a task") };
        self.work().add_task(&t.tl, &t.intent, &new).unwrap()
    }

    /// A task assigned to `agent`, started and delivered by it.
    pub fn delivered(&self, t: &Team, kind: Kind, line: Option<&LineId>, agent: &AgentId, by: &Calling, sha: Option<&str>) -> TaskId {
        let task = self.task(t, kind, line);
        self.work().assign(&t.tl, &task, agent).unwrap();
        self.work().start_task(by, &task).unwrap();
        self.work().deliver(by, &task, &Delivery { note: "done".into(), findings: Vec::new(), reviewed_sha: sha.map(str::to_string) }).unwrap();
        task
    }
}
