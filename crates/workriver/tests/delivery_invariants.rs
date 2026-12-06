//! Random histories against `delivery` over the real backend and chat, checked after every
//! step. The transition checks read section 4's table as text (`node::doc`). The expectations
//! for reports and turn ends are a hand-written model of section 4's rows (`said`,
//! `turn_said`).
//! Invariants that name no scenario:
//!
//! 1. What is known only grows: an end changes only from `unknown` to `effect`.
//! 2. At most one attempt that may have reached the object: a thing is handed again only
//!    after the attempt before was shown not made (row 14a, back to `waiting`).
//! 3. An attempt is recorded before anything is given: what `take` returns is `handed` to
//!    that agent in the store when it returns.
//! 4. Among the deliveries of one kind on one object at most one is `handed`.
//! 5. What is handed is the first by (order number, written number) among those that can be
//!    attempted (B5, B6), as a small model computes it from the rows.
//! 6. No transition outside section 4's table, as the document has it.
//! 7. Whoever sent a delivery that ended `no_effect`, `unknown` or `moot` is told once, and
//!    nobody is told of what the system sent.
//! 8. Every message to an agent or a role has its delivery on the side it names, once both
//!    sides have looked.
//! 9. What a report or a turn's end gives to what it is about is the table's.
//! 10. After a start is known dead and swept, nothing of the agent is `handed` and nothing of
//!     that start waits, but messages that wait for the agent.
//!
//! `DELIVERY_SEEDS` sets how many histories run (default 12), `DELIVERY_STEPS` their length.

mod node;

use std::collections::{BTreeMap, HashMap, HashSet};

use node::deliver::{Crew, Keeper};
use node::doc::DocRow;
use workriver::access::Role;
use workriver::delivery::{Ask, Carries, Kind, NewThing, NotWritten, Of, Order, Origin, Reason, Report, Sender, Situation, State};
use workriver::ids::{AgentId, ThingId};
use workriver::delivery::Turn;
use workriver_chat::{Recipient, Who};
use workriver_unit::{Backend, Side};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// One row as the store holds it, read behind the module's back.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    kind: Kind,
    owner: String,
    state: State,
    by: String,
    recipient: Option<String>,
    agent: Option<String>,
    generation: Option<u32>,
    turn: Option<u32>,
    request: Option<i64>,
    order_no: u32,
    no: i64,
}

type Rows = BTreeMap<(String, String), Snap>;

