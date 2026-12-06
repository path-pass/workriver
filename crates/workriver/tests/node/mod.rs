//! A machine for the next model's module tests: the real SQLite backend over its own data
//! directory with the schema of the modules built so far and the chat crate's, put together
//! as `node` will (chat with `work`'s `team_of`), and callers made the real way, from tokens,
//! bound inside each operation's unit.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use workriver::access::{self, AgentRef, AgentRow, BlindTask, Bound, Caller, Connection, Error, Facts, Principal, Role, Standing, Who};
use workriver::ids::{AgentId, Fresh, IntentId, MachineId, MessageId, ProjectId};
use workriver_chat::Chat;
use workriver::projects::{self, Here, How, Machine, PageMachine, ProjectView, Repository, Todo};
use workriver_store::rusqlite;
use workriver_store::{Schema, Sqlite, Stream, View};
use workriver_unit::{Backend, Fault, Read, Side};

pub const A: &str = "0193a000-0000-7000-8000-00000000000a";
pub const B: &str = "0193a000-0000-7000-8000-00000000000b";
pub const C: &str = "0193a000-0000-7000-8000-00000000000c";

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
    machines: Mutex<HashSet<MachineId>>,
}

impl Facts<Sqlite> for TestFacts {
    fn agent(&self, _: &View<'_>, id: &AgentId) -> Result<Read<AgentRow>, Fault> {
        Ok(self.agents.lock().unwrap().get(id).cloned().map_or_else(|| Read::NotHere(format!("agent {id}")), Read::Here))
    }

    fn blind(&self, v: &View<'_>, agent: &AgentId) -> Result<Read<Option<BlindTask>>, Fault> {
        self.agent(v, agent)?.and_then(|_| Ok(Read::Here(self.blind.lock().unwrap().get(agent).cloned())))
    }

    fn registered(&self, _: &View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        Ok(self.machines.lock().unwrap().contains(machine))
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
    /// What `sync` remembers as the highest page machine seen; read in each unit.
    pub remembered: Arc<Mutex<Option<PageMachine>>>,
    /// Chat over this node's backend, with `work`'s `team_of`, as `node` puts it together.
    pub chat: &'static Chat<Sqlite>,
    /// `work`'s and `merges`' posts through `chat`, with the inputs' counter stood in.
    pub posts: &'static workriver::work::ChatPosts<'static, Sqlite>,
    pub merge_posts: &'static workriver::merges::ChatPosts<'static, Sqlite>,
}

impl Node {
    pub fn new(machine: &str) -> Node {
        let dir = TempDir::new().unwrap();
        let me = mid(machine);
        let shared = Arc::new(Sqlite::open(&dir.path().join("workriver.sqlite"), &me, &schema()).unwrap());
        let b: &'static Sqlite = Box::leak(Box::new(Arc::clone(&shared)));
        let chat: &'static Chat<Sqlite> = Box::leak(Box::new(Chat::new(shared, |b: &Sqlite, v: &View<'_>, i: &IntentId| workriver::work::team_of(b, v, i).map(|r| r.map(|t| t.map(|(project, _)| project))))));
        let stand: &'static Stand = Box::leak(Box::new(Stand::new(b, chat, dir.path().to_path_buf())));
        let posts = Box::leak(Box::new(workriver::work::ChatPosts { b, chat, counter: stand }));
        let merge_posts = Box::leak(Box::new(workriver::merges::ChatPosts { b, chat, counter: stand }));
        Node { dir, b, me, facts: Box::leak(Box::default()), stand, remembered: Arc::default(), chat, posts, merge_posts }
    }

    /// A node over a store another assembly opened (`workriver::node`'s, in the process
    /// tests): its data directory, its store and chat, and the stand-in it was given.
    pub fn over(dir: TempDir, me: MachineId, b: &'static Sqlite, chat: &'static Chat<Sqlite>, stand: &'static Stand, remembered: Arc<Mutex<Option<PageMachine>>>) -> Node {
        let posts = Box::leak(Box::new(workriver::work::ChatPosts { b, chat, counter: stand }));
        let merge_posts = Box::leak(Box::new(workriver::merges::ChatPosts { b, chat, counter: stand }));
        Node { dir, b, me, facts: Box::leak(Box::default()), stand, remembered, chat, posts, merge_posts }
    }

    /// The stand-in for the modules not built yet, over a store and chat.
    pub fn stand(b: &'static Sqlite, chat: &'static Chat<Sqlite>, data: &std::path::Path) -> &'static Stand {
        Box::leak(Box::new(Stand::new(b, chat, data.to_path_buf())))
    }

    /// This machine as `here`, reading what `remembered` holds.
    pub fn here_of(me: &MachineId, remembered: &Arc<Mutex<Option<PageMachine>>>, service_runs: bool) -> Here<Sqlite> {
        let remembered = Arc::clone(remembered);
        Here { me: me.clone(), service_runs, remembered: Box::new(move |_| Ok(remembered.lock().unwrap().clone())) }
    }

    fn here(&self, service_runs: bool) -> Here<Sqlite> {
        let remembered = Arc::clone(&self.remembered);
        Here { me: self.me.clone(), service_runs, remembered: Box::new(move |_| Ok(remembered.lock().unwrap().clone())) }
    }

    /// This machine as the page machine, serving: it took the role first and remembers that.
    pub fn serving(&self) -> Here<Sqlite> {
        let n = projects::take_page_machine(self.b, &self.not_serving(), &self.user_caller(), How::First).unwrap();
        self.remember(n, &self.me.clone());
        self.here(true)
    }

    /// This machine as it is, its page service running.
    pub fn running(&self) -> Here<Sqlite> {
        self.here(true)
    }

    /// This machine with no page service.
    pub fn not_serving(&self) -> Here<Sqlite> {
        self.here(false)
    }

    /// `sync` remembers page machine `n` on `machine`.
    pub fn remember(&self, n: i64, machine: &MachineId) {
        *self.remembered.lock().unwrap() = Some(PageMachine { n, machine: machine.clone() });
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
        let secret = access::standing(self.b, &self.me, Standing::User).unwrap();
        Caller::new(access::authenticate(self.b, secret.expose()).unwrap(), Connection::default(), self.facts)
    }

    /// An agent's token for `row`'s generation, written on this machine's side.
    pub fn agent_token(&self, row: &AgentRef) -> String {
        let bound = Bound::Agent { agent: row.id.clone(), generation: row.generation };
        self.b.write(&Side::Machine(self.me.clone()), |u| access::issue(self.b, u, &bound)).unwrap().expose().to_string()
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
        let secret = self.b.write(&Side::Machine(self.me.clone()), |u| access::issue(self.b, u, &bound)).unwrap();
        Caller::new(access::authenticate(self.b, secret.expose()).unwrap(), Connection { on_hello: true, peer: None }, self.facts)
    }

    /// A peer's caller: registered machine `machine` came in with this machine's peer token.
    pub fn peer_caller(&self, machine: &str) -> Calling {
        self.facts.machines.lock().unwrap().insert(mid(machine));
        let secret = access::standing(self.b, &self.me, Standing::Peer).unwrap();
        Caller::new(access::authenticate(self.b, secret.expose()).unwrap(), Connection { on_hello: false, peer: Some(mid(machine)) }, self.facts)
    }

    /// A second connection that writes behind the store's back: damage, as a test makes it.
    pub fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.stand.data.join("workriver.sqlite")).unwrap()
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
        projects::ProjectsStore::watch(self.b, Box::new(move |n| s.lock().unwrap().push(n)));
        seen
    }
}

