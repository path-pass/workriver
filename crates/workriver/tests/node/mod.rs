//! A machine for the next model's module tests: the real SQLite backend over its own data
//! directory with the schema of the modules built so far and the chat crate's, put together
//! as `node` will (chat with `work`'s `team_of`), and callers made the real way, from tokens,
//! bound inside each operation's unit.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use workriver::access::{self, AgentRef, AgentRow, BlindTask, Bound, Caller, Connection, Error, Facts, Principal, Role, Standing, Who};
use workriver::agents::AgentObjects;
use workriver::delivery::{self, Answer, Delivery, Object, Objects};
use workriver::ids::{AgentId, Fresh, IntentId, MachineId, MessageId, ProjectId};
use workriver_chat::{Chat, Reader, TeamOf};
use workriver::projects::{self, Here, Machine, ProjectView, Repository, Todo};
use workriver_store::rusqlite;
use workriver_store::{Schema, Sqlite, View};
use workriver_unit::{Backend, Fault, Read};

pub const A: &str = "0193a000-0000-7000-8000-00000000000a";
pub const B: &str = "0193a000-0000-7000-8000-00000000000b";
pub const C: &str = "0193a000-0000-7000-8000-00000000000c";

#[path = "../store/mod.rs"]
pub mod store;
pub mod stand;
pub mod world;
pub mod deliver;
pub mod daemon;
pub mod doc;
pub mod procs;

pub use workriver::dev::stand::Stand;

pub type Calling = Caller<'static, Sqlite>;

/// The id of a message nobody posted. Only chat makes a message's id, so a test that needs
/// one for a record of its own names a fresh UUID.
pub fn message_id() -> MessageId {
    MessageId::parse(IntentId::new().as_str()).unwrap()
}

pub fn mid(s: &str) -> MachineId {
    MachineId::parse(s).unwrap()
}

/// The modules' schema as `node` puts it together, with the stand-ins' tables.
pub fn schema() -> Schema {
    workriver::dev::schema()
}

/// What `agents` and `work` will answer for a binding, until they are built: the tests
/// set it, and change it between making a caller and its call.
#[derive(Default)]
pub struct TestFacts {
    agents: Mutex<HashMap<AgentId, AgentRow>>,
    blind: Mutex<HashMap<AgentId, BlindTask>>,
}

impl Facts<Sqlite> for TestFacts {
    fn agent(&self, _: &View<'_>, id: &AgentId) -> Result<Read<AgentRow>, Fault> {
        Ok(self.agents.lock().unwrap().get(id).cloned().map_or_else(|| Read::NotHere(format!("agent {id}")), Read::Here))
    }

    fn blind(&self, v: &View<'_>, agent: &AgentId) -> Result<Read<Option<BlindTask>>, Fault> {
        self.agent(v, agent)?.and_then(|_| Ok(Read::Here(self.blind.lock().unwrap().get(agent).cloned())))
    }

    /// The token table as the store holds it: the tests make real tokens.
    fn live_token(&self, v: &View<'_>, secret: &str) -> Result<bool, Fault> {
        use workriver_store::rusqlite::OptionalExtension;
        let ended: Option<Option<String>> = v.conn().query_row("SELECT ended_at FROM token WHERE secret = ?1", [secret], |r| r.get(0)).optional().map_err(|e| Fault::new(workriver_unit::FaultKind::Broken, e.to_string()))?;
        Ok(matches!(ended, Some(None)))
    }
}

impl TestFacts {
    /// The agent's row is now `row`.
    pub fn put(&self, row: AgentRow) {
        self.agents.lock().unwrap().insert(row.agent.id.clone(), row);
    }

    /// What the facts answer for `id` is `row`, whatever agent it names.
    pub fn put_as(&self, id: &AgentId, row: AgentRow) {
        self.agents.lock().unwrap().insert(id.clone(), row);
    }

    pub fn remove(&self, agent: &AgentId) {
        self.agents.lock().unwrap().remove(agent);
    }

    pub fn close(&self, agent: &AgentId) {
        self.agents.lock().unwrap().get_mut(agent).unwrap().closed = true;
    }

    pub fn set_blind(&self, agent: &AgentId, blind: Option<BlindTask>) {
        let mut m = self.blind.lock().unwrap();
        match blind {
            Some(b) => m.insert(agent.clone(), b),
            None => m.remove(agent),
        };
    }
}

pub struct Node {
    pub dir: TempDir,
    /// Lives as long as the test, for the stand-ins that read through the modules.
    pub b: &'static Sqlite,
    pub me: MachineId,
    /// Lives as long as the test: every caller of this node borrows it.
    pub facts: &'static TestFacts,
    /// The stand-ins for the modules not built yet, over this node's database.
    pub stand: &'static Stand,
    /// Chat over this node's backend, with `work`'s `team_of`, as `node` puts it together: it
    /// writes each post's delivery row through `delivery` over the objects as `node`
    /// resolves them, or over a test's own model ([`Node::deliver_with`]).
    pub chat: &'static Chat<Sqlite>,
    /// The objects `chat`'s deliveries are written over; none for a node over another
    /// assembly's chat.
    pub objects: Option<&'static Switch>,
    /// `work`'s and `merges`' posts through `chat`.
    pub posts: &'static workriver::work::ChatPosts<'static, Sqlite>,
    pub merge_posts: &'static workriver::merges::ChatPosts<'static, Sqlite>,
}

