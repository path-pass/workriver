//! N1's stand-in for the agent runtime (README 9.1; runtime.md 12.8): it **plays the
//! sidecar** of each generation it spawns, with the queue of runtime.md 12.1 item 3, the
//! action record with its three states, and a harness that can be busy, start a turn by
//! itself and open a request. It **counts every write to a harness** ([`Effect`]). Compiled
//! for tests only (the `stand-in` feature, which the crate's own tests turn on): `node` has
//! no default runtime.
//!
//! It does nothing by itself: a test steps each sidecar ([`StandIn::connect`],
//! [`StandIn::read`], [`StandIn::work`], [`StandIn::send`], ...) and plays its harness
//! ([`StandIn::end_turn`], [`StandIn::own_turn`], ...). What a sidecar sends the daemon waits
//! in its outbox, in order, until the test takes one ([`StandIn::send`]) and gives it to the
//! entry; an outbox is what is in flight on its connection.
//!
//! It can be told, independently: to drop a connection with what was not yet sent on it
//! (a notice is lost only with its connection); to die before the mark, after the mark, after
//! the write or after the outcome of its next write ([`Fault`]), the harness living on, and to
//! come back with its durable record ([`StandIn::revive`]); to lose a write's confirmation
//! while the effect happened; to lose its harness while it lives ([`StandIn::harness_dies`]);
//! to die with its harness; to stay silent; to exit before its harness is up; that its file
//! cannot be read. A spawn that "returns late" is a child whose `hello` the test sends after
//! anything else it chooses.
//!
//! **Where it decides what runtime.md section 12 does not say** (N2's sidecar must decide the
//! same, or say otherwise in the text):
//!
//! 1. The inbox is the connection's: what an `owed` gave it and it had not read goes when that
//!    connection ends, and a new connection reads nothing before its own first `owed`. A prompt
//!    it keeps after `busy` stays across a reconnect, is written only once the new
//!    connection's first `owed` is read, and is dropped when that `owed` does not hold it.
//! 2. A prompt marked `possibly_issued` in an earlier life, with a harness that deduplicates
//!    by id and never took it, is a new write under 12.5's rule: kept with `busy` while a
//!    turn runs, a request is open or another prompt waits for its confirmation; its mark
//!    stays until it is written.
//! 3. An answer names its request and is written only to that request while it is open. One
//!    marked in an earlier life is written again only while that request is still open (the
//!    harness takes one answer per request); otherwise it is in doubt, `gone` when the harness
//!    is. OPEN for `inputs`: inputs.md 1.4 calls the second `request_ended`; the protocol has
//!    no such outcome, so `inputs` maps "in doubt, request ended" to it. After a close it is
//!    "not written (closed)". A lost confirmation means nothing for an answer: the harness
//!    takes it at once.
//! 4. The harness keeps how each turn ended and which stop interrupted it. A stop marked in an
//!    earlier life whose turn has ended is done `interrupted` when that record names it, else
//!    `already_ended`; one whose turn still runs is issued again (a stop of a named turn is
//!    idempotent, inputs.md 1.3). The turn's end lost with the connection is not sent again:
//!    that replay is N2's `events {after}`.
//! 5. A close ends the harness, then the generation's marker sweep (runtime.md 5): each process
//!    left with that marker is signalled and named `ended`, one whose environment cannot be
//!    read is named `unverifiable` and not signalled. Its outcome is recorded whole and kept
//!    when the sidecar dies after it ([`Recorded::Closed`]). For a generation known dead the
//!    daemon starts the marker sweep under the close's action id and, on its [`Swept`], records
//!    the close with what the sweep found and what that record kept (OPEN in runtime.md 12.2,
//!    which names only the sweep's outcome; inputs.md 1.4 says "a recorded outcome is kept").
//!    The machine's record gives a repeated sweep action its first outcome. A harness that
//!    dies with a close owed reports that sweep as the close's outcome.
//! 6. The marker is `<agent>/<generation>`; a request's id is `request-<turn>-<n>`.
//! 7. A harness is its own process: it may start a turn while its sidecar is down, and what it
//!    says then is lost; the next `hello` says where it is.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use workriver_chat::Posts;

use super::runtime::{ActionId, Asked, ChildId, CloseOutcome, Conn, Done, Ended, Fail, Hello, How, Launch, Live, Notice, Observed, Process, ProcessOutcome, Publish, RecordRead, Recorded, Request, Runtime, SweepTarget, Swept, Unwritten};
use crate::ids::AgentId;

/// Where the next write to a harness dies, or what it loses (one at a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The sidecar dies having received the id and done nothing more.
    DieBeforeMark,
    /// It dies having marked the id `possibly_issued`, before writing to the harness.
    DieAfterMark,
    /// It dies after the write: the effect happened; the id stays `possibly_issued`.
    DieAfterWrite,
    /// It dies after recording the outcome, before sending it.
    DieAfterOutcome,
    /// The effect happens and the harness's confirmation never comes: the sidecar learns it
    /// can no longer come when that turn ends.
    LoseConfirmation,
}

/// One effect on the machine the stand-in carried out: a child started, or a write to a
/// harness, with what held when it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// A sidecar child was started.
    Spawn { agent: AgentId, generation: u32 },
    /// Its harness was started.
    Start { agent: AgentId, generation: u32 },
    /// A prompt was written. `published`: the number of the `owed` it came in; `busy`: a turn
    /// ran or a request was open; `after_close`: the sidecar had read a close.
    Prompt { agent: AgentId, generation: u32, action: ActionId, text: String, published: u64, busy: bool, after_close: bool },
    Interrupt { agent: AgentId, generation: u32, turn: u32, action: ActionId, after_close: bool },
    Answer { agent: AgentId, generation: u32, action: ActionId, after_close: bool },
    /// A close ended the harness of that generation.
    Close { agent: AgentId, generation: u32 },
    Signal { process: Process },
}

/// What a sidecar sends the daemon, in order on its connection; the child's exit last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// A frame: its connection and the sidecar's token, which the entry authenticates.
    Hello { conn: Conn, token: String, hello: Hello },
    Notice { conn: Conn, token: String, notice: Notice },
    /// The connection ended.
    Hangup { conn: Conn },
    /// The child the daemon spawned exited.
    Exit { agent: AgentId, generation: u32, child: ChildId, error: Option<String> },
}

/// An action as the stand-in's file keeps it: a close's outcome is the `closed` notice.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Rec {
    Accepted,
    /// Marked in this life of the sidecar.
    PossiblyIssued(u32),
    Done(How),
    Closed(CloseOutcome),
}