pub fn agent(role: Role, project: &ProjectId, intent: Option<&IntentId>, machine: &MachineId) -> AgentRef {
    AgentRef { id: AgentId::new(), role, project: project.clone(), intent: intent.cloned(), generation: 1, machine: machine.clone() }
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

    /// Every open to-do of the project in rank order, two at a time, until a page says it is
    /// the end.
    pub fn todos(n: &Node, c: &Calling, project: &ProjectId) -> Result<Vec<Todo>, Error> {
        let mut all: Vec<Todo> = Vec::new();
        let mut at: Option<projects::TodoAt> = None;
        loop {
            let page = n.b.read(|v| projects::open_todos(n.b, v, c, project, at.as_ref(), 2))?.page;
            all.extend(page.items);
            match page.next {
                Some(next) => at = Some(next),
                None => return Ok(all),
            }
        }
    }

    /// Every archived to-do of the project, newest first, two at a time.
    pub fn archived(n: &Node, c: &Calling, project: &ProjectId) -> Result<Vec<Todo>, Error> {
        let mut all: Vec<Todo> = Vec::new();
        let mut at: Option<projects::ArchivedAt> = None;
        loop {
            let page = n.b.read(|v| projects::archived_todos(n.b, v, c, project, at.as_ref(), 2))?;
            all.extend(page.items);
            match page.next {
                Some(next) => at = Some(next),
                None => return Ok(all),
            }
        }
    }

    /// A project's manager state as the module reads it for others (X12).
    pub fn project(n: &Node, id: &ProjectId) -> projects::Project {
        n.b.read(|v| projects::project(n.b, v, id)).unwrap().unwrap()
    }
}

/// Sends `stream` whole from one node to another, as the exchange will (the connection is
/// N5's): what a second machine sees once the stream has arrived.
pub fn copy(from: &Node, to: &Node, stream: &Stream) {
    let whole = from.b.read_handle().build_whole(stream).unwrap();
    to.b.apply_whole(&whole, workriver_store::Replace::Ordinary).unwrap();
}
