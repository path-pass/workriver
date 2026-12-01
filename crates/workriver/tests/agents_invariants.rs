//! `agents` under random interleavings, checked against invariants stated once (runtime.md
//! section 12). A small deterministic generator (fixed seeds, no dependency) drives the
//! module's outward functions and reactions over the real SQLite backend and the stand-in
//! runtime: a manager and two teams of a teamlead and up to two workers; overlapping runs of
//! every reaction, each paused at its runtime calls while others run to the end; the user's,
//! the teamlead's and workriver's commands at any point; every fault the stand-in offers at any
//! effect; notices late, twice and out of order; and daemon restarts, the stand-in's processes
//! living on. After every step the invariants are checked; at the end everything settles (the
//! runtime reachable, every notice given, every reaction run until nothing changes) and the
//! end invariants are checked.
//!
//! Scheduling is cooperative: every runtime call parks its thread, and only the controller
//! lets one go, so one thread runs at a time. A step a thread waits for another's turn on an
//! agent is counted by [`Steps::waiting`].
//!
//! `AGENTS_SEEDS=a..b` runs those seeds; `AGENTS_STEPS=n` the steps of each; `AGENTS_LOG=n`
//! shows the last n steps of a failed seed; `AGENTS_IGNORE=I2,…` leaves those invariants
//! uncounted; `AGENTS_STATS=1` prints how often each kind of step ran, and the probes.

mod node;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime};

use node::world::model;
use node::{A, Calling, Node};
use workriver::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient};
use workriver::access::{self, Caller, Connection, Error};
use workriver::agents::stand_in::{Effect, Fault, StandIn};
use workriver::agents::{self, *};
use workriver::ids::{AgentId, IntentId, MessageId, ProjectId};
use workriver::inputs::Counter;
use workriver::projects::{self, Approvals, Here, NewProject};
use workriver::work::{self, Kind, NewIntent, NewTask, TeamState, Work};
use workriver_chat::{AuthorTurn, Posts, Routing};
use workriver_store::Sqlite;
use workriver_unit::{Backend, Side};

// --- the invariants, stated once ---

/// What must hold after every step, and at the end. Each is a sentence of runtime.md 12 or
/// of the case it comes from; a violation names it.
const NO_SECOND_TURN: &str = "I1 no prompt is written to an agent that runs a turn";
const NO_PROMPT_AFTER_FENCE: &str = "I2 no prompt is written once a close is accepted or the team is stopped";
const ONCE: &str = "I3 every effect owed happens exactly once";
const NOBODY_ASKED: &str = "I4 no effect happens that nobody asked for (a healthy agent is never closed)";
const ONE_GENERATION: &str = "I5 at most one generation of an agent is alive";
const ROW_TRUE: &str = "I6 the row never says idle while the runtime runs a turn of its generation, nor working once every notice of the turn's end is given, nor running once known dead";
const STOPPED_TEAM: &str = "I7 a stopped team gets no spawn and no turn";
const USER_CLOSE: &str = "I8 what the user closed stays closed until the user starts it; the user's start or close is never lost";
const NOT_KNOWN: &str = "I9 nothing irreversible on 'not known': no row stopped and no generation left while its process runs";
const SETTLES: &str = "I10 once things settle nothing stays in doubt, and every delivery owed ran";
const TURNS: &str = "I12 a generation's turn never goes down";
const DEADLINES: &str = "I13 what a step leaves in doubt keeps a deadline for its agent";
const REACTION_FAILS: &str = "I11 a reaction does not fail";
const ORDER: &str = "I14 inputs written in P are taken in ord across agents: a later one never goes before an earlier one to another recipient that can take it";
const STOP_REACHES: &str = "I15 a stop of the turn the row names, which may still run and has no close accepted, reaches the harness";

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

// --- cooperative scheduling ---