#[derive(Debug)]
struct Harness {
    turn: u32,
    /// The turn that runs, and the action that started it as the harness names it.
    running: Option<(u32, Option<ActionId>)>,
    /// The request of the running turn that waits for an answer, by its id.
    open_request: Option<String>,
    /// How many requests it opened: their ids.
    requests: u32,
    /// Each turn that ended, and the stop that interrupted it, if one did: the harness's own
    /// record, which a sidecar that comes back reads (runtime.md 12.7).
    ended: HashMap<u32, Option<ActionId>>,
    /// Every prompt it took, with the turn it started: what a deduplicating harness knows.
    started: HashMap<ActionId, u32>,
    process: Process,
    session: String,
    runs_model: Option<String>,
}

#[derive(Debug)]
struct Sidecar {
    agent: AgentId,
    generation: u32,
    /// The child the daemon holds; none once the daemon that spawned it is gone.
    child: Option<ChildId>,
    token: String,
    alive: bool,
    /// Which life of the sidecar this is: a mark of an earlier one is "from before its own
    /// start" (runtime.md 12.5).
    life: u32,
    conn: Option<Conn>,
    silent: bool,
    /// The last `owed` and what of it was not read yet, each with the number of its `owed`.
    inbox: Vec<(u64, Request)>,
    /// An `owed` came on this connection and was read whole.
    read_owed: bool,
    /// The one prompt it keeps, after `busy`.
    held: Option<(u64, Request)>,
    read_close: bool,
    harness: Option<Harness>,
    started: bool,
    /// It reported its harness up on this connection.
    reported_up: bool,
    /// Its own write whose confirmation it waits for, in this life: the action and turn.
    awaiting: Option<(ActionId, u32)>,
    /// Writes whose confirmation will never come.
    unconfirmed: HashSet<ActionId>,
    /// It dies after recording the outcome of the write it waits for.
    die_after_outcome: bool,
    outbox: VecDeque<Out>,
    launch: Launch,
}

#[derive(Default)]
struct Inner {
    sidecars: HashMap<(AgentId, u32), Sidecar>,
    records: HashMap<(AgentId, u32), HashMap<ActionId, Rec>>,
    effects: Vec<Effect>,
    next: Option<Fault>,
    dedupes_prompts: bool,
    refused_models: HashMap<String, String>,
    missing: HashSet<String>,
    runs: HashMap<String, String>,
    unreadable: HashSet<(AgentId, u32)>,
    leftovers: Vec<Process>,
    unreadable_env: HashSet<u32>,
    swept: Vec<Swept>,
    /// The machine's record of each sweep's action: one effect per action id.
    sweeps: HashMap<ActionId, Vec<(Process, ProcessOutcome)>>,
    /// Every publication, with the agent and generation whose sidecar held the connection.
    publications: Vec<Publication>,
    panic_publish: bool,
    published: u64,
    conns: u64,
    children: u64,
    pids: u32,
}

/// One publication, as the stand-in saw it: the connection, whose sidecar held it then
/// (none: no sidecar held it), and what was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publication {
    pub conn: Conn,
    pub to: Option<(AgentId, u32)>,
    pub what: Publish,
}

/// The stand-in runtime.
#[derive(Default)]
pub struct StandIn {
    inner: Mutex<Inner>,
    /// While set, `spawn` waits: a test holds the consumer in a pass.
    held: Mutex<bool>,
    release: Condvar,
    /// How many spawns wait now.
    waiting: std::sync::atomic::AtomicUsize,
}

impl Inner {
    fn rec(&self, key: &(AgentId, u32), action: &ActionId) -> Option<Rec> {
        self.records.get(key).and_then(|r| r.get(action)).cloned()
    }

    /// Moves an action's record forward, never back: accepted < possibly issued < done.
    fn mark(&mut self, key: &(AgentId, u32), action: &ActionId, to: Rec) {
        let rank = |r: &Rec| match r {
            Rec::Accepted => 1,
            Rec::PossiblyIssued(_) => 2,
            Rec::Done(_) | Rec::Closed(_) => 3,
        };
        let records = self.records.entry(key.clone()).or_default();
        // A mark of this life replaces one of an earlier life: it is this life's own write.
        let again = matches!((records.get(action), &to), (Some(Rec::PossiblyIssued(was)), Rec::PossiblyIssued(now)) if now > was);
        if again || records.get(action).is_none_or(|now| rank(&to) > rank(now)) {
            records.insert(action.clone(), to);
        }
    }

    fn sidecar(&mut self, key: &(AgentId, u32)) -> Option<&mut Sidecar> {
        self.sidecars.get_mut(key)
    }
}

impl Sidecar {
    /// Sends a notice on its connection: lost when it has none.
    fn say(&mut self, notice: Notice) {
        if let Some(conn) = self.conn {
            self.outbox.push_back(Out::Notice { conn, token: self.token.clone(), notice });
        }
    }

    fn hello(&self) -> Hello {
        match self.harness.as_ref().filter(|_| self.started) {
            None => Hello { state: None, turn: 0, session: None, runs_model: None, runs_version: None },
            Some(h) => Hello { state: Some(live(h)), turn: h.turn, session: Some(h.session.clone()), runs_model: h.runs_model.clone(), runs_version: Some(VERSION.into()) },
        }
    }

    /// Its connection ends: what was in flight on it is lost, both ways. What it was given
    /// on it and had not read goes with it: the inbox is the binding's, and the next `owed`,
    /// on the next connection, is the only source of what is asked (runtime.md 12.1 item 2).
    /// The end of an earlier connection not yet reported still reaches the daemon (its socket
    /// closed), as a child's exit does.
    fn hang_up(&mut self) {
        if let Some(conn) = self.conn.take() {
            self.outbox.retain(|o| matches!(o, Out::Exit { .. } | Out::Hangup { .. }));
            self.outbox.push_back(Out::Hangup { conn });
        }
        self.inbox.clear();
        self.read_owed = false;
        self.reported_up = false;
    }

    /// The sidecar's process ends; what it wrote before goes out first, then the connection's
    /// end and the child's exit.
    fn exit(&mut self, error: Option<String>) {
        if let Some(conn) = self.conn.take() {
            self.outbox.push_back(Out::Hangup { conn });
        }
        if let Some(child) = self.child.take() {
            self.outbox.push_back(Out::Exit { agent: self.agent.clone(), generation: self.generation, child, error });
        }
        self.alive = false;
        self.inbox.clear();
        self.held = None;
        self.awaiting = None;
    }

    /// The sidecar alone dies, its harness living on: nothing in flight arrives, its memory
    /// is gone, its file stays.
    fn die(&mut self) {
        self.hang_up();
        if let Some(child) = self.child.take() {
            self.outbox.push_back(Out::Exit { agent: self.agent.clone(), generation: self.generation, child, error: Some("the sidecar died".into()) });
        }
        self.alive = false;
        self.inbox.clear();
        self.held = None;
        self.awaiting = None;
        self.die_after_outcome = false;
        self.read_close = false;
    }

