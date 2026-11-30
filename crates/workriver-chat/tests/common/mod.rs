//! Machines as data directories with chat's tables over the real SQLite backend, the scopes
//! `access` would build, and a stand-in record of another owner (`task`) to post with.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;

use tempfile::TempDir;
use workriver_chat::*;
use workriver_store::rusqlite::{self, Connection, params};
use workriver_store::{Schema, Sqlite, Stream, Streams, Table, Version, fault};
use workriver_unit::{Backend, Fault, MachineId, Side};

pub const H: &str = "0193a000-0000-7000-8000-0000000000aa";
pub const X: &str = "0193a000-0000-7000-8000-0000000000bb";
pub const G: &str = "0193a000-0000-7000-8000-0000000000cc";

pub const PROJECT: &str = "p1";
pub const INTENT: &str = "i1";
pub const OTHER_INTENT: &str = "i2";

pub fn mid(id: &str) -> MachineId {
    MachineId::parse(id).unwrap()
}

pub fn on(id: &str) -> Side {
    Side::Machine(mid(id))
}

/// Another owner's record, written in the same unit as a post (chat.md 4).
const TASK: Table = Table { name: "task", columns: &["id", "owner", "thread_root"], key: &["id"], streams: Streams::Machine };

fn step(c: &Connection) -> rusqlite::Result<()> {
    workriver_chat::sqlite::create(c)?;
    c.execute_batch("CREATE TABLE task(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, thread_root TEXT);")
}

pub fn schema() -> Schema {
    let mut tables = workriver_chat::sqlite::tables();
    tables.push(TASK);
    Schema::new(vec![Version { tables, step }]).unwrap()
}

/// One machine: its data directory, its backend, chat over it.
pub struct Node {
    pub dir: TempDir,
    pub chat: Chat<Sqlite>,
    pub me: &'static str,
}

pub fn node(id: &'static str) -> Node {
    let dir = TempDir::new().unwrap();
    let b = Sqlite::open(&dir.path().join("main.sqlite"), &mid(id), &schema()).unwrap();
    Node { dir, chat: Chat::new(Arc::new(b)), me: id }
}

impl Node {
    pub fn b(&self) -> &Sqlite {
        self.chat.backend()
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("main.sqlite")
    }