thread_local! {
    /// This thread's number and its daemon's epoch; 0 is the controller, which never parks.
    static ME: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

/// A thread of a daemon that died: it unwinds at its next park, writing nothing more.
struct Killed;

#[derive(Default)]
struct G {
    parked: HashMap<usize, Park>,
    go: HashSet<usize>,
    live: HashSet<usize>,
    dead_epochs: HashSet<usize>,
    next: usize,
}

#[derive(Clone, Debug)]
struct Park {
    what: String,
    /// It waits before a command with an effect: a fault may be armed for it.
    effect: bool,
    epoch: usize,
}

#[derive(Default)]
struct Gate {
    g: Mutex<G>,
    cv: Condvar,
}

impl Gate {
    fn lock(&self) -> std::sync::MutexGuard<'_, G> {
        self.g.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Parks the calling thread until the controller lets it go.
    fn park(&self, what: String, effect: bool) {
        let (id, epoch) = ME.get();
        if id == 0 {
            return;
        }
        let mut g = self.lock();
        g.parked.insert(id, Park { what, effect, epoch });
        self.cv.notify_all();
        loop {
            if g.dead_epochs.contains(&epoch) {
                g.parked.remove(&id);
                drop(g);
                resume_unwind(Box::new(Killed));
            }
            if g.go.remove(&id) {
                return;
            }
            g = self.cv.wait(g).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    fn resume(&self, id: usize) {
        let mut g = self.lock();
        g.parked.remove(&id);
        g.go.insert(id);
        self.cv.notify_all();
    }

    fn parked(&self) -> Vec<(usize, Park)> {
        let mut v: Vec<(usize, Park)> = self.lock().parked.iter().map(|(k, p)| (*k, p.clone())).collect();
        v.sort_by_key(|(k, _)| *k);
        v
    }

    /// Waits until every live thread is parked, waits for an agent's turn, or has ended.
    fn quiet(&self, waiting: &dyn Fn() -> usize) {
        let start = std::time::Instant::now();
        loop {
            {
                let g = self.lock();
                if g.parked.len() + waiting() >= g.live.len() {
                    return;
                }
                let _ = self.cv.wait_timeout(g, Duration::from_millis(1)).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            assert!(start.elapsed() < Duration::from_secs(60), "the threads never became quiet: {:?}", self.parked());
        }
    }

    fn kill_epoch(&self, epoch: usize) {
        self.lock().dead_epochs.insert(epoch);
        self.cv.notify_all();
    }

    fn live(&self) -> usize {
        self.lock().live.len()
    }
}

// --- the world ---

/// One machine that is the page machine and its own team's machine: a project, its manager
/// started by X12, two intents delegated here.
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

    fn all(&self) -> Vec<Agent> {
        let b = self.n.b;
        let all = b.read(|v| {
            let mut out = Vec::new();
            for i in &self.intents {
                for f in agents::facts_of(b, v, i)? {
                    out.extend(agents::agent(b, v, &f.agent.id)?);
                }
            }
            Ok::<_, workriver_unit::Fault>(out)
        })
        .unwrap()
        .into_iter()
        .chain(self.manager())
        .collect::<Vec<_>>();
        // A stable order for the generator to pick from: rows made in the same millisecond are
        // ordered by their ids' random part in the store.
        let at = |a: &Agent| a.intent.as_ref().and_then(|i| self.intents.iter().position(|x| x == i)).map_or(0, |p| p + 1);
        let role = |a: &Agent| a.role as u8;
        let mut all = all;
        all.sort_by(|x, y| (at(x), role(x), &x.name).cmp(&(at(y), role(y), &y.name)));
        all
    }

    fn manager(&self) -> Option<Agent> {
        let b = self.n.b;
        let m = b.read(|v| agents::list_agents(b, v, &self.user, &self.project, None, None, 200)).unwrap();
        m.into_iter().find(|a| a.role == workriver::access::Role::Manager)
    }

    fn team(&self, intent: &IntentId) -> Option<work::Team> {
        self.n.b.read(|v| work::team(self.n.b, v, intent, &self.n.me)).unwrap()
    }

    fn team_of(&self, a: &Agent) -> Option<work::Team> {
        a.intent.as_ref().and_then(|i| self.team(i))
    }

    /// The agent's own caller, with the token its present generation was given.
    fn caller(&self, rt: &StandIn, a: &AgentId) -> Option<Calling> {
        let row = self.row(a)?;
        let token = rt.agent_token(a, row.generation)?;
        Some(Caller::new(access::authenticate(self.n.b, &token).ok()?, Connection::default(), self.n.stand))
    }

    fn sidecar(&self, rt: &StandIn, a: &AgentId, generation: u32) -> Option<Calling> {
        let token = rt.sidecar_token(a, generation)?;
        Some(Caller::new(access::authenticate(self.n.b, &token).ok()?, Connection { on_hello: true, peer: None }, self.n.stand))
    }

    /// The user posts in the intent's channel to `to`.
    fn user_post(&self, intent: &IntentId, to: Recipient, text: &str) -> Result<MessageId, Error> {
        let n = &self.n;
        let place = Place::main(Channel::Intent(intent.clone()));
        n.b.write(&Side::Project, |u| {
            let view = Sqlite::view(u);
            let p = self.user.principal(view)?;
            let by = access_chat::scope(n.b, view, &p)?;
            let team = work::team_of(n.b, view, intent)?;
            let named = match &to {
                Recipient::Agent(id) => agents::agent(n.b, view, id)?.map(|a| agents::reference(&a)),
                _ => None,
            };
            let mut routing: Routing = access_chat::routing(&by, &place, Some(&to), &PlaceFacts { team }, named.as_ref())?;
            routing.ord = Some(n.stand.next_ord(u)?);
            Ok::<_, Error>(n.chat.post(u, &by, place.clone(), text, routing, AuthorTurn(None), None)?)
        })
    }

    /// Whether chat has a message waiting for `a`, as chat orders them (its `next_for`).
    fn waiting_for(&self, a: &Agent) -> bool {
        let n = &self.n;
        n.b.read(|v| {
            let blind = work::blind_task(n.b, v, &a.id)?;
            let scope = access_chat::scope_of(n.b, v, &agents::reference(a), blind.as_ref())?;
            Ok::<_, Error>(n.chat.next_for(v, &scope, workriver_chat::Inputs::Open)?.is_some())
        })
        .unwrap_or(true)
    }

    /// The user voids a message not yet taken up.
    fn user_void(&self, id: &MessageId) -> Result<(), Error> {
        let n = &self.n;
        n.b.write(&Side::Project, |u| {
            let scope = access_chat::scope(n.b, Sqlite::view(u), &self.user.principal(Sqlite::view(u))?)?;
            Ok::<_, Error>(n.chat.request_void(u, &scope, id.clone())?)
        })
    }

    /// A message as the user reads it, with its receipt.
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

    /// Every delivery in progress, on both sides.
    fn in_progress(&self) -> Vec<workriver_chat::InProgress> {
        let n = &self.n;
        let mut out = n.b.read(|v| n.chat.in_progress(v, &Side::Machine(n.me.clone()))).unwrap();
        out.extend(n.b.read(|v| n.chat.in_progress(v, &Side::Project)).unwrap());
        out
    }
}

fn det(name: &str) -> Detected {
    Detected { harness: name.into(), path: format!("/usr/local/bin/{name}"), version: Some("1.0".into()), models: None }
}

// --- what the controller knows ---

#[derive(Default)]
struct Book {
    violations: Vec<String>,
    /// Agents the user closed and has not started again.
    user_closed: HashSet<AgentId>,
    /// Generations observed known dead.
    known_dead: HashSet<(AgentId, u32)>,
    /// The highest turn seen of each generation.
    turns: HashMap<(AgentId, u32), u32>,
    /// Every message to an agent the test wrote: each is owed a delivery, kept here and not
    /// read back from the module's own list of what is in progress.
    posted: Vec<MessageId>,
    /// Messages whose end was judged.
    ended: HashSet<MessageId>,
    /// What a thread's runtime call left in doubt, to be judged when that thread next
    /// reaches the runtime or ends: (thread, agent, what).
    doubts: Vec<(usize, AgentId, Doubt)>,
    /// How many `ask_again` passes run now: one has taken deadlines and is asking for them,
    /// so a doubt is judged only when none runs.
    asking: usize,
    /// Effects per action, counted when the stand-in counted one.
    effects: HashMap<String, usize>,
    log: Vec<String>,
}

impl Book {
    fn violate(&mut self, which: &str, detail: String) {
        // `AGENTS_IGNORE=I2,I13` leaves those uncounted: to see what else a build breaks when
        // one invariant breaks first in every seed.
        let ignored = std::env::var("AGENTS_IGNORE").unwrap_or_default();
        if ignored.split(',').any(|i| !i.is_empty() && which.starts_with(&format!("{i} "))) {
            return;
        }
        if self.violations.len() < 20 {
            self.violations.push(format!("{which}: {detail}"));
        }
    }
}

/// What a runtime call left in doubt.
#[derive(Clone, Debug)]
enum Doubt {
    Spawn(u32),
    Close(u32),
    Delivery(workriver_chat::DeliveryKey),
    Other,
}

/// The runtime as `agents` sees it: the stand-in, with every call a place to park, and every
/// effect checked against what held when the call arrived (after the last unit before it).
struct Sched<'a> {
    rt: &'a StandIn,
    gate: &'a Gate,
    f: &'a Fix,
    book: &'a Mutex<Book>,
    daemons: &'a [Daemon],
}

/// What held when a command with an effect arrived.
struct Arrival {
    row: Option<Agent>,
    team_stopped: bool,
    user_closed: bool,
}

impl Sched<'_> {
    /// A runtime call of this thread left `what` of `agent` in doubt.
    fn doubted(&self, agent: &AgentId, what: Doubt) {
        let (id, _) = ME.get();
        if id != 0 {
            self.book.lock().unwrap().doubts.push((id, agent.clone(), what));
        }
    }

    /// This thread's earlier doubts, judged now that the module went on: each keeps a
    /// deadline for its agent, unless it was settled meanwhile.
    fn judge_doubts(&self) {
        let (id, epoch) = ME.get();
        // A dead daemon's deadlines are gone with it; the next one asks at its start.
        if id == 0 || self.gate.lock().dead_epochs.contains(&epoch) {
            return;
        }
        let mine: Vec<(usize, AgentId, Doubt)> = {
            let mut b = self.book.lock().unwrap();
            if b.asking > 0 {
                return;
            }
            let (mine, rest) = std::mem::take(&mut b.doubts).into_iter().partition(|(t, _, _)| *t == id);
            b.doubts = rest;
            mine
        };
        for (_, agent, what) in mine {
            if due_for(&self.daemons[epoch], &agent).is_some() {
                continue;
            }
            let row = self.f.row(&agent);
            let settled = match &what {
                Doubt::Spawn(g) => row.as_ref().is_none_or(|r| !(r.state == AgentState::Starting && r.generation == *g)),
                Doubt::Close(g) => row.as_ref().is_none_or(|r| r.generation != *g || !r.close_owed()),
                Doubt::Delivery(key) => !self.f.in_progress().iter().any(|d| &d.key == key),
                Doubt::Other => false,
            };
            if !settled {
                self.book.lock().unwrap().violate(DEADLINES, format!("{agent}: {what:?} was left in doubt with no deadline"));
            }
        }
    }

    fn arrive(&self, a: &AgentId) -> Arrival {
        let row = self.f.row(a);
        let team_stopped = row.as_ref().and_then(|r| self.f.team_of(r)).is_some_and(|t| t.state == TeamState::Stopped);
        let user_closed = self.book.lock().unwrap().user_closed.contains(a);
        Arrival { row, team_stopped, user_closed }
    }

    fn effects(&self) -> usize {
        self.rt.effects().len()
    }

    fn new_effects(&self, before: usize) -> Vec<Effect> {
        self.rt.effects()[before..].to_vec()
    }

    fn count(&self, action: &ActionId, n: usize) {
        if n > 0 {
            let mut b = self.book.lock().unwrap();
            let c = b.effects.entry(action.to_string()).or_default();
            *c += n;
            if *c > 1 {
                let c = *c;
                b.violate(ONCE, format!("{action} had {c} effects"));
            }
        }
    }
}

// The adapter to the module's API: the one part that follows its signatures.
#[path = "agents_invariants/api.rs"]
mod api;
use api::*;

impl Sched<'_> {
    fn on_spawn(&self, agent: &AgentId, generation: u32, at: &Arrival, before: usize) {
        let made = self.new_effects(before).iter().any(|e| matches!(e, Effect::Spawn { .. }));
        if !made {
            return;
        }
        let mut b = self.book.lock().unwrap();
        if at.team_stopped {
            b.violate(STOPPED_TEAM, format!("spawn of {agent}/{generation} after its team stopped"));
        }
        if at.user_closed {
            b.violate(USER_CLOSE, format!("spawn of {agent}/{generation} which the user closed"));
        }
        if let Some(r) = &at.row
            && (r.generation != generation || r.fenced())
        {
            b.violate(NOBODY_ASKED, format!("spawn of {agent}/{generation} with the row at {}/{:?} fenced {}", r.generation, r.state, r.fenced()));
        }
    }

    /// `at` is what held when the call arrived, after the module's last unit before it; `now`
    /// what holds at the write itself. runtime.md 12.1 item 2 and 12.5: the fence committed
    /// and a prompt's write beginning are ordered; **a prompt written after its agent's fence
    /// is committed is always a violation**, whatever the row said before. A team stopped
    /// before the call left is one too; a team stopped while it was out is a stop accepted
    /// after the write began: X2's fence of that agent comes after it and closes the turn.
    fn on_prompt(&self, agent: &AgentId, generation: u32, at: &Arrival, now: &Arrival, running: Option<u32>, before: usize) {
        let made = self.new_effects(before).iter().any(|e| matches!(e, Effect::Prompt { .. }));
        if !made {
            return;
        }
        let mut b = self.book.lock().unwrap();
        if let Some(t) = running {
            b.violate(NO_SECOND_TURN, format!("prompt to {agent}/{generation} while its turn {t} runs"));
        }
        let fenced = |a: &Arrival| a.row.as_ref().is_some_and(|r| r.closed_generation == Some(generation));
        if at.team_stopped {
            b.violate(STOPPED_TEAM, format!("prompt to {agent}/{generation} after its team stopped"));
        }
        if fenced(at) || fenced(now) {
            b.violate(NO_PROMPT_AFTER_FENCE, format!("prompt to {agent}/{generation} after its close was accepted (at the call: {}, at the write: {})", fenced(at), fenced(now)));
        }
    }

    fn on_close(&self, agent: &AgentId, generation: u32, at: &Arrival, before: usize) {
        let ended = self.new_effects(before).iter().any(|e| matches!(e, Effect::Close { .. }));
        if !ended {
            return;
        }
        let Some(r) = &at.row else { return };
        let asked = r.closed_generation == Some(generation) || r.generation > generation;
        if !asked {
            self.book.lock().unwrap().violate(NOBODY_ASKED, format!("close of healthy {agent}/{generation}: row {:?}, generation {}, no close accepted", r.state, r.generation));
        }
    }
}

