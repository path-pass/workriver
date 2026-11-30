//! Machines as data directories with chat's tables over the real SQLite backend, the scopes
//! `access` would build, `work`'s answer to `team_of`, and a stand-in record of another owner
//! (`task`) to post with. Tests go through `Chat`'s functions; the port is not reachable.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use tempfile::TempDir;
use workriver_chat::*;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, params};
use workriver_store::{Schema, Sqlite, Stream, Streams, Table, Version, fault};
use workriver_unit::{Backend, Fault, FaultKind, Side};

pub const H: &str = "0193a000-0000-7000-8000-0000000000aa";
pub const X: &str = "0193a000-0000-7000-8000-0000000000bb";
pub const G: &str = "0193a000-0000-7000-8000-0000000000cc";

pub const PROJECT: &str = "0193a000-0000-7000-8000-0000000000d1";
/// An intent delegated to X.
pub const INTENT: &str = "0193a000-0000-7000-8000-0000000000e1";
/// Another intent delegated to X.
pub const OTHER_INTENT: &str = "0193a000-0000-7000-8000-0000000000e2";
/// An intent delegated to the page machine H itself.
pub const HOME_INTENT: &str = "0193a000-0000-7000-8000-0000000000e3";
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

pub fn on(id: &str) -> Side {
    Side::Machine(mid(id))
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
pub fn team_of(_: &Sqlite, _: &<Sqlite as Backend>::View<'_>, i: &IntentId) -> Result<Option<(ProjectId, MachineId)>, Fault> {
    Ok(match i.as_str() {
        INTENT | OTHER_INTENT => Some((project(), mid(X))),
        HOME_INTENT => Some((project(), mid(H))),
        _ => None,
    })
}

/// `work`'s answer as it reads the delegation in the current view: an intent's project and
/// team machine, from a stand-in row of P (none: a draft).
pub fn delegated(_: &Sqlite, v: &<Sqlite as Backend>::View<'_>, i: &IntentId) -> Result<Option<(ProjectId, MachineId)>, Fault> {
    let found: Option<(String, String)> = v
        .conn()
        .query_row("SELECT project_id, team FROM delegation WHERE id = ?1", [i.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(fault)?;
    Ok(found.map(|(p, t)| (ProjectId::parse(&p).unwrap(), mid(&t))))
}

/// Another owner's record, written in the same unit as a post (chat.md 4).
const TASK: Table = Table { name: "task", columns: &["id", "owner", "thread_root"], key: &["id"], streams: Streams::Machine };

/// `work`'s delegation of an intent to its team machine, a row of P.
const DELEGATION: Table = Table { name: "delegation", columns: &["id", "owner", "project_id", "team"], key: &["id"], streams: Streams::Project };

fn step(c: &Connection) -> rusqlite::Result<()> {
    workriver_chat::sqlite::create(c)?;
    c.execute_batch(
        "CREATE TABLE task(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, thread_root TEXT);
         CREATE TABLE delegation(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, project_id TEXT NOT NULL, team TEXT NOT NULL);",
    )
}

pub fn schema() -> Schema {
    let mut tables = workriver_chat::sqlite::tables();
    tables.extend([TASK, DELEGATION]);
    Schema::new(vec![Version { tables, step }]).unwrap().with_derived(workriver_chat::sqlite::derived()).unwrap()
}

/// One machine: its data directory, its backend, chat over it, and the inputs' counter the
/// callers would take `ord` from.
pub struct Node {
    pub dir: TempDir,
    pub b: Arc<Sqlite>,
    pub chat: Chat<Sqlite>,
    pub me: &'static str,
    ord: AtomicI64,
}

pub type U<'a> = <Sqlite as Backend>::Unit<'a>;

pub fn node(id: &'static str) -> Node {
    let dir = TempDir::new().unwrap();
    let b = Arc::new(Sqlite::open(&dir.path().join("main.sqlite"), &mid(id), &schema()).unwrap());
    Node { chat: Chat::<Sqlite>::new(Arc::clone(&b), team_of), b, dir, me: id, ord: AtomicI64::new(0) }
}

/// A machine whose `team_of` reads the delegation rows of its copy of P ([`delegated`]).
pub fn node_delegating(id: &'static str) -> Node {
    let dir = TempDir::new().unwrap();
    let b = Arc::new(Sqlite::open(&dir.path().join("main.sqlite"), &mid(id), &schema()).unwrap());
    Node { chat: Chat::<Sqlite>::new(Arc::clone(&b), delegated), b, dir, me: id, ord: AtomicI64::new(0) }
}

impl Node {
    /// The same data directory opened again, as after a restart.
    pub fn reopen(self) -> Node {
        let Node { dir, b, chat, me, ord } = self;
        drop(chat);
        drop(b);
        let b = Arc::new(Sqlite::open(&dir.path().join("main.sqlite"), &mid(me), &schema()).unwrap());
        Node { chat: Chat::<Sqlite>::new(Arc::clone(&b), team_of), b, dir, me, ord }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.path().join("main.sqlite")
    }

    /// A connection behind the store's back, for fixtures and damage.
    pub fn raw(&self) -> Connection {
        Connection::open(self.path()).unwrap()
    }

    pub fn write<T>(&self, side: &Side, f: impl Fn(&mut U<'_>) -> Result<T>) -> Result<T> {
        self.b.write(side, f)
    }

    pub fn read<T>(&self, f: impl Fn(&<Sqlite as Backend>::View<'_>) -> Result<T>) -> Result<T> {
        self.b.read(f)
    }

    /// The next `ord`, as `inputs`' counter gives it.
    pub fn next_ord(&self) -> Ord {
        self.ord.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Posts as the caller would: a post for the page machine's side takes the next `ord`.
    pub fn post(&self, side: &Side, scope: &Scope, place: Place, text: &str, mut routing: Routing, turn: AuthorTurn) -> Result<MessageId> {
        if *side == Side::Project && routing.ord.is_none() {
            routing.ord = Some(self.next_ord());
        }
        self.post_as_is(side, scope, place, text, routing, turn)
    }

    /// Posts with the routing exactly as given.
    pub fn post_as_is(&self, side: &Side, scope: &Scope, place: Place, text: &str, routing: Routing, turn: AuthorTurn) -> Result<MessageId> {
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

    pub fn next(&self, scope: &Scope) -> Option<Pending> {
        self.read(|v| self.chat.next_for(v, scope, Inputs::Open)).unwrap()
    }

    pub fn next_held(&self, scope: &Scope) -> Option<Pending> {
        self.read(|v| self.chat.next_for(v, scope, Inputs::Held)).unwrap()
    }

    pub fn accept(&self, side: &Side, d: &DeliveryKey, scope: &Scope, generation: u32, outcome: Accept) -> Result<Taken> {
        self.accept_with(side, d, Some(Target { scope, generation }), outcome, Inputs::Open)
    }

    pub fn accept_with(&self, side: &Side, d: &DeliveryKey, target: Option<Target<'_>>, outcome: Accept, inputs: Inputs) -> Result<Taken> {
        self.write(side, |u| self.chat.accept(u, d.clone(), target, outcome, inputs))
    }

    pub fn confirm(&self, side: &Side, d: &DeliveryKey, turn: &Turn) -> Result<()> {
        self.write(side, |u| self.chat.confirm(u, d.clone(), turn.clone(), Confirm::Handed))
    }

    pub fn ended(&self, side: &Side, turn: &Turn, by: Option<&DeliveryKey>, posts: Posts) -> Result<()> {
        self.write(side, |u| self.chat.turn_ended(u, turn.clone(), by.cloned(), posts))
    }

    pub fn end(&self, side: &Side, d: &DeliveryKey, reason: Reason) -> Result<()> {
        self.write(side, |u| self.chat.end_unconfirmed(u, d.clone(), reason))
    }

    pub fn receipt(&self, id: &MessageId) -> Option<Receipt> {
        self.full(id).receipt
    }

    pub fn in_progress(&self, side: &Side) -> Vec<InProgress> {
        self.read(|v| self.chat.in_progress(v, side)).unwrap()
    }

    pub fn order_arrived(&self, side: &Side, limit: u32) -> u32 {
        self.write(side, |u| self.chat.order_arrived(u, side, limit)).unwrap()
    }

    /// Writes the stand-in task and its announcing message in one unit, and fails after
    /// both when `fail`.
    pub fn make_task(&self, side: &Side, id: &str, fail: bool) -> Result<MessageId> {
        self.write(side, |u| {
            let root = self.chat.post(u, &system(), intent_main(), &format!("task {id}"), Routing::default(), AuthorTurn(None), Some(RecordRef { kind: "task".into(), id: id.into() }))?;
            u.conn().execute("INSERT INTO task(id, owner, thread_root) VALUES (?1, ?2, ?3)", params![id, u.owner(), root.as_str()]).map_err(fault)?;
            if fail {
                return Err(Error::Fault(Fault::new(FaultKind::Refused, "the rule refused after both")));
            }
            Ok(root)
        })
    }

    /// Delegates `intent` to `team` in P, as `work` would.
    pub fn delegate(&self, intent: &str, team: &str) {
        self.write(&Side::Project, |u| {
            u.conn().execute("INSERT INTO delegation(id, owner, project_id, team) VALUES (?1, ?2, ?3, ?4)", params![intent, u.owner(), PROJECT, team]).map_err(fault)?;
            Ok(())
        })
        .unwrap()
    }

    pub fn tasks(&self) -> Vec<(String, String)> {
        let r = self.b.read_handle().reader().unwrap();
        let mut st = r.prepare("SELECT id, thread_root FROM task ORDER BY id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect()
    }

    /// The packets of `stream` this machine holds.
    pub fn packets(&self, stream: &Stream) -> usize {
        self.b.read_handle().packets_after(stream, 0).unwrap().unwrap().len()
    }

    /// Carries every packet of `stream` from `self` to `to` that `to` lacks.
    pub fn carry(&self, to: &Node, stream: &Stream) {
        let have = to.b.read_handle().progress(stream).unwrap().map_or(0, |p| p.mark.seq);
        for p in self.b.read_handle().packets_after(stream, have).unwrap().unwrap() {
            to.b.apply(&p).unwrap();
        }
    }

    /// Replaces this machine's copy of P by `from`'s, as a page machine with a higher number
    /// would (sync.md 5).
    pub fn take_p_whole(&self, from: &Node) {
        let whole = from.b.read_handle().build_whole(&Stream::PROJECT).unwrap();
        self.b.apply_whole(&whole, workriver_store::Replace::Regardless).unwrap();
    }
}

pub fn hub() -> Hub {
    Hub { n: 1, machine: mid(H) }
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
    Scope { who, read: places.clone(), post: places, hub: hub() }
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

pub fn to(a: &str, side: Side) -> Routing {
    Routing { recipient: Some(Recipient::Agent(agent(a))), side: Some(side), ord: None }
}

pub fn to_lead() -> Routing {
    Routing { recipient: Some(Recipient::Teamlead), side: Some(on(X)), ord: None }
}

pub fn to_manager() -> Routing {
    Routing { recipient: Some(Recipient::Manager), side: Some(Side::Project), ord: None }
}

pub fn to_user() -> Routing {
    Routing { recipient: Some(Recipient::Human), side: None, ord: None }
}

pub fn key(id: &MessageId, a: &str) -> DeliveryKey {
    DeliveryKey { message: id.clone(), recipient: Recipient::Agent(agent(a)) }
}

pub fn turn(a: &str, generation: u32, n: u32) -> Turn {
    Turn { agent: agent(a), generation, n }
}

pub fn certain(a: &str, generation: u32, n: u32) -> AuthorTurn {
    AuthorTurn(Some(turn(a, generation, n)))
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