/// The objects a test world's chat writes deliveries over: the node's own until the test
/// chooses its model. Only the tests switch; `node` gives chat its objects once.
pub struct Switch(Mutex<&'static dyn Objects<Sqlite>>);

impl Switch {
    fn now(&self) -> &'static dyn Objects<Sqlite> {
        *self.0.lock().unwrap()
    }
}

impl Objects<Sqlite> for Switch {
    fn object(&self, view: &View<'_>, d: &Delivery) -> Result<Object, Fault> {
        self.now().object(view, d)
    }
    fn answer(&self, view: &View<'_>, d: &Delivery) -> Result<Option<Answer>, Fault> {
        self.now().answer(view, d)
    }
    fn start_try(&self, view: &View<'_>, close: &Delivery) -> Result<Option<i64>, Fault> {
        self.now().start_try(view, close)
    }
}

/// Posts `text` to `to` through the entrance chat has for it, as a route does: chat writes
/// the delivery of one to an agent or a role.
pub fn post_to(chat: &Chat<Sqlite>, u: &mut <Sqlite as Backend>::Unit<'_>, scope: &workriver_chat::Scope, place: workriver_chat::Place, text: &str, to: workriver_chat::Recipient) -> workriver_chat::Result<MessageId> {
    use workriver_chat::{Addressee, Quiet, Recipient};
    match to {
        Recipient::Human => chat.post_quiet(u, scope, place, text, Quiet::Human, None),
        Recipient::Agent(a) => chat.post_to(u, scope, place, text, Addressee::Agent(a), None),
        Recipient::Manager => chat.post_to(u, scope, place, text, Addressee::Manager, None),
        Recipient::Teamlead => chat.post_to(u, scope, place, text, Addressee::Teamlead, None),
    }
}

/// `work`'s answer to "which project has this intent", as `node` gives it to chat.
pub const TEAM_OF: TeamOf<Sqlite> = |b, v, i| workriver::work::team_of(b, v, i).map(|r| r.map(|t| t.map(|(project, _)| project)));

type Posts = (&'static workriver::work::ChatPosts<'static, Sqlite>, &'static workriver::merges::ChatPosts<'static, Sqlite>);

/// `work`'s and `merges`' posts through `chat`.
fn posts(b: &'static Sqlite, chat: &'static Chat<Sqlite>) -> Posts {
    (Box::leak(Box::new(workriver::work::ChatPosts { b, chat })), Box::leak(Box::new(workriver::merges::ChatPosts { b, chat })))
}

impl Node {
    pub fn new(machine: &str) -> Node {
        let dir = TempDir::new().unwrap();
        let me = mid(machine);
        let shared = Arc::new(Sqlite::open(&dir.path().join("workriver.sqlite"), &schema()).unwrap());
        let b: &'static Sqlite = Box::leak(Box::new(Arc::clone(&shared)));
        let stand = Node::stand(b, Box::leak(Box::new(Reader::<Sqlite>::reader(Arc::clone(&shared), TEAM_OF))), dir.path());
        // `delivery` as `node` puts it together: the agents' objects of machine `me`.
        let me_s: &'static MachineId = Box::leak(Box::new(me.clone()));
        let own: &'static AgentObjects<'static, Sqlite> = Box::leak(Box::new(AgentObjects { b, me: me_s, others: stand }));
        let objects: &'static Switch = Box::leak(Box::new(Switch(Mutex::new(own))));
        let chat: &'static Chat<Sqlite> = Box::leak(Box::new(Chat::<Sqlite>::new(shared, TEAM_OF, delivery::deliverer(b, objects, stand))));
        let (posts, merge_posts) = posts(b, chat);
        Node { dir, b, me, facts: Box::leak(Box::default()), stand, chat, objects: Some(objects), posts, merge_posts }
    }

    /// A node over a store another assembly opened (`workriver::node`'s, in the process
    /// tests): its data directory, its store and chat, and the stand-in it was given.
    pub fn over(dir: TempDir, me: MachineId, b: &'static Sqlite, chat: &'static Chat<Sqlite>, stand: &'static Stand) -> Node {
        let (posts, merge_posts) = posts(b, chat);
        Node { dir, b, me, facts: Box::leak(Box::default()), stand, chat, objects: None, posts, merge_posts }
    }

    /// Chat writes the delivery rows of its posts over `objects`: a model of the test's own,
    /// or the consumer's.
    pub fn deliver_with(&self, objects: &'static dyn Objects<Sqlite>) {
        *self.objects.expect("a node of its own chat").0.lock().unwrap() = objects;
    }

