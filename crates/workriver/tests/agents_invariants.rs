//! `agents` under random interleavings, checked against invariants stated once (runtime.md
//! section 12). A small deterministic generator (fixed seeds, no dependency) drives both sides
//! one step at a time (runtime.md 12.8) over the real SQLite backend. The daemon's side is
//! its real one queue (`agents::Queue`) and its real consumer: the test holds what is on its
//! way to the queue (each connection's frames in the order they were sent, each child's exit,
//! the sweeps completed) and chooses which arrives next; commits put the store's "rows changed"
//! in it; the consumer takes from it in its order; its timers run on a clock the test moves.
//! The other side is the stand-in's sidecars and their harnesses. A step is one of: a
//! command or a reaction of `work`;
//! one event handled; one step of one sidecar (it connects, sends one thing, reads one
//! request, or does its own work); something its harness does; a fault (a sidecar that dies
//! at a point of its next write, or alone, or with its harness; a connection dropped; a
//! harness that dies under a living sidecar; a child that exits early; silence); a daemon
//! restart, or a consumer's panic. After every step the invariants are checked; at the end both sides settle (every
//! sidecar speaks, every event is handled, every turn ends, every reaction runs until nothing
//! changes) and the end invariants are checked.
//!
//! `AGENTS_SEEDS=a..b` runs those seeds; `AGENTS_STEPS=n` the steps of each; `AGENTS_LOG=n`
//! shows the last n steps of a failed seed; `AGENTS_STATS=1` prints how often each kind of
//! step ran; `AGENTS_IGNORE=I18,I21` sets those invariants aside (a seed stops at its first
//! violation, so one class can hide another).
//!
//! A third of the seeds are focused: each kind of step, harness event and fault is weighted
//! by a random square, so that long chains of a few kinds come up. Most seeds lower the
//! number of waiting inputs one pass examines ([`Timings::page`]) to a few, so that walks
//! stop at a page and go on after other events, as 200 inputs would make them do.

mod node;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use node::world::model;
use node::{A, Calling, Node};
use workriver::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient};
use workriver::access::{self, Caller, Connection, Error, Role};
use workriver::agents::stand_in::{Effect, Fault, Out, StandIn};
use workriver::agents::{self, *};
use workriver::ids::{AgentId, IntentId, MessageId, ProjectId};
use workriver::inputs::Counter;
use workriver::projects::{self, Approvals, Here, NewProject};
use workriver::work::{self, Kind, NewIntent, NewTask, TeamState, Work};
use workriver_chat::{AuthorTurn, DeliveryKey, Outcome, Posts, Progress, Reason, Routing};
use workriver_store::Sqlite;
use workriver_unit::{Backend, Side};

// --- the invariants, stated once ---

const NO_SECOND_TURN: &str = "I1 no prompt is written to a harness while a turn runs or a request is open";
const NOTHING_AFTER_CLOSE: &str = "I2 nothing is written to a harness after its sidecar read a close of that generation, and no prompt from an `owed` published after the close was accepted";
const ONCE: &str = "I3 every request has at most one effect (a spawn, a harness start, a write, a close per generation)";
const NOBODY_ASKED: &str = "I4 no effect happens that nobody asked for (a healthy agent is never closed, nothing is spawned that is not claimed)";
const ONE_GENERATION: &str = "I5 at most one generation of an agent lives, and it is the row's";
const ROW_TRUE: &str = "I6 the row is what applying its sidecar's notices in order gives: never idle, working or blocked except by a notice, and, once everything is applied, the harness's state and turn";
const STOPPED_TEAM: &str = "I7 a stopped team gets no spawn and no delivery accepted";
const USER_CLOSE: &str = "I8 what the user closed stays closed until the user starts it; the user's start or close is never lost (a manager's try included)";
const NOT_KNOWN: &str = "I9 nothing irreversible on 'not known': no row stopped while a process of its generation runs";
const SETTLES: &str = "I10 once both sides are quiet nothing is owed, nothing is in doubt, and every delivery owed ran to a fitting end";
const REACTION_FAILS: &str = "I11 no reaction, command or handling fails";
const TURNS: &str = "I12 a generation's turn never goes down";
const DEADLINES: &str = "I13 the consumer keeps a deadline to observe a lost agent again";
const ORDER: &str = "I14 inputs written in P are accepted in ord across agents: a later one never before an earlier one to another recipient that can take it";
const STOP_REACHES: &str = "I15 a stop of a turn that runs, with no close accepted, reaches the harness once its sidecar is connected";
const NO_CLAIM: &str = "I16 no generation is claimed while a close is owed or the row is lost";
const ONE_OUTCOME: &str = "I17 every request has exactly one outcome: a final receipt only ever becomes confirmed";
const CLOSE_WHILE_STARTING: &str = "I21 a close accepted while its agent is starting is carried out: nothing is ever written to that generation's harness, and the row ends closed (the user's decision 86)";
const RELAUNCH: &str = "I22 the daemon claims a launch again by itself only when an earlier daemon may have spawned it; one whose child it saw exit before its harness was up fails instead";
const STOP_TRUE: &str = "I23 a stop is answered `already_ended` only when it interrupted nothing";
const ONE_SPAWN: &str = "I19 a generation is spawned at most once, whatever the order of the first events for its agent";
const CLAIMS_SPAWNED: &str = "I20 an agent claimed while the daemon runs is spawned by the next pass, named by nobody";
const OWN_CONN: &str = "I24 a request is published to its own agent's connection and to no other";
const RECIPIENT_ORDER: &str = "I25 for one recipient, no input is accepted while one that chat's hand-over order puts before it waits, judged at the acceptance's commit (inputs written in P first, by ord; across pages, changes of who may take them, and writers that commit between two units)";
const INBOX: &str = "I18 a sidecar writes to its harness only what was published to it on the connection it holds: its inbox is that binding's";

// --- a small generator ---

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<T: Clone>(&mut self, v: &[T]) -> Option<T> {
        if v.is_empty() { None } else { Some(v[self.below(v.len())].clone()) }
    }
}

// --- the world ---

/// One machine that is the page machine and its own team's machine: a project, its manager
/// started by X12, three intents delegated here.
struct Fix {
    n: Node,
    here: Here<Sqlite>,
    user: Calling,
    project: ProjectId,
    intents: Vec<IntentId>,
    posts: work::ChatPosts<'static, Sqlite>,
}

impl Fix {
    fn new() -> Fix {
        let n = Node::new(A);
        let here = n.serving();
        let user = n.user_of();
        let new = NewProject { title: "one".into(), manager: model("claude", None), lead: model("codex", Some("gpt-lead")), approvals: Approvals::Ask };
        let project = projects::add_project(n.b, &here, &user, &new).unwrap();
        projects::add_machine(n.b, &here, &user, &n.me, "here").unwrap();
        agents::record_harnesses(n.b, &n.me, &[det("claude"), det("codex")]).unwrap();
        let posts = work::ChatPosts { b: n.b, chat: n.chat, counter: n.stand };
        let mut f = Fix { n, here, user, project, intents: Vec::new(), posts };
        for title in ["one", "two", "three"] {
            let w = f.work();
            let i = w.add_intent(&f.user, &f.project, &NewIntent { title: title.into(), goal: format!("the goal of {title}"), lead: None }).unwrap();
            w.delegate(&f.user, &i, &f.n.me, None, None).unwrap();
            f.intents.push(i);
        }
        f
    }

    fn work(&self) -> Work<'_, Sqlite> {
        Work { b: self.n.b, here: &self.here, others: self.n.stand, posts: &self.posts }
    }

    fn row(&self, a: &AgentId) -> Option<Agent> {
        self.n.b.read(|v| agents::agent(self.n.b, v, a)).unwrap()
    }

    /// Every agent row, in a stable order for the generator to pick from.
    fn all(&self) -> Vec<Agent> {
        let raw = self.n.raw();
        let mut st = raw.prepare("SELECT id FROM agent ORDER BY rowid").unwrap();
        let ids: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        ids.iter().filter_map(|id| self.row(&AgentId::parse(id).unwrap())).collect()
    }

    fn team(&self, intent: &IntentId) -> Option<work::Team> {
        self.n.b.read(|v| work::team(self.n.b, v, intent, &self.n.me)).unwrap()
    }

    fn team_of(&self, a: &Agent) -> Option<work::Team> {
        a.intent.as_ref().and_then(|i| self.team(i))
    }

    fn stopped(&self, a: &Agent) -> bool {
        self.team_of(a).is_some_and(|t| t.state == TeamState::Stopped)
    }

    /// The agent's own caller, with the token its present generation was given.
    fn caller(&self, rt: &StandIn, a: &AgentId) -> Option<Calling> {
        let row = self.row(a)?;
        let token = rt.agent_token(a, row.generation)?;
        Some(Caller::new(access::authenticate(self.n.b, &token).ok()?, Connection::default(), self.n.stand))
    }

    /// The user posts in the intent's channel to `to`.
    fn user_post(&self, intent: &IntentId, to: Recipient, text: &str) -> Result<MessageId, Error> {
        post_as(self.n.b, self.n.chat, self.n.stand, &self.user, intent, to, text)
    }

    /// Whether chat has a message waiting for `a`, as chat orders them.
    fn waiting_for(&self, a: &Agent) -> bool {
        let n = &self.n;
        n.b.read(|v| {
            let blind = work::blind_task(n.b, v, &a.id)?;
            let scope = access_chat::scope_of(n.b, v, &agents::reference(a), blind.as_ref())?;
            Ok::<_, Error>(n.chat.next_for(v, &scope, workriver_chat::Inputs::Open)?.is_some())
        })
        .unwrap_or(true)
    }

    fn user_void(&self, id: &MessageId) -> Result<(), Error> {
        let n = &self.n;
        n.b.write(&Side::Project, |u| {
            let scope = access_chat::scope(n.b, Sqlite::view(u), &self.user.principal(Sqlite::view(u))?)?;
            Ok::<_, Error>(n.chat.request_void(u, &scope, id.clone())?)
        })
    }

    fn message(&self, id: &MessageId) -> Option<workriver_chat::Message> {
        let n = &self.n;
        let scope = n.b.read(|v| access_chat::scope(n.b, v, &self.user.principal(v)?)).ok()?;
        n.b.read(|v| Ok::<_, Error>(n.chat.full(v, &scope, id.clone()).ok())).ok().flatten()
    }

    /// The "assigned to you" notice of a task, in its thread.
    fn assigned_notice(&self, task: &workriver::ids::TaskId) -> Option<MessageId> {
        let n = &self.n;
        let t = n.b.read(|v| work::show_task(n.b, v, n.stand, &self.user, task)).ok()?.task;
        let scope = n.b.read(|v| access_chat::scope(n.b, v, &self.user.principal(v)?)).ok()?;
        let place = Place::thread(Channel::Intent(t.intent.clone()), t.thread_root.clone());
        let page = n.b.read(|v| Ok::<_, Error>(n.chat.read(v, &scope, place.clone(), None, 200, scope.hub.clone())?)).ok()?;
        page.messages.into_iter().rev().find(|m| m.text == "Assigned to you.").map(|m| m.id)
    }

    /// Whether `a` holds a blind review (its scope is that review's thread).
    fn blind(&self, a: &Agent) -> bool {
        self.n.b.read(|v| work::blind_task(self.n.b, v, &a.id)).unwrap().is_some()
    }

    /// Every delivery in progress, on both sides.
    fn in_progress(&self) -> Vec<workriver_chat::InProgress> {
        let n = &self.n;
        let mut out = n.b.read(|v| n.chat.in_progress(v, &Side::Machine(n.me.clone()))).unwrap();
        out.extend(n.b.read(|v| n.chat.in_progress(v, &Side::Project)).unwrap());
        out
    }

    fn manager(&self) -> Option<Agent> {
        self.all().into_iter().find(|a| a.role == Role::Manager)
    }
}