// --- the controller ---

/// The reactions and the one command that calls the runtime, weighted toward those that act.
const PASSES: &[&str] = &[
    "launch", "launch", "launch", "closes", "closes", "hand_over", "hand_over", "hand_over", "reconcile", "reconcile", "check", "recover", "managers", "x1", "x2", "x2", "remind",
    "stop_turn", "ask_again",
];

struct Run<'s, 'e> {
    s: &'s std::thread::Scope<'s, 'e>,
    f: &'e Fix,
    rt: &'e StandIn,
    gate: &'e Gate,
    book: &'e Mutex<Book>,
    sched: &'e Sched<'e>,
    daemons: &'e [Daemon],
    epoch: usize,
    rng: Rng,
    /// Notices taken from the stand-in and not given yet, and some given once kept to give again.
    held: Vec<(AgentId, u32, Notice)>,
    tasks: usize,
    /// Set by `agents`' change notice.
    changed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Whether the runtime answers now.
    reachable: bool,
    /// Notices given, newest last: some are given again, late.
    given: Vec<(AgentId, u32, Notice)>,
    /// Rows a repeated state notice moved within its own turn, (agent, generation, turn): a
    /// repeat within one turn is told only by its position in the sidecar's log, which N2 adds
    /// (runtime.md 12.3, last item). Such a row may say working after that turn ended.
    repeated: HashSet<(AgentId, u32, u32)>,
    /// The probes' messages, numbered.
    probes: usize,
}