    fn busy(&self) -> bool {
        self.harness.as_ref().is_some_and(|h| h.running.is_some() || h.open_request.is_some()) || self.awaiting.is_some()
    }
}

fn live(h: &Harness) -> Live {
    if h.open_request.is_some() {
        Live::Blocked
    } else if h.running.is_some() {
        Live::Working
    } else {
        Live::Idle
    }
}

const VERSION: &str = "stand-in 1";

impl StandIn {
    pub fn new() -> StandIn {
        StandIn::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // --- what a test tells it ---

    /// The next write to a harness meets `fault`.
    pub fn fail_next(&self, fault: Fault) {
        self.lock().next = Some(fault);
    }

    /// No fault waits for the next write any more.
    pub fn clear_fault(&self) {
        self.lock().next = None;
    }

    /// Whether the harness deduplicates prompts by their action id (then a prompt marked
    /// `possibly_issued` in an earlier life of the sidecar is given again, and starts no
    /// second turn).
    pub fn dedupes_prompts(&self, on: bool) {
        self.lock().dedupes_prompts = on;
    }

    /// The harness refuses `model`, with `error` as it would say it.
    pub fn refuse_model(&self, model: &str, error: &str) {
        self.lock().refused_models.insert(model.into(), error.into());
    }

    /// The harness reports it runs `runs` when started with `model`.
    pub fn reports(&self, model: &str, runs: &str) {
        self.lock().runs.insert(model.into(), runs.into());
    }

    /// `harness` is not on the machine after all.
    pub fn missing(&self, harness: &str) {
        self.lock().missing.insert(harness.into());
    }

    /// The file of that generation cannot be read.
    pub fn unreadable(&self, agent: &AgentId, generation: u32) {
        self.lock().unreadable.insert((agent.clone(), generation));
    }

    /// A process left on the machine; with `readable` false its environment cannot be read.
    pub fn leave(&self, process: Process, readable: bool) {
        let mut i = self.lock();
        if !readable {
            i.unreadable_env.insert(process.pid);
        }
        i.leftovers.push(process);
    }

    /// While set, that sidecar sends nothing and reads nothing: it stays silent.
    pub fn silent(&self, agent: &AgentId, generation: u32, on: bool) {
        if let Some(s) = self.lock().sidecar(&(agent.clone(), generation)) {
            s.silent = on;
        }
    }

    /// The daemon died: every connection to it is gone without a word, and so is what was in
    /// flight; the sidecars live on, children of nobody now.
    pub fn daemon_gone(&self) {
        for s in self.lock().sidecars.values_mut() {
            s.conn = None;
            s.child = None;
            s.outbox.clear();
            s.inbox.clear();
            s.read_owed = false;
            s.reported_up = false;
        }
    }

    // --- one step of a sidecar ---

    /// It connects and says `hello`, if it lives, has no connection and is not silent.
    pub fn connect(&self, agent: &AgentId, generation: u32) -> bool {
        let mut i = self.lock();
        i.conns += 1;
        let conn = Conn(i.conns);
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if !s.alive || s.conn.is_some() || s.silent {
            return false;
        }
        s.conn = Some(conn);
        s.inbox.clear();
        s.read_owed = false;
        s.reported_up = false;
        let hello = s.hello();
        s.outbox.push_back(Out::Hello { conn, token: s.token.clone(), hello });
        true
    }

    /// The next thing it sent goes out to the daemon. While it is silent nothing it says goes
    /// out; the end of its connection, and its exit, still do.
    pub fn send(&self, agent: &AgentId, generation: u32) -> Option<Out> {
        let mut i = self.lock();
        let s = i.sidecar(&(agent.clone(), generation))?;
        if s.silent && s.alive && matches!(s.outbox.front(), Some(Out::Hello { .. } | Out::Notice { .. })) {
            return None;
        }
        s.outbox.pop_front()
    }

    /// It reads one request of its last `owed`, a close before anything else, and acts on it
    /// (runtime.md 12.1 item 3). Reading the last one, or an empty `owed`, completes it.
    pub fn read(&self, agent: &AgentId, generation: u32) -> bool {
        let key = (agent.clone(), generation);
        let mut i = self.lock();
        let dedupes = i.dedupes_prompts;
        let Some(s) = i.sidecar(&key) else { return false };
        if !s.alive || s.silent || s.conn.is_none() {
            return false;
        }
        if s.inbox.is_empty() {
            return false;
        }
        let at = s.inbox.iter().position(|(_, r)| r.what == Asked::Close).unwrap_or(0);
        let (published, r) = s.inbox.remove(at);
        if s.inbox.is_empty() {
            s.read_owed = true;
        }
        if r.generation != generation {
            return true;
        }
        match r.what.clone() {
            Asked::Close => close(&mut i, &key, &r.action),
            Asked::Prompt { text } => prompt(&mut i, &key, published, &r, &text, dedupes),
            Asked::Stop { turn } => stop(&mut i, &key, &r.action, turn),
            Asked::Answer { request, .. } => answer(&mut i, &key, &r.action, &request),
        }
        true
    }

    /// Its own work, when no request waits to be read: after its first `owed` it starts its
    /// harness (or, on a new connection, reports it up again); then it writes the prompt it
    /// keeps once the agent is free.
    pub fn work(&self, agent: &AgentId, generation: u32) -> bool {
        let key = (agent.clone(), generation);
        let mut i = self.lock();
        let refused = i.refused_models.clone();
        let runs = i.runs.clone();
        i.pids += 1;
        let pid = 1000 + i.pids;
        let Some(s) = i.sidecar(&key) else { return false };
        if !s.alive || s.silent || s.conn.is_none() || !s.read_owed || s.read_close {
            return false;
        }
        if !s.started {
            s.started = true;
            let l = &s.launch;
            if let Some(e) = l.model.as_ref().and_then(|m| refused.get(m)) {
                let e = e.clone();
                s.say(Notice::Stopped { reason: Some(e.clone()) });
                s.exit(Some(e));
                return true;
            }
            let runs_model = l.model.as_ref().map(|m| runs.get(m).cloned().unwrap_or_else(|| m.clone()));
            let session = l.resume.clone().unwrap_or_else(|| format!("session-{}-{}", l.agent, l.generation));
            let process = Process { pid, start: format!("start-{pid}"), marker: format!("{}/{}", l.agent, l.generation) };
            s.harness = Some(Harness { turn: 0, running: None, open_request: None, requests: 0, ended: HashMap::new(), started: HashMap::new(), process, session, runs_model });
            i.effects.push(Effect::Start { agent: agent.clone(), generation });
            return true;
        }
        let Some(h) = s.harness.as_ref() else { return false };
        if !s.reported_up {
            s.reported_up = true;
            let notice = Notice::State { state: live(h), turn: h.turn, session: Some(h.session.clone()), runs_model: h.runs_model.clone(), runs_version: Some(VERSION.into()) };
            s.say(notice);
            return true;
        }
        if s.held.is_some() && !s.busy() {
            let (published, r) = s.held.take().expect("held");
            let Asked::Prompt { text } = &r.what else { return false };
            let text = text.clone();
            let dedupes = i.dedupes_prompts;
            // Its record first, as for any request it reads.
            prompt(&mut i, &key, published, &r, &text, dedupes);
            return true;
        }
        false
    }

    /// The harness confirms the prompt the sidecar waits for: its outcome is recorded and
    /// sent (unless the sidecar was told to die right after recording it).
    pub fn confirm(&self, agent: &AgentId, generation: u32) -> bool {
        let key = (agent.clone(), generation);
        let mut i = self.lock();
        let Some(s) = i.sidecar(&key) else { return false };
        let Some((action, turn)) = s.awaiting.clone() else { return false };
        if !s.alive || s.unconfirmed.contains(&action) {
            return false;
        }
        settle(&mut i, &key, &action, How::Done(Done::Prompted { turn }));
        true
    }

    /// Its connection drops, with what was in flight on it.
    pub fn drop_conn(&self, agent: &AgentId, generation: u32) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if s.conn.is_none() {
            return false;
        }
        s.hang_up();
        true
    }