/// `user` posts in the intent's channel to `to`, in a unit of its own.
fn post_as(b: &'static Sqlite, chat: &'static workriver_chat::Chat<Sqlite>, stand: &'static node::stand::Stand, user: &Calling, intent: &IntentId, to: Recipient, text: &str) -> Result<MessageId, Error> {
    let place = Place::main(Channel::Intent(intent.clone()));
    b.write(&Side::Project, |u| {
        let view = Sqlite::view(u);
        let p = user.principal(view)?;
        let by = access_chat::scope(b, view, &p)?;
        let team = work::team_of(b, view, intent)?;
        let named = match &to {
            Recipient::Agent(id) => agents::agent(b, view, id)?.map(|a| agents::reference(&a)),
            _ => None,
        };
        let mut routing: Routing = access_chat::routing(&by, &place, Some(&to), &PlaceFacts { team }, named.as_ref())?;
        routing.ord = Some(stand.next_ord(u)?);
        Ok::<_, Error>(chat.post(u, &by, place.clone(), text, routing, AuthorTurn(None), None)?)
    })
}

/// The newest receipt's row number: receipts are written in this order.
fn last_receipt(b: &Sqlite) -> i64 {
    b.read(|v| v.conn().query_row("SELECT coalesce(max(rowid), 0) FROM chat_delivery", [], |r| r.get(0)).map_err(workriver_store::fault)).unwrap()
}

/// The row number of a message's receipt, if it has one.
fn receipt_of(b: &Sqlite, m: &MessageId) -> Option<i64> {
    b.read(|v| v.conn().query_row("SELECT max(rowid) FROM chat_delivery WHERE message_id = ?1", [m.as_str()], |r| r.get(0)).map_err(workriver_store::fault)).unwrap()
}

/// Another writer between two units (`Sqlite::before_unit`): while the consumer handles an
/// event, at a unit boundary chosen at random, the user posts an input to one of `targets`
/// (an agent that may take it: by name, or a teamlead by its role). What it posted is kept,
/// with the newest receipt's row number just after, for I25.
struct Between {
    armed: bool,
    rng: Rng,
    /// The chance, in percent, at each unit boundary; at most two posts in one handling.
    chance: u64,
    fired: usize,
    targets: Vec<(IntentId, Recipient, AgentId)>,
    posted: Vec<(MessageId, AgentId, i64)>,
    n: usize,
}

fn between(h: &Mutex<Between>, b: &'static Sqlite, chat: &'static workriver_chat::Chat<Sqlite>, stand: &'static node::stand::Stand, secret: &str) {
    let (intent, to, agent, n) = {
        let mut s = h.lock().unwrap();
        let chance = s.chance;
        if !s.armed || s.fired >= 2 || s.targets.is_empty() || !s.rng.chance(chance) {
            return;
        }
        let len = s.targets.len();
        let i = s.rng.below(len);
        let (intent, to, agent) = s.targets[i].clone();
        s.fired += 1;
        s.n += 1;
        (intent, to, agent, s.n)
    };
    let user = Caller::new(access::authenticate(b, secret).unwrap(), Connection::default(), stand);
    let Ok(m) = post_as(b, chat, stand, &user, &intent, to, &format!("between two units ({n})")) else { return };
    let at = last_receipt(b);
    h.lock().unwrap().posted.push((m, agent, at));
}

fn det(name: &str) -> Detected {
    Detected { harness: name.into(), path: format!("/usr/local/bin/{name}"), version: Some("1.0".into()), models: None }
}

fn manager_ended(f: &Fix, v: &<Sqlite as Backend>::View<'_>) -> Result<bool, workriver_unit::Fault> {
    let m = agents::list_agents(f.n.b, v, &f.user, &f.project, None, None, 200).map_err(|e| workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, e.to_string()))?;
    Ok(m.iter().find(|a| a.role == Role::Manager).is_some_and(|m| matches!(m.state, AgentState::Closed | AgentState::Stopped)))
}

/// `accepted`, or `unconfirmed` with no reason: chat.md 3.2's "in progress".
fn in_progress(rc: &workriver_chat::Receipt) -> bool {
    rc.progress == Progress::Accepted || (rc.progress == Progress::Unconfirmed && rc.reason.is_none())
}

// The adapter to the module's API: the one part that follows its signatures.
#[path = "agents_invariants/api.rs"]
mod api;

// --- the run ---

/// The daemon's one queue and its one consumer (runtime.md 12.8), and what is on its way to
/// the queue: each connection's frames and its end in the order they were sent, each child's
/// exit, the sweeps completed. The test chooses which arrives next. The queue's timers run on
/// `now`, which the test moves. Gone when the daemon dies.
struct Daemon {
    consumer: Consumer,
    conns: BTreeMap<Conn, VecDeque<Event>>,
    exits: BTreeMap<AgentId, VecDeque<Event>>,
    swept: VecDeque<Event>,
    queue: Queue,
    now: Instant,
}

impl Default for Daemon {
    fn default() -> Daemon {
        Daemon { consumer: Consumer::default(), conns: BTreeMap::new(), exits: BTreeMap::new(), swept: VecDeque::new(), queue: Queue::default(), now: Instant::now() }
    }
}

/// What the next step of the daemon's side is: one event arrives at the queue from where it
/// was on its way, the consumer takes the queue's next, or the clock moves to the queue's
/// first timer and the consumer takes the next.
#[derive(Clone, Debug)]
enum Source {
    Conn(Conn),
    Exit(AgentId),
    Swept,
    Queue,
    Timer,
}

#[derive(Default)]
struct Book {
    violations: Vec<String>,
    log: Vec<String>,
}

impl Book {
    fn violate(&mut self, which: &str, detail: String) {
        // `AGENTS_IGNORE=I18,I21` sets those invariants aside, to see what else a build breaks.
        let ignored = std::env::var("AGENTS_IGNORE").unwrap_or_default();
        if ignored.split(',').any(|i| !i.is_empty() && which.split_whitespace().next() == Some(i)) {
            return;
        }
        if self.violations.len() < 20 {
            self.violations.push(format!("{which}: {detail}"));
        }
    }
}

struct Run<'a> {
    f: &'a Fix,
    rt: &'a StandIn,
    d: Daemon,
    rng: Rng,
    book: Book,
    tasks: usize,
    probes: usize,
    /// Agents the user closed and has not started again.
    user_closed: HashSet<AgentId>,
    /// Generations seen known dead.
    known_dead: HashSet<(AgentId, u32)>,
    /// The highest turn seen of each generation.
    turns: HashMap<(AgentId, u32), u32>,
    /// The number of `owed` published when each generation's close was first seen accepted.
    fenced_at: HashMap<(AgentId, u32), u64>,
    /// Rows as the last check saw them.
    prev: HashMap<AgentId, Agent>,
    /// Agents whose task applied a sidecar's frame in this step.
    heard: HashSet<AgentId>,
    /// Effects the checks have seen.
    seen: usize,
    /// Teams stopped, and rows, when this step began.
    stopped_at_start: HashSet<IntentId>,
    rows_at_start: HashMap<AgentId, Agent>,
    /// Every message to an agent the test wrote: each is owed a delivery.
    posted: Vec<MessageId>,
    /// Each receipt as last seen.
    receipts: HashMap<MessageId, workriver_chat::Receipt>,
    stats: BTreeMap<&'static str, usize>,
    /// Sidecars told to be silent.
    silenced: Vec<(AgentId, u32)>,
    /// What each connection was given: every action published on it.
    published_on: HashMap<Conn, HashSet<String>>,
    /// The publications the checks have seen.
    publications: usize,
    /// Whose each connection is, from the `hello` the entry authenticated on it.
    conn_agent: HashMap<Conn, AgentId>,
    /// How often each kind of step is chosen ([`KINDS`]): a third of the seeds lean hard on a
    /// few kinds, so that long chains of one kind (faults, harness turns) come up.
    weights: Vec<u32>,
    harness_w: Vec<u32>,
    fault_w: Vec<u32>,
    /// The generations that were `starting` when the daemon last started: an earlier daemon
    /// may have spawned them.
    starting_at_restart: HashSet<(AgentId, u32)>,
    /// The generations closed while `starting`, with the number of effects when the close was
    /// accepted.
    closed_starting: HashMap<(AgentId, u32), usize>,
    /// The tasks the teamleads made, by intent: what a review can review.
    made: Vec<(IntentId, workriver::ids::TaskId)>,
    /// How many waiting inputs one pass examines at most, for this seed.
    page: u32,
    /// Whether the last event handled was a pass.
    passed: bool,
    /// The writer between two units, armed while the consumer handles an event.
    between: Arc<Mutex<Between>>,
}

/// The kinds of step and their weights in an ordinary seed.
const KINDS: [(&str, u32); 12] =
    [("pass", 8), ("command", 12), ("handle", 22), ("sidecar", 30), ("harness", 9), ("fault", 4), ("restart", 1), ("deadline", 1), ("quiet", 1), ("order", 2), ("stop", 3), ("race", 7)];

/// Harness events (a turn ends, one starts by itself, a request opens or settles, the quota
/// ends, it comes back) and faults (a write that meets a fault, a dropped connection, a death
/// alone, a revival, a death with the harness, the harness's death, silence), by weight.
const HARNESS: [u32; 5] = [6, 1, 1, 1, 1];
const FAULTS: [u32; 7] = [4, 2, 1, 2, 1, 1, 1];

/// The index chosen among `weights`.
fn pick(rng: &mut Rng, weights: &[u32]) -> usize {
    let total: u32 = weights.iter().sum();
    let mut at = rng.below(total.max(1) as usize) as u32;
    for (k, w) in weights.iter().enumerate() {
        if at < *w {
            return k;
        }
        at -= w;
    }
    weights.len() - 1
}

/// Weights as given, or, in a focused seed, each scaled by a random square (never all zero).
fn focus(seed: u64, salt: u64, base: &[u32]) -> Vec<u32> {
    if !seed.is_multiple_of(3) {
        return base.to_vec();
    }
    let mut rng = Rng(seed ^ salt);
    let w: Vec<u32> = base.iter().map(|w| w * (rng.below(4) as u32).pow(2)).collect();
    if w.iter().all(|w| *w == 0) { base.to_vec() } else { w }
}

