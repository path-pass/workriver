//! A machine for the next model's module tests: the real SQLite backend over its own data
//! directory with the schema of the modules built so far and the chat crate's, put together
//! as `node` will (chat with `work`'s `team_of`), and callers made the real way, from tokens,
//! bound inside each operation's unit.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use workriver::access::{self, AgentRef, AgentRow, BlindTask, Bound, Caller, Connection, Error, Facts, Principal, Role, Who};
use workriver::agents::{AccessFacts, AgentThings, WorkFacts};
use workriver::delivery;
use workriver::ids::{AgentId, Fresh, IntentId, MachineId, MessageId, ProjectId, TaskId};
use workriver_chat::{Chat, TeamOf};
use workriver::projects::{self, Here, Machine, ProjectView, Repository, Todo};
use workriver::store::rusqlite;
use workriver::store::{Schema, Sqlite, View};
use workriver_unit::{Backend, Fault, FaultKind};

pub const A: &str = "0193a000-0000-7000-8000-00000000000a";
pub const B: &str = "0193a000-0000-7000-8000-00000000000b";
pub const C: &str = "0193a000-0000-7000-8000-00000000000c";

pub fn configure(data: &std::path::Path, value: &serde_json::Value) -> Vec<u8> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).recursive(true).create(data).unwrap();
    let bytes = serde_json::to_vec_pretty(value).unwrap();
    std::fs::write(data.join("workriver.json"), &bytes).unwrap();
    bytes
}

/// The two processes in a World can read two directories with the same socket.
pub fn here(directory: &std::path::Path, data: &std::path::Path, port: u16) {
    configure(directory, &serde_json::json!({
        "machine_id": A, "machine_name": "here", "socket": data.join("api.sock"), "page_port": port,
    }));
}

#[path = "../store/mod.rs"]
pub mod store;
pub mod stand;
pub mod stream;
pub mod world;
pub mod deliver;
pub mod daemon;
pub mod procs;

/// Close the server end first. TIME_WAIT keeps the port out of automatic
/// allocation while the service can still bind it with SO_REUSEADDR.
pub fn reserve(listener: std::net::TcpListener) {
    let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let peer = client.local_addr().unwrap();
    // A reconnecting sidecar can reach the listener before our client.
    while listener.accept().unwrap().1 != peer {}
}

pub fn reserve_again(port: u16) -> std::io::Result<()> {
    std::net::TcpListener::bind(("127.0.0.1", port)).map(reserve)
}

/// What the data service holds locked in its directory: the directory itself, its own lock and
/// its two databases' writers.
pub const DATA_LOCKS: &[&str] = &["", "serve.lock", "workriver.sqlite.writer", "output.sqlite.writer"];
pub const MACHINE_LOCK: &[&str] = &["lock"];

/// Returns once the `locks` of a killed service on `data` are free: a child it was starting keeps
/// copies of them until its exec. Each is unlocked before it is closed, as a child this process
/// starts meanwhile has a copy of it too.
pub fn released(data: &std::path::Path, locks: &[&str]) {
    for lock in locks {
        let file = match std::fs::File::open(data.join(lock)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            file => file.unwrap(),
        };
        file.lock().unwrap();
        file.unlock().unwrap();
    }
}

/// [`reserve_again`] after [`released`]: the exec that closes a child's copy of the last lock
/// closes its copy of the listener too, a moment before it or after. That takes milliseconds; but
/// unlike a lock, a port can be taken by anybody, so this fails where it is not free in the end.
pub fn reserve_released(port: u16) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while let Err(e) = reserve_again(port) {
        assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse, "{e}");
        assert!(std::time::Instant::now() < end, "port {port} is still taken 30 s after its service was killed");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Do what the daemon asks of a login shell (`-l -c command`) without reading a profile.
pub fn login_shell(dir: &std::path::Path, before: &str) -> std::path::PathBuf {
    let (_, path) = tempfile::Builder::new().prefix("login-shell-").tempfile_in(dir).unwrap().keep().unwrap();
    std::fs::write(&path, format!("#!/bin/sh\n{before}\nexec /bin/sh -c \"$3\"\n")).unwrap();
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    path
}

pub type Calling = Caller<'static, Sqlite>;

/// Initial records and in-process callers have no running page to sign in through.
pub fn fixture_user(b: &Sqlite) -> Result<access::Secret, Error> {
    access::sign_in(b)
}

/// The id of a message nobody posted. Only chat makes a message's id, so a test that needs
/// one for a record of its own names a fresh UUID.
pub fn message_id() -> MessageId {
    MessageId::parse(IntentId::new().as_str()).unwrap()
}

pub fn mid(s: &str) -> MachineId {
    MachineId::parse(s).unwrap()
}

/// The modules' schema as `node` puts it together.
pub fn schema() -> Schema {
    workriver::store::schema()
}

/// What `agents` and `work` will answer for a binding, until they are built: the tests
/// set it, and change it between making a caller and its call.
#[derive(Default)]
pub struct TestFacts {
    agents: Mutex<HashMap<AgentId, AgentRow>>,
    blind: Mutex<HashMap<AgentId, BlindTask>>,
}