    /// The sidecar alone dies; its harness lives on.
    pub fn die_alone(&self, agent: &AgentId, generation: u32) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if !s.alive {
            return false;
        }
        s.die();
        true
    }

    /// A sidecar that died alone comes back with its durable record, to its living harness:
    /// a new life (runtime.md 12.7).
    pub fn revive(&self, agent: &AgentId, generation: u32) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if s.alive || s.harness.is_none() {
            return false;
        }
        s.alive = true;
        s.life += 1;
        s.unconfirmed.clear();
        true
    }

    /// The sidecar and its harness die at once: known dead. Its file stays.
    pub fn die(&self, agent: &AgentId, generation: u32) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if !s.alive && s.harness.is_none() {
            return false;
        }
        let was = s.alive;
        s.harness = None;
        if was {
            s.die();
        }
        true
    }

    /// Its harness dies while the sidecar lives (runtime.md 12.3): every unfinished request
    /// gets its outcome, then `stopped` (or `closed` with a close owed), and it exits.
    pub fn harness_dies(&self, agent: &AgentId, generation: u32) -> bool {
        let key = (agent.clone(), generation);
        let mut i = self.lock();
        let Some(s) = i.sidecar(&key) else { return false };
        if !s.alive || s.harness.is_none() {
            return false;
        }
        s.harness = None;
        if let Some((_, r)) = s.held.take() {
            settle(&mut i, &key, &r.action, How::NotWritten(Unwritten::HarnessGone));
        }
        let s = i.sidecar(&key).expect("the sidecar");
        if let Some((action, _)) = s.awaiting.clone() {
            settle(&mut i, &key, &action, How::InDoubt { gone: true });
        }
        let s = i.sidecar(&key).expect("the sidecar");
        let close = s.inbox.iter().find(|(_, r)| r.what == Asked::Close).map(|(_, r)| r.action.clone());
        match close {
            Some(action) => {
                // Its close: the harness is gone already; what is left with its marker.
                let outcome = reap(&mut i, &key);
                i.mark(&key, &action, Rec::Closed(outcome.clone()));
                let s = i.sidecar(&key).expect("the sidecar");
                s.say(Notice::Closed { outcome });
            }
            None => s.say(Notice::Stopped { reason: Some("the harness exited".into()) }),
        }
        let s = i.sidecar(&key).expect("the sidecar");
        s.exit(None);
        true
    }

    /// The sidecar exits before its harness is up.
    pub fn exit_early(&self, agent: &AgentId, generation: u32) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if !s.alive || s.started {
            return false;
        }
        s.exit(Some("the sidecar exited before its harness came up".into()));
        true
    }

    // --- what a test plays as the harness ---

    /// The running turn of that generation ends; the turn's end names the action that started
    /// it. A prompt still waiting for its confirmation is settled first.
    pub fn end_turn(&self, agent: &AgentId, generation: u32, how: Ended, posts: Posts) -> Option<u32> {
        let key = (agent.clone(), generation);
        let mut i = self.lock();
        let s = i.sidecar(&key)?;
        if !s.alive {
            return None;
        }
        let h = s.harness.as_mut()?;
        let (turn, by) = h.running.take()?;
        h.open_request = None;
        h.ended.insert(turn, None);
        end_awaited(&mut i, &key, turn);
        let s = i.sidecar(&key)?;
        s.say(Notice::TurnEnded { turn, how, by_action: by, stopped_by: None, posts });
        s.say(Notice::State { state: Live::Idle, turn, session: None, runs_model: None, runs_version: None });
        Some(turn)
    }

    /// The harness of that generation starts a turn by itself. It is its own process: it may
    /// do so while its sidecar is down, and what it says then is lost (the next `hello` says
    /// where it is).
    pub fn own_turn(&self, agent: &AgentId, generation: u32) -> Option<u32> {
        let mut i = self.lock();
        let s = i.sidecar(&(agent.clone(), generation))?;
        let h = s.harness.as_mut()?;
        if h.running.is_some() {
            return None;
        }
        h.turn += 1;
        let turn = h.turn;
        h.running = Some((turn, None));
        s.say(Notice::State { state: Live::Working, turn, session: None, runs_model: None, runs_version: None });
        Some(turn)
    }

    /// The running turn opens a request (the agent is `blocked`), or settles it.
    pub fn request(&self, agent: &AgentId, generation: u32, open: bool) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if !s.alive {
            return false;
        }
        let Some(h) = s.harness.as_mut() else { return false };
        let Some((turn, _)) = h.running else { return false };
        if h.open_request.is_some() == open {
            return false;
        }
        h.open_request = if open {
            h.requests += 1;
            Some(format!("request-{turn}-{}", h.requests))
        } else {
            None
        };
        let state = live(h);
        s.say(Notice::State { state, turn, session: None, runs_model: None, runs_version: None });
        true
    }

    /// The quota is back: the sidecar says its agent's state again.
    pub fn quota_over(&self, agent: &AgentId, generation: u32) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if !s.alive {
            return false;
        }
        let Some(h) = s.harness.as_ref() else { return false };
        let (state, turn) = (live(h), h.turn);
        s.say(Notice::State { state, turn, session: None, runs_model: None, runs_version: None });
        true
    }

    /// The sidecar of that generation says the quota is exhausted.
    pub fn quota(&self, agent: &AgentId, generation: u32, until: Option<&str>) -> bool {
        let mut i = self.lock();
        let Some(s) = i.sidecar(&(agent.clone(), generation)) else { return false };
        if !s.alive || s.harness.is_none() {
            return false;
        }
        s.say(Notice::Quota { until: until.map(str::to_string) });
        true
    }

    // --- what a test reads ---

    /// Every effect carried out, in order.
    pub fn effects(&self) -> Vec<Effect> {
        self.lock().effects.clone()
    }

    /// How many effects match `f`.
    pub fn count(&self, f: impl Fn(&Effect) -> bool) -> usize {
        self.lock().effects.iter().filter(|e| f(e)).count()
    }

    pub fn prompts_of(&self, agent: &AgentId) -> Vec<String> {
        self.lock().effects.iter().filter_map(|e| if let Effect::Prompt { agent: a, text, .. } = e { (a == agent).then(|| text.clone()) } else { None }).collect()
    }

    /// Every sidecar the stand-in ever spawned: (agent, generation).
    pub fn sidecars(&self) -> Vec<(AgentId, u32)> {
        let mut v: Vec<(AgentId, u32)> = self.lock().sidecars.keys().cloned().collect();
        v.sort();
        v
    }

    /// The generations of `agent` of which a sidecar or a harness runs.
    pub fn up(&self, agent: &AgentId) -> Vec<u32> {
        let mut g: Vec<u32> = self.lock().sidecars.values().filter(|s| &s.agent == agent && (s.alive || s.harness.is_some())).map(|s| s.generation).collect();
        g.sort();
        g
    }

    /// Whether that generation's sidecar lives.
    pub fn alive(&self, agent: &AgentId, generation: u32) -> bool {
        self.lock().sidecars.get(&(agent.clone(), generation)).is_some_and(|s| s.alive)
    }

    /// Whether that generation's harness runs.
    pub fn harness_up(&self, agent: &AgentId, generation: u32) -> bool {
        self.lock().sidecars.get(&(agent.clone(), generation)).is_some_and(|s| s.harness.is_some())
    }

    /// The turn that runs in that generation, if one does.
    pub fn running(&self, agent: &AgentId, generation: u32) -> Option<u32> {
        self.lock().sidecars.get(&(agent.clone(), generation)).and_then(|s| s.harness.as_ref()).and_then(|h| h.running.as_ref().map(|r| r.0))
    }

    /// The last turn that generation's harness started, if it runs.
    pub fn turn(&self, agent: &AgentId, generation: u32) -> Option<u32> {
        self.lock().sidecars.get(&(agent.clone(), generation)).and_then(|s| s.harness.as_ref()).map(|h| h.turn)
    }

    /// Whether a request of that generation's harness is open.
    pub fn open_request(&self, agent: &AgentId, generation: u32) -> bool {
        self.open_request_id(agent, generation).is_some()
    }

    /// The id of the request of that generation's harness that is open, if one is.
    pub fn open_request_id(&self, agent: &AgentId, generation: u32) -> Option<String> {
        self.lock().sidecars.get(&(agent.clone(), generation)).and_then(|s| s.harness.as_ref()).and_then(|h| h.open_request.clone())
    }

    /// The connection that sidecar has now.
    pub fn conn(&self, agent: &AgentId, generation: u32) -> Option<Conn> {
        self.lock().sidecars.get(&(agent.clone(), generation)).and_then(|s| s.conn)
    }

    /// How many things that sidecar has in flight, and how many requests it has to read.
    pub fn pending(&self, agent: &AgentId, generation: u32) -> (usize, usize) {
        self.lock().sidecars.get(&(agent.clone(), generation)).map_or((0, 0), |s| (s.outbox.len(), s.inbox.len()))
    }

    /// Whether that sidecar keeps a prompt, or waits for a confirmation.
    pub fn holds(&self, agent: &AgentId, generation: u32) -> bool {
        self.lock().sidecars.get(&(agent.clone(), generation)).is_some_and(|s| s.held.is_some() || s.awaiting.is_some())
    }

    /// Whether that sidecar read a close of its generation.
    pub fn read_close(&self, agent: &AgentId, generation: u32) -> bool {
        self.lock().sidecars.get(&(agent.clone(), generation)).is_some_and(|s| s.read_close)
    }

    /// How many `owed` were published.
    pub fn published(&self) -> u64 {
        self.lock().published
    }

    /// The action's state in that generation's file, if it has one.
    pub fn record(&self, agent: &AgentId, generation: u32, action: &ActionId) -> Option<Recorded> {
        self.lock().rec(&(agent.clone(), generation), action).map(|r| recorded(&r))
    }

    /// The sidecar token the launch of that generation was given.
    pub fn sidecar_token(&self, agent: &AgentId, generation: u32) -> Option<String> {
        self.lock().sidecars.get(&(agent.clone(), generation)).map(|s| s.launch.sidecar_token.clone())
    }

    /// The agent token the launch of that generation was given (`WORKRIVER_TOKEN`).
    pub fn agent_token(&self, agent: &AgentId, generation: u32) -> Option<String> {
        self.lock().sidecars.get(&(agent.clone(), generation)).map(|s| s.launch.agent_token.clone())
    }

    /// The launch that generation was started with.
    pub fn launch(&self, agent: &AgentId, generation: u32) -> Option<Launch> {
        self.lock().sidecars.get(&(agent.clone(), generation)).map(|s| s.launch.clone())
    }

    /// The sweeps completed since the last call: each is an event of the daemon's queue.
    pub fn take_swept(&self) -> Vec<Swept> {
        std::mem::take(&mut self.lock().swept)
    }

    /// Every publication so far.
    pub fn publications(&self) -> Vec<Publication> {
        self.lock().publications.clone()
    }

    /// The next `publish` panics.
    pub fn panic_next_publish(&self) {
        self.lock().panic_publish = true;
    }

    /// How many spawns wait while held.
    pub fn spawns_waiting(&self) -> usize {
        self.waiting.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// While on, `spawn` waits: the consumer is held in its pass until it is turned off.
    pub fn hold_spawns(&self, on: bool) {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = on;
        self.release.notify_all();
    }
}