/// The weights of a seed: as [`KINDS`] says, or, for a third of the seeds, each scaled by a
/// random square (zero included), handling, the sidecars' steps and the commands never below
/// their own.
fn weights(seed: u64) -> Vec<u32> {
    let mut rng = Rng(seed ^ 0x5eed_f0c5);
    if !seed.is_multiple_of(3) {
        return KINDS.iter().map(|(_, w)| *w).collect();
    }
    KINDS
        .iter()
        .map(|(k, w)| {
            let r = rng.below(4) as u32;
            let scaled = w * r * r;
            if matches!(*k, "handle" | "sidecar" | "command") { scaled.max(*w) } else { scaled }
        })
        .collect()
}

impl<'a> Run<'a> {
    fn ag(&self) -> Agents<'a, Sqlite> {
        api::ag(self.f, self.rt)
    }

    fn note(&mut self, s: String) {
        self.book.log.push(s);
    }

    fn count(&mut self, k: &'static str) {
        *self.stats.entry(k).or_default() += 1;
    }

    // --- the daemon's side ---

    /// An event on its way to the queue, from its source; "rows changed" is the store's notice,
    /// in the queue at once.
    fn tell(&mut self, e: Event) {
        match &e {
            Event::Connected { conn, .. } | Event::Notice { conn, .. } | Event::Disconnected { conn } => self.d.conns.entry(*conn).or_default().push_back(e),
            Event::ChildExited { agent, .. } => self.d.exits.entry(agent.clone()).or_default().push_back(e),
            Event::Swept(_) => self.d.swept.push_back(e),
            Event::Changed | Event::Deadline { .. } => self.d.queue.put(e),
        }
    }

    /// A commit: the store's notice, "rows changed", which names no agent.
    fn committed(&mut self) {
        self.d.queue.changed();
    }

    /// What can happen next on the daemon's side; the clock moves only with `timers`.
    fn sources(&self, timers: bool) -> Vec<Source> {
        let mut out: Vec<Source> = self.d.conns.iter().filter(|(_, q)| !q.is_empty()).map(|(c, _)| Source::Conn(*c)).collect();
        out.extend(self.d.exits.iter().filter(|(_, q)| !q.is_empty()).map(|(a, _)| Source::Exit(a.clone())));
        if !self.d.swept.is_empty() {
            out.push(Source::Swept);
        }
        if !self.d.queue.is_empty() {
            out.push(Source::Queue);
        }
        if timers && self.d.queue.due().is_some() {
            out.push(Source::Timer);
        }
        out
    }

    /// One event arrives from `src`, or the consumer handles the queue's next (after the clock
    /// moved to the first timer, for [`Source::Timer`]): what the handling left.
    fn handle(&mut self, src: Source) -> Option<Handled> {
        self.passed = false;
        let arrived = match &src {
            Source::Conn(c) => self.d.conns.get_mut(c).and_then(VecDeque::pop_front),
            Source::Exit(a) => self.d.exits.get_mut(a).and_then(VecDeque::pop_front),
            Source::Swept => self.d.swept.pop_front(),
            Source::Queue => None,
            Source::Timer => {
                if let Some(at) = self.d.queue.due() {
                    self.d.now = self.d.now.max(at);
                }
                None
            }
        };
        if let Some(e) = arrived {
            self.d.queue.put(e);
            return None;
        }
        let e = self.d.queue.take(self.d.now)?;
        let label = format!("{e:?}");
        let pass = e == Event::Changed;
        let frame = match &e {
            Event::Connected { agent, .. } => Some(agent.clone()),
            Event::Notice { conn, .. } => self.conn_agent.get(conn).cloned(),
            _ => None,
        };
        let before: HashMap<AgentId, Agent> = self.f.all().into_iter().map(|a| (a.id.clone(), a)).collect();
        let waited = self.waiting();
        let effects = self.rt.effects().len();
        let at = last_receipt(self.f.n.b);
        self.arm(&before);
        let mut consumer = std::mem::take(&mut self.d.consumer);
        let h = consumer.handle(&self.ag(), e);
        self.d.consumer = consumer;
        let posted = self.disarm();
        self.after(&h, pass);
        self.passed = pass;
        self.note(format!("handle {}: {h:?}", label.chars().take(120).collect::<String>()));
        for f in &h.failures {
            self.book.violate(REACTION_FAILS, format!("{label}: {f}"));
        }
        self.recipient_order(&waited, at, &posted, &h.accepted, &label);
        // A spawn is the consumer's, from the row it read: `starting` for that generation and
        // fenced by nobody, or the next one, claimed in this handling (by its pass's reactions,
        // or in place of a spawn known dead; I16 judges the claim).
        for e in self.rt.effects()[effects..].to_vec() {
            if let Effect::Spawn { agent, generation } = e {
                let was = before.get(&agent);
                let claimed_now = was.is_some_and(|r| r.generation + 1 == generation) && self.f.row(&agent).is_some_and(|now| now.generation >= generation);
                let fits = was.is_some_and(|r| r.state == AgentState::Starting && !r.fenced() && r.generation == generation) || claimed_now;
                if !fits {
                    self.book.violate(NOBODY_ASKED, format!("spawn of {agent}/{generation} with the row at {:?}", was.map(|r| (r.generation, r.state, r.fenced()))));
                }
                if was.is_some_and(|r| self.f.stopped(r)) {
                    self.book.violate(STOPPED_TEAM, format!("spawn of {agent}/{generation} after its team stopped"));
                }
                if self.user_closed.contains(&agent) {
                    self.book.violate(USER_CLOSE, format!("spawn of {agent}/{generation}, which the user closed"));
                }
                // A claim the consumer made by itself, in place of a launch known dead.
                if let Some(r) = was.filter(|r| r.state == AgentState::Starting && r.generation + 1 == generation)
                    && !self.starting_at_restart.contains(&(agent.clone(), r.generation))
                {
                    self.book.violate(RELAUNCH, format!("{agent}/{} was launched again as {generation} by the daemon, which spawned it in its present life", r.generation));
                }
            }
        }
        if let Some(a) = frame {
            self.heard.insert(a);
        }
        // What the pass accepted: never for an agent whose close was accepted or whose team
        // was stopped when it began (runtime.md 12.5).
        for (a, key) in &h.accepted {
            if let Some(r) = before.get(a) {
                if r.fenced() && self.f.row(a).is_some_and(|now| now.generation == r.generation) {
                    self.book.violate(NOTHING_AFTER_CLOSE, format!("{key:?} accepted for {a}/{}, whose close was accepted", r.generation));
                }
                if self.f.stopped(r) {
                    self.book.violate(STOPPED_TEAM, format!("{key:?} accepted for {a} of a stopped team"));
                }
            }
        }
        let rows = self.f.all();
        for row in &rows {
            if row.state == AgentState::Lost && self.d.consumer.bound(&row.id).is_none() && !self.d.queue.has_deadline(&row.id) {
                self.book.violate(DEADLINES, format!("{}/{} is lost and the consumer keeps no deadline for it after {label}", row.id, row.generation));
            }
        }
        // I20: after a pass, every claim it could take up was taken up, named by nobody.
        if pass {
            for r in &rows {
                let spawned = self.rt.count(|e| matches!(e, Effect::Spawn { agent, generation } if agent == &r.id && *generation == r.generation)) > 0;
                if r.state == AgentState::Starting && !r.fenced() && !self.f.stopped(r) && !self.starting_at_restart.contains(&(r.id.clone(), r.generation)) && !spawned {
                    self.book.violate(CLAIMS_SPAWNED, format!("{}/{} is starting after a pass and was never spawned", r.id, r.generation));
                }
            }
        }
        Some(h)
    }

    /// What a handling asked of the shell: deadlines, a pass again; the sweeps it started
    /// complete as events; and what it published, checked (I24) and kept for I18.
    fn after(&mut self, h: &Handled, pass: bool) {
        self.d.queue.after(h, &Timings::default(), pass, self.d.now);
        for s in self.rt.take_swept() {
            self.tell(Event::Swept(s));
        }
        let all = self.rt.publications();
        for p in &all[self.publications..] {
            let requests = match &p.what {
                Publish::Owed(rs) => rs.clone(),
                Publish::Ask(r) => vec![r.clone()],
            };
            let given = self.published_on.entry(p.conn).or_default();
            given.extend(requests.iter().map(|r| r.action.to_string()));
            let Some((owner, g)) = p.to.clone() else { continue };
            for r in &requests {
                let whose = self.whose(&r.action);
                if whose.as_ref().is_some_and(|w| w != &owner) || r.generation != g {
                    self.book.violate(OWN_CONN, format!("{} of {whose:?} generation {} was published on {:?}, {owner}/{g}'s", r.action, r.generation, p.conn));
                }
            }
        }
        self.publications = all.len();
    }

    /// The inputs written in P that wait now, each with its `ord` and the agent of this
    /// machine it is for, as `agents` resolves them.
    fn waiting(&self) -> HashMap<DeliveryKey, (workriver_chat::Ord, AgentId)> {
        let ag = self.ag();
        let all = self.f.n.b.read(|v| ag.waiting_inputs(v));
        all.unwrap_or_default().into_iter().map(|w| (w.key, (w.ord, w.agent))).collect()
    }

    /// The writer between two units is armed for one handling, with the agents that may take
    /// an input now (not fenced, not closed, of a team that runs).
    fn arm(&mut self, rows: &HashMap<AgentId, Agent>) {
        let mut targets = Vec::new();
        for a in rows.values() {
            let Some(i) = a.intent.clone() else { continue };
            if a.fenced() || a.state == AgentState::Closed || self.f.stopped(a) || self.f.blind(a) {
                continue;
            }
            let to = if a.role == Role::Teamlead { Recipient::Teamlead } else { Recipient::Agent(a.id.clone()) };
            targets.push((i, to, a.id.clone()));
        }
        targets.sort_by(|x, y| x.2.cmp(&y.2));
        let mut s = self.between.lock().unwrap();
        s.targets = targets;
        s.fired = 0;
        s.armed = true;
    }

    /// What the writer between two units posted in this handling; each is owed a delivery.
    fn disarm(&mut self) -> Vec<(MessageId, AgentId, i64)> {
        let posted = {
            let mut s = self.between.lock().unwrap();
            s.armed = false;
            std::mem::take(&mut s.posted)
        };
        for (m, a, _) in &posted {
            self.note(format!("between two units the user wrote {m:?} to {a}"));
            self.posted.push(m.clone());
            self.count("between two units");
        }
        posted
    }

    /// I25: each acceptance of a handling, judged at its commit. What waited when the
    /// handling began, and each input another writer committed between two units of it, is
    /// held against every acceptance whose receipt was written after it: an input for the same
    /// recipient that chat's hand-over order puts first (written in P, with a lower `ord`, or
    /// before a message of a machine stream) must not wait still, nor be receipted after it.
    fn recipient_order(&mut self, waited: &HashMap<DeliveryKey, (workriver_chat::Ord, AgentId)>, at: i64, posted: &[(MessageId, AgentId, i64)], accepted: &[(AgentId, DeliveryKey)], label: &str) {
        if accepted.is_empty() {
            return;
        }
        let b = self.f.n.b;
        let still = self.waiting();
        let ord_of = |m: &MessageId| self.f.message(m).and_then(|x| x.ord);
        let mut known: Vec<(MessageId, Option<workriver_chat::Ord>, AgentId, i64)> = waited.iter().map(|(k, (o, a))| (k.message.clone(), Some(*o), a.clone(), at)).collect();
        known.extend(posted.iter().map(|(m, a, since)| (m.clone(), ord_of(m), a.clone(), *since)));
        for (to, key) in accepted {
            let Some(r_k) = receipt_of(b, &key.message) else { continue };
            let k_ord = ord_of(&key.message);
            for (e, e_ord, e_to, since) in &known {
                if e_to != to || e == &key.message || *since >= r_k || e_ord.is_none() {
                    continue;
                }
                if k_ord.is_some_and(|k| *e_ord >= Some(k)) {
                    continue;
                }
                let r_e = receipt_of(b, e);
                let waits = still.keys().any(|w| &w.message == e);
                if waits || r_e.is_some_and(|r| r > r_k) {
                    let then = if waits { "still waits" } else { "was receipted after it" };
                    self.book.violate(RECIPIENT_ORDER, format!("{key:?} (ord {k_ord:?}) was accepted for {to} while {e:?} (ord {e_ord:?}) for it waited, and {then}; in {label}"));
                }
            }
        }
    }

    /// The agent a request is for, from its own row.
    fn whose(&self, action: &ActionId) -> Option<AgentId> {
        if let Some(key) = action.delivery_key() {
            return self.f.message(&key.message).and_then(|m| m.receipt).and_then(|r| r.target).map(|(a, _)| a);
        }
        if let Some(rest) = action.as_str().strip_prefix("close:") {
            return rest.split_once('/').and_then(|(a, _)| AgentId::parse(a).ok());
        }
        self.f.n.orders().into_iter().find(|(a, ..)| a == action).map(|(_, _, _, who, _)| who)
    }

    fn handle_any(&mut self) {
        let timers = self.rng.chance(10);
        let sources = self.sources(timers);
        if let Some(src) = self.rng.pick(&sources) {
            self.handle(src);
        }
    }

    /// Everything on its way arrives and every event is handled, the timers' aside.
    fn drain_daemon(&mut self) -> bool {
        let mut any = false;
        for _ in 0..100_000 {
            let src = if self.d.queue.is_empty() { self.sources(false).into_iter().next() } else { Some(Source::Queue) };
            let Some(src) = src else { break };
            any = true;
            self.handle(src);
        }
        any
    }

    /// The clock moves to the queue's first timer, and the queue is handled until empty: what
    /// was in it before the timer's event, first.
    fn fire_timer(&mut self) -> bool {
        let Some(at) = self.d.queue.due() else { return false };
        self.d.now = self.d.now.max(at);
        for _ in 0..100_000 {
            if self.d.queue.is_empty() {
                break;
            }
            self.handle(Source::Queue);
        }
        // What was due went into the queue as it was taken; one more take finds a timer due
        // after the queue was empty.
        if self.handle(Source::Queue).is_some() {
            while !self.d.queue.is_empty() {
                self.handle(Source::Queue);
            }
        }
        true
    }

    /// The daemon dies (`panic`: its consumer panics, the process lives): the queue and the
    /// consumer's memory are dropped, every connection with them, and a new consumer begins
    /// as at the daemon's start.
    fn restart(&mut self, panic: bool) {
        self.note(format!("restart: the {} dies", if panic { "consumer" } else { "daemon" }));
        self.starting_at_restart = self.f.all().into_iter().filter(|a| a.state == AgentState::Starting).map(|a| (a.id.clone(), a.generation)).collect();
        if panic {
            self.rt.hang_up_all();
            // What the hang-ups say goes to a queue that is gone.
            for (a, g) in self.rt.sidecars() {
                while self.rt.send(&a, g).is_some_and(|o| matches!(o, Out::Hangup { .. })) {}
            }
        } else {
            self.rt.daemon_gone();
        }
        self.d = Daemon::default();
        match api::begin(&self.ag(), self.page) {
            Ok((consumer, h)) => {
                self.d.consumer = consumer;
                self.after(&h, true);
                for f in &h.failures {
                    self.book.violate(REACTION_FAILS, format!("the consumer's beginning: {f}"));
                }
            }
            Err(e) => self.book.violate(REACTION_FAILS, format!("the consumer's beginning: {e}")),
        }
    }

    /// One step of `a`'s sidecar of generation `g` that may write to its harness; what it
    /// writes is checked against what its present connection was given (I18).
    fn act(&mut self, a: &AgentId, g: u32, op: impl FnOnce(&StandIn) -> bool) -> bool {
        let conn = self.rt.conn(a, g);
        let seen = self.rt.effects().len();
        let did = op(self.rt);
        for e in self.rt.effects()[seen..].to_vec() {
            let action = match &e {
                Effect::Prompt { agent, generation, action, .. } | Effect::Interrupt { agent, generation, action, .. } | Effect::Answer { agent, generation, action, .. } if agent == a && *generation == g => action.to_string(),
                _ => continue,
            };
            let given = conn.and_then(|c| self.published_on.get(&c)).is_some_and(|s| s.contains(&action));
            if !given {
                self.book.violate(INBOX, format!("{action} written to {a}/{g} on {conn:?}, which was never given it"));
            }
        }
        did
    }

    // --- the sidecars' side ---

    /// What a sidecar sent arrives at the daemon, through the entry.
    fn deliver(&mut self, a: &AgentId, g: u32) -> bool {
        let Some(out) = self.rt.send(a, g) else { return false };
        let ag = self.ag();
        let e = match out {
            Out::Hello { conn, token, hello } => {
                self.conn_agent.insert(conn, a.clone());
                api::frame(&ag, self.f, &token, conn, Frame::Hello(hello))
            }
            Out::Notice { conn, token, notice } => api::frame(&ag, self.f, &token, conn, Frame::Notice(notice)),
            Out::Hangup { conn } => Some(Event::Disconnected { conn }),
            Out::Exit { agent, generation, child, error } => Some(Event::ChildExited { agent, child, generation, error }),
        };
        if let Some(e) = e {
            self.tell(e);
        }
        true
    }

    /// One step of one sidecar: of the sidecars and their steps, in a random order, the first
    /// that does something.
    fn sidecar_step(&mut self) {
        const OPS: [&str; 5] = ["connect", "send", "read", "work", "confirm"];
        let mut all = self.rt.sidecars();
        while !all.is_empty() {
            let (a, g) = all.remove(self.rng.below(all.len()));
            let mut ops: Vec<usize> = vec![0, 1, 1, 1, 2, 2, 3, 3, 4];
            while !ops.is_empty() {
                let op = ops.remove(self.rng.below(ops.len()));
                let did = match op {
                    0 => self.rt.connect(&a, g),
                    1 => self.deliver(&a, g),
                    2 => self.act(&a, g, |rt| rt.read(&a, g)),
                    3 => self.act(&a, g, |rt| rt.work(&a, g)),
                    _ => self.rt.confirm(&a, g),
                };
                if did {
                    self.count(OPS[op]);
                    self.note(format!("sidecar {a}/{g}: {}", OPS[op]));
                    return;
                }
            }
        }
    }

    /// Mostly a sidecar on which `fit` says the step can take effect; else any.
    fn pick_sidecar(&mut self, fit: impl Fn(&StandIn, &AgentId, u32) -> bool) -> Option<(AgentId, u32)> {
        let all = self.rt.sidecars();
        let rt = self.rt;
        let fitting: Vec<(AgentId, u32)> = all.iter().filter(|(a, g)| fit(rt, a, *g)).cloned().collect();
        let from = if !fitting.is_empty() && self.rng.chance(80) { fitting } else { all };
        self.rng.pick(&from)
    }

    fn harness_event(&mut self) {
        let kind = pick(&mut self.rng, &self.harness_w);
        let Some((a, g)) = self.pick_sidecar(|rt, a, g| match kind {
            0 | 2 => rt.running(a, g).is_some(),
            1 => rt.harness_up(a, g) && rt.running(a, g).is_none(),
            _ => rt.harness_up(a, g),
        }) else {
            return;
        };
        match kind {
            0 => {
                let how = if self.rng.chance(20) { Ended::Interrupted } else { Ended::Finished };
                let posts = if self.rng.chance(30) { Posts::Complete } else { Posts::Unknown };
                if let Some(t) = self.rt.end_turn(&a, g, how, posts) {
                    self.note(format!("{a}/{g} ends turn {t}"));
                }
            }
            1 => {
                if let Some(t) = self.rt.own_turn(&a, g) {
                    self.note(format!("{a}/{g} starts turn {t} by itself"));
                    self.count(if self.rt.alive(&a, g) { "own turn" } else { "own turn, sidecar down" });
                }
            }
            2 => {
                let open = self.rng.chance(60);
                if self.rt.request(&a, g, open) {
                    self.note(format!("{a}/{g} request open {open}"));
                }
            }
            3 => {
                let until = if self.rng.chance(50) { Some("tomorrow") } else { None };
                if self.rt.quota(&a, g, until) {
                    self.note(format!("{a}/{g} is out of quota"));
                }
            }
            _ => {
                if self.rt.quota_over(&a, g) {
                    self.note(format!("{a}/{g} has quota again"));
                }
            }
        }
    }

    fn fault(&mut self) {
        let k = pick(&mut self.rng, &self.fault_w);
        let Some((a, g)) = self.pick_sidecar(|rt, a, g| match k {
            // A write's fault: a sidecar with something to read or a prompt it keeps.
            0 => rt.alive(a, g) && (rt.pending(a, g).1 > 0 || rt.holds(a, g)),
            3 => !rt.alive(a, g) && rt.harness_up(a, g),
            _ => rt.alive(a, g),
        }) else {
            return;
        };
        let did = match k {
            0 => {
                let fault = self.rng.pick(&[Fault::DieBeforeMark, Fault::DieAfterMark, Fault::DieAfterWrite, Fault::DieAfterOutcome, Fault::LoseConfirmation]).unwrap();
                self.rt.fail_next(fault);
                // It meets the next write of this sidecar, if it reads or works now.
                let wrote = self.act(&a, g, |rt| rt.read(&a, g) || rt.work(&a, g));
                self.rt.clear_fault();
                self.note(format!("{a}/{g} with {fault:?}: {wrote}"));
                if wrote {
                    self.count(match fault {
                        Fault::DieBeforeMark => "fault: die before the mark",
                        Fault::DieAfterMark => "fault: die after the mark",
                        Fault::DieAfterWrite => "fault: die after the write",
                        Fault::DieAfterOutcome => "fault: die after the outcome",
                        Fault::LoseConfirmation => "fault: lose the confirmation",
                    });
                }
                wrote
            }
            1 => self.rt.drop_conn(&a, g),
            2 => self.rt.die_alone(&a, g),
            3 => self.rt.revive(&a, g),
            4 => self.rt.die(&a, g),
            5 => self.rt.harness_dies(&a, g),
            _ => {
                self.rt.silent(&a, g, true);
                self.silenced.push((a.clone(), g));
                self.note(format!("{a}/{g} goes silent"));
                false
            }
        };
        if did && k >= 1 {
            self.count(["", "fault: drop", "fault: die alone", "fault: revive", "fault: die", "fault: harness dies", ""][k]);
            self.note(format!("{a}/{g}: {}", ["", "drops its connection", "dies alone", "revives", "dies", "loses its harness", ""][k]));
        }
    }

    // --- commands and reactions ---

    /// `work`'s reactions that `agents` follows (X1 claims a teamlead, X2 stops a team), each
    /// a commit; `agents`' own reactions are the consumer's pass, which their commits queue.
    fn pass(&mut self) {
        let f = self.f;
        let w = f.work();
        let which = self.rng.below(3);
        let r = (|| {
            if which < 2 {
                for i in w.teams_to_start()? {
                    w.start_team(&Caller::workriver(), &i)?;
                }
            } else {
                for i in w.teams_to_stop()? {
                    w.stop_team(&Caller::workriver(), &i)?;
                }
            }
            Ok::<_, Error>(())
        })();
        let name = ["x1", "x1", "x2 stop"][which];
        self.count(name);
        self.note(format!("pass {name}: {r:?}"));
        if let Err(e) = r {
            self.book.violate(REACTION_FAILS, format!("{name}: {e}"));
        }
        self.committed();
    }

    /// I21: a close accepted for a generation its row was `starting` at, just before, is
    /// followed from here on.
    fn close_while_starting(&mut self, was: Option<&Agent>, g: u32, accepted: bool) {
        if accepted && let Some(r) = was.filter(|r| r.state == AgentState::Starting && r.generation == g) {
            let at = self.rt.effects().len();
            self.closed_starting.entry((r.id.clone(), g)).or_insert(at);
        }
    }

    /// A commit, and its "rows changed" handled now, and the walk's next pages after it with
    /// nothing between: the acceptances, in the order they committed.
    fn pass_now(&mut self) -> Vec<(AgentId, DeliveryKey)> {
        self.committed();
        let mut out = Vec::new();
        // What is in the queue before the pass is handled first, as the queue orders it.
        for _ in 0..100_000 {
            let Some(h) = self.handle(Source::Queue) else { break };
            if self.passed {
                out.extend(h.accepted);
                if !h.walk_on {
                    break;
                }
            }
        }
        out
    }

    /// The workers among `rows`: mostly those a delivery is in progress for, when there are.
    fn workers<'r>(&mut self, rows: &'r [Agent]) -> Vec<&'r Agent> {
        let all: Vec<&Agent> = rows.iter().filter(|a| a.role == Role::Worker).collect();
        let owed: HashSet<AgentId> = self.f.in_progress().into_iter().filter_map(|d| d.receipt.target.map(|(a, _)| a)).collect();
        let busy: Vec<&Agent> = all.iter().filter(|a| owed.contains(&a.id)).copied().collect();
        if !busy.is_empty() && self.rng.chance(60) { busy } else { all }
    }

    fn command(&mut self) {
        let f = self.f;
        let ag = self.ag();
        let rows = f.all();
        match self.rng.below(24) {
            // The user closes an agent, mostly one not closed yet.
            0..=1 => {
                // Not too often: a closed agent stays closed until the user starts it again.
                if !self.rng.chance(20) {
                    return;
                }
                let open: Vec<Agent> = rows.iter().filter(|a| a.state != AgentState::Closed).cloned().collect();
                let Some(a) = (if self.rng.chance(85) { self.rng.pick(&open) } else { self.rng.pick(&rows) }) else { return };
                let g = if self.rng.chance(15) { a.generation.saturating_sub(1).max(1) } else { a.generation };
                let was = f.row(&a.id);
                let r = api::user_close(f, &a.id, g);
                self.note(format!("the user closes {}/{g}: {r:?}", a.id));
                self.close_while_starting(was.as_ref(), g, matches!(r, Ok(true)));
                match r {
                    Ok(true) if f.row(&a.id).is_some_and(|r| r.closed_by == Some(By::Human) && r.closed_generation == Some(g)) => {
                        self.user_closed.insert(a.id.clone());
                    }
                    Ok(_) => {}
                    Err(e) => self.book.violate(REACTION_FAILS, format!("the user's close: {e}")),
                }
            }
            // The teamlead closes one of its workers.
            2 => {
                let workers = self.workers(&rows);
                let Some(w) = self.rng.pick(&workers) else { return };
                let Some(lead) = f.team_of(w).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                let was = f.row(&w.id);
                let r = api::close(&ag, &tl, &w.id, w.generation);
                self.close_while_starting(was.as_ref(), w.generation, r.is_ok());
                self.note(format!("the teamlead closes {}/{}: {r:?}", w.id, w.generation));
            }
            // The teamlead starts a worker.
            3..=4 => {
                let i = self.rng.pick(&f.intents).unwrap();
                let Some(lead) = f.team(&i).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                if rows.iter().filter(|a| a.intent.as_ref() == Some(&i) && a.role == Role::Worker).count() >= 2 {
                    return;
                }
                let name = format!("w{}", self.rng.below(1000));
                let r = api::start_worker(&ag, &tl, &i, name);
                self.note(format!("the teamlead of {i} starts a worker: {r:?}"));
            }
            // The teamlead resumes a stopped worker.
            5 => {
                let stopped: Vec<&Agent> = rows.iter().filter(|a| a.role == Role::Worker && a.state == AgentState::Stopped).collect();
                let Some(w) = self.rng.pick(&stopped) else { return };
                let Some(lead) = f.team_of(w).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                let r = api::resume(&ag, &tl, &w.id);
                self.note(format!("the teamlead resumes {}: {r:?}", w.id));
            }
            // The user starts a team again.
            6 | 14 => {
                let i = self.rng.pick(&f.intents).unwrap();
                let r = f.work().start_team_again(&f.user, &i);
                self.note(format!("the user starts {i} again: {r:?}"));
                if r.is_ok()
                    && let Some(lead) = f.team(&i).and_then(|t| t.lead)
                {
                    self.user_closed.remove(&lead);
                }
            }
            // The user starts the manager again.
            7 => {
                let r = projects::start_manager_again(f.n.b, &f.here, &f.user, &f.project, |v| manager_ended(f, v));
                self.note(format!("the user starts the manager again: {r:?}"));
                if r.is_ok()
                    && let Some(m) = f.manager()
                {
                    self.user_closed.remove(&m.id);
                }
            }
            // The user abandons an intent; one is always left.
            8 | 15 => {
                let live: Vec<IntentId> = f.intents.iter().filter(|i| f.team(i).is_none_or(|t| t.state != TeamState::Stopped)).cloned().collect();
                if live.len() < 2 || !self.rng.chance(15) {
                    return;
                }
                let i = self.rng.pick(&live).unwrap();
                let r = f.work().abandon(&f.user, &i, None);
                self.note(format!("the user abandons {i}: {r:?}"));
            }
            // The user writes to the teamlead or a worker.
            9 | 12 | 16..=17 => {
                let i = self.rng.pick(&f.intents).unwrap();
                let workers: Vec<&Agent> = rows.iter().filter(|a| a.intent.as_ref() == Some(&i) && a.role == Role::Worker).collect();
                let to = match self.rng.pick(&workers) {
                    Some(w) if self.rng.chance(50) => Recipient::Agent(w.id.clone()),
                    _ => Recipient::Teamlead,
                };
                // Now and then several at once, so that more wait than a page holds.
                let n = if self.rng.chance(30) { 2 + self.rng.below(5) } else { 1 };
                for _ in 0..n {
                    self.probes += 1;
                    let r = f.user_post(&i, to.clone(), &format!("a word from the user ({})", self.probes));
                    if let Ok(m) = &r {
                        self.posted.push(m.clone());
                    }
                    self.note(format!("the user writes to {to:?} in {i}: {r:?}"));
                }
                self.kick();
            }
            // The teamlead gives a worker a task.
            10 | 13 | 18..=19 => {
                let workers = self.workers(&rows);
                let Some(w) = self.rng.pick(&workers) else { return };
                let i = w.intent.clone().unwrap();
                let Some(lead) = f.team(&i).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                self.tasks += 1;
                let new = NewTask { kind: Kind::Implement, title: format!("task {}", self.tasks), text: "do it".into(), line: None, blind: false, after: Vec::new(), reviews: None, cause: None };
                let r = f.work().add_task(&tl, &i, &new).and_then(|t| f.work().assign(&tl, &t, &w.id).map(|()| t));
                if let Ok(t) = &r {
                    self.made.push((i.clone(), t.clone()));
                }
                if let Some(m) = r.as_ref().ok().and_then(|t| f.assigned_notice(t)) {
                    self.posted.push(m);
                }
                self.note(format!("the teamlead assigns a task to {}: {r:?}", w.id));
                self.kick();
            }
            // The teamlead gives a worker a blind review of a task of its intent, through the
            // work API as it is on this branch.
            22..=23 => {
                let workers = self.workers(&rows);
                let Some(w) = self.rng.pick(&workers) else { return };
                let i = w.intent.clone().unwrap();
                let of_intent: Vec<workriver::ids::TaskId> = self.made.iter().filter(|(at, _)| at == &i).map(|(_, t)| t.clone()).collect();
                let Some(reviewed) = self.rng.pick(&of_intent) else { return };
                let Some(lead) = f.team(&i).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                self.tasks += 1;
                let new = NewTask { kind: Kind::Review, title: format!("review {}", self.tasks), text: "review it".into(), line: None, blind: true, after: Vec::new(), reviews: Some(reviewed), cause: None };
                let r = f.work().add_task(&tl, &i, &new).and_then(|t| f.work().assign(&tl, &t, &w.id).map(|()| t));
                if let Some(m) = r.as_ref().ok().and_then(|t| f.assigned_notice(t)) {
                    self.posted.push(m);
                }
                self.note(format!("the teamlead gives {} a blind review: {r:?}", w.id));
                self.kick();
            }
            // The teamlead stops a worker's turn: the running one, or the row's.
            _ => {
                let workers = self.workers(&rows);
                let Some(w) = self.rng.pick(&workers) else { return };
                let Some(lead) = f.team_of(w).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                let turn = self.rt.running(&w.id, w.generation).unwrap_or(w.turn);
                let r = api::stop_turn(&ag, &tl, &w.id, w.generation, turn);
                self.note(format!("the teamlead stops {}/{} turn {turn}: {r:?}", w.id, w.generation));
                if let Err(e @ (Error::Fault(_) | Error::Missing(_))) = r {
                    self.book.violate(REACTION_FAILS, format!("stop: {e}"));
                }
            }
        }
        self.committed();
    }

    /// Often, the pass at once, as the change notice of a new message wakes it.
    fn kick(&mut self) {
        if self.rng.chance(60) {
            self.pass_now();
            self.count("pass at once");
        }
    }

    /// A targeted schedule, judged on its own: idle agents that can take a message, the user
    /// writes a few to them and voids some, and one hand-over pass runs. Acceptances follow
    /// `ord` across agents: each recipient's first one it can take.
    fn probe_order(&mut self) {
        // What is in the queue now comes before the probe's pass: handled first, so that
        // the agents it picks are as the pass will find them.
        for _ in 0..100_000 {
            if self.d.queue.is_empty() {
                break;
            }
            self.handle(Source::Queue);
        }
        let f = self.f;
        let busy: HashSet<AgentId> = f.in_progress().into_iter().filter_map(|d| d.receipt.target.map(|(a, _)| a)).collect();
        let mut ready: Vec<Agent> = f
            .all()
            .into_iter()
            // A blind worker reads its review's thread only: a post in the channel is not for it.
            .filter(|a| a.intent.is_some() && a.state == AgentState::Idle && !a.fenced() && f.team_of(a).is_some_and(|t| t.state != TeamState::Stopped) && !busy.contains(&a.id) && !f.waiting_for(a) && !f.blind(a))
            .collect();
        if ready.len() < 2 {
            return;
        }
        self.count("probe order");
        let mut chosen: Vec<Agent> = Vec::new();
        for _ in 0..2 + self.rng.below(2) {
            if !ready.is_empty() {
                let i = self.rng.below(ready.len());
                chosen.push(ready.remove(i));
            }
        }
        let mut posts: Vec<(MessageId, AgentId, bool)> = Vec::new();
        for k in 0..3 + self.rng.below(3) {
            let w = if k < chosen.len() { chosen[k].clone() } else if self.rng.chance(60) { chosen[0].clone() } else { self.rng.pick(&chosen).unwrap() };
            self.probes += 1;
            let to = if w.role == Role::Teamlead { Recipient::Teamlead } else { Recipient::Agent(w.id.clone()) };
            let Ok(m) = f.user_post(w.intent.as_ref().unwrap(), to, &format!("probe [{}]", self.probes)) else { return };
            self.posted.push(m.clone());
            posts.push((m, w.id.clone(), false));
        }
        for (k, p) in posts.iter_mut().enumerate() {
            if self.rng.chance(if k == 0 { 60 } else { 25 }) && f.user_void(&p.0).is_ok() {
                p.2 = true;
            }
        }
        let mut seen: HashSet<AgentId> = HashSet::new();
        let expected: Vec<MessageId> = posts.iter().filter(|(_, to, v)| !v && seen.insert(to.clone())).map(|(m, _, _)| m.clone()).collect();
        let got: Vec<MessageId> = self.pass_now().into_iter().map(|(_, k)| k.message).filter(|m| posts.iter().any(|p| &p.0 == m)).collect();
        self.note(format!("probe: order expected {expected:?}, got {got:?}"));
        if got != expected {
            // What became of each one expected and not taken, and its recipient as it is now.
            let missed: Vec<String> = expected
                .iter()
                .filter(|m| !got.contains(m))
                .map(|m| {
                    let to = posts.iter().find(|p| &p.0 == m).map(|p| p.1.clone());
                    let row = to.as_ref().and_then(|a| f.row(a)).map(|r| (r.role, r.generation, r.state, r.fenced()));
                    format!("{m:?}: receipt {:?}, recipient {to:?} {row:?}", f.message(m).and_then(|x| x.receipt))
                })
                .collect();
            self.book.violate(ORDER, format!("the pass accepted {got:?}; the text orders {expected:?}; {missed:?}"));
        }
        self.committed();
    }

    /// A targeted schedule: a worker's connection drops while its turn runs; its task finds
    /// it lost; its teamlead stops that turn; the sidecar comes back. The stop reaches the
    /// harness once.
    fn probe_stop(&mut self) {
        let f = self.f;
        let working: Vec<Agent> = f
            .all()
            .into_iter()
            .filter(|a| a.role == Role::Worker && a.state == AgentState::Working && !a.fenced() && self.rt.running(&a.id, a.generation) == Some(a.turn) && self.rt.alive(&a.id, a.generation))
            .collect();
        let Some(w) = self.rng.pick(&working) else { return };
        let Some(lead) = f.team_of(&w).and_then(|t| t.lead) else { return };
        let Some(tl) = f.caller(self.rt, &lead) else { return };
        self.count("probe stop");
        let (id, g, t) = (w.id.clone(), w.generation, w.turn);
        self.note(format!("probe: {id}/{g} is cut off during turn {t}"));
        self.rt.drop_conn(&id, g);
        while self.deliver(&id, g) {}
        self.drain_daemon();
        let stops = |rt: &StandIn| rt.count(|e| matches!(e, Effect::Interrupt { agent, generation, turn, .. } if (agent, *generation, *turn) == (&id, g, t)));
        let before = stops(self.rt);
        let r = api::stop_turn(&self.ag(), &tl, &id, g, t);
        self.note(format!("probe: the teamlead stops {id}/{g} turn {t}: {r:?}"));
        let Ok(Some(_)) = r else { return };
        self.committed();
        // Its sidecar speaks again; both sides run until quiet, no turn ending by itself.
        self.quiet(false);
        if self.rt.running(&id, g) != Some(t) && stops(self.rt) == before + 1 {
            return;
        }
        let row = f.row(&id).unwrap();
        if row.generation == g && !row.fenced() && self.rt.alive(&id, g) && stops(self.rt) != before + 1 {
            self.book.violate(STOP_REACHES, format!("{id}/{g}: the stop of turn {t} reached it {} times", stops(self.rt) - before));
        }
    }

    /// A targeted schedule around the queue: a message accepted for an idle agent, then in a
    /// random order its publication, the sidecar's reading, a close or a team's stop, the
    /// harness's own turn, a dropped connection, a restart.
    fn probe_race(&mut self) {
        let f = self.f;
        let busy: HashSet<AgentId> = f.in_progress().into_iter().filter_map(|d| d.receipt.target.map(|(a, _)| a)).collect();
        let ready: Vec<Agent> = f.all().into_iter().filter(|a| a.intent.is_some() && a.state == AgentState::Idle && !a.fenced() && !busy.contains(&a.id) && !f.stopped(a)).collect();
        let Some(a) = self.rng.pick(&ready) else { return };
        self.count("probe race");
        self.probes += 1;
        let to = if a.role == Role::Teamlead { Recipient::Teamlead } else { Recipient::Agent(a.id.clone()) };
        let Ok(m) = f.user_post(a.intent.as_ref().unwrap(), to, &format!("race [{}]", self.probes)) else { return };
        self.posted.push(m);
        self.pass_now();
        self.committed();
        let g = a.generation;
        for _ in 0..12 {
            match self.rng.below(10) {
                0..=2 => self.handle_any(),
                3..=4 => {
                    let _ = self.act(&a.id, g, |rt| rt.read(&a.id, g) || rt.work(&a.id, g)) || self.deliver(&a.id, g);
                }
                5 if self.rng.chance(30) => {
                    let was = f.row(&a.id);
                    let r = api::user_close(f, &a.id, g);
                    self.close_while_starting(was.as_ref(), g, matches!(r, Ok(true)));
                    self.note(format!("race: the user closes {}/{g}: {r:?}", a.id));
                    if matches!(r, Ok(true)) {
                        self.user_closed.insert(a.id.clone());
                    }
                    self.committed();
                }
                6 if self.rng.chance(20) => {
                    let i = a.intent.clone().unwrap();
                    if f.intents.iter().filter(|i| f.team(i).is_none_or(|t| t.state != TeamState::Stopped)).count() >= 2 {
                        let r = f.work().abandon(&f.user, &i, None);
                        self.note(format!("race: the user abandons {i}: {r:?}"));
                        self.committed();
                    }
                }
                7 => {
                    self.rt.own_turn(&a.id, g);
                }
                8 => {
                    self.rt.drop_conn(&a.id, g);
                }
                _ => {
                    if self.rng.chance(30) {
                        let panic = self.rng.chance(40);
                        self.restart(panic);
                    }
                }
            }
            self.check(false);
        }
    }

    /// Both sides run until quiet with nothing committed meanwhile, and then, with both sides
    /// quiet, nothing is owed to a sidecar that is bound and speaks (runtime.md 12.8): every
    /// delivery in progress for it is in its record, and a launch it said hello for has its
    /// harness up.
    fn probe_quiet(&mut self) {
        self.count("probe quiet");
        let silent: HashSet<(AgentId, u32)> = self.silenced.iter().cloned().collect();
        self.quiet(false);
        let f = self.f;
        for d in f.in_progress() {
            let Some((a, g)) = d.receipt.target.clone() else { continue };
            let bound = self.d.consumer.bound(&a).is_some_and(|(c, bg)| bg == g && self.rt.conn(&a, g) == Some(c));
            if bound && self.rt.alive(&a, g) && !silent.contains(&(a.clone(), g)) && self.rt.record(&a, g, &agents::ActionId::delivery(&d.key)).is_none() {
                self.book.violate(SETTLES, format!("{:?} is owed to {a}/{g}, whose sidecar is bound and quiet, and it never got it", d.key));
            }
        }
        for a in f.all() {
            let bound = self.d.consumer.bound(&a.id).is_some_and(|(c, g)| g == a.generation && self.rt.conn(&a.id, g) == Some(c));
            if bound && a.state == AgentState::Starting && !a.fenced() && self.rt.alive(&a.id, a.generation) && !silent.contains(&(a.id.clone(), a.generation)) && !self.rt.harness_up(&a.id, a.generation) {
                self.book.violate(SETTLES, format!("{}/{} said hello and its harness is not up once both sides are quiet", a.id, a.generation));
            }
        }
    }

    /// One step chosen at random.
    fn step(&mut self) {
        self.begin();
        // A silent sidecar speaks again before long; a sidecar that died alone comes back.
        if !self.silenced.is_empty() && self.rng.chance(8) {
            let (a, g) = self.silenced.remove(self.rng.below(self.silenced.len()));
            self.rt.silent(&a, g, false);
            self.note(format!("{a}/{g} speaks again"));
        }
        let kind = pick(&mut self.rng, &self.weights);
        match KINDS[kind].0 {
            "pass" => self.pass(),
            "command" => self.command(),
            "handle" => {
                self.count("handle");
                self.handle_any();
                if self.rng.chance(30) {
                    self.handle_any();
                }
            }
            "sidecar" => self.sidecar_step(),
            "harness" => {
                self.count("harness");
                self.harness_event();
            }
            "fault" => {
                self.count("fault");
                self.fault();
            }
            "restart" if self.rng.chance(50) => {
                let panic = self.rng.chance(40);
                self.count(if panic { "the consumer panics" } else { "restart" });
                self.restart(panic);
            }
            // The clock moves to a timer the consumer set.
            "deadline" => {
                self.fire_timer();
            }
            "quiet" => self.probe_quiet(),
            "order" => self.probe_order(),
            "stop" => self.probe_stop(),
            "race" => self.probe_race(),
            _ => {}
        }
        self.check(false);
    }

    /// What held when a step began, for the checks of what it did.
    fn begin(&mut self) {
        self.heard.clear();
        self.stopped_at_start = self.f.intents.iter().filter(|i| self.f.team(i).is_some_and(|t| t.state == TeamState::Stopped)).cloned().collect();
        self.rows_at_start = self.f.all().into_iter().map(|a| (a.id.clone(), a)).collect();
    }

    /// Both sides run until nothing more happens; with `end_turns`, every harness ends its
    /// turns as well.
    fn quiet(&mut self, end_turns: bool) {
        for _ in 0..400 {
            let mut any = self.drain_daemon();
            for (a, g) in self.rt.sidecars() {
                for _ in 0..200 {
                    let did = self.rt.connect(&a, g) || self.deliver(&a, g) || self.act(&a, g, |rt| rt.read(&a, g) || rt.work(&a, g)) || self.rt.confirm(&a, g);
                    if !did {
                        break;
                    }
                    any = true;
                    self.drain_daemon();
                }
                if end_turns {
                    if self.f.row(&a).is_some_and(|r| r.generation == g && r.state == AgentState::WaitingQuota) && self.rt.quota_over(&a, g) {
                        any = true;
                    }
                    self.rt.request(&a, g, false);
                    if self.rt.end_turn(&a, g, Ended::Finished, Posts::Unknown).is_some() {
                        any = true;
                    }
                }
            }
            if !any {
                return;
            }
        }
        self.book.violate(SETTLES, "the two sides never became quiet".into());
    }

    /// Everything settles: every sidecar speaks, every event is handled, every turn ends,
    /// every reaction runs until nothing changes.
    fn settle(&mut self) {
        self.note("settle".into());
        for round in 0..20 {
            // Every sidecar speaks and one that died comes back, also one that met a fault
            // left pending in an earlier round.
            for (a, g) in self.rt.sidecars() {
                self.rt.silent(&a, g, false);
                self.rt.revive(&a, g);
            }
            let before = (self.rt.effects().len(), self.f.all(), self.f.in_progress().len());
            self.begin();
            let w = self.f.work();
            let r = (|| {
                for i in w.teams_to_stop()? {
                    w.stop_team(&Caller::workriver(), &i)?;
                }
                for i in w.teams_to_start()? {
                    w.start_team(&Caller::workriver(), &i)?;
                }
                Ok::<_, Error>(())
            })();
            if let Err(e) = r {
                self.book.violate(REACTION_FAILS, format!("settle: {e}"));
            }
            self.committed();
            self.quiet(round > 2);
            // Every timer set by now fires, once: the clock moves past them all (one the
            // consumer sets again while they fire waits for the next round).
            let until = self.d.queue.due().map(|at| at + Timings::default().observe_again.max(Timings::default().pass_again));
            while let (Some(until), Some(at)) = (until, self.d.queue.due()) {
                if at > until || !self.fire_timer() {
                    break;
                }
            }
            self.committed();
            self.quiet(round > 2);
            self.check(false);
            let after = (self.rt.effects().len(), self.f.all(), self.f.in_progress().len());
            if before == after && round > 3 {
                break;
            }
        }
        self.check(true);
    }

    // --- the checks ---

    fn check(&mut self, end: bool) {
        let f = self.f;
        let rows = f.all();
        let effects = self.rt.effects();
        let published = self.rt.published();
        // What every new effect wrote, against what held.
        for e in &effects[self.seen..] {
            match e {
                Effect::Prompt { agent, generation, action, published: p, busy, after_close, .. } => {
                    if *busy {
                        self.book.violate(NO_SECOND_TURN, format!("{action} written to {agent}/{generation} while a turn ran or a request was open"));
                    }
                    if *after_close {
                        self.book.violate(NOTHING_AFTER_CLOSE, format!("{action} written to {agent}/{generation} after its sidecar read the close"));
                    }
                    if let Some(at) = self.fenced_at.get(&(agent.clone(), *generation))
                        && p > at
                    {
                        self.book.violate(NOTHING_AFTER_CLOSE, format!("{action} written to {agent}/{generation} from owed #{p}, published after the close was accepted (#{at})"));
                    }
                    // Asked: a delivery accepted for that agent and generation.
                    let target = action.delivery_key().and_then(|k| f.message(&k.message)).and_then(|m| m.receipt).and_then(|r| r.target);
                    if target != Some((agent.clone(), *generation)) {
                        self.book.violate(NOBODY_ASKED, format!("{action} written to {agent}/{generation} with no delivery accepted for it ({target:?})"));
                    }
                }
                Effect::Interrupt { agent, generation, after_close: true, .. } | Effect::Answer { agent, generation, after_close: true, .. } => {
                    self.book.violate(NOTHING_AFTER_CLOSE, format!("a write to {agent}/{generation} after its sidecar read the close"));
                }
                Effect::Close { agent, generation } => {
                    if let Some(r) = rows.iter().find(|r| &r.id == agent)
                        && !(r.closed_generation == Some(*generation) || r.generation > *generation)
                    {
                        self.book.violate(NOBODY_ASKED, format!("close of healthy {agent}/{generation}: row {:?} at {}", r.state, r.generation));
                    }
                }
                _ => {}
            }
        }
        for ((a, g), at) in self.closed_starting.clone() {
            for e in &effects[at..] {
                let wrote = match e {
                    Effect::Prompt { agent, generation, .. } | Effect::Interrupt { agent, generation, .. } | Effect::Answer { agent, generation, .. } => agent == &a && *generation == g,
                    _ => false,
                };
                if wrote {
                    self.book.violate(CLOSE_WHILE_STARTING, format!("{e:?} after {a}/{g}'s close was accepted while it was starting"));
                }
            }
        }
        self.seen = effects.len();
        let interrupted: HashSet<String> = effects.iter().filter_map(|e| if let Effect::Interrupt { action, .. } = e { Some(action.to_string()) } else { None }).collect();
        for (action, _, result, agent, generation) in f.n.orders() {
            if result.as_deref() == Some("Done(AlreadyEnded)") && interrupted.contains(&action.to_string()) {
                self.book.violate(STOP_TRUE, format!("the stop {action} of {agent}/{generation} interrupted its turn and was answered already_ended"));
            }
        }
        // I3: one effect per request.
        let mut per: HashMap<String, usize> = HashMap::new();
        for e in &effects {
            let key = match e {
                Effect::Spawn { agent, generation } => format!("spawn {agent}/{generation}"),
                Effect::Start { agent, generation } => format!("start {agent}/{generation}"),
                Effect::Close { agent, generation } => format!("close {agent}/{generation}"),
                Effect::Prompt { agent, generation, action, .. } => format!("{action} {agent}/{generation}"),
                Effect::Interrupt { action, .. } | Effect::Answer { action, .. } => action.to_string(),
                Effect::Signal { process } => format!("signal {}", process.pid),
            };
            *per.entry(key).or_default() += 1;
        }
        for (k, n) in per {
            if n > 1 {
                self.book.violate(if k.starts_with("spawn ") { ONE_SPAWN } else { ONCE }, format!("{k} had {n} effects"));
            }
        }
        for a in &rows {
            let key = (a.id.clone(), a.generation);
            let up = self.rt.up(&a.id);
            if up.iter().any(|g| *g != a.generation) {
                self.book.violate(ONE_GENERATION, format!("{} is at generation {} ({:?}) and {up:?} live", a.id, a.generation, a.state));
            }
            if a.fenced() && a.close_outcome.is_none() {
                self.fenced_at.entry(key.clone()).or_insert(published);
            }
            if a.state == AgentState::Stopped {
                self.known_dead.insert(key.clone());
                if up.contains(&a.generation) && !a.fenced() {
                    self.book.violate(NOT_KNOWN, format!("{}/{} is stopped while a process of it runs", a.id, a.generation));
                }
            }
            if matches!(a.state, AgentState::Idle | AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota) && self.known_dead.contains(&key) {
                self.book.violate(ROW_TRUE, format!("{}/{} is {:?} after it was known dead", a.id, a.generation, a.state));
            }
            let was = *self.turns.entry(key.clone()).or_insert(a.turn);
            if a.turn < was {
                self.book.violate(TURNS, format!("{}/{} went from turn {was} to {}", a.id, a.generation, a.turn));
            }
            self.turns.insert(key.clone(), was.max(a.turn));
            if let Some(p) = self.prev.get(&a.id) {
                // I6: idle, working or blocked only by a notice.
                let moved = (p.generation, p.state, p.turn) != (a.generation, a.state, a.turn);
                if moved && matches!(a.state, AgentState::Idle | AgentState::Working | AgentState::Blocked) && !self.heard.contains(&a.id) {
                    self.book.violate(ROW_TRUE, format!("{} became {:?} at turn {} with no notice applied", a.id, a.state, a.turn));
                }
                // I16: a claim only of a generation known dead with no close owed, or closed and
                // accounted for.
                // A handling may observe a lost row dead and claim in its pass, or account for a
                // close and claim: what must hold is that the old generation no longer runs and
                // its close, if one was owed, was accounted for.
                let close_left = p.close_owed() && !(a.closed_generation == Some(p.generation) && a.close_outcome.is_some());
                let lost_alive = p.state == AgentState::Lost && up.contains(&p.generation);
                if a.generation > p.generation && (close_left || lost_alive) {
                    self.book.violate(NO_CLAIM, format!("{} claimed generation {} while {:?} with close owed {}, generation {} up {}", a.id, a.generation, p.state, p.close_owed(), p.generation, lost_alive));
                }
            }
            // I6, quiet: everything the sidecar said is applied.
            let bound = self.d.consumer.bound(&a.id);
            let queue_empty = bound.is_none_or(|(c, _)| self.d.conns.get(&c).is_none_or(VecDeque::is_empty) && !self.d.queue.holds(c));
            let conn = self.rt.conn(&a.id, a.generation);
            if bound.is_some_and(|(c, g)| Some(c) == conn && g == a.generation) && queue_empty && self.rt.pending(&a.id, a.generation).0 == 0 && self.rt.harness_up(&a.id, a.generation) && a.state != AgentState::WaitingQuota {
                let running = self.rt.running(&a.id, a.generation).is_some();
                let open = self.rt.open_request(&a.id, a.generation);
                let want = if open { AgentState::Blocked } else if running { AgentState::Working } else { AgentState::Idle };
                let turn = self.rt.turn(&a.id, a.generation).unwrap_or(0);
                if a.state != AgentState::Starting && (a.state, a.turn) != (want, turn) {
                    self.book.violate(ROW_TRUE, format!("{}/{} is {:?} at turn {} once all is applied; its harness is {want:?} at turn {turn}", a.id, a.generation, a.state, a.turn));
                }
            }
        }
        self.prev = rows.iter().map(|a| (a.id.clone(), a.clone())).collect();
        // I17: a receipt, once final, only ever becomes confirmed, on evidence, from a
        // possibly given end (inputs.md 1.2, 1.4); `not_issued` means nothing was given.
        let written: HashSet<String> = effects.iter().filter_map(|e| if let Effect::Prompt { action, .. } = e { Some(action.to_string()) } else { None }).collect();
        for id in self.posted.clone() {
            let Some(m) = f.message(&id) else { continue };
            let Some(rc) = m.receipt.clone() else { continue };
            if let Some(was) = self.receipts.get(&id)
                && !in_progress(was)
                && was != &rc
            {
                let from_doubt = matches!(was.reason, Some(Reason::NoEcho | Reason::AgentGone));
                let settled = was.progress == Progress::Confirmed && ((was.outcome == Some(Outcome::Ended) && rc.outcome == Some(Outcome::Answered)) || was.outcome == Some(Outcome::Handed));
                let promoted = rc.progress == Progress::Confirmed && (from_doubt || settled);
                if !promoted {
                    self.book.violate(ONE_OUTCOME, format!("message {id} went from {was:?} to {rc:?}"));
                }
            }
            if rc.reason == Some(Reason::NotIssued)
                && let Some(r) = &m.recipient
                && written.contains(&agents::ActionId::delivery(&DeliveryKey { message: id.clone(), recipient: r.clone() }).to_string())
            {
                self.book.violate(ONE_OUTCOME, format!("message {id} ended not_issued and was written to the harness"));
            }
            self.receipts.insert(id, rc);
        }
        if !end {
            return;
        }
        for (a, g) in self.closed_starting.keys() {
            if let Some(r) = rows.iter().find(|r| &r.id == a && r.generation == *g)
                && !(r.state == AgentState::Closed && r.accounted())
            {
                self.book.violate(CLOSE_WHILE_STARTING, format!("{a}/{g} was closed while starting and is {:?} at the end", r.state));
            }
        }
        for a in &rows {
            let stopped = f.stopped(a);
            let up = self.rt.up(&a.id);
            if a.fenced() && (a.close_outcome.is_none() || a.state != AgentState::Closed || !up.is_empty()) {
                self.book.violate(SETTLES, format!("{}: the close of generation {} is owed at the end ({:?}, outcome {:?}, up {up:?})", a.id, a.generation, a.state, a.close_outcome));
            }
            if stopped && a.state != AgentState::Closed {
                self.book.violate(STOPPED_TEAM, format!("{} of a stopped team is {:?} at the end", a.id, a.state));
            }
            if a.state == AgentState::Starting {
                self.book.violate(SETTLES, format!("{} is still starting at the end", a.id));
            }
            if (a.state.running() || a.state == AgentState::Lost) && !up.contains(&a.generation) {
                self.book.violate(ROW_TRUE, format!("{}/{} is {:?} at the end and not up", a.id, a.generation, a.state));
            }
            if a.state == AgentState::Lost {
                self.book.violate(SETTLES, format!("{}/{} is lost at the end", a.id, a.generation));
            }
            if self.user_closed.contains(&a.id) && a.state != AgentState::Closed {
                self.book.violate(USER_CLOSE, format!("{} was closed by the user and is {:?} at the end", a.id, a.state));
            }
            // A teamlead of a live team, not closed by the user and whose start did not fail,
            // runs; and a manager the user did not close runs.
            let team = f.team_of(a);
            if a.role == Role::Teamlead
                && let Some(t) = &team
                && t.lead.as_ref() == Some(&a.id)
                && matches!(t.state, TeamState::Working | TeamState::Starting)
                && t.fail_reason.is_none()
                && !self.user_closed.contains(&a.id)
                && a.start_error.is_none()
                && !a.state.running()
            {
                self.book.violate(USER_CLOSE, format!("teamlead {} of a {:?} team is {:?} at the end (closed by {:?})", a.id, t.state, a.state, a.closed_by));
            }
            if a.role == Role::Manager && !self.user_closed.contains(&a.id) && a.start_error.is_none() && !a.state.running() {
                self.book.violate(USER_CLOSE, format!("the manager {} is {:?} at the end and the user did not close it", a.id, a.state));
            }
        }
        for d in f.in_progress() {
            self.book.violate(SETTLES, format!("delivery {:?} still in progress at the end: {:?}", d.key, d.receipt));
        }
        // A stop owed to a generation that runs is published and answered. One of a generation
        // known dead, or closed, is `inputs`' to end from the agent's file (X7, its slice).
        for (action, state, _, agent, generation) in f.n.orders() {
            let live = rows.iter().any(|r| r.id == agent && r.generation == generation && r.state.running());
            if state == "accepted" && live {
                self.book.violate(SETTLES, format!("the stop {action} is still owed at the end"));
            }
        }
        // The ledger: every message the test wrote to an agent ran to a fitting end.
        for id in self.posted.clone() {
            let Some(m) = f.message(&id) else { continue };
            let lead = |i: &IntentId| f.team(i).and_then(|t| t.lead);
            let to = match (&m.recipient, &m.place.channel) {
                (Some(Recipient::Agent(a)), _) => Some(a.clone()),
                (Some(Recipient::Teamlead), Channel::Intent(i)) => lead(i),
                _ => None,
            };
            let row = to.as_ref().and_then(|a| rows.iter().find(|r| &r.id == a));
            let fit = |r: &Agent| r.state.running() && !r.fenced() && f.team_of(r).is_some_and(|t| t.state != TeamState::Stopped);
            match (&m.receipt, row) {
                (None, Some(r)) if fit(r) => self.book.violate(SETTLES, format!("message {id} to {} was never taken up though it is {:?}", r.id, r.state)),
                (Some(rc), Some(r)) if matches!(rc.reason, Some(Reason::NotIssued | Reason::AgentGone)) => {
                    let gone = rc.target.as_ref().is_none_or(|(_, g)| *g != r.generation) || !fit(r);
                    if !gone {
                        self.book.violate(SETTLES, format!("message {id} ended {:?} though {}/{} is {:?} and may read it", rc.reason, r.id, r.generation, r.state));
                    }
                }
                _ => {}
            }
        }
    }
}