    pub fn write<T>(&self, side: &Side, f: impl Fn(&mut <Sqlite as Backend>::Unit<'_>) -> Result<T>) -> Result<T> {
        self.b().write(side, f)
    }

    pub fn read<T>(&self, f: impl Fn(&<Sqlite as Backend>::View<'_>) -> Result<T>) -> Result<T> {
        self.b().read(f)
    }

    pub fn post(&self, side: &Side, scope: &Scope, place: Option<Place>, text: &str, routing: Routing, turn: AuthorTurn) -> Result<MessageId> {
        self.write(side, |u| self.chat.post(u, scope, place.clone(), text, routing.clone(), turn.clone(), None))
    }

    pub fn page(&self, scope: &Scope, place: Place) -> Page {
        self.read(|v| self.chat.read(v, scope, place.clone(), None, 50, hub())).unwrap()
    }

    pub fn texts(&self, scope: &Scope, place: Place) -> Vec<String> {
        self.page(scope, place).messages.into_iter().map(|m| m.text).collect()
    }

    pub fn full(&self, id: &MessageId) -> Message {
        self.read(|v| self.chat.full(v, &user(), id.clone())).unwrap()
    }

    pub fn next(&self, scope: &Scope, agent: &str) -> Option<Pending> {
        self.read(|v| self.chat.next_for(v, scope, AgentId(agent.into()))).unwrap()
    }

    pub fn accept(&self, side: &Side, scope: &Scope, d: &DeliveryKey, agent: &str, generation: u32, outcome: Accept) -> Result<Accept> {
        self.write(side, |u| self.chat.accept(u, scope, d.clone(), AgentId(agent.into()), generation, outcome))
    }

    pub fn confirm(&self, side: &Side, d: &DeliveryKey, turn: &Turn) -> Result<()> {
        self.write(side, |u| self.chat.confirm(u, d.clone(), turn.clone(), Confirm::Handed))
    }

    pub fn ended(&self, side: &Side, turn: &Turn, by: Option<&DeliveryKey>, posts: Posts) -> Result<()> {
        self.write(side, |u| self.chat.turn_ended(u, turn.clone(), by.cloned(), posts))
    }

    pub fn receipt(&self, id: &MessageId) -> Option<Receipt> {
        self.full(id).receipt
    }

    pub fn order_arrived(&self, side: &Side, scope: &Scope) -> u32 {
        self.write(side, |u| self.chat.order_arrived(u, scope)).unwrap()
    }

    /// Writes the stand-in task and its announcing message in one unit, and fails after
    /// both when `fail`.
    pub fn make_task(&self, side: &Side, scope: &Scope, id: &str, fail: bool) -> Result<MessageId> {
        self.write(side, |u| {
            let root = self.chat.post(u, scope, Some(intent_main()), &format!("task {id}"), Routing::default(), AuthorTurn(None), Some(RecordRef { kind: "task".into(), id: id.into() }))?;
            u.conn().execute("INSERT INTO task(id, owner, thread_root) VALUES (?1, ?2, ?3)", params![id, u.owner(), root.as_str()]).map_err(fault)?;
            if fail {
                return Err(Error::Fault(Fault::new(workriver_unit::FaultKind::Refused, "the rule refused after both")));
            }
            Ok(root)
        })
    }

    pub fn tasks(&self) -> Vec<(String, String)> {
        let r = self.b().read_handle().reader().unwrap();
        let mut st = r.prepare("SELECT id, thread_root FROM task ORDER BY id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect()
    }

    /// The tables each packet of `stream` holds rows of, packet by packet.
    pub fn packets(&self, stream: &Stream) -> usize {
        self.b().read_handle().packets_after(stream, 0).unwrap().unwrap().len()
    }

    /// Carries every packet of `stream` from `self` to `to` that `to` lacks.
    pub fn carry(&self, to: &Node, stream: &Stream) {
        let have = to.b().read_handle().progress(stream).unwrap().map_or(0, |p| p.mark.seq);
        for p in self.b().read_handle().packets_after(stream, have).unwrap().unwrap() {
            to.b().apply(&p).unwrap();
        }
    }
}

pub fn hub() -> Hub {
    Hub { n: 1, machine: mid(H) }
}

pub fn project_area() -> Area {
    Area::Project(PROJECT.into())
}

pub fn intent_area(intent: &str) -> Area {
    Area::Intent { project: PROJECT.into(), intent: intent.into(), team: mid(X) }
}

pub fn project_main() -> Place {
    Place::main(Channel::Project(PROJECT.into()))
}

pub fn intent_main() -> Place {
    Place::main(Channel::Intent(INTENT.into()))
}

pub fn in_thread(root: &MessageId) -> Place {
    Place::thread(Channel::Intent(INTENT.into()), root.clone())
}

fn scope(who: Who, areas: Vec<Area>) -> Scope {
    Scope { who, read: areas.clone(), post: areas, hub: hub() }
}

pub fn user() -> Scope {
    scope(Who::Human, vec![project_area(), intent_area(INTENT), intent_area(OTHER_INTENT)])
}

pub fn system() -> Scope {
    scope(Who::System, vec![project_area(), intent_area(INTENT), intent_area(OTHER_INTENT)])
}

pub const MANAGER: &str = "a-manager";
pub const LEAD: &str = "a-lead";
pub const WORKER: &str = "a-worker";
pub const REVIEWER: &str = "a-reviewer";

pub fn manager() -> Scope {
    scope(Who::Agent { id: AgentId(MANAGER.into()), role: Role::Manager }, vec![project_area(), intent_area(INTENT), intent_area(OTHER_INTENT)])
}

pub fn lead() -> Scope {
    scope(Who::Agent { id: AgentId(LEAD.into()), role: Role::Teamlead }, vec![intent_area(INTENT)])
}

pub fn worker() -> Scope {
    scope(Who::Agent { id: AgentId(WORKER.into()), role: Role::Worker }, vec![intent_area(INTENT)])
}

/// A worker holding a blind review: its task's thread only.
pub fn blind(root: &MessageId) -> Scope {
    let area = Area::Thread { project: PROJECT.into(), intent: INTENT.into(), team: mid(X), root: root.clone() };
    scope(Who::Agent { id: AgentId(REVIEWER.into()), role: Role::Worker }, vec![area])
}

pub fn reviewer() -> Scope {
    scope(Who::Agent { id: AgentId(REVIEWER.into()), role: Role::Worker }, vec![intent_area(INTENT)])
}

pub fn to(agent: &str, side: Side) -> Routing {
    Routing { recipient: Some(Recipient::Agent(AgentId(agent.into()))), side: Some(side), ord: None }
}

pub fn turn(agent: &str, generation: u32, n: u32) -> Turn {
    Turn { agent: AgentId(agent.into()), generation, n }
}

pub fn certain(agent: &str, generation: u32, n: u32) -> AuthorTurn {
    AuthorTurn(Some(turn(agent, generation, n)))
}

pub fn refused<T: std::fmt::Debug>(r: Result<T>) -> Refusal {
    match r {
        Err(Error::Refused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}