fn recorded(r: &Rec) -> Recorded {
    match r {
        Rec::Accepted => Recorded::Accepted,
        Rec::PossiblyIssued(_) => Recorded::PossiblyIssued,
        Rec::Done(h) => Recorded::Done(*h),
        Rec::Closed(o) => Recorded::Closed(o.clone()),
    }
}

/// Records a request's one outcome and sends it; when the sidecar waited for that one, it
/// waits no more, and it dies there if told to.
fn settle(i: &mut Inner, key: &(AgentId, u32), action: &ActionId, how: How) {
    i.mark(key, action, Rec::Done(how));
    let s = i.sidecar(key).expect("the sidecar");
    if s.awaiting.as_ref().is_some_and(|(a, _)| a == action) {
        s.awaiting = None;
        if std::mem::take(&mut s.die_after_outcome) {
            s.die();
            return;
        }
    }
    s.say(Notice::Outcome { action: action.clone(), how });
}

/// A turn ends: the prompt that waits for its confirmation and started it is settled first,
/// done, or in doubt when its confirmation will not come.
fn end_awaited(i: &mut Inner, key: &(AgentId, u32), turn: u32) {
    let s = i.sidecar(key).expect("the sidecar");
    let Some((action, t)) = s.awaiting.clone() else { return };
    if t != turn {
        return;
    }
    let how = if s.unconfirmed.contains(&action) { How::InDoubt { gone: false } } else { How::Done(Done::Prompted { turn }) };
    settle(i, key, &action, how);
}