impl<'s, 'e> Run<'s, 'e>
where
    'e: 's,
{
    fn note(&mut self, s: String) {
        if s.starts_with("probe") && std::env::var("AGENTS_STATS").is_ok() {
            eprintln!("  {s}");
        }
        self.book.lock().unwrap().log.push(s);
    }

    fn quiet(&self) {
        let d = &self.daemons[self.epoch];
        self.gate.quiet(&|| d.waiting());
    }

    /// Runs `pass` in a thread of the present daemon.
    fn start(&mut self, pass: &'static str) {
        let seed = self.rng.next();
        self.start_job(pass.to_string(), move |ag, f, rt, sched| run_pass(pass, ag, f, rt, sched, seed));
    }

    /// Runs `job` in a thread of the present daemon, with that daemon's `agents`. A command
    /// that waits for an agent's step (a close) runs here, never on the controller.
    fn start_job(&mut self, label: String, job: impl FnOnce(&Agents<'_, Sqlite>, &Fix, &StandIn, &Sched<'_>) -> Result<(), Error> + Send + 'e) {
        let id = {
            let mut g = self.gate.lock();
            g.next += 1;
            let id = g.next;
            g.live.insert(id);
            id
        };
        let epoch = self.epoch;
        let (f, rt, gate, book, sched, daemon) = (self.f, self.rt, self.gate, self.book, self.sched, &self.daemons[epoch]);
        self.note(format!("start #{id} {label} (daemon {epoch})"));
        self.s.spawn(move || {
            ME.set((id, epoch));
            let out = catch_unwind(AssertUnwindSafe(|| {
                let ag = daemon.agents(f, sched);
                let r = job(&ag, f, rt, sched);
                sched.judge_doubts();
                r
            }));
            match out {
                Ok(Ok(())) => {}
                Ok(Err(e)) => book.lock().unwrap().violate(REACTION_FAILS, format!("{label}: {e}")),
                Err(p) if p.is::<Killed>() => {}
                Err(p) => {
                    let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                    book.lock().unwrap().violate(REACTION_FAILS, format!("{label} panicked: {why}"));
                }
            }
            let mut g = gate.lock();
            g.live.remove(&id);
            gate.cv.notify_all();
        });
        self.quiet();
    }

    /// The user closes `a` at `generation`, in a thread: the close takes the agent's step.
    /// Only a close that took counts: one of an agent already closed changes nothing
    /// (inputs.md 2.4), and a start request of the user's made before it stands.
    fn user_closes(&mut self, a: &AgentId, generation: u32, role: workriver::access::Role) {
        let (a, book) = (a.clone(), self.book);
        self.start_job(format!("the user closes {a}/{generation} ({role:?})"), move |ag, f, _, _| {
            let r = user_close(ag, f, &a, generation);
            book.lock().unwrap().log.push(format!("the user closed {a}/{generation}: {r:?}"));
            if is_fenced(&r) && f.row(&a).is_some_and(|r| r.closed_by == Some(By::Human) && r.closed_generation == Some(generation)) {
                book.lock().unwrap().user_closed.insert(a.clone());
            }
            r.map(drop)
        });
    }

    fn resume_one(&mut self, with_faults: bool) {
        let parked = self.gate.parked();
        let Some((id, park)) = self.rng.pick(&parked) else { return };
        if park.epoch != self.epoch {
            return;
        }
        // The windows the reviews name: between a prompt's decision and its write, and during
        // a liveness call; there something happens to the agent more often.
        let window = (park.what.starts_with("prompt ") && !park.what.ends_with("returns")) || park.what.starts_with("live ");
        if with_faults && self.rng.chance(if window { 60 } else { 35 }) {
            self.race(&park.what, window);
        }
        if with_faults && park.effect && self.rng.chance(if window { 50 } else { 35 }) {
            let fault = self.rng.pick(&[Fault::DieBeforeMark, Fault::DieAfterMark, Fault::DieAfterWrite, Fault::DieAfterOutcome, Fault::LoseConfirmation]).unwrap();
            self.rt.fail_next(fault);
            self.note(format!("resume #{id} at {} with {fault:?}", park.what));
        } else {
            self.note(format!("resume #{id} at {}", park.what));
        }
        self.gate.resume(id);
        self.quiet();
        // A fault the call did not meet does not wait for another.
        self.rt.clear_fault();
    }

    /// Before a parked call goes on, something happens to the agent it is about.
    fn race(&mut self, what: &str, window: bool) {
        let f = self.f;
        let Some(a) = f.all().into_iter().find(|a| what.contains(a.id.as_str())) else { return };
        let pick = if window && self.rng.chance(60) { self.rng.pick(&[0, 2, 8, 8, 10, 10]).unwrap() } else { self.rng.below(11) };
        self.happen(&a, pick);
    }

    /// Something of kind `pick` happens to `a` (see [`Run::race`]).
    fn happen(&mut self, a: &Agent, pick: usize) {
        let f = self.f;
        match pick {
            // A notice of it given before is given again, late: mostly a repeat of what it said
            // last (its turn's state), sometimes an older one.
            8 | 9 => {
                let mut old: Vec<(AgentId, u32, Notice)> = self.given.iter().filter(|(x, _, _)| x == &a.id).cloned().collect();
                if self.rng.chance(70) {
                    // One of the last two things it said of its state: a genuine notice, repeated.
                    let states: Vec<(AgentId, u32, Notice)> = old.iter().filter(|(_, _, n)| matches!(n, Notice::State { .. })).cloned().collect();
                    if !states.is_empty() {
                        old = states[states.len().saturating_sub(2)..].to_vec();
                    }
                }
                if let Some((x, g, n)) = self.rng.pick(&old) {
                    self.note(format!("race: a notice of {x}/{g} again"));
                    self.give(&x, g, &n);
                }
            }
            // Its harness ends its turn, and what its sidecar says is recorded meanwhile.
            10 => {
                for g in self.rt.up(&a.id) {
                    if let Some(t) = self.rt.end_turn(&a.id, g, How::Finished, None, Posts::Unknown) {
                        self.note(format!("race: {}/{g} ends turn {t}", a.id));
                    }
                }
                let (mine, rest): (Vec<_>, Vec<_>) = self.rt.take_notices().into_iter().chain(std::mem::take(&mut self.held)).partition(|(x, _, _)| x == &a.id);
                self.held = rest;
                for (x, g, n) in mine {
                    self.give(&x, g, &n);
                }
            }
            // Its sidecar reconnects and what it says is recorded before the step goes on.
            6 | 7 => {
                self.note(format!("race: {} reconnects", a.id));
                set_unreachable(self.rt, false);
                self.reachable = true;
                for g in self.rt.up(&a.id) {
                    self.rt.reconnect(&a.id, g);
                }
                let (mine, rest): (Vec<_>, Vec<_>) = self.rt.take_notices().into_iter().chain(std::mem::take(&mut self.held)).partition(|(x, _, _)| x == &a.id);
                self.held = rest;
                for (x, g, n) in mine {
                    self.give(&x, g, &n);
                }
            }
            0 | 1 => {
                self.note(format!("race: the user closes {}/{}", a.id, a.generation));
                self.user_closes(&a.id, a.generation, a.role);
            }
            2 => {
                let Some(i) = a.intent.clone() else { return };
                let live = f.intents.iter().filter(|i| f.team(i).is_none_or(|t| t.state != TeamState::Stopped)).count();
                if live < 2 {
                    return;
                }
                let r = f.work().abandon(&f.user, &i, None);
                self.note(format!("race: the user abandons {i}: {r:?}"));
                self.start("x2");
            }
            3 => {
                for g in self.rt.up(&a.id) {
                    if self.rt.running(&a.id, g).is_none()
                        && let Some(t) = self.rt.own_turn(&a.id, g)
                    {
                        self.note(format!("race: {}/{g} starts turn {t} by itself", a.id));
                    }
                }
            }
            4 => {
                for g in self.rt.up(&a.id) {
                    self.note(format!("race: {}/{g} dies", a.id));
                    self.rt.die(&a.id, g);
                }
            }
            _ => {
                let Some(i) = a.intent.clone() else { return };
                let r = f.work().start_team_again(&f.user, &i);
                self.note(format!("race: the user starts {i} again: {r:?}"));
                if r.is_ok()
                    && let Some(lead) = f.team(&i).and_then(|t| t.lead)
                {
                    self.book.lock().unwrap().user_closed.remove(&lead);
                }
            }
        }
    }

    fn restart(&mut self) {
        self.note(format!("restart: daemon {} dies", self.epoch));
        let old = self.epoch;
        self.gate.kill_epoch(old);
        // Its threads unwind at their next park; one waiting for an agent's turn gets it when
        // the holder unwinds.
        let start = std::time::Instant::now();
        while self.gate.parked().iter().any(|(_, p)| p.epoch == old) || self.gate.live() > 0 {
            std::thread::sleep(Duration::from_millis(1));
            assert!(start.elapsed() < Duration::from_secs(60), "the dead daemon's threads never ended");
        }
        self.epoch += 1;
        // The new daemon: every sidecar connects to it again and says hello, and what runs at
        // a daemon's start runs (runtime.md 7, 12.1).
        for a in self.agents() {
            for g in self.rt.up(&a.id) {
                self.rt.reconnect(&a.id, g);
            }
        }
        for pass in ["check", "launch", "closes", "reconcile"] {
            self.start(pass);
        }
    }

    fn agents(&self) -> Vec<Agent> {
        self.f.all()
    }

    fn harness_event(&mut self) {
        let rows = self.agents();
        let Some(a) = self.rng.pick(&rows) else { return };
        let gens = self.rt.up(&a.id);
        let Some(g) = self.rng.pick(&gens) else { return };
        match self.rng.below(10) {
            0..=4 => {
                let how = if self.rng.chance(20) { How::Interrupted } else { How::Finished };
                let posts = if self.rng.chance(30) { Posts::Complete } else { Posts::Unknown };
                if let Some(t) = self.rt.end_turn(&a.id, g, how, None, posts) {
                    self.note(format!("{}/{g} ends turn {t}", a.id));
                }
            }
            5..=6 => {
                if self.rt.running(&a.id, g).is_none()
                    && let Some(t) = self.rt.own_turn(&a.id, g)
                {
                    self.note(format!("{}/{g} starts turn {t} by itself", a.id));
                }
            }
            7..=8 => {
                self.note(format!("{}/{g} dies", a.id));
                self.rt.die(&a.id, g);
            }
            _ => {
                self.note(format!("{}/{g} is out of quota", a.id));
                let until = if self.rng.chance(50) { Some("tomorrow") } else { None };
                self.rt.quota(&a.id, g, until);
            }
        }
    }

    fn give_notices(&mut self) {
        self.held.extend(self.rt.take_notices());
        if self.held.is_empty() {
            return;
        }
        // Some now, in order or not; some kept for later; some given twice. A sidecar's `hello`
        // opens its connection: nothing it sent after it comes before it (notices of an older
        // connection are the entry's to drop, permissions.md 7.1).
        let hello = |n: &Notice| matches!(n, Notice::Hello(_));
        let mut now: Vec<(AgentId, u32, Notice)> = Vec::new();
        let mut later = Vec::new();
        let mut behind: HashSet<(AgentId, u32)> = HashSet::new();
        for (a, g, n) in std::mem::take(&mut self.held) {
            let key = (a.clone(), g);
            if behind.contains(&key) || !self.rng.chance(75) {
                if hello(&n) {
                    behind.insert(key);
                }
                later.push((a, g, n));
            } else {
                now.push((a, g, n));
            }
        }
        if self.rng.chance(30) && now.len() > 1 {
            let i = self.rng.below(now.len());
            let j = self.rng.below(now.len());
            let (i, j) = (i.min(j), i.max(j));
            // The later one moves ahead: never past a hello of its own sidecar, never a hello.
            let passes_hello = now[i..j].iter().any(|(a, g, n)| hello(n) && (a, *g) == (&now[j].0, now[j].1));
            if !hello(&now[i].2) && !hello(&now[j].2) && !passes_hello {
                now.swap(i, j);
            }
        }
        for (a, g, n) in now {
            if self.rng.chance(10) {
                later.push((a.clone(), g, n.clone()));
            }
            self.give(&a, g, &n);
        }
        self.held = later;
    }

    fn give(&mut self, a: &AgentId, g: u32, n: &Notice) {
        let Some(c) = self.f.sidecar(self.rt, a, g) else { return };
        let ag = self.daemons[self.epoch].agents(self.f, self.sched);
        let again = self.given.iter().any(|(x, y, m)| (x, *y, m) == (a, g, n));
        let before = self.f.row(a).map(|r| (r.generation, r.state, r.turn));
        let r = notice(&ag, &c, a, g, n);
        if let (true, Notice::State { turn, .. }) = (again, n)
            && self.f.row(a).map(|r| (r.generation, r.state, r.turn)) != before
        {
            self.repeated.insert((a.clone(), g, *turn));
        }
        self.note(format!("notice {a}/{g} {n:?}: {r:?}"));
        self.given.push((a.clone(), g, n.clone()));
        if self.given.len() > 200 {
            self.given.remove(0);
        }
        if let Err(e) = r {
            self.book.lock().unwrap().violate(REACTION_FAILS, format!("notice {n:?}: {e}"));
        }
    }

    fn give_all(&mut self) {
        self.held.extend(self.rt.take_notices());
        for (a, g, n) in std::mem::take(&mut self.held) {
            self.give(&a, g, &n);
        }
    }

    fn command(&mut self) {
        let f = self.f;
        let rows = self.agents();
        match self.rng.below(21) {
            // The user closes an agent, at the generation the page shows (sometimes an older one),
            // mostly one that is not closed yet.
            0..=1 => {
                let open: Vec<Agent> = rows.iter().filter(|a| a.state != AgentState::Closed).cloned().collect();
                let Some(a) = (if self.rng.chance(85) { self.rng.pick(&open) } else { self.rng.pick(&rows) }) else { return };
                let g = if self.rng.chance(15) { a.generation.saturating_sub(1).max(1) } else { a.generation };
                self.user_closes(&a.id, g, a.role);
                self.kick("closes");
            }
            // The teamlead closes one of its workers.
            2 => {
                let workers: Vec<&Agent> = rows.iter().filter(|a| a.role == workriver::access::Role::Worker).collect();
                let Some(w) = self.rng.pick(&workers) else { return };
                let Some(lead) = f.team_of(w).and_then(|t| t.lead) else { return };
                let (w, book) = ((*w).clone(), self.book);
                // In a thread: the close takes the worker's step.
                self.start_job(format!("the teamlead closes {}/{}", w.id, w.generation), move |ag, f, rt, _| {
                    let Some(tl) = f.caller(rt, &lead) else { return Ok(()) };
                    let r = ag.close(&tl, &w.id, w.generation);
                    book.lock().unwrap().log.push(format!("the teamlead closed {}/{}: {r:?}", w.id, w.generation));
                    Ok(())
                });
            }
            // The teamlead starts a worker.
            3..=4 => {
                let i = self.rng.pick(&f.intents).unwrap();
                let Some(lead) = f.team(&i).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                if rows.iter().filter(|a| a.intent.as_ref() == Some(&i) && a.role == workriver::access::Role::Worker).count() >= 2 {
                    return;
                }
                let ag = self.daemons[self.epoch].agents(f, self.sched);
                let name = format!("w{}", self.rng.below(1000));
                let r = ag.start_worker(&tl, &i, &NewWorker { name, harness: "claude".into(), model: Some("opus".into()), dir: None });
                self.note(format!("the teamlead of {i} starts a worker: {r:?}"));
                self.kick("launch");
            }
            // The teamlead resumes a stopped worker.
            5 => {
                let stopped: Vec<&Agent> = rows.iter().filter(|a| a.role == workriver::access::Role::Worker && a.state == AgentState::Stopped).collect();
                let Some(w) = self.rng.pick(&stopped) else { return };
                let Some(lead) = f.team_of(w).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                let ag = self.daemons[self.epoch].agents(f, self.sched);
                let r = ag.resume(&tl, &w.id);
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
                    self.book.lock().unwrap().user_closed.remove(&lead);
                }
            }
            // The user starts the manager again.
            7 => {
                let b = f.n.b;
                let r = projects::start_manager_again(b, &f.here, &f.user, &f.project, |v| manager_ended(f, v));
                self.note(format!("the user starts the manager again: {r:?}"));
                if r.is_ok()
                    && let Some(m) = f.manager()
                {
                    self.book.lock().unwrap().user_closed.remove(&m.id);
                }
            }
            // The user abandons an intent; one is always left.
            8 | 15 => {
                let live: Vec<IntentId> = f.intents.iter().filter(|i| f.team(i).is_none_or(|t| t.state != TeamState::Stopped)).cloned().collect();
                if live.len() < 2 || !self.rng.chance(40) {
                    return;
                }
                let i = self.rng.pick(&live).unwrap();
                let r = f.work().abandon(&f.user, &i, None);
                self.note(format!("the user abandons {i}: {r:?}"));
                self.kick("x2");
            }
            // The user writes to the teamlead or a worker.
            9 | 12 | 16..=18 => {
                let i = self.rng.pick(&f.intents).unwrap();
                let workers: Vec<&Agent> = rows.iter().filter(|a| a.intent.as_ref() == Some(&i) && a.role == workriver::access::Role::Worker).collect();
                let to = match self.rng.pick(&workers) {
                    Some(w) if self.rng.chance(50) => Recipient::Agent(w.id.clone()),
                    _ => Recipient::Teamlead,
                };
                self.probes += 1;
                let r = f.user_post(&i, to.clone(), &format!("a word from the user ({})", self.probes));
                if let Ok(m) = &r {
                    self.book.lock().unwrap().posted.push(m.clone());
                }
                self.note(format!("the user writes to {to:?} in {i}: {r:?}"));
                self.kick("hand_over");
            }
            // The teamlead gives a worker a task.
            10 | 13 | 19..=20 => {
                let workers: Vec<&Agent> = rows.iter().filter(|a| a.role == workriver::access::Role::Worker).collect();
                let Some(w) = self.rng.pick(&workers) else { return };
                let i = w.intent.clone().unwrap();
                let Some(lead) = f.team(&i).and_then(|t| t.lead) else { return };
                let Some(tl) = f.caller(self.rt, &lead) else { return };
                self.tasks += 1;
                let new = NewTask { kind: Kind::Implement, title: format!("task {}", self.tasks), text: "do it".into(), line: None, blind: false, after: Vec::new(), reviews: None, cause: None };
                let r = f.work().add_task(&tl, &i, &new).and_then(|t| f.work().assign(&tl, &t, &w.id).map(|()| t));
                if let Some(m) = r.as_ref().ok().and_then(|t| f.assigned_notice(t)) {
                    self.book.lock().unwrap().posted.push(m);
                }
                self.note(format!("the teamlead assigns a task to {}: {r:?}", w.id));
                self.kick("hand_over");
            }
            // The runtime becomes unreachable, or reachable again.
            _ => {
                let on = self.rng.chance(40);
                self.note(format!("the runtime is {}", if on { "unreachable" } else { "reachable" }));
                set_unreachable(self.rt, on);
                self.reachable = !on;
                // A lost connection wakes the liveness check (runtime.md 12.2).
                if on {
                    self.kick("check");
                }
            }
        }
    }

    /// Often, the reaction a change notice would wake, as `node` will run it.
    fn kick(&mut self, pass: &'static str) {
        if self.rng.chance(60) {
            self.start(pass);
        }
    }

    /// One step chosen at random.
    fn step(&mut self) {
        let parked = !self.gate.parked().is_empty();
        match self.rng.below(124) {
            0..=31 => {
                let pass = self.rng.pick(PASSES).unwrap();
                self.start(pass);
            }
            32..=56 if parked => self.resume_one(true),
            57..=66 => self.harness_event(),
            67..=78 => self.give_notices(),
            79..=97 => self.command(),
            98..=99 if self.rng.chance(30) && self.epoch + 1 < self.daemons.len() - 1 => self.restart(),
            100..=105 => self.probe_order(),
            106..=107 => self.probe_stop(),
            108..=123 => self.probe_window(),
            _ => {}
        }
        self.check(false);
    }

    /// A targeted schedule around the windows the reviews name: with nothing else running, the
    /// user writes to an agent that can take it, and a hand-over, then a reconcile, run; at each
    /// of that agent's prompt and liveness calls something may happen to it (what it said of its
    /// state given again, its turn ending and told, the user's close), and each call may meet a
    /// fault. Then everything it left is asked again with no fault, and what the runtime said is
    /// given; the step's own checks judge the rows (I6, I2, I13) and the end judges the rest.
    fn probe_window(&mut self) {
        // Nothing else runs: what runs is let go first, with no fault.
        self.drain();
        if self.gate.live() > 0 || !self.reachable {
            return;
        }
        let f = self.f;
        let busy: HashSet<AgentId> = f.in_progress().into_iter().filter_map(|d| d.receipt.target.map(|(a, _)| a)).collect();
        let ready: Vec<Agent> = f
            .all()
            .into_iter()
            .filter(|a| a.intent.is_some() && a.state == AgentState::Idle && !a.fenced() && self.rt.up(&a.id).contains(&a.generation) && !busy.contains(&a.id))
            .collect();
        // Mostly one that ran a turn before: what it said then can come again.
        let ran: Vec<Agent> = ready.iter().filter(|a| a.turn > 0).cloned().collect();
        let Some(a) = (if !ran.is_empty() && self.rng.chance(85) { self.rng.pick(&ran) } else { self.rng.pick(&ready) }) else { return };
        self.probes += 1;
        let to = if a.role == workriver::access::Role::Teamlead { Recipient::Teamlead } else { Recipient::Agent(a.id.clone()) };
        let Ok(m) = f.user_post(a.intent.as_ref().unwrap(), to, &format!("window [{}]", self.probes)) else { return };
        self.book.lock().unwrap().posted.push(m);
        self.note(format!("probe: a window of {}", a.id));
        for pass in ["hand_over", "reconcile"] {
            self.start(pass);
            for _ in 0..200 {
                // Any thread may go next: one that closes or stops it may come before the call.
                let parked = self.gate.parked();
                let Some((id, park)) = self.rng.pick(&parked) else { break };
                let window = park.what.contains(a.id.as_str()) && !park.what.ends_with("returns") && ["prompt ", "live ", "asked "].iter().any(|w| park.what.starts_with(w));
                if window && self.rng.chance(90) {
                    // At the prompt's own call a close or a team's stop comes more often.
                    let picks: &[usize] = if park.what.starts_with("prompt ") { &[0, 2, 2, 8, 8, 10] } else { &[0, 2, 8, 8, 10, 10] };
                    let pick = self.rng.pick(picks).unwrap();
                    self.note(format!("probe: at {} {pick}", park.what));
                    self.happen(&a, pick);
                }
                if park.effect && park.what.contains(a.id.as_str()) && self.rng.chance(70) {
                    let fault = self.rng.pick(&[Fault::DieBeforeMark, Fault::DieAfterMark, Fault::DieAfterWrite, Fault::DieAfterOutcome, Fault::LoseConfirmation]).unwrap();
                    self.rt.fail_next(fault);
                    self.note(format!("probe: resume #{id} at {} with {fault:?}", park.what));
                } else {
                    self.note(format!("probe: resume #{id} at {}", park.what));
                }
                self.gate.resume(id);
                self.quiet();
                self.rt.clear_fault();
            }
        }
        self.give_all();
        for pass in ["ask_again", "reconcile", "hand_over"] {
            self.start(pass);
            self.drain();
            self.give_all();
        }
    }

    /// A targeted schedule, judged on its own: with nothing else running, the user writes a few
    /// messages to idle teamleads and workers that can take them, voids some, and one hand-over pass runs.
    /// What the text orders (chat.md 3.2; code.md 2, X8): inputs in `ord` across agents, each
    /// recipient's first one it can take; a voided one is passed over and holds back nobody.
    fn probe_order(&mut self) {
        // Nothing else runs: what runs is let go first, with no fault.
        self.drain();
        if self.gate.live() > 0 || !self.reachable {
            return;
        }
        let f = self.f;
        let busy: HashSet<AgentId> = f.in_progress().into_iter().filter_map(|d| d.receipt.target.map(|(a, _)| a)).collect();
        let ready: Vec<Agent> = f
            .all()
            .into_iter()
            .filter(|a| {
                a.intent.is_some()
                    && a.state == AgentState::Idle
                    && !a.fenced()
                    && f.team_of(a).is_some_and(|t| t.state != TeamState::Stopped)
                    && self.rt.up(&a.id).contains(&a.generation)
                    && self.rt.running(&a.id, a.generation).is_none()
                    && !busy.contains(&a.id)
                    && !f.waiting_for(a)
            })
            .collect();
        if ready.len() < 2 {
            return;
        }
        // Two or three recipients, the messages spread over them.
        let mut ready = ready;
        let mut chosen: Vec<Agent> = Vec::new();
        for _ in 0..2 + self.rng.below(2) {
            if !ready.is_empty() {
                let i = self.rng.below(ready.len());
                chosen.push(ready.remove(i));
            }
        }
        let mut posts: Vec<(MessageId, AgentId, usize, bool)> = Vec::new();
        for k in 0..3 + self.rng.below(3) {
            // Each recipient once, then mostly the first again.
            let w = if k < chosen.len() {
                chosen[k].clone()
            } else if self.rng.chance(60) {
                chosen[0].clone()
            } else {
                self.rng.pick(&chosen).unwrap()
            };
            self.probes += 1;
            let n = self.probes;
            let to = if w.role == workriver::access::Role::Teamlead { Recipient::Teamlead } else { Recipient::Agent(w.id.clone()) };
            let Ok(m) = f.user_post(w.intent.as_ref().unwrap(), to, &format!("probe [{n}]")) else { return };
            self.book.lock().unwrap().posted.push(m.clone());
            posts.push((m, w.id.clone(), n, false));
        }
        let mut voided = 0;
        for (k, p) in posts.iter_mut().enumerate() {
            if self.rng.chance(if k == 0 { 60 } else { 25 }) && f.user_void(&p.0).is_ok() {
                p.3 = true;
                voided += 1;
            }
        }
        let mut seen: HashSet<AgentId> = HashSet::new();
        let expected: Vec<usize> = posts.iter().filter(|(_, to, _, v)| !v && seen.insert(to.clone())).map(|(_, _, n, _)| *n).collect();
        self.note(format!("probe: order of {:?}, voided {voided}, expected {expected:?}", posts.iter().map(|(_, to, n, v)| (n, to.to_string(), v)).collect::<Vec<_>>()));
        let before = self.rt.effects().len();
        self.start("hand_over");
        self.drain();
        let got: Vec<usize> = self.rt.effects()[before..]
            .iter()
            .filter_map(|e| if let Effect::Prompt { text, .. } = e { text.split("probe [").nth(1).and_then(|r| r.split(']').next()).and_then(|n| n.parse().ok()) } else { None })
            // An earlier probe's message still waiting may go too, in its own place.
            .filter(|n| posts.iter().any(|p| p.2 == *n))
            .collect();
        if got != expected {
            let wrote: Vec<String> = self.rt.effects()[before..].iter().map(|e| format!("{e:?}")).collect();
            self.book.lock().unwrap().violate(ORDER, format!("the pass wrote {got:?}; the text orders {expected:?}; effects {wrote:?}"));
        }
    }

    /// A targeted schedule, judged on its own: a worker's sidecar is cut off while its turn
    /// runs, the check finds it not known (`lost`), the sidecar answers again before its hello
    /// is recorded, and its teamlead stops that turn. The turn may still run and no close is
    /// accepted: the stop reaches the harness, once.
    fn probe_stop(&mut self) {
        // Nothing else runs: what runs is let go first, with no fault.
        self.drain();
        if self.gate.live() > 0 || !self.reachable {
            return;
        }
        let f = self.f;
        let working: Vec<Agent> = f
            .all()
            .into_iter()
            .filter(|a| a.role == workriver::access::Role::Worker && a.state == AgentState::Working && !a.fenced() && self.rt.running(&a.id, a.generation) == Some(a.turn))
            .collect();
        let Some(w) = self.rng.pick(&working) else { return };
        let Some(lead) = f.team_of(&w).and_then(|t| t.lead) else { return };
        self.note(format!("probe: {} is cut off during turn {}", w.id, w.turn));
        set_unreachable(self.rt, true);
        self.reachable = false;
        self.start("check");
        self.drain();
        set_unreachable(self.rt, false);
        self.reachable = true;
        let row = f.row(&w.id).unwrap();
        if row.state != AgentState::Lost || row.fenced() || row.generation != w.generation || self.rt.running(&w.id, w.generation) != Some(row.turn) {
            return;
        }
        let (id, g, t) = (w.id.clone(), w.generation, row.turn);
        let stops = |rt: &StandIn| rt.count(|e| matches!(e, Effect::Interrupt { agent, generation, turn } if (agent, *generation, *turn) == (&id, g, t)));
        let before = stops(self.rt);
        let id2 = id.clone();
        let said = std::sync::Arc::new(Mutex::new(None));
        let saying = std::sync::Arc::clone(&said);
        self.start_job(format!("probe: the teamlead stops {id}/{g} turn {t}"), move |ag, f, rt, _| {
            // A teamlead that is gone asks for nothing.
            let Some(tl) = f.caller(rt, &lead) else { return Ok(()) };
            *saying.lock().unwrap() = Some(stop_turn(ag, &tl, &id2, g, t)?);
            Ok(())
        });
        self.drain();
        let after = stops(self.rt);
        let said = said.lock().unwrap().take();
        if said.is_some() && after != before + 1 {
            self.book.lock().unwrap().violate(STOP_REACHES, format!("{id}/{g} is lost while its turn {t} runs; the stop reached it {} times and said {said:?}", after - before));
        }
    }

    /// Lets every thread run to its end, no faults.
    fn drain(&mut self) {
        for _ in 0..10_000 {
            let parked = self.gate.parked();
            let Some((id, park)) = parked.into_iter().next() else { break };
            self.note(format!("resume #{id} at {}", park.what));
            self.gate.resume(id);
            self.quiet();
        }
    }

    /// Everything settles: the runtime reachable, every thread run out, every notice given,
    /// every turn ended, every reaction run until nothing changes.
    fn settle(&mut self) {
        self.note("settle".into());
        set_unreachable(self.rt, false);
        self.reachable = true;
        self.drain();
        // First with no turn ending: what was left in doubt is asked again only from its own
        // deadline, and the reactions a change wakes run on a change, as `node` will run them.
        self.calm(false);
        self.check_doubt();
        // Then the harnesses finish their turns, and busy deliveries go.
        self.calm(true);
        self.check(true);
    }

    fn calm(&mut self, end_turns: bool) {
        for round in 0..14 {
            let before = (self.rt.effects().len(), self.f.all(), self.f.in_progress().len(), due(&self.daemons[self.epoch]));
            if end_turns {
                for a in self.agents() {
                    for g in self.rt.up(&a.id) {
                        self.rt.end_turn(&a.id, g, How::Finished, None, Posts::Unknown);
                    }
                }
            }
            self.give_all();
            let changed = self.changed.swap(false, std::sync::atomic::Ordering::SeqCst);
            let mut passes = vec!["x2", "x1", "check", "recover", "managers", "hand_over"];
            if changed {
                passes.extend(["launch", "closes"]);
            }
            if due(&self.daemons[self.epoch]).is_some() {
                passes.push("ask_again");
            }
            for pass in passes {
                self.start(pass);
                self.drain();
                self.give_all();
            }
            let after = (self.rt.effects().len(), self.f.all(), self.f.in_progress().len(), due(&self.daemons[self.epoch]));
            if before == after && round > 1 && !self.changed.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
        }
    }

    /// After the first calm: no claim and no close is left in doubt.
    fn check_doubt(&mut self) {
        let mut b = self.book.lock().unwrap();
        for a in self.f.all() {
            let stopped = self.f.team_of(&a).is_some_and(|t| t.state == TeamState::Stopped);
            if a.state == AgentState::Starting && !stopped {
                b.violate(SETTLES, format!("{} is still starting when nothing is in doubt any more", a.id));
            }
            if a.close_owed() {
                b.violate(SETTLES, format!("{}: its close is still owed when nothing is in doubt any more", a.id));
            }
        }
    }

    fn check(&mut self, end: bool) {
        let rows = self.agents();
        let mut b = self.book.lock().unwrap();
        // Every notice given: the row has heard all there is (a thread parked before its call
        // has written nothing yet).
        let calm = self.held.is_empty() && self.rt.queued() == 0;
        let idle_daemon = self.gate.live() == 0;
        for a in &rows {
            let up = self.rt.up(&a.id);
            if up.iter().any(|g| *g != a.generation) {
                b.violate(ONE_GENERATION, format!("{} is at generation {} ({:?}) and the runtime has {up:?} up", a.id, a.generation, a.state));
            }
            if a.state == AgentState::Stopped {
                b.known_dead.insert((a.id.clone(), a.generation));
                if up.contains(&a.generation) && !a.fenced() {
                    b.violate(NOT_KNOWN, format!("{} generation {} is stopped while its process runs", a.id, a.generation));
                }
            }
            let was = *b.turns.entry((a.id.clone(), a.generation)).or_insert(a.turn);
            if a.turn < was {
                b.violate(TURNS, format!("{}/{} went from turn {was} to {}", a.id, a.generation, a.turn));
            }
            b.turns.insert((a.id.clone(), a.generation), was.max(a.turn));
            if a.state.running() && b.known_dead.contains(&(a.id.clone(), a.generation)) {
                b.violate(ROW_TRUE, format!("{}/{} is {:?} after it was known dead", a.id, a.generation, a.state));
            }
            // Lost is left only by its hello: once every notice is given and the runtime
            // answers, a generation that is up and said hello is not lost.
            if calm && self.reachable && a.state == AgentState::Lost && up.contains(&a.generation) {
                b.violate(NOT_KNOWN, format!("{}/{} is lost though the runtime answers, it is up and its hello was given", a.id, a.generation));
            }
            if calm && a.state == AgentState::Idle && self.rt.running(&a.id, a.generation).is_some() {
                b.violate(ROW_TRUE, format!("{}/{} is idle while the runtime runs turn {:?}", a.id, a.generation, self.rt.running(&a.id, a.generation)));
            }
            // Working is what the runtime said: once all it said is given and no step is under
            // way, a row working at a generation that is up runs a turn there.
            if calm
                && idle_daemon
                && matches!(a.state, AgentState::Working | AgentState::Blocked)
                && up.contains(&a.generation)
                && self.rt.running(&a.id, a.generation).is_none()
                && !self.repeated.contains(&(a.id.clone(), a.generation, a.turn))
            {
                b.violate(ROW_TRUE, format!("{}/{} is {:?} at turn {} while the runtime runs no turn and every notice is given", a.id, a.generation, a.state, a.turn));
            }
        }
        // Each delivery the test wrote, judged when it ends: `not_issued` or `agent_gone` only
        // for a generation that is not up, or no longer fit to take it.
        for id in b.posted.clone() {
            if b.ended.contains(&id) {
                continue;
            }
            let Some(m) = self.f.message(&id) else { continue };
            let Some(rc) = m.receipt.filter(|rc| !in_progress(&rc)) else { continue };
            b.ended.insert(id.clone());
            if !matches!(rc.reason, Some(workriver_chat::Reason::NotIssued | workriver_chat::Reason::AgentGone)) {
                continue;
            }
            let Some((agent, g)) = rc.target.clone() else { continue };
            let Some(r) = rows.iter().find(|r| r.id == agent) else { continue };
            let fit = r.generation == g && r.state.running() && !r.fenced() && self.f.team_of(r).is_none_or(|t| t.state != TeamState::Stopped);
            if fit && self.rt.up(&agent).contains(&g) {
                b.violate(SETTLES, format!("message {id} ended {:?} while {agent}/{g} is up and {:?}", rc.reason, r.state));
            }
        }
        // Spawns: one per generation.
        let mut spawns: HashMap<(AgentId, u32), usize> = HashMap::new();
        for e in self.rt.effects() {
            if let Effect::Spawn { agent: who, generation } = e {
                *spawns.entry((who, generation)).or_default() += 1;
            }
        }
        for ((a, g), n) in spawns {
            if n > 1 {
                b.violate(ONCE, format!("{a}/{g} spawned {n} times"));
            }
        }
        if !end {
            return;
        }
        for a in &rows {
            let team = self.f.team_of(a);
            let stopped = team.as_ref().is_some_and(|t| t.state == TeamState::Stopped);
            let up = self.rt.up(&a.id);
            if a.fenced() && (a.close_outcome.is_none() || a.state != AgentState::Closed || !up.is_empty()) {
                b.violate(ONCE, format!("{}: the close of generation {} is owed at the end ({:?}, outcome {:?}, up {up:?})", a.id, a.generation, a.state, a.close_outcome));
            }
            if stopped && a.state != AgentState::Closed {
                b.violate(STOPPED_TEAM, format!("{} of a stopped team is {:?} at the end", a.id, a.state));
            }
            if a.state == AgentState::Starting {
                b.violate(SETTLES, format!("{} is still starting at the end", a.id));
            }
            if (a.state.running() || a.state == AgentState::Lost) && !up.contains(&a.generation) {
                b.violate(ROW_TRUE, format!("{}/{} is {:?} at the end and not up", a.id, a.generation, a.state));
            }
            if matches!(a.state, AgentState::Closed | AgentState::Stopped) && !up.is_empty() {
                b.violate(ONE_GENERATION, format!("{} is {:?} at the end with {up:?} up", a.id, a.state));
            }
            if b.user_closed.contains(&a.id) && a.state != AgentState::Closed {
                b.violate(USER_CLOSE, format!("{} was closed by the user and is {:?} at the end", a.id, a.state));
            }
            // A teamlead of a live team, not closed by the user and whose start did not fail, runs.
            if a.role == workriver::access::Role::Teamlead
                && let Some(t) = &team
                && t.lead.as_ref() == Some(&a.id)
                && matches!(t.state, TeamState::Working | TeamState::Starting)
                && t.fail_reason.is_none()
                && !b.user_closed.contains(&a.id)
                && a.start_error.is_none()
                && !a.state.running()
            {
                b.violate(USER_CLOSE, format!("teamlead {} of a {:?} team is {:?} at the end (closed by {:?})", a.id, t.state, a.state, a.closed_by));
            }
        }
        for d in self.f.in_progress() {
            b.violate(SETTLES, format!("delivery {:?} still in progress at the end: {:?}", d.key, d.receipt));
        }
        for a in &rows {
            if a.state == AgentState::Lost && self.rt.up(&a.id).contains(&a.generation) {
                b.violate(SETTLES, format!("{}/{} is lost at the end while it is up and the runtime answers", a.id, a.generation));
            }
        }
        // The ledger: every message the test wrote to an agent ran to a fitting end.
        for id in b.posted.clone() {
            let Some(m) = self.f.message(&id) else { continue };
            let lead = |i: &IntentId| self.f.team(i).and_then(|t| t.lead);
            let to = match (&m.recipient, &m.place.channel) {
                (Some(Recipient::Agent(a)), _) => Some(a.clone()),
                (Some(Recipient::Teamlead), Channel::Intent(i)) => lead(i),
                _ => None,
            };
            let row = to.as_ref().and_then(|a| rows.iter().find(|r| &r.id == a));
            let fit = |r: &Agent| r.state.running() && !r.fenced() && self.f.team_of(r).is_some_and(|t| t.state != TeamState::Stopped);
            match (&m.receipt, row) {
                (None, Some(r)) if fit(r) => b.violate(SETTLES, format!("message {id} to {} was never taken up though it is {:?}", r.id, r.state)),
                (Some(rc), _) if in_progress(&rc) => {}
                (Some(rc), Some(r)) if matches!(rc.reason, Some(workriver_chat::Reason::NotIssued | workriver_chat::Reason::AgentGone)) => {
                    let gone = rc.target.as_ref().is_none_or(|(_, g)| *g != r.generation) || !fit(r);
                    if !gone {
                        b.violate(SETTLES, format!("message {id} ended {:?} though {}/{} is {:?} and may read it", rc.reason, r.id, r.generation, r.state));
                    }
                }
                _ => {}
            }
        }
    }
}