    /// The stand-in for the modules not built yet, over a store, reading chat.
    pub fn stand(b: &'static Sqlite, chat: &'static Reader<Sqlite>, data: &std::path::Path) -> &'static Stand {
        Box::leak(Box::new(Stand::new(b, chat, data.to_path_buf())))
    }

    /// This machine as `here`.
    pub fn here(&self) -> Here {
        Here { me: self.me.clone() }
    }

    /// `f` of the caller bound in a view of its own, inside that view: a principal decides
    /// only in the view it was bound in.
    pub fn with<T>(&self, c: &Calling, f: impl Fn(&Principal<'_>) -> T) -> T {
        self.b.read(|v| Ok::<_, Error>(f(&c.principal(v)?))).unwrap()
    }

    /// Binds the caller in a view of its own: who it is, or why it is refused.
    pub fn bind(&self, c: &Calling) -> Result<Who, Error> {
        self.b.read(|v| c.principal(v).map(|p| p.who()))
    }

    pub fn user_caller(&self) -> Calling {
        let secret = access::standing(self.b, Standing::User).unwrap();
        Caller::new(access::authenticate(self.b, secret.expose()).unwrap(), Connection::default(), self.facts)
    }

    /// An agent's token for `row`'s generation.
    pub fn agent_token(&self, row: &AgentRef) -> String {
        let bound = Bound::Agent { agent: row.id.clone(), generation: row.generation };
        self.b.write(|u| access::issue(self.b, u, &bound)).unwrap().expose().to_string()
    }

    /// An agent's caller from a real token; its row and blind review are the facts now.
    pub fn agent_caller(&self, row: &AgentRef, blind: Option<BlindTask>) -> Calling {
        self.facts.agents.lock().unwrap().insert(row.id.clone(), AgentRow { agent: row.clone(), closed: false });
        self.facts.set_blind(&row.id, blind);
        Caller::new(access::authenticate(self.b, &self.agent_token(row)).unwrap(), Connection::default(), self.facts)
    }

    /// A sidecar's caller for `row`'s agent and generation, on its hello connection.
    pub fn sidecar_caller(&self, row: &AgentRef) -> Calling {
        self.facts.agents.lock().unwrap().entry(row.id.clone()).or_insert(AgentRow { agent: row.clone(), closed: false });
        let bound = Bound::Sidecar { agent: row.id.clone(), generation: row.generation };
        let secret = self.b.write(|u| access::issue(self.b, u, &bound)).unwrap();
        Caller::new(access::authenticate(self.b, secret.expose()).unwrap(), Connection { on_hello: true }, self.facts)
    }

    /// A second connection that writes behind the store's back: damage, as a test makes it.
    pub fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.stand.data.join("workriver.sqlite")).unwrap()
    }

    /// How many notices `projects` sends from now on.
    pub fn project_notices(&self) -> Notices {
        let seen = Notices::default();
        let s = seen.clone();
        projects::ProjectsStore::watch(self.b, Box::new(move || s.heard()));
        seen
    }
}

/// A count of an owner's notices.
#[derive(Clone, Default)]
pub struct Notices(Arc<AtomicUsize>);

impl Notices {
    pub fn heard(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    /// How many came since the last `take`.
    pub fn take(&self) -> usize {
        self.0.swap(0, Ordering::SeqCst)
    }
}

pub fn agent(role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId) -> AgentRef {
    AgentRef { id: AgentId::new(), role, project: project.clone(), intent: intent.cloned(), generation: 1, machine: Some(machine.clone()) }
}

/// projects' reads, each in a view of its own.
pub mod rd {
    use super::*;

    pub fn open_projects(n: &Node, c: &Calling) -> Result<Vec<ProjectView>, Error> {
        n.b.read(|v| projects::open_projects(n.b, v, c))
    }

    pub fn show_project(n: &Node, c: &Calling, id: &ProjectId) -> Result<ProjectView, Error> {
        n.b.read(|v| projects::show_project(n.b, v, c, id))
    }

    pub fn repositories(n: &Node, c: &Calling, project: &ProjectId) -> Result<Vec<Repository>, Error> {
        n.b.read(|v| projects::repositories(n.b, v, c, project))
    }

    pub fn machines(n: &Node, c: &Calling) -> Result<Vec<Machine>, Error> {
        n.b.read(|v| projects::machines(n.b, v, c))
    }

    /// Every open to-do of the project in rank order.
    pub fn todos(n: &Node, c: &Calling, project: &ProjectId) -> Result<Vec<Todo>, Error> {
        Ok(n.b.read(|v| projects::open_todos(n.b, v, c, project))?.items)
    }

    /// Every archived to-do of the project, newest first.
    pub fn archived(n: &Node, c: &Calling, project: &ProjectId) -> Result<Vec<Todo>, Error> {
        n.b.read(|v| projects::archived_todos(n.b, v, c, project))
    }

    /// A project's manager state as the module reads it for others (X12).
    pub fn project(n: &Node, id: &ProjectId) -> projects::Project {
        n.b.read(|v| projects::project(n.b, v, id)).unwrap().unwrap()
    }
}