/// Answers a request from the record, if it has its outcome: sent again.
fn from_record(i: &mut Inner, key: &(AgentId, u32), action: &ActionId) -> bool {
    match i.rec(key, action) {
        Some(Rec::Done(how)) => {
            i.sidecar(key).expect("the sidecar").say(Notice::Outcome { action: action.clone(), how });
            true
        }
        Some(Rec::Closed(outcome)) => {
            i.sidecar(key).expect("the sidecar").say(Notice::Closed { outcome });
            true
        }
        _ => false,
    }
}

/// The mark of a write, and the fault met on the way: whether to go on to the write.
fn mark(i: &mut Inner, key: &(AgentId, u32), action: &ActionId) -> Option<Option<Fault>> {
    let fault = i.next.take();
    i.mark(key, action, Rec::Accepted);
    if fault == Some(Fault::DieBeforeMark) {
        i.sidecar(key).expect("the sidecar").die();
        return None;
    }
    let life = i.sidecar(key).expect("the sidecar").life;
    i.mark(key, action, Rec::PossiblyIssued(life));
    if fault == Some(Fault::DieAfterMark) {
        i.sidecar(key).expect("the sidecar").die();
        return None;
    }
    Some(fault)
}

/// A close, read: it acts at once (runtime.md 12.1 item 3). What it keeps and what is left
/// to read is "not written (closed)"; a write waiting for its confirmation, which will not
/// come now, is in doubt with the harness gone; then the harness ends, and `closed`.
fn close(i: &mut Inner, key: &(AgentId, u32), action: &ActionId) {
    if from_record(i, key, action) {
        let s = i.sidecar(key).expect("the sidecar");
        s.read_close = true;
        s.exit(None);
        return;
    }
    let s = i.sidecar(key).expect("the sidecar");
    s.read_close = true;
    let held = s.held.take();
    let rest: Vec<(u64, Request)> = std::mem::take(&mut s.inbox);
    let awaiting = s.awaiting.clone();
    for (_, r) in held.into_iter().chain(rest) {
        if from_record(i, key, &r.action) || awaiting.as_ref().is_some_and(|(a, _)| a == &r.action) {
            continue;
        }
        let how = match (&r.what, i.rec(key, &r.action)) {
            // A stop read with the close interrupts nothing now; one an earlier life wrote is
            // done as the harness's own record says (as `stop` recovers it).
            (Asked::Stop { turn }, _) => How::Done(if stopped_earlier(i, key, &r.action, *turn) { Done::Interrupted { turn: *turn } } else { Done::AlreadyEnded }),
            // Marked in an earlier life: possibly given, and the harness ends now.
            (_, Some(Rec::PossiblyIssued(_))) => How::InDoubt { gone: true },
            _ => How::NotWritten(Unwritten::Closed),
        };
        settle(i, key, &r.action, how);
    }
    if let Some((a, _)) = awaiting {
        settle(i, key, &a, How::InDoubt { gone: true });
    }
    let Some(fault) = mark(i, key, action) else { return };
    let s = i.sidecar(key).expect("the sidecar");
    let mut outcome = CloseOutcome::default();
    if let Some(h) = s.harness.take() {
        outcome.ended.push(h.process);
        i.effects.push(Effect::Close { agent: key.0.clone(), generation: key.1 });
    }
    // The group: what is left with this generation's marker (runtime.md 5).
    let left = reap(i, key);
    outcome.ended.extend(left.ended);
    outcome.alive.extend(left.alive);
    outcome.unverifiable.extend(left.unverifiable);
    if fault == Some(Fault::DieAfterWrite) {
        i.sidecar(key).expect("the sidecar").die();
        return;
    }
    i.mark(key, action, Rec::Closed(outcome.clone()));
    let s = i.sidecar(key).expect("the sidecar");
    if fault == Some(Fault::DieAfterOutcome) {
        s.die();
        return;
    }
    s.say(Notice::Closed { outcome });
    s.exit(None);
}

/// The marker sweep of one generation: each process left with its marker is signalled and
/// ended, unless its environment cannot be read (then it is not signalled).
fn reap(i: &mut Inner, key: &(AgentId, u32)) -> CloseOutcome {
    let marker = format!("{}/{}", key.0, key.1);
    let mut out = CloseOutcome::default();
    let (mine, rest): (Vec<Process>, Vec<Process>) = std::mem::take(&mut i.leftovers).into_iter().partition(|p| p.marker == marker);
    i.leftovers = rest;
    for p in mine {
        if i.unreadable_env.contains(&p.pid) {
            out.unverifiable.push(p.clone());
            i.leftovers.push(p);
        } else {
            i.effects.push(Effect::Signal { process: p.clone() });
            out.ended.push(p);
        }
    }
    out
}

