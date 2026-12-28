//! A machine as a data directory with chat's tables over the real SQLite backend, the scopes
//! `access` would build, `work`'s answer to `team_of`, and a stand-in record of another owner
//! (`task`) to post with. Tests go through `Chat`'s functions; the port is not reachable.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use workriver_chat::*;
use workriver::store::rusqlite::{self, Connection, params};
use workriver::store::{Schema, Sqlite, Table, Version, fault};
use workriver_unit::{Backend, Fault, FaultKind};

pub const X: &str = "0193a000-0000-7000-8000-0000000000bb";

pub const PROJECT: &str = "0193a000-0000-7000-8000-0000000000d1";
/// An intent delegated to X.
pub const INTENT: &str = "0193a000-0000-7000-8000-0000000000e1";
/// Another intent delegated to X.
pub const OTHER_INTENT: &str = "0193a000-0000-7000-8000-0000000000e2";
/// An intent not delegated yet.
pub const DRAFT: &str = "0193a000-0000-7000-8000-0000000000e9";

pub const MANAGER: &str = "0193a000-0000-7000-8000-0000000000f0";
pub const WORKER: &str = "0193a000-0000-7000-8000-0000000000f1";
pub const LEAD: &str = "0193a000-0000-7000-8000-0000000000f2";
pub const REVIEWER: &str = "0193a000-0000-7000-8000-0000000000f3";
pub const OTHER_LEAD: &str = "0193a000-0000-7000-8000-0000000000f4";

pub fn mid(id: &str) -> MachineId {
    MachineId::parse(id).unwrap()
}

pub fn agent(id: &str) -> AgentId {
    AgentId::parse(id).unwrap()
}

pub fn project() -> ProjectId {
    ProjectId::parse(PROJECT).unwrap()
}

pub fn intent(id: &str) -> IntentId {
    IntentId::parse(id).unwrap()
}

/// `work`'s answer, as `node` would hand it to chat.
/// An intent it does not know is a draft, or no intent: no team, alike.
pub fn team_of(_: &Sqlite, _: &<Sqlite as Backend>::View<'_>, i: &IntentId) -> Result<Option<ProjectId>, Fault> {
    Ok(match i.as_str() {
        INTENT | OTHER_INTENT => Some(project()),
        _ => None,
    })
}

/// Another owner's record, written in the same unit as a post (chat.md 4).
const TASK: Table = Table { name: "task", columns: &["id", "thread_root"], key: &["id"] };

fn step(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE task(id TEXT NOT NULL PRIMARY KEY, thread_root TEXT);",
    )?;
    workriver::store::chat::v1(c)
}

/// The other owners' tables with chat's, as the store assembles them: one line each.
pub fn schema() -> Schema {
    Schema::new(vec![Version { tables: [&[TASK], workriver::store::chat::V1].concat(), step }]).unwrap()
}

/// One machine: its data directory, its backend, and chat over it, whose `deliver` records
/// what it was called with (and fails while `fail` is set).
pub struct Node {
    pub dir: TempDir,
    pub b: Arc<Sqlite>,
    pub chat: Chat<Sqlite>,
    pub me: &'static str,
    pub delivered: Arc<Mutex<Vec<Addressed>>>,
    pub fail: Arc<AtomicBool>,
}

/// The one @ of a post, or none, as the tests write it: [`Node::post`] picks the entrance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routing {
    pub recipient: Option<Recipient>,
}

/// Posts through the entrance the recipient asks for.
pub fn post(chat: &Chat<Sqlite>, u: &mut U<'_>, scope: &Scope, place: Place, text: &str, routing: Routing, record: Option<RecordRef>) -> Result<MessageId> {
    match routing.recipient {
        None => chat.post_quiet(u, scope, place, text, Quiet::Nobody, record, None),
        Some(Recipient::Human) => chat.post_quiet(u, scope, place, text, Quiet::Human, record, None),
        Some(Recipient::Agent(a)) => chat.post_to(u, scope, place, text, Addressee::Agent(a), record, None),
        Some(Recipient::Manager) => chat.post_to(u, scope, place, text, Addressee::Manager, record, None),
        Some(Recipient::Teamlead) => chat.post_to(u, scope, place, text, Addressee::Teamlead, record, None),
    }
}

fn chat_over(b: &Arc<Sqlite>, delivered: &Arc<Mutex<Vec<Addressed>>>, fail: &Arc<AtomicBool>) -> Chat<Sqlite> {
    let (d, f) = (Arc::clone(delivered), Arc::clone(fail));
    Chat::<Sqlite>::new(
        Arc::clone(b),
        team_of,
        Deliver::new(move |_, _, a| {
            if f.load(Ordering::SeqCst) {
                return Err(Error::Fault(Fault::new(FaultKind::Refused, "the delivery's write failed")));
            }
            d.lock().unwrap().push(a.clone());
            Ok(())
        }),
    )
}

pub type U<'a> = <Sqlite as Backend>::Unit<'a>;

pub fn node(id: &'static str) -> Node {
    let dir = TempDir::new().unwrap();
    let b = Arc::new(Sqlite::open(&dir.path().join("main.sqlite"), &schema()).unwrap());
    let (delivered, fail) = (Arc::default(), Arc::default());
    Node { chat: chat_over(&b, &delivered, &fail), b, dir, me: id, delivered, fail }
}

impl Node {
    /// The same data directory opened again, as after a restart.
    pub fn reopen(self) -> Node {
        let Node { dir, b, chat, me, delivered, fail } = self;
        drop(chat);
        drop(b);
        let b = Arc::new(Sqlite::open(&dir.path().join("main.sqlite"), &schema()).unwrap());
        Node { chat: chat_over(&b, &delivered, &fail), b, dir, me, delivered, fail }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("main.sqlite")
    }

