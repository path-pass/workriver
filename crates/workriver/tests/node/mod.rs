//! A machine for the next model's module tests: the real SQLite backend over its own data
//! directory with the schema of the modules built so far, put together as `node` will, and
//! principals made the real way, from tokens.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use workriver::access::{self, AgentRef, AgentRow, Binding, BlindTask, Bound, Principal, Role, Standing};
use workriver::ids::{AgentId, IntentId, MachineId, ProjectId};
use workriver::projects::{self, Here, How, PageMachine};
use workriver_store::rusqlite::{Connection, Result as SqlResult};
use workriver_store::{Schema, Sqlite, Stream, Version};
use workriver_unit::{Backend, Side};

pub const A: &str = "0193a000-0000-7000-8000-00000000000a";
pub const B: &str = "0193a000-0000-7000-8000-00000000000b";
pub const C: &str = "0193a000-0000-7000-8000-00000000000c";

pub fn mid(s: &str) -> MachineId {
    MachineId::parse(s).unwrap()
}

/// Version 1 of every module's tables, as `node` puts them together.
fn v1(conn: &Connection) -> SqlResult<()> {
    access::sqlite::v1(conn)?;
    projects::sqlite::v1(conn)
}

pub fn schema() -> Schema {
    Schema::new(vec![Version { tables: [access::sqlite::V1, projects::sqlite::V1].concat(), step: v1 }]).unwrap()
}

pub struct Node {
    pub dir: TempDir,
    pub b: Sqlite,
    pub me: MachineId,
}

impl Node {
    pub fn new(machine: &str) -> Node {
        let dir = TempDir::new().unwrap();
        let me = mid(machine);
        let b = Sqlite::open(&dir.path().join("workriver.sqlite"), &me, &schema()).unwrap();
        Node { dir, b, me }
    }

    /// This machine as the page machine, serving: it took the role first and remembers that.
    pub fn serving(&self) -> Here {
        let n = projects::take_page_machine(&self.b, &self.not_serving(), &self.user(), How::First).unwrap();
        Here { me: self.me.clone(), remembered: Some(PageMachine { n, machine: self.me.clone() }), service_runs: true }
    }

    /// This machine with no page service.
    pub fn not_serving(&self) -> Here {
        Here { me: self.me.clone(), remembered: None, service_runs: false }
    }

    /// The user, from the standing token, through the entry's two steps.
    pub fn user(&self) -> Principal {
        let secret = access::standing(&self.b, &self.me, Standing::User).unwrap();
        let c = access::authenticate(&self.b, secret.expose()).unwrap();
        access::principal(&c, Binding::User).unwrap()
    }

    /// An agent's token for `row`'s generation, written on this machine's side.
    pub fn agent_token(&self, row: &AgentRef) -> String {
        let bound = Bound::Agent { agent: row.id.clone(), generation: row.generation };
        self.b.write(&Side::Machine(self.me.clone()), |u| access::issue(&self.b, u, &bound)).unwrap().expose().to_string()
    }

    /// An agent principal from a real token, bound to `row` as the records say.
    pub fn agent(&self, row: &AgentRef, blind: Option<BlindTask>) -> Principal {
        let c = access::authenticate(&self.b, &self.agent_token(row)).unwrap();
        access::principal(&c, Binding::Agent { row: Some(&AgentRow { agent: row.clone(), closed: false }), blind }).unwrap()
    }

    /// A sidecar principal for `row`'s agent and generation, on its hello connection.
    pub fn sidecar(&self, row: &AgentRef) -> Principal {
        let bound = Bound::Sidecar { agent: row.id.clone(), generation: row.generation };
        let secret = self.b.write(&Side::Machine(self.me.clone()), |u| access::issue(&self.b, u, &bound)).unwrap();
        let c = access::authenticate(&self.b, secret.expose()).unwrap();
        access::principal(&c, Binding::Sidecar { row: Some(&AgentRow { agent: row.clone(), closed: false }), on_hello_connection: true }).unwrap()
    }

    /// A peer principal: machine `machine` came in with this machine's peer token.
    pub fn peer(&self, machine: &str) -> Principal {
        let secret = access::standing(&self.b, &self.me, Standing::Peer).unwrap();
        let c = access::authenticate(&self.b, secret.expose()).unwrap();
        access::principal(&c, Binding::Peer { machine: mid(machine), confirmed: true }).unwrap()
    }

    /// How many packets each stream has: (P, this machine's).
    pub fn packets(&self) -> (usize, usize) {
        let r = self.b.read_handle();
        let n = |s: &Stream| r.packets_after(s, 0).unwrap().unwrap().len();
        (n(&Stream::PROJECT), n(self.b.machine()))
    }

    /// Every notice `projects` sends, as they come.
    pub fn project_notices(&self) -> Arc<Mutex<Vec<projects::ProjectsChanged>>> {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = Arc::clone(&seen);
        projects::ProjectsStore::watch(&self.b, Box::new(move |n| s.lock().unwrap().push(n)));
        seen
    }
}

pub fn agent(role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId) -> AgentRef {
    AgentRef { id: AgentId::new(), role, project: project.clone(), intent: intent.cloned(), generation: 1, machine: machine.clone() }
}