/// A prompt, read (runtime.md 12.5): its record first; then `busy`, kept; else written.
fn prompt(i: &mut Inner, key: &(AgentId, u32), published: u64, r: &Request, text: &str, dedupes: bool) {
    let action = &r.action;
    if from_record(i, key, action) {
        return;
    }
    let s = i.sidecar(key).expect("the sidecar");
    let life = s.life;
    match i.rec(key, action) {
        // Its own write: the confirmation can still come. No new write, no outcome.
        Some(Rec::PossiblyIssued(l)) if l == life => {}
        // A mark from before its own start: the recovery rule of inputs.md 1.3. A harness
        // that deduplicates by the id answers whether it took it; one it never took is a new
        // write, under the same rule as any prompt (runtime.md 12.5): kept while a turn runs,
        // a request is open or another prompt waits for its confirmation.
        Some(Rec::PossiblyIssued(_)) => {
            let s = i.sidecar(key).expect("the sidecar");
            let busy = s.busy();
            match s.harness.as_ref() {
                None => settle(i, key, action, How::InDoubt { gone: true }),
                Some(h) if dedupes => match h.started.get(action).copied() {
                    Some(turn) => settle(i, key, action, How::Done(Done::Prompted { turn })),
                    None if busy => {
                        s.held = Some((published, r.clone()));
                        s.say(Notice::Busy { action: action.clone() });
                    }
                    None => write_prompt(i, key, published, r, text),
                },
                Some(_) => settle(i, key, action, How::InDoubt { gone: false }),
            }
        }
        _ => {
            let s = i.sidecar(key).expect("the sidecar");
            if s.read_close {
                settle(i, key, action, How::NotWritten(Unwritten::Closed));
            } else if s.harness.is_none() {
                settle(i, key, action, How::NotWritten(Unwritten::HarnessGone));
            } else if s.busy() {
                s.held = Some((published, r.clone()));
                s.say(Notice::Busy { action: action.clone() });
                i.mark(key, action, Rec::Accepted);
            } else {
                write_prompt(i, key, published, r, text);
            }
        }
    }
}

/// Writes a prompt to the harness: marked first, then the turn it starts; its confirmation
/// comes when the harness gives it ([`StandIn::confirm`]) or the turn ends.
fn write_prompt(i: &mut Inner, key: &(AgentId, u32), published: u64, r: &Request, text: &str) {
    let action = &r.action;
    let s = i.sidecar(key).expect("the sidecar");
    if s.held.as_ref().is_some_and(|(_, h)| &h.action == action) {
        s.held = None;
    }
    let Some(fault) = mark(i, key, action) else { return };
    let s = i.sidecar(key).expect("the sidecar");
    let busy = s.harness.as_ref().is_some_and(|h| h.running.is_some() || h.open_request.is_some());
    let after_close = s.read_close || closed_before(i, key);
    let s = i.sidecar(key).expect("the sidecar");
    let Some(h) = s.harness.as_mut() else { return };
    h.turn += 1;
    let turn = h.turn;
    let lose = fault == Some(Fault::LoseConfirmation);
    h.running = Some((turn, (!lose).then(|| action.clone())));
    h.started.insert(action.clone(), turn);
    s.awaiting = Some((action.clone(), turn));
    if lose {
        s.unconfirmed.insert(action.clone());
    }
    s.say(Notice::State { state: Live::Working, turn, session: None, runs_model: None, runs_version: None });
    match fault {
        Some(Fault::DieAfterWrite) => s.die(),
        Some(Fault::DieAfterOutcome) => s.die_after_outcome = true,
        _ => {}
    }
    i.effects.push(Effect::Prompt { agent: key.0.clone(), generation: key.1, action: action.clone(), text: text.to_string(), published, busy, after_close });
}

/// Whether a sidecar of that generation, in any life, read a close of it: its record has it.
fn closed_before(i: &Inner, key: &(AgentId, u32)) -> bool {
    i.rec(key, &ActionId::close(&key.0, key.1)).is_some()
}

/// A stop marked in an earlier life whose turn has ended: whether the harness's own record
/// says this stop interrupted it (inputs.md 1.4: the end names this order).
fn stopped_earlier(i: &mut Inner, key: &(AgentId, u32), action: &ActionId, turn: u32) -> bool {
    matches!(i.rec(key, action), Some(Rec::PossiblyIssued(_))) && i.sidecar(key).expect("the sidecar").harness.as_ref().is_some_and(|h| h.ended.get(&turn) == Some(&Some(action.clone())))
}

/// A stop, read: it waits behind nothing. It interrupts the turn it names if that turn runs,
/// and is `already_ended` otherwise (or after a close).
fn stop(i: &mut Inner, key: &(AgentId, u32), action: &ActionId, turn: u32) {
    if from_record(i, key, action) {
        return;
    }
    let s = i.sidecar(key).expect("the sidecar");
    let runs = !s.read_close && s.harness.as_ref().is_some_and(|h| h.running.as_ref().is_some_and(|r| r.0 == turn));
    if !runs {
        let stopped = stopped_earlier(i, key, action, turn);
        settle(i, key, action, How::Done(if stopped { Done::Interrupted { turn } } else { Done::AlreadyEnded }));
        return;
    }
    let Some(fault) = mark(i, key, action) else { return };
    end_awaited(i, key, turn);
    let s = i.sidecar(key).expect("the sidecar");
    if !s.alive {
        return;
    }
    let after_close = s.read_close || closed_before(i, key);
    let s = i.sidecar(key).expect("the sidecar");
    let Some(h) = s.harness.as_mut() else { return };
    let by = h.running.take().and_then(|r| r.1);
    h.open_request = None;
    h.ended.insert(turn, Some(action.clone()));
    i.effects.push(Effect::Interrupt { agent: key.0.clone(), generation: key.1, turn, action: action.clone(), after_close });
    let s = i.sidecar(key).expect("the sidecar");
    s.say(Notice::TurnEnded { turn, how: Ended::Interrupted, by_action: by, stopped_by: Some(action.clone()), posts: Posts::Unknown });
    s.say(Notice::State { state: Live::Idle, turn, session: None, runs_model: None, runs_version: None });
    match fault {
        Some(Fault::DieAfterWrite) => s.die(),
        Some(Fault::DieAfterOutcome) => {
            i.mark(key, action, Rec::Done(How::Done(Done::Interrupted { turn })));
            i.sidecar(key).expect("the sidecar").die();
        }
        _ => settle(i, key, action, How::Done(Done::Interrupted { turn })),
    }
}

/// An answer, read: written if the request it names is the one open, else "not written".
/// A mark from an earlier life is written again only while that request is still open: the
/// harness takes exactly one answer per request (inputs.md 1.3's last condition).
fn answer(i: &mut Inner, key: &(AgentId, u32), action: &ActionId, request: &str) {
    if from_record(i, key, action) {
        return;
    }
    let s = i.sidecar(key).expect("the sidecar");
    let (life, read_close) = (s.life, s.read_close);
    let open = s.harness.as_ref().map(|h| h.open_request.as_deref() == Some(request));
    match (i.rec(key, action), open) {
        // Its own write in this life: answered at once, so its outcome is already recorded.
        (Some(Rec::PossiblyIssued(l)), _) if l == life => {}
        (Some(Rec::PossiblyIssued(_)), Some(true)) if !read_close => write_answer(i, key, action),
        (Some(Rec::PossiblyIssued(_)), open) => settle(i, key, action, How::InDoubt { gone: open.is_none() }),
        _ if read_close => settle(i, key, action, How::NotWritten(Unwritten::Closed)),
        (_, None) => settle(i, key, action, How::NotWritten(Unwritten::HarnessGone)),
        (_, Some(false)) => settle(i, key, action, How::NotWritten(Unwritten::RequestEnded)),
        (_, Some(true)) => write_answer(i, key, action),
    }
}