fn run_pass(pass: &str, ag: &Agents<'_, Sqlite>, f: &Fix, rt: &StandIn, sched: &Sched<'_>, seed: u64) -> Result<(), Error> {
    match pass {
        "launch" => launch_pass(ag),
        "closes" => closes_pass(ag),
        "hand_over" => hand_over_pass(ag),
        "reconcile" => reconcile_pass(ag),
        "check" => check_pass(ag),
        "recover" => recover_pass(ag),
        "managers" => managers_pass(ag, f),
        "x1" => {
            let w = f.work();
            for i in w.teams_to_start()? {
                w.start_team(&Caller::workriver(), &i)?;
            }
            Ok(())
        }
        "x2" => {
            let w = f.work();
            for i in w.teams_to_stop()? {
                let named = w.stop_team(&Caller::workriver(), &i)?;
                // Between X2's two writes other runs may go on.
                sched.gate.park(format!("x2 between the stop of {i} and its closes"), false);
                close_for_stopped(ag, &named)?;
            }
            Ok(())
        }
        "remind" => remind_pass(ag, SystemTime::now() + Duration::from_secs(3600)),
        // The deadlines are reached: `node`'s timer fires.
        "ask_again" => {
            sched.book.lock().unwrap().asking += 1;
            struct Done<'a>(&'a Mutex<Book>);
            impl Drop for Done<'_> {
                fn drop(&mut self) {
                    self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).asking -= 1;
                }
            }
            let _done = Done(sched.book);
            ask_again_pass(ag, SystemTime::now() + Duration::from_secs(3600))
        }
        "stop_turn" => {
            let rows = f.all();
            let mut rng = Rng(seed);
            let workers: Vec<&Agent> = rows.iter().filter(|a| a.role == workriver::access::Role::Worker).collect();
            let Some(w) = rng.pick(&workers) else { return Ok(()) };
            let Some(lead) = f.team_of(w).and_then(|t| t.lead) else { return Ok(()) };
            let Some(tl) = f.caller(rt, &lead) else { return Ok(()) };
            let turn = rt.running(&w.id, w.generation).unwrap_or(w.turn);
            match stop_turn(ag, &tl, &w.id, w.generation, turn) {
                Ok(_) | Err(Error::Invalid(_)) | Err(Error::NotAllowed(_)) | Err(Error::NotAuthenticated(_)) => Ok(()),
                Err(e) => Err(e),
            }
        }
        _ => unreachable!("{pass}"),
    }
}