fn snapshot(k: &Keeper) -> Rows {
    let raw = k.w.n.raw();
    let mut st = raw
        .prepare("SELECT thing_id, owner, kind, state, by, recipient, agent_id, generation, turn, request, order_no, no FROM delivery")
        .unwrap();
    st.query_map([], |r| {
        Ok((
            (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
            Snap {
                owner: r.get(1)?,
                kind: Kind::from_code(&r.get::<_, String>(2)?).unwrap(),
                state: State::from_code(&r.get::<_, String>(3)?).unwrap(),
                by: r.get(4)?,
                recipient: r.get(5)?,
                agent: r.get(6)?,
                generation: r.get(7)?,
                turn: r.get(8)?,
                request: r.get(9)?,
                order_no: r.get(10)?,
                no: r.get(11)?,
            },
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn notices(k: &Keeper) -> HashMap<String, usize> {
    let raw = k.w.n.raw();
    let mut st = raw.prepare("SELECT record_id FROM message WHERE record_kind = 'delivery_failed'").unwrap();
    let mut n = HashMap::new();
    for id in st.query_map([], |r| r.get::<_, String>(0)).unwrap() {
        *n.entry(id.unwrap()).or_insert(0) += 1;
    }
    n
}

fn is_end(s: State) -> bool {
    matches!(s, State::Effect | State::NoEffect | State::Unknown | State::TakenBack | State::Moot)
}

/// The object a delivery's exclusion is about (B1): a message's agent; an answer's request,
/// a stop's turn, a close's generation, each of its agent.
type Object = (String, Kind, Option<String>, Option<u32>, Option<u32>, Option<i64>);

fn object(s: &Snap) -> Object {
    let (g, t, q) = match s.kind {
        Kind::Message => (None, None, None),
        Kind::Answer => (s.generation, None, s.request),
        Kind::Stop => (s.generation, s.turn, None),
        Kind::Close => (s.generation, None, None),
    };
    (s.owner.clone(), s.kind, s.agent.clone(), g, t, q)
}

/// sidecar.md 3.4's action ids: each names its delivery.
fn action(thing: &str, s: &Snap) -> String {
    match s.kind {
        Kind::Message => format!("prompt:{thing}/{}", s.recipient.clone().unwrap()),
        Kind::Answer | Kind::Stop => format!("order:{thing}"),
        Kind::Close => format!("close:{thing}"),
    }
}

fn name(k: Kind) -> &'static str {
    match k {
        Kind::Message => "prompt",
        Kind::Answer => "answer",
        Kind::Stop => "stop",
        Kind::Close => "close",
    }
}

/// The model's choice (invariant 5), from the rows alone, by B1's table: the condition, the
/// exclusion, what the sidecar carries, a message's take-back (read at the take while arrival
/// stays), B6's order.
#[allow(clippy::too_many_arguments)]
fn expected(rows: &Rows, owner: &str, void: &HashSet<String>, agent: &AgentId, generation: u32, s: &Situation, carries: &Carries) -> Option<String> {
    let me = Some(agent.to_string());
    let busy = |o: &Object| rows.values().any(|r| &object(r) == o && r.state == State::Handed);
    rows.iter()
        .filter(|((t, o), r)| {
            o == owner
                && r.agent == me
                && r.state == State::Waiting
                && carries.what.iter().any(|w| w == name(r.kind))
                && !busy(&object(r))
                && !void.contains(t)
                && match r.kind {
                    Kind::Message => s.free,
                    Kind::Answer => r.generation == Some(generation) && s.open.iter().any(|o| Some(*o as i64) == r.request),
                    Kind::Stop => r.generation == Some(generation) && s.turn.is_some() && s.turn == r.turn,
                    Kind::Close => r.generation == Some(generation),
                }
        })
        .min_by_key(|(_, r)| (r.order_no, r.no))
        .map(|((t, _), r)| action(t, r))
}

/// What section 4's rows say a report gives to the delivery it names, from the state it was
/// in: the states it may be in after. A return to `waiting` goes the one way into waiting,
/// which may end it at once (its object gone, its take-back asked, its role's holder gone).
fn said(kind: Kind, from: State, r: &Report) -> Vec<State> {
    use NotWritten as N;
    use State::*;
    let back = vec![Waiting, Moot, TakenBack, Unclaimed, Effect];
    match (kind, from, r) {
        // Rows 21, 13, 25: the kind's evidence of done, from `handed` or `unknown`.
        (Kind::Message, Handed | Unknown, Report::Prompted { .. } | Report::Used { .. }) => vec![Effect],
        (Kind::Answer, Handed | Unknown, Report::Answered) => vec![Effect],
        (Kind::Stop, Handed | Unknown, Report::Interrupted) => vec![Effect],
        // Row 14.
        (Kind::Message | Kind::Answer | Kind::Stop, Handed, Report::Refused) => vec![NoEffect],
        // Row 15.
        (Kind::Message | Kind::Answer | Kind::Stop, Handed, Report::InDoubt) => vec![Unknown],
        // Row 16.
        (Kind::Message | Kind::Answer | Kind::Stop, Handed, Report::NotWritten(N::Closed)) => vec![Moot],
        (Kind::Answer, Handed, Report::NotWritten(N::RequestEnded | N::HarnessGone)) => vec![Moot],
        (Kind::Stop, Handed, Report::AlreadyEnded | Report::NotWritten(N::HarnessGone)) => vec![Moot],
        // Row 14a.
        (_, Handed, Report::NotWritten(N::CannotRead)) => vec![Moot],
        (Kind::Message, Handed, Report::NotWritten(N::HarnessGone)) => back,
        (Kind::Message | Kind::Close, Handed, Report::NotWritten(N::InProgress)) => back,
        (Kind::Answer | Kind::Stop, Handed, Report::NotWritten(N::InProgress)) => vec![Moot],
        (Kind::Stop, Handed, Report::NotWritten(N::NothingToStop)) => vec![Moot],
        _ => vec![from],
    }
}

/// What the end of a turn gives: a stop of that turn that waits is `moot` (row 9); nothing
/// else moves.
fn turn_said(r: &Snap) -> Vec<State> {
    match (r.kind, r.state) {
        (Kind::Stop, State::Waiting) => vec![State::Moot],
        (_, s) => vec![s],
    }
}

/// An expectation to hold after the step: these rows in one of these states.
type Expect = Vec<((String, String), Vec<State>)>;

struct Sim {
    k: Keeper,
    c: Crew,
    rng: Rng,
    checked: usize,
    doc: Vec<DocRow>,
    rows: Rows,
    /// The things that may be handed: never handed, or shown not made since (row 14a).
    handed: HashSet<String>,
    /// The messages whose take-back was asked.
    void: HashSet<String>,
    /// The things that ever ended `no_effect`, `unknown` or `moot`.
    failed: HashSet<String>,
    /// What the table says the step gives (invariant 9), and the start it says is gone
    /// (invariant 10).
    expect: Expect,
    swept: Option<(AgentId, u32)>,
}

impl Sim {
    fn agents(&self) -> [AgentId; 3] {
        [self.c.x.id.clone(), self.c.y.id.clone(), self.c.team.lead.id.clone()]
    }

    fn generation(&self, a: &AgentId) -> u32 {
        self.k.objects.with(|m| m.present[a])
    }

    fn me(&self) -> Side {
        self.k.me()
    }

    fn owner(&self) -> String {
        self.k.w.n.me.to_string()
    }

    fn step(&mut self) {
        let agents = self.agents();
        let a = agents[self.rng.below(3)].clone();
        let g = self.generation(&a);
        match self.rng.below(100) {
            0..=22 => self.post(&a),
            23..=29 => self.order(&a, Kind::Answer, g),
            30..=35 => self.order(&a, Kind::Stop, g),
            36..=38 => self.order(&a, Kind::Close, g),
            39..=60 => self.take(&a, g),
            61..=75 => self.report(&a, g),
            76..=82 => self.turn_ended(&a, g),
            83..=87 => self.take_back(),
            88..=91 => self.request_ended(&a, g),
            92..=94 => self.reseat(),
            _ => self.restart(&a, g),
        }
    }

    /// Both sides look at what was addressed to them: this machine's and P's (the manager's).
    fn arrive(&self) {
        self.k.arrive(&Side::Project);
        self.k.arrive(&self.me());
    }

    fn post(&mut self, to: &AgentId) {
        let lead = Who::Agent { id: self.c.team.lead.id.clone(), role: Role::Teamlead };
        let other = if *to == self.c.x.id { &self.c.y.id } else { &self.c.x.id };
        let worker = Who::Agent { id: other.clone(), role: Role::Worker };
        let who = [Who::Human, Who::System, lead, worker][self.rng.below(4)].clone();
        let recipient = match self.rng.below(100) {
            0..=11 => Recipient::Teamlead,
            12..=19 => Recipient::Manager,
            _ => Recipient::Agent(to.clone()),
        };
        if matches!((&who, &recipient), (Who::Agent { role: Role::Teamlead, .. }, Recipient::Teamlead)) {
            return;
        }
        self.k.post(&self.c, who, recipient, "a message");
        self.arrive();
    }

    fn order(&mut self, a: &AgentId, kind: Kind, g: u32) {
        let generation = if g > 1 && self.rng.chance(10) { g - 1 } else { g };
        let by = [Sender::User, Sender::System, Sender::Agent(self.c.team.lead.id.clone())][self.rng.below(3)].clone();
        let order = match kind {
            Kind::Answer => Order::Answer { request: self.rng.below(3) as u64, card: self.k.post(&self.c, Who::System, Recipient::Human, "approve?") },
            Kind::Stop => Order::Stop { turn: 1 + self.rng.below(3) as u32 },
            _ => Order::Close,
        };
        let new = NewThing {
            order,
            thing: ThingId::new(),
            origin: if matches!(by, Sender::User) { Origin::Row } else { Origin::Local },
            by,
            project: self.k.w.project.clone(),
            intent: Some(self.c.team.intent.clone()),
            agent: a.clone(),
            generation,
        };
        self.k.on(&self.me(), |d, u| d.arrive(u, &new));
    }

    fn take(&mut self, a: &AgentId, g: u32) {
        let s = Situation {
            free: self.rng.chance(60),
            turn: self.rng.chance(50).then(|| 1 + self.rng.below(3) as u32),
            open: (0..3).filter(|_| self.rng.chance(40)).collect(),
        };
        let mut what: Vec<String> = ["prompt", "stop", "answer", "close"].iter().filter(|_| self.rng.chance(85)).map(|w| w.to_string()).collect();
        if what.is_empty() {
            what.push("prompt".into());
        }
        let carries = Carries { what, answers: vec!["option".into()] };
        let want = expected(&self.rows, &self.owner(), &self.void, a, g, &s, &carries);
        let got: Option<Ask> = self.k.on(&self.me(), |d, u| d.take(u, a, g, &s, &carries)).0;
        assert_eq!(got.as_ref().map(|a| a.action.clone()), want, "5: the first that can be attempted, by the two numbers");
        if let Some(ask) = got {
            assert_eq!(ask.generation, g);
            let now = snapshot(&self.k);
            let recorded = now.iter().any(|((t, o), r)| *o == self.owner() && action(t, r) == ask.action && r.state == State::Handed && r.agent.as_deref() == Some(a.as_str()));
            assert!(recorded, "3: {} is recorded handed to {a} before it is given", ask.action);
        }
    }

    /// A report of one of the agent's deliveries that is `handed` or `unknown`: any report.
    fn report(&mut self, a: &AgentId, g: u32) {
        let mine: Vec<(String, Snap)> = self
            .rows
            .iter()
            .filter(|((_, o), r)| *o == self.owner() && r.agent.as_deref() == Some(a.as_str()) && matches!(r.state, State::Handed | State::Unknown))
            .map(|((t, _), r)| (t.clone(), r.clone()))
            .collect();
        if mine.is_empty() {
            return;
        }
        let (t, r) = &mine[self.rng.below(mine.len())];
        let reports = [
            Report::Prompted { turn: 1 + self.rng.below(3) as u32 },
            Report::Interrupted,
            Report::AlreadyEnded,
            Report::Answered,
            Report::Refused,
            Report::NotWritten(NotWritten::Closed),
            Report::NotWritten(NotWritten::HarnessGone),
            Report::NotWritten(NotWritten::RequestEnded),
            Report::NotWritten(NotWritten::CannotRead),
            Report::NotWritten(NotWritten::InProgress),
            Report::NotWritten(NotWritten::NothingToStop),
            Report::InDoubt,
            Report::Used { turn: 1 + self.rng.below(3) as u32 },
        ];
        let report = reports[self.rng.below(reports.len())].clone();
        let mut states = said(r.kind, r.state, &report);
        self.k.on(&self.me(), |d, u| d.report(u, a, &action(t, r), report.clone()));
        // The sidecar's `closed`, a fact of the start, sometimes after it: every close of that
        // start that has not ended, waiting or handed, is `effect` (rows 6c, 13).
        if r.kind == Kind::Close && self.rng.chance(30) {
            self.k.on(&self.me(), |d, u| d.closed(u, a, g));
            if r.generation == Some(g) {
                states = states.into_iter().map(|s| if matches!(s, State::Handed | State::Waiting) { State::Effect } else { s }).collect();
            }
        }
        self.expect.push(((t.clone(), self.owner()), states));
    }

    fn turn_ended(&mut self, a: &AgentId, g: u32) {
        let turn = 1 + self.rng.below(3) as u32;
        for ((t, o), r) in &self.rows {
            if *o == self.owner() && r.agent.as_deref() == Some(a.as_str()) && r.kind == Kind::Stop && r.generation == Some(g) && r.turn == Some(turn) {
                self.expect.push(((t.clone(), o.clone()), turn_said(r)));
            }
        }
        self.k.objects.with(|m| m.turns_ended.insert((a.clone(), g, turn)));
        self.k.on(&self.me(), |d, u| d.turn_ended(u, &Turn { agent: a.clone(), generation: g, n: turn }));
    }

    fn take_back(&mut self) {
        let mine: Vec<(String, Snap)> = self.rows.iter().filter(|((_, o), _)| *o == self.owner()).map(|((t, _), r)| (t.clone(), r.clone())).collect();
        if mine.is_empty() {
            return;
        }
        let (t, r) = mine[self.rng.below(mine.len())].clone();
        let thing = ThingId::parse(&t).unwrap();
        if r.kind != Kind::Message {
            return;
        }
        let n = &self.k.w.n;
        let user = n.user_of();
        let scope = n.b.read(|v| workriver::access::chat::scope(&user.principal(v)?)).unwrap();
        let id = workriver::ids::MessageId::parse(&t).unwrap();
        if n.b.write(&Side::Project, |u| n.chat.request_void(u, &scope, id.clone()).map_err(workriver::access::Error::from)).is_err() {
            return;
        }
        self.void.insert(t);
        let state = self.k.on(&self.me(), |d, u| d.take_back(u, &thing)).0;
        if self.rng.chance(50) {
            self.k.on(&self.me(), |d, u| d.take_backs(u, 50));
        }
        assert!(state.is_some());
    }

    fn request_ended(&mut self, a: &AgentId, g: u32) {
        let request = self.rng.below(3) as u64;
        self.k.objects.with(|m| m.ended.insert(request));
        self.k.on(&self.me(), |d, u| d.gone(u, &Of::Request { agent: a.clone(), generation: g, request }, Reason::RequestEnded));
    }

    /// Another agent holds the teamlead role: the one before is closed, by the system, and
    /// the role's messages go to the new holder.
    fn reseat(&mut self) {
        let before = self.k.objects.with(|m| m.teamlead.clone());
        let next = [self.c.x.id.clone(), self.c.y.id.clone(), self.c.team.lead.id.clone()][self.rng.below(3)].clone();
        if before.as_ref() == Some(&next) {
            return;
        }
        if let Some(old) = &before {
            let g = self.generation(old);
            let close = NewThing {
                order: Order::Close,
                thing: ThingId::new(),
                origin: Origin::Local,
                by: Sender::System,
                project: self.k.w.project.clone(),
                intent: Some(self.c.team.intent.clone()),
                agent: old.clone(),
                generation: g,
            };
            self.k.on(&self.me(), |d, u| d.arrive(u, &close));
        }
        self.k.objects.with(|m| m.teamlead = Some(next.clone()));
        self.k.on(&self.me(), |d, u| d.claim(u, &Recipient::Teamlead, &self.k.w.project, Some(&self.c.team.intent)));
    }

    /// The start is known dead: what was handed to it is not knowable (row 17), its close is
    /// the daemon's (row 18) and is swept; the agent comes back at the next start.
    fn restart(&mut self, a: &AgentId, g: u32) {
        let mut done = self.k.on(&self.me(), |d, u| d.dead(u, a, g));
        done.sweep.extend(self.k.on(&self.me(), |d, u| d.daemon_take(u, a, g)).sweep);
        for s in &done.sweep {
            self.k.on(&self.me(), |d, u| d.swept(u, &s.agent, s.generation, &s.action));
        }
        self.swept = Some((a.clone(), g));
        self.k.objects.with(|m| {
            m.present.insert(a.clone(), g + 1);
            m.closed.retain(|(x, _)| x != a);
        });
        if self.k.objects.with(|m| m.teamlead.as_ref() == Some(a)) {
            self.k.on(&self.me(), |d, u| d.claim(u, &Recipient::Teamlead, &self.k.w.project, Some(&self.c.team.intent)));
        }
    }

    /// Checks the invariants against the rows before the step, then keeps the new ones.
    fn check(&mut self) {
        // Both sides look at what came, the notices of this step included (a notice to an
        // agent is a message too); a notice of a notice is nobody's (B7), so it ends.
        for _ in 0..3 {
            self.arrive();
        }
        let now = snapshot(&self.k);
        let moves = self.k.moves_after(self.checked);
        for (thing, kind, from, to) in &moves {
            assert!(self.doc.iter().any(|row| node::doc::arrow(row, *kind, *from, *to)), "[table] {thing} {kind:?}: {from:?} → {to:?}");
            // 2: handed again only after the attempt before was shown not made.
            if *to == State::Handed {
                assert!(!self.handed.contains(thing), "2: {thing} handed again though no attempt was shown not made");
                self.handed.insert(thing.clone());
            }
            if *from == Some(State::Handed) && *to == State::Waiting {
                self.handed.remove(thing);
            }
        }
        self.checked += moves.len();
        for (key, r) in &now {
            let t = &key.0;
            let before = self.rows.get(key);
            if let Some(b) = before {
                assert_eq!((b.kind, b.order_no, b.no, &b.by), (r.kind, r.order_no, r.no, &r.by), "{t}: the kind and the two numbers never change");
            }
            let from = before.map(|b| b.state);
            if from != Some(r.state) {
                if let Some(old) = from {
                    // 1: what is known only grows.
                    assert!(!is_end(old) || (old == State::Unknown && r.state == State::Effect), "1: {t} left the end {old:?} for {:?}", r.state);
                }
            }
        }
        // 4: one attempt of a kind on an object.
        let mut busy: HashMap<Object, Vec<&String>> = HashMap::new();
        for ((t, _), r) in &now {
            if r.state == State::Handed {
                busy.entry(object(r)).or_default().push(t);
            }
        }
        for (o, ts) in &busy {
            assert!(ts.len() <= 1, "4: {o:?} has {} attempts in progress: {ts:?}", ts.len());
        }
        // 7: the sender of what did not get through is told once; nobody else.
        let told = notices(&self.k);
        for ((t, _), r) in &now {
            if matches!(r.state, State::NoEffect | State::Unknown | State::Moot) {
                self.failed.insert(t.clone());
            }
            let tell = self.failed.contains(t) && r.by != "workriver";
            assert_eq!(told.get(t).copied().unwrap_or(0), usize::from(tell), "7: {t} {:?} by {}", r.state, r.by);
        }
        // 8: every message to an agent or a role has its delivery on the side it names.
        let raw = self.k.w.n.raw();
        let missing: Vec<String> = raw
            .prepare("SELECT m.id FROM message m WHERE m.recipient IS NOT NULL AND m.recipient <> 'human' AND NOT EXISTS (SELECT 1 FROM delivery d WHERE d.thing_id = m.id AND d.owner = m.recipient_side)")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let shown: Vec<String> = missing
            .iter()
            .map(|m| {
                raw.query_row("SELECT author || ' ' || recipient || ' ' || recipient_side || ' ' || coalesce(ord, -1) || ' ' || coalesce((SELECT group_concat(owner || ':' || state) FROM delivery WHERE thing_id = ?1), '-') FROM message WHERE id = ?1", [m], |r| r.get(0)).unwrap()
            })
            .collect();
        assert!(missing.is_empty(), "8: no delivery on the side it names: {shown:?}");
        // 9: what the table says.
        for (key, states) in self.expect.drain(..) {
            let got = now.get(&key).map(|r| r.state);
            assert!(got.is_some_and(|s| states.contains(&s)), "9: {} is {got:?}, the table says one of {states:?}", key.0);
        }
        // 10: nothing of the agent is handed, nothing of a dead start waits, but messages.
        if let Some((a, g)) = self.swept.take() {
            let left: Vec<_> = now
                .iter()
                .filter(|((_, o), r)| *o == self.owner() && r.agent.as_deref() == Some(a.as_str()))
                .filter(|(_, r)| r.state == State::Handed || (r.kind != Kind::Message && r.state == State::Waiting && r.generation == Some(g)))
                .map(|((t, _), r)| (t.clone(), r.kind, r.state))
                .collect();
            assert!(left.is_empty(), "10: generation {g} of {a} left {left:?}");
        }
        self.rows = now;
    }
}

fn run(seed: u64, steps: usize) {
    let k = Keeper::new();
    k.watch_moves();
    let c = k.crew();
    let mut sim = Sim {
        k,
        c,
        rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
        checked: 0,
        doc: node::doc::rows(),
        rows: BTreeMap::new(),
        handed: HashSet::new(),
        void: HashSet::new(),
        failed: HashSet::new(),
        expect: Vec::new(),
        swept: None,
    };
    for i in 0..steps {
        sim.step();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sim.check()));
        if let Err(e) = r {
            eprintln!("seed {seed}, step {i}");
            std::panic::resume_unwind(e);
        }
    }
}

fn env(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
fn random_histories_keep_the_invariants() {
    let (seeds, steps) = (env("DELIVERY_SEEDS", 12), env("DELIVERY_STEPS", 160));
    for seed in 1..=seeds as u64 {
        run(seed, steps);
    }
}

#[test]
fn the_model_hands_by_the_two_numbers_only() {
    // The model itself: the first by (order number, written number), whatever came first.
    let a = AgentId::parse("0193a000-0000-7000-8000-0000000000a1").unwrap();
    let row = |order_no, no| Snap {
        kind: Kind::Message,
        owner: "m".into(),
        state: State::Waiting,
        by: "human".into(),
        recipient: Some(format!("agent:{a}")),
        agent: Some(a.to_string()),
        generation: None,
        turn: None,
        request: None,
        order_no,
        no,
    };
    let rows: Rows = [(("t1".to_string(), "m".to_string()), row(4000, 1)), (("t2".to_string(), "m".to_string()), row(1000, 3)), (("t3".to_string(), "m".to_string()), row(1000, 2))].into_iter().collect();
    let carries = Carries { what: vec!["prompt".into()], answers: Vec::new() };
    let free = Situation { free: true, turn: None, open: Vec::new() };
    assert_eq!(expected(&rows, "m", &HashSet::new(), &a, 1, &free, &carries), Some(format!("prompt:t3/agent:{a}")));
}

#[test]
fn the_model_maps_reports_by_kind_and_state() {
    assert_eq!(said(Kind::Stop, State::Handed, &Report::Interrupted), [State::Effect]);
    assert_eq!(said(Kind::Close, State::Handed, &Report::NotWritten(NotWritten::HarnessGone)), [State::Handed], "a close has no 'harness gone'");
    assert_eq!(said(Kind::Answer, State::Handed, &Report::NotWritten(NotWritten::InProgress)), [State::Moot]);
    assert!(said(Kind::Close, State::Handed, &Report::NotWritten(NotWritten::InProgress)).contains(&State::Waiting));
    assert_eq!(said(Kind::Message, State::Effect, &Report::Used { turn: 3 }), [State::Effect], "an end moves only from unknown");
}