impl Facts<Sqlite> for TestFacts {
    /// The row as put, naming the blind review set for its agent.
    fn agent(&self, _: &View<'_>, id: &AgentId) -> Result<Option<AgentRow>, Fault> {
        let blind = self.blind.lock().unwrap().get(id).map(|b| b.task.clone());
        Ok(self.agents.lock().unwrap().get(id).cloned().map(|r| AgentRow { blind, ..r }))
    }

    fn blind(&self, _: &View<'_>, task: &TaskId) -> Result<BlindTask, Fault> {
        let set = self.blind.lock().unwrap();
        set.values().find(|b| &b.task == task).cloned().ok_or_else(|| Fault::new(FaultKind::Broken, format!("task {task} is not a blind review")))
    }

    fn live_token(&self, v: &View<'_>, secret: &str) -> Result<bool, Fault> {
        access::live_token::<Sqlite>(v, secret)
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
    // A node over the service's parts borrows its writers.
    writers: Option<workriver::node::Writers>,
    pub dir: TempDir,
    pub b: &'static Sqlite,
    /// The node's data directory: its store's file is in it.
    pub data: std::path::PathBuf,
    pub me: MachineId,
    /// Lives as long as the test: every caller of this node borrows it.
    pub facts: &'static TestFacts,
    /// `agents`' answers to `access`, as `node` gives them to every caller.
    pub access: &'static AccessFacts<'static, Sqlite>,
    /// What `work` asks of `agents` and chat, as `node` gives it.
    pub others: &'static dyn workriver::work::Others<Sqlite>,
    /// Chat over this node's backend, with `work`'s `team_of`, as `node` puts it together: it
    /// writes each post's delivery row through `delivery`.
    pub chat: &'static Chat<Sqlite>,
    /// `work`'s and `merges`' posts through `chat`.
    pub posts: &'static workriver::work::ChatPosts<'static, Sqlite>,
    pub merge_posts: &'static workriver::merges::ChatPosts<'static, Sqlite>,
}

/// Posts `text` to `to` through the entrance chat has for it, as a route does: chat writes
/// the delivery of one to an agent or a role.
pub fn post_to(chat: &Chat<Sqlite>, u: &mut <Sqlite as Backend>::Unit<'_>, scope: &workriver_chat::Scope, place: workriver_chat::Place, text: &str, to: workriver_chat::Recipient) -> workriver_chat::Result<MessageId> {
    use workriver_chat::{Addressee, Quiet, Recipient};
    match to {
        Recipient::Human => chat.post_quiet(u, scope, place, text, Quiet::Human, None, None),
        Recipient::Agent(a) => chat.post_to(u, scope, place, text, Addressee::Agent(a), None, None),
        Recipient::Manager => chat.post_to(u, scope, place, text, Addressee::Manager, None, None),
        Recipient::Teamlead => chat.post_to(u, scope, place, text, Addressee::Teamlead, None, None),
    }
}

/// `work`'s answer to "which project has this intent", as `node` gives it to chat.
pub const TEAM_OF: TeamOf<Sqlite> = |b, v, i| workriver::work::team_of(b, v, i).map(|t| t.map(|(project, _)| project));

type Posts = (&'static workriver::work::ChatPosts<'static, Sqlite>, &'static workriver::merges::ChatPosts<'static, Sqlite>);

/// `work`'s and `merges`' posts through `chat`.
fn posts(b: &'static Sqlite, chat: &'static Chat<Sqlite>) -> Posts {
    (Box::leak(Box::new(workriver::work::ChatPosts { b, chat })), Box::leak(Box::new(workriver::merges::ChatPosts { b, chat })))
}

impl Node {
    pub fn new(machine: &str) -> Node {
        Self::in_dir(machine, TempDir::new().unwrap())
    }

    fn in_dir(machine: &str, dir: TempDir) -> Node {
        let me = mid(machine);
        let shared = Arc::new(Sqlite::open(&dir.path().join("workriver.sqlite"), &schema()).unwrap());
        let b: &'static Sqlite = Box::leak(Box::new(Arc::clone(&shared)));
        let writers = Some(workriver::node::Writers::main_only(b));
        // `delivery` and `work`'s facts as `node` puts them together.
        let access: &'static AccessFacts<'static, Sqlite> = Box::leak(Box::new(AccessFacts { b }));
        let things: &'static AgentThings<'static, Sqlite> = Box::leak(Box::new(AgentThings { b }));
        let chat: &'static Chat<Sqlite> = Box::leak(Box::new(Chat::<Sqlite>::new(shared, TEAM_OF, delivery::deliverer(b, things, access))));
        let data = dir.path().to_path_buf();
        let others: &'static WorkFacts<'static, Sqlite> = Box::leak(Box::new(WorkFacts { runtime: None, b, chat, data: Box::leak(data.clone().into_boxed_path()) }));
        let (posts, merge_posts) = posts(b, chat);
        Node { writers, dir, b, data, me, facts: Box::leak(Box::default()), access, others, chat, posts, merge_posts }
    }