fn seeds() -> std::ops::Range<u64> {
    match std::env::var("AGENTS_SEEDS").ok().and_then(|s| s.split_once("..").map(|(a, b)| (a.parse().ok(), b.parse().ok()))) {
        Some((Some(a), Some(b))) => a..b,
        _ => 1..41,
    }
}

/// The page of a seed: mostly a few inputs, sometimes the module's own.
fn page(seed: u64) -> u32 {
    let mut r = Rng(seed ^ 0x9a6e);
    [1, 2, 3, 4, 1, 2, MOST_PER_PAGE][r.below(7)]
}

fn steps() -> usize {
    std::env::var("AGENTS_STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(260)
}

fn one(seed: u64) -> Vec<String> {
    let f = Fix::new();
    let rt = StandIn::new();
    // Most seeds have another writer commit between two units now and then.
    let between_state = Arc::new(Mutex::new(Between { armed: false, rng: Rng(seed ^ 0xb7ee), chance: [0, 1, 3, 6][Rng(seed ^ 0x51).below(4)], fired: 0, targets: Vec::new(), posted: Vec::new(), n: 0 }));
    {
        let h = Arc::clone(&between_state);
        let (b, chat, stand) = (f.n.b, f.n.chat, f.n.stand);
        let secret = workriver::access::standing(b, &f.n.me, workriver::access::Standing::User).unwrap().expose().to_string();
        b.before_unit(move || between(&h, b, chat, stand, &secret));
    }
    let mut run = Run {
        f: &f,
        rt: &rt,
        d: Daemon::default(),
        rng: Rng(seed),
        book: Book::default(),
        tasks: 0,
        probes: 0,
        user_closed: HashSet::new(),
        known_dead: HashSet::new(),
        turns: HashMap::new(),
        fenced_at: HashMap::new(),
        prev: HashMap::new(),
        heard: HashSet::new(),
        seen: 0,
        stopped_at_start: HashSet::new(),
        rows_at_start: HashMap::new(),
        posted: Vec::new(),
        receipts: HashMap::new(),
        stats: BTreeMap::new(),
        silenced: Vec::new(),
        published_on: HashMap::new(),
        publications: 0,
        conn_agent: HashMap::new(),
        weights: weights(seed),
        harness_w: focus(seed, 0x4a55, &HARNESS),
        starting_at_restart: HashSet::new(),
        closed_starting: HashMap::new(),
        fault_w: focus(seed, 0xfa17, &FAULTS),
        made: Vec::new(),
        page: page(seed),
        passed: false,
        between: Arc::clone(&between_state),
    };
    // Half the seeds play a harness that deduplicates prompts by their id.
    if seed.is_multiple_of(2) {
        rt.dedupes_prompts(true);
    }
    // The daemon starts; the manager (X12, in its first pass) and the teams come up the
    // ordinary way.
    run.begin();
    run.restart(false);
    let started = (|| {
        let w = f.work();
        for i in w.teams_to_start()? {
            w.start_team(&Caller::workriver(), &i)?;
        }
        Ok::<_, Error>(())
    })();
    if let Err(e) = started {
        run.book.violate(REACTION_FAILS, format!("the start: {e}"));
    }
    run.committed();
    run.quiet(false);
    run.check(false);
    for _ in 0..steps() {
        run.step();
        if !run.book.violations.is_empty() {
            break;
        }
    }
    if std::env::var("AGENTS_STATS").is_ok() {
        let rows: Vec<String> = f.all().iter().map(|a| format!("{:?}/{}:{:?}{}{}", a.role, a.generation, a.state, if run.d.consumer.bound(&a.id).is_some() { " bound" } else { "" }, if rt.alive(&a.id, a.generation) { " alive" } else { "" })).collect();
        eprintln!("seed {seed} before settling: {rows:?}");
    }
    if run.book.violations.is_empty() {
        run.settle();
    }
    if std::env::var("AGENTS_STATS").is_ok() {
        eprintln!("seed {seed}: {:?}", run.stats);
    }
    let b = run.book;
    if b.violations.is_empty() {
        return Vec::new();
    }
    let keep = std::env::var("AGENTS_LOG").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    let tail: Vec<String> = b.log.iter().rev().take(keep).rev().cloned().collect();
    vec![format!("seed {seed}: {}\n  last steps:\n    {}", b.violations.join("\n  "), tail.join("\n    "))]
}

#[test]
fn the_invariants_hold_under_random_interleavings() {
    let mut failed = Vec::new();
    for seed in seeds() {
        failed.extend(one(seed));
    }
    assert!(failed.is_empty(), "{} seeds broke an invariant:\n{}", failed.len(), failed.join("\n\n"));
}