fn manager_ended(f: &Fix, v: &<Sqlite as Backend>::View<'_>) -> Result<bool, workriver_unit::Fault> {
    let b = f.n.b;
    let m = agents::list_agents(b, v, &f.user, &f.project, None, None, 200).map_err(|e| workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, e.to_string()))?;
    Ok(m.iter().find(|a| a.role == workriver::access::Role::Manager).is_some_and(|m| matches!(m.state, AgentState::Closed | AgentState::Stopped)))
}

fn seeds() -> std::ops::Range<u64> {
    match std::env::var("AGENTS_SEEDS").ok().and_then(|s| s.split_once("..").map(|(a, b)| (a.parse().ok(), b.parse().ok()))) {
        Some((Some(a), Some(b))) => a..b,
        _ => 1..41,
    }
}

fn steps() -> usize {
    std::env::var("AGENTS_STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(260)
}

fn one(seed: u64) -> Vec<String> {
    let f = Fix::new();
    let rt = StandIn::new();
    let gate = Gate::default();
    let book = Mutex::new(Book::default());
    let daemons: Vec<Daemon> = (0..6).map(|_| Daemon::default()).collect();
    let sched = Sched { rt: &rt, gate: &gate, f: &f, book: &book, daemons: &daemons };
    std::thread::scope(|s| {
        let changed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = std::sync::Arc::clone(&changed);
        agents::watch(f.n.b, Box::new(move |_| seen.store(true, std::sync::atomic::Ordering::SeqCst)));
        let mut run = Run { s, f: &f, rt: &rt, gate: &gate, book: &book, sched: &sched, daemons: &daemons, epoch: 0, rng: Rng(seed), held: Vec::new(), tasks: 0, changed, reachable: true, given: Vec::new(), repeated: HashSet::new(), probes: 0 };
        // Half the seeds play a harness that deduplicates prompts by their id.
        if seed.is_multiple_of(2) {
            rt.dedupes_prompts(true);
        }
        // The manager and the teams come up the ordinary way.
        for pass in ["managers", "x1", "launch"] {
            run.start(pass);
            run.drain();
        }
        run.give_all();
        for _ in 0..steps() {
            run.step();
            if !run.book.lock().unwrap().violations.is_empty() {
                break;
            }
        }
        if run.book.lock().unwrap().violations.is_empty() {
            run.settle();
        }
        // Whatever still waits ends with its daemon.
        for e in 0..daemons.len() {
            gate.kill_epoch(e);
        }
    });
    let b = book.into_inner().unwrap();
    // `AGENTS_STATS=1`: how often each kind of step ran, to see what the generator reaches.
    if std::env::var("AGENTS_STATS").is_ok() {
        let mut kinds: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for l in &b.log {
            let k: String = l.split(['0', '#', '(', '[']).next().unwrap_or("").chars().take(40).collect();
            *kinds.entry(k).or_default() += 1;
        }
        eprintln!("seed {seed}: {kinds:?}");
    }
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

#[allow(dead_code)]
fn unused(_: Place) {}

/// `accepted`, or `unconfirmed` with no reason: chat.md 3.2's "in progress".
fn in_progress(rc: &workriver_chat::Receipt) -> bool {
    rc.progress == workriver_chat::Progress::Accepted || (rc.progress == workriver_chat::Progress::Unconfirmed && rc.reason.is_none())
}