/// Writes an answer to the open request: marked first; the harness takes it at once.
fn write_answer(i: &mut Inner, key: &(AgentId, u32), action: &ActionId) {
    let Some(fault) = mark(i, key, action) else { return };
    let s = i.sidecar(key).expect("the sidecar");
    let after_close = s.read_close || closed_before(i, key);
    let s = i.sidecar(key).expect("the sidecar");
    if let Some(h) = s.harness.as_mut() {
        h.open_request = None;
    }
    i.effects.push(Effect::Answer { agent: key.0.clone(), generation: key.1, action: action.clone(), after_close });
    match fault {
        Some(Fault::DieAfterWrite) => i.sidecar(key).expect("the sidecar").die(),
        Some(Fault::DieAfterOutcome) => {
            i.mark(key, action, Rec::Done(How::Done(Done::Answered)));
            i.sidecar(key).expect("the sidecar").die();
        }
        _ => settle(i, key, action, How::Done(Done::Answered)),
    }
}

impl Runtime for StandIn {
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        self.waiting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        while *held {
            held = self.release.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
        self.waiting.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        drop(held);
        let mut i = self.lock();
        if i.missing.contains(&launch.harness) {
            return Err(Fail::HarnessMissing);
        }
        i.children += 1;
        let child = ChildId(i.children);
        let key = (launch.agent.clone(), launch.generation);
        i.effects.push(Effect::Spawn { agent: key.0.clone(), generation: key.1 });
        if let Some(s) = i.sidecars.get_mut(&key).filter(|s| s.alive) {
            // At most one sidecar of a generation: a second cannot take the lock and exits.
            s.outbox.push_back(Out::Exit { agent: key.0.clone(), generation: key.1, child, error: Some("the instance lock is held".into()) });
            return Ok(child);
        }
        let s = Sidecar {
            agent: key.0.clone(),
            generation: key.1,
            child: Some(child),
            token: launch.sidecar_token.clone(),
            alive: true,
            life: 1,
            conn: None,
            silent: false,
            inbox: Vec::new(),
            read_owed: false,
            held: None,
            read_close: false,
            harness: None,
            started: false,
            reported_up: false,
            awaiting: None,
            unconfirmed: HashSet::new(),
            die_after_outcome: false,
            outbox: VecDeque::new(),
            launch: launch.clone(),
        };
        i.sidecars.insert(key, s);
        Ok(child)
    }

    fn publish(&self, to: Conn, what: Publish) -> bool {
        let mut i = self.lock();
        if std::mem::take(&mut i.panic_publish) {
            drop(i);
            panic!("the stand-in was told to panic in publish");
        }
        i.published += 1;
        let n = i.published;
        let owner = i.sidecars.values().find(|s| s.conn == Some(to) && s.alive).map(|s| (s.agent.clone(), s.generation));
        i.publications.push(Publication { conn: to, to: owner, what: what.clone() });
        let Some(s) = i.sidecars.values_mut().find(|s| s.conn == Some(to) && s.alive) else { return false };
        match what {
            Publish::Owed(owed) => {
                // The whole set replaces what it had to read; a prompt it keeps that is not
                // in it was ended by the daemon and is dropped.
                if s.held.as_ref().is_some_and(|(_, h)| !owed.iter().any(|r| r.action == h.action)) {
                    s.held = None;
                }
                if owed.is_empty() {
                    s.read_owed = true;
                }
                s.inbox = owed.into_iter().map(|r| (n, r)).collect();
            }
            Publish::Ask(r) => s.inbox.push((n, r)),
        }
        true
    }

    fn hang_up(&self, conn: Conn) {
        if let Some(s) = self.lock().sidecars.values_mut().find(|s| s.conn == Some(conn)) {
            s.hang_up();
        }
    }

    fn hang_up_all(&self) {
        for s in self.lock().sidecars.values_mut() {
            s.hang_up();
        }
    }

    fn observe(&self, agent: &AgentId, generation: u32) -> Observed {
        match self.lock().sidecars.get(&(agent.clone(), generation)) {
            Some(s) if s.alive || s.harness.is_some() => Observed::NotKnown,
            // The stand-in sees the whole machine: no sidecar and no harness is known dead.
            _ => Observed::Dead,
        }
    }

    fn recorded(&self, agent: &AgentId, generation: u32, action: &ActionId) -> RecordRead {
        let i = self.lock();
        let key = (agent.clone(), generation);
        if i.unreadable.contains(&key) {
            return RecordRead::Unreadable;
        }
        match i.rec(&key, action) {
            Some(r) => RecordRead::Found(recorded(&r)),
            None => RecordRead::Absent,
        }
    }

    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        let mut i = self.lock();
        let close = match target {
            SweepTarget::Marker { agent, generation } => Some((agent.clone(), *generation)),
            SweepTarget::Processes(_) => None,
        };
        // The machine's record: the same action has one effect.
        if let Some(outcome) = i.sweeps.get(action).cloned() {
            i.swept.push(Swept { close, action: action.clone(), outcome });
            return;
        }
        let outcome: Vec<(Process, ProcessOutcome)> = match target {
            SweepTarget::Marker { agent, generation } => {
                let o = reap(&mut i, &(agent.clone(), *generation));
                o.ended.into_iter().map(|p| (p, ProcessOutcome::Ended)).chain(o.alive.into_iter().map(|p| (p, ProcessOutcome::Alive))).chain(o.unverifiable.into_iter().map(|p| (p, ProcessOutcome::Unverifiable))).collect()
            }
            SweepTarget::Processes(processes) => {
                let mut out = Vec::new();
                for p in processes {
                    let outcome = if i.unreadable_env.contains(&p.pid) {
                        ProcessOutcome::Unverifiable
                    } else if let Some(at) = i.leftovers.iter().position(|l| l == p) {
                        // Checked again at the signal: pid, start and marker still match.
                        let gone = i.leftovers.remove(at);
                        i.effects.push(Effect::Signal { process: gone });
                        ProcessOutcome::Ended
                    } else if i.leftovers.iter().any(|l| l.pid == p.pid) {
                        // Another process holds that pid now: not signalled, and what became
                        // of the one named cannot be told (inputs.md 4.7).
                        ProcessOutcome::Unverifiable
                    } else {
                        ProcessOutcome::Ended
                    };
                    out.push((p.clone(), outcome));
                }
                out
            }
        };
        i.sweeps.insert(action.clone(), outcome.clone());
        i.swept.push(Swept { close, action: action.clone(), outcome });
    }
}