    /// A connection behind the store's back, for fixtures and damage.
    pub fn raw(&self) -> Connection {
        Connection::open(self.path()).unwrap()
    }

    pub fn write<T>(&self, f: impl Fn(&mut U<'_>) -> Result<T>) -> Result<T> {
        self.b.write(f)
    }

    pub fn read<T>(&self, f: impl Fn(&<Sqlite as Backend>::View<'_>) -> Result<T>) -> Result<T> {
        self.b.read(f)
    }

    /// Posts in a unit of its own and gives the message's id.
    pub fn post(&self, scope: &Scope, place: Place, text: &str, routing: Routing) -> Result<MessageId> {
        Ok(self.posted(scope, place, text, routing)?.0)
    }

    /// Posts in a unit of its own and gives the id, and what `deliver` was called with in its
    /// unit (none: the post has no delivery).
    pub fn posted(&self, scope: &Scope, place: Place, text: &str, routing: Routing) -> Result<(MessageId, Option<Addressed>)> {
        self.delivered.lock().unwrap().clear();
        let id = self.write(|u| post(&self.chat, u, scope, place.clone(), text, routing.clone(), None))?;
        let mut calls = std::mem::take(&mut *self.delivered.lock().unwrap());
        assert!(calls.len() <= 1, "deliver called once at most: {calls:?}");
        Ok((id, calls.pop()))
    }

    pub fn page(&self, scope: &Scope, place: Place) -> Page {
        self.read(|v| self.chat.read(v, scope, place.clone(), None, 50)).unwrap()
    }

    pub fn texts(&self, scope: &Scope, place: Place) -> Vec<String> {
        self.page(scope, place).messages.into_iter().map(|m| m.text).collect()
    }

    pub fn full(&self, id: &MessageId) -> Message {
        self.read(|v| self.chat.full(v, &user(), id.clone())).unwrap()
    }

    /// Writes the stand-in task and its announcing message in one unit, and fails after
    /// both when `fail`.
    pub fn make_task(&self, id: &str, fail: bool) -> Result<MessageId> {
        self.write(|u| {
            let root = self.chat.post_quiet(u, &system(), intent_main(), &format!("task {id}"), Quiet::Nobody, Some(RecordRef { kind: "task".into(), id: id.into(), said: None }), None)?;
            u.conn().execute("INSERT INTO task(id, thread_root) VALUES (?1, ?2)", params![id, root.as_str()]).map_err(fault)?;
            if fail {
                return Err(Error::Fault(Fault::new(FaultKind::Refused, "the rule refused after both")));
            }
            Ok(root)
        })
    }

    pub fn tasks(&self) -> Vec<(String, String)> {
        let r = self.b.read_handle().reader().unwrap();
        let mut st = r.prepare("SELECT id, thread_root FROM task ORDER BY id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect()
    }

}

pub fn project_main() -> Place {
    Place::main(Channel::Project(project()))
}

pub fn intent_main() -> Place {
    Place::main(Channel::Intent(intent(INTENT)))
}

pub fn main_of(i: &str) -> Place {
    Place::main(Channel::Intent(intent(i)))
}

pub fn in_thread(root: &MessageId) -> Place {
    Place::thread(Channel::Intent(intent(INTENT)), root.clone())
}

fn scope(who: Who, places: Places) -> Scope {
    Scope { who, read: places.clone(), post: places }
}

pub fn user() -> Scope {
    scope(Who::Human, Places::All)
}

pub fn system() -> Scope {
    scope(Who::System, Places::All)
}

pub fn manager() -> Scope {
    scope(Who::Agent { id: agent(MANAGER), role: Role::Manager }, Places::Project(project()))
}

pub fn lead() -> Scope {
    scope(Who::Agent { id: agent(LEAD), role: Role::Teamlead }, Places::Intent(intent(INTENT)))
}

pub fn other_lead() -> Scope {
    scope(Who::Agent { id: agent(OTHER_LEAD), role: Role::Teamlead }, Places::Intent(intent(OTHER_INTENT)))
}

pub fn worker() -> Scope {
    scope(Who::Agent { id: agent(WORKER), role: Role::Worker }, Places::Intent(intent(INTENT)))
}

pub fn reviewer() -> Scope {
    scope(Who::Agent { id: agent(REVIEWER), role: Role::Worker }, Places::Intent(intent(INTENT)))
}

/// A worker holding a blind review: its task's thread only.
pub fn blind(root: &MessageId) -> Scope {
    scope(Who::Agent { id: agent(REVIEWER), role: Role::Worker }, Places::Thread { intent: intent(INTENT), root: root.clone() })
}

pub fn to(a: &str) -> Routing {
    Routing { recipient: Some(Recipient::Agent(agent(a))) }
}

pub fn to_lead() -> Routing {
    Routing { recipient: Some(Recipient::Teamlead) }
}

pub fn to_manager() -> Routing {
    Routing { recipient: Some(Recipient::Manager) }
}

pub fn to_user() -> Routing {
    Routing { recipient: Some(Recipient::Human) }
}

pub fn refused<T: std::fmt::Debug>(r: Result<T>) -> Refusal {
    match r {
        Err(Error::Refused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

pub fn fault_kind<T: std::fmt::Debug>(r: Result<T>) -> FaultKind {
    match r {
        Err(Error::Fault(f)) => f.kind,
        other => panic!("expected a fault, got {other:?}"),
    }
}