    /// A node over the parts `workriver::node` put together (the process tests), with a
    /// directory of its own for what the test keeps.
    pub fn over(dir: TempDir, me: MachineId, parts: workriver::node::Parts) -> Node {
        let (posts, merge_posts) = posts(parts.b, parts.chat);
        // Build the initial world before its services start. The live
        // entry and consumer keep using parts.work with its real links.
        let others = Box::leak(Box::new(WorkFacts { runtime: None, b: parts.b, chat: parts.chat, data: parts.data }));
        Node { writers: None, dir, b: parts.b, data: parts.data.to_path_buf(), me, facts: Box::leak(Box::default()), access: parts.facts, others, chat: parts.chat, posts, merge_posts }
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
        let secret = fixture_user(self.b).unwrap();
        Caller::new(access::authenticate(self.b, secret.expose()).unwrap(), Connection::default(), self.facts)
    }

    /// An agent's token for `row`'s generation.
    pub fn agent_token(&self, row: &AgentRef) -> String {
        let bound = Bound::Agent { agent: row.id.clone(), generation: row.generation };
        self.b.write(|u| access::issue(self.b, u, &bound)).unwrap().expose().to_string()
    }

    /// An agent's caller from a real token; its row and blind review are the facts now.
    pub fn agent_caller(&self, row: &AgentRef, blind: Option<BlindTask>) -> Calling {
        self.facts.agents.lock().unwrap().insert(row.id.clone(), AgentRow { agent: row.clone(), closed: false, blind: None });
        self.facts.set_blind(&row.id, blind);
        Caller::new(access::authenticate(self.b, &self.agent_token(row)).unwrap(), Connection::default(), self.facts)
    }

    /// A sidecar's caller for `row`'s agent and generation, on its hello connection.
    pub fn sidecar_caller(&self, row: &AgentRef) -> Calling {
        self.facts.agents.lock().unwrap().entry(row.id.clone()).or_insert(AgentRow { agent: row.clone(), closed: false, blind: None });
        let bound = Bound::Sidecar { agent: row.id.clone(), generation: row.generation };
        let secret = self.b.write(|u| access::issue(self.b, u, &bound)).unwrap();
        Caller::new(access::authenticate(self.b, secret.expose()).unwrap(), Connection { on_hello: true }, self.facts)
    }

    /// A second connection that writes behind the store's back: damage, as a test makes it.
    pub fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.data.join("workriver.sqlite")).unwrap()
    }

    /// How many notices `projects` sends from now on.
    pub fn project_notices(&self) -> Notices {
        let seen = Notices::default();
        let s = seen.clone();
        projects::watch(self.b, Box::new(move || s.heard()));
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

/// The SQL statements `f` runs on the view's connection whose text holds `needle`.
pub fn statements_holding(v: &workriver::store::View<'_>, needle: &str, f: impl FnOnce()) -> u64 {
    traced(unsafe { v.conn().handle() }, needle, f)
}

/// The same of the connection `db`, which outlives the call.
pub fn traced(db: *mut workriver::store::rusqlite::ffi::sqlite3, needle: &str, f: impl FnOnce()) -> u64 {
    use workriver::store::rusqlite::ffi;
    struct Count<'a> {
        needle: &'a str,
        n: u64,
    }
    unsafe extern "C" fn each(_: std::ffi::c_uint, c: *mut std::ffi::c_void, _: *mut std::ffi::c_void, sql: *mut std::ffi::c_void) -> std::ffi::c_int {
        let c = unsafe { &mut *(c as *mut Count<'_>) };
        let sql = unsafe { std::ffi::CStr::from_ptr(sql as *const std::ffi::c_char) }.to_string_lossy();
        if sql.contains(c.needle) {
            c.n += 1;
        }
        0
    }
    let mut c = Count { needle, n: 0 };
    unsafe { ffi::sqlite3_trace_v2(db, ffi::SQLITE_TRACE_STMT as std::ffi::c_uint, Some(each), (&mut c as *mut Count<'_>).cast()) };
    f();
    unsafe { ffi::sqlite3_trace_v2(db, 0, None, std::ptr::null_mut()) };
    c.n
}

/// The SQL statements `f` runs on the view's connection (each begun, its triggers' too).
pub fn statements(v: &workriver::store::View<'_>, f: impl FnOnce()) -> u64 {
    use workriver::store::rusqlite::ffi;
    unsafe extern "C" fn each(_: std::ffi::c_uint, n: *mut std::ffi::c_void, _: *mut std::ffi::c_void, _: *mut std::ffi::c_void) -> std::ffi::c_int {
        unsafe { *(n as *mut u64) += 1 };
        0
    }
    let mut n: u64 = 0;
    unsafe { ffi::sqlite3_trace_v2(v.conn().handle(), ffi::SQLITE_TRACE_STMT as std::ffi::c_uint, Some(each), (&mut n as *mut u64).cast()) };
    f();
    unsafe { ffi::sqlite3_trace_v2(v.conn().handle(), 0, None, std::ptr::null_mut()) };
    n
}
