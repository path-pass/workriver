//! Random histories against `delivery` over the real backend and chat, checked after every
//! step against invariants that name no scenario (delivery.md sections 2 to 4):
//!
//! 1. What is known only grows: an end changes only from `unknown` to `effect`; a delivery
//!    goes back to `waiting` from an attempt only with the count of attempts not made one up.
//! 2. At most one attempt that may have reached the object: every hand after the first comes
//!    after the one before it was shown not made, and to a later generation.
//! 3. An attempt is recorded before anything is given: what `take` returns is `handed` to
//!    that generation in the store when it returns.
//! 4. Among the deliveries of one kind on one object at most one is handed (a message: handed
//!    or taken, per agent).
//! 5. What is handed is the first by (order number, arrival number) among those that can be
//!    attempted, as a small model of its own computes them from the rows.
//! 6. No transition outside the table: every change of a row is a row of `delivery::ROWS`.
//! 7. Whoever sent a delivery that ended `no_effect`, `unknown` or `moot` is told once (an
//!    `unknown` that later becomes `effect` posts nothing more), and nobody is told of the
//!    system's or of any other.
//!
//! `DELIVERY_SEEDS` sets how many histories run (default 12), `DELIVERY_STEPS` their length.

mod node;

use std::collections::{BTreeMap, HashMap, HashSet};

use node::deliver::{Crew, Keeper};
use workriver::access::Role;
use workriver::delivery::{Ask, Carries, FileShows, Kind, NewThing, NotWritten, Origin, ROWS, Reason, Report, Sender, Situation, State, TurnEnd};
use workriver::ids::{AgentId, ThingId};
use workriver_chat::{Posts, Recipient, Turn, Who};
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
    state: State,
    by: String,
    recipient: Option<String>,
    agent: Option<String>,
    generation: Option<u32>,
    turn: Option<u32>,
    request: Option<String>,
    order_no: u32,
    arrival_no: i64,
    handed_to: Option<u32>,
    not_made: u32,
}

fn snapshot(k: &Keeper) -> BTreeMap<String, Snap> {
    let raw = k.w.n.raw();
    let mut st = raw.prepare("SELECT thing_id, kind, state, by, recipient, agent_id, generation, turn, request, order_no, arrival_no, handed_to, not_made FROM delivery").unwrap();
    st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Snap {
                kind: Kind::from_code(&r.get::<_, String>(1)?).unwrap(),
                state: State::from_code(&r.get::<_, String>(2)?).unwrap(),
                by: r.get(3)?,
                recipient: r.get(4)?,
                agent: r.get(5)?,
                generation: r.get(6)?,
                turn: r.get(7)?,
                request: r.get(8)?,
                order_no: r.get(9)?,
                arrival_no: r.get(10)?,
                handed_to: r.get(11)?,
                not_made: r.get(12)?,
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

/// The object a delivery's exclusion is about (B5): a message's agent; an answer's request,
/// a stop's turn, a close's generation, each of its agent.
fn object(s: &Snap) -> (Kind, Option<String>, Option<u32>, Option<u32>, Option<String>) {
    match s.kind {
        Kind::Message => (s.kind, s.agent.clone(), None, None, None),
        Kind::Answer => (s.kind, s.agent.clone(), s.generation, None, s.request.clone()),
        Kind::Stop => (s.kind, s.agent.clone(), s.generation, s.turn, None),
        Kind::Close => (s.kind, s.agent.clone(), s.generation, None, None),
    }
}

fn action(thing: &str, s: &Snap) -> String {
    match s.kind {
        Kind::Message => format!("prompt:{thing}/{}", s.recipient.clone().unwrap()),
        Kind::Answer | Kind::Stop => format!("order:{thing}"),
        Kind::Close => format!("close:{}/{}", s.agent.clone().unwrap(), s.generation.unwrap()),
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

/// The model's choice (invariant 5), from the rows alone.
fn expected(rows: &BTreeMap<String, Snap>, void: &HashSet<String>, agent: &AgentId, generation: u32, s: &Situation, carries: &Carries) -> Option<String> {
    let me = Some(agent.to_string());
    let busy = |o: &(Kind, Option<String>, Option<u32>, Option<u32>, Option<String>)| {
        rows.values().any(|r| &object(r) == o && (r.state == State::Handed || (r.kind == Kind::Message && r.state == State::Taken)))
    };
    rows.iter()
        .filter(|(t, r)| {
            r.agent == me
                && r.state == State::Waiting
                && r.handed_to.is_none_or(|h| h < generation)
                && carries.what.iter().any(|w| w == name(r.kind))
                && !busy(&object(r))
                && !void.contains(*t)
                && match r.kind {
                    Kind::Message => s.free,
                    Kind::Answer => r.generation == Some(generation) && s.open.iter().any(|o| Some(o) == r.request.as_ref()),
                    Kind::Stop => r.generation == Some(generation) && s.turn.is_some() && s.turn == r.turn,
                    Kind::Close => r.generation == Some(generation),
                }
        })
        .min_by_key(|(_, r)| (r.order_no, r.arrival_no))
        .map(|(t, r)| action(t, r))
}

struct Sim {
    k: Keeper,
    c: Crew,
    rng: Rng,
    rows: BTreeMap<String, Snap>,
    /// Per thing: how many times it was handed.
    hands: HashMap<String, u32>,
    /// The things whose take-back was asked.
    void: HashSet<String>,
    /// The things that ever ended `no_effect`, `unknown` or `moot`.
    failed: HashSet<String>,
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

    fn step(&mut self) {
        let agents = self.agents();
        let a = agents[self.rng.below(3)].clone();
        let g = self.generation(&a);
        match self.rng.below(100) {
            0..=24 => self.post(&a),
            25..=31 => self.order(&a, Kind::Answer, g),
            32..=37 => self.order(&a, Kind::Stop, g),
            38..=40 => self.order(&a, Kind::Close, g),
            41..=64 => self.take(&a, g),
            65..=79 => self.report(&a, g),
            80..=86 => self.turn_ended(&a, g),
            87..=91 => self.take_back(),
            92..=95 => self.request_ended(&a, g),
            _ => self.restart(&a, g),
        }
    }

    fn post(&mut self, to: &AgentId) {
        let lead = Who::Agent { id: self.c.team.lead.id.clone(), role: Role::Teamlead };
        let other = if *to == self.c.x.id { &self.c.y.id } else { &self.c.x.id };
        let worker = Who::Agent { id: other.clone(), role: Role::Worker };
        let who = [Who::Human, Who::System, lead, worker][self.rng.below(4)].clone();
        let recipient = if self.rng.chance(15) { Recipient::Teamlead } else { Recipient::Agent(to.clone()) };
        if matches!((&who, &recipient), (Who::Agent { role: Role::Teamlead, .. }, Recipient::Teamlead)) {
            return;
        }
        self.k.post(&self.c, who, recipient, "a message");
        self.k.arrive(&self.me());
    }

    fn order(&mut self, a: &AgentId, kind: Kind, g: u32) {
        let generation = if g > 1 && self.rng.chance(10) { g - 1 } else { g };
        let by = [Sender::User, Sender::System, Sender::Agent(self.c.team.lead.id.clone())][self.rng.below(3)].clone();
        let new = NewThing {
            kind,
            thing: ThingId::new(),
            origin: if matches!(by, Sender::User) { Origin::Row } else { Origin::Local },
            by,
            project: self.k.w.project.clone(),
            intent: Some(self.c.team.intent.clone()),
            agent: a.clone(),
            generation,
            turn: (kind == Kind::Stop).then(|| 1 + self.rng.below(3) as u32),
            request: (kind == Kind::Answer).then(|| format!("r{}", self.rng.below(3))),
        };
        self.k.w.n.b.write(&self.me(), |u| self.k.d().arrive(u, &new)).unwrap();
    }

    fn take(&mut self, a: &AgentId, g: u32) {
        let s = Situation {
            free: self.rng.chance(60),
            turn: self.rng.chance(50).then(|| 1 + self.rng.below(3) as u32),
            open: (0..3).filter(|_| self.rng.chance(40)).map(|i| format!("r{i}")).collect(),
        };
        let mut what: Vec<String> = ["prompt", "stop", "answer", "close"].iter().filter(|_| self.rng.chance(85)).map(|w| w.to_string()).collect();
        if what.is_empty() {
            what.push("prompt".into());
        }
        let carries = Carries { what, answers: vec!["option".into()] };
        let want = expected(&self.rows, &self.void, a, g, &s, &carries);
        let got: Option<Ask> = self.k.d().take(&self.me(), a, g, &s, &carries).unwrap();
        assert_eq!(got.as_ref().map(|a| a.action.clone()), want, "5: the first that can be attempted, by the two numbers");
        if let Some(ask) = got {
            assert_eq!(ask.generation, g);
            let now = snapshot(&self.k);
            // Two closes of one generation share an action id: one of them is the attempt.
            let recorded = now.iter().any(|(t, r)| action(t, r) == ask.action && r.state == State::Handed && r.handed_to == Some(g));
            assert!(recorded, "3: {} is recorded handed to {g} before it is given", ask.action);
        }
    }

    /// One of the in-progress or unknown deliveries of the agent, with a report its kind can
    /// have, or any other report.
    fn report(&mut self, a: &AgentId, g: u32) {
        let mine: Vec<(String, Snap)> = self
            .rows
            .iter()
            .filter(|(_, r)| r.agent.as_deref() == Some(a.as_str()) && matches!(r.state, State::Handed | State::Taken | State::Unknown))
            .map(|(t, r)| (t.clone(), r.clone()))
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
            Report::InDoubt,
            Report::Used,
            Report::Closed,
        ];
        let report = reports[self.rng.below(reports.len())].clone();
        let generation = if self.rng.chance(90) { r.handed_to.unwrap_or(g) } else { g + 1 };
        self.k.d().report(&self.me(), a, generation, &action(t, r), report).unwrap();
    }

    fn turn_ended(&mut self, a: &AgentId, g: u32) {
        let turn = 1 + self.rng.below(3) as u32;
        let named = |k: Kind| {
            self.rows
                .iter()
                .find(|(_, r)| r.kind == k && r.agent.as_deref() == Some(a.as_str()) && matches!(r.state, State::Handed | State::Taken) && r.handed_to == Some(g) && (k == Kind::Message || r.turn == Some(turn)))
                .map(|(t, r)| action(t, r))
        };
        let by_action = named(Kind::Message).filter(|_| self.rng.chance(70));
        let stopped_by = named(Kind::Stop).filter(|_| self.rng.chance(50));
        let how = [TurnEnd::Finished, TurnEnd::Interrupted, TurnEnd::Unknown][self.rng.below(3)];
        self.k.objects.with(|m| m.turns_ended.insert((a.clone(), g, turn)));
        let posts = if self.rng.chance(50) { Posts::Complete } else { Posts::Unknown };
        self.k.d().turn_ended(&self.me(), &Turn { agent: a.clone(), generation: g, n: turn }, how, by_action.as_deref(), stopped_by.as_deref(), posts).unwrap();
    }

    fn take_back(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let i = self.rng.below(self.rows.len());
        let (t, r) = self.rows.iter().nth(i).map(|(t, r)| (t.clone(), r.clone())).unwrap();
        let thing = ThingId::parse(&t).unwrap();
        if r.kind == Kind::Message {
            let n = &self.k.w.n;
            let user = n.user_of();
            let scope = n.b.read(|v| workriver::access::chat::scope(n.b, v, &user.principal(v)?)).unwrap();
            let id = workriver::ids::MessageId::parse(&t).unwrap();
            if n.b.write(&Side::Project, |u| n.chat.request_void(u, &scope, id.clone()).map_err(workriver::access::Error::from)).is_err() {
                return;
            }
        } else {
            self.k.objects.with(|m| m.void.insert(thing.clone()));
        }
        self.void.insert(t);
        let state = self.k.d().take_back(&self.me(), &thing).unwrap();
        if self.rng.chance(50) {
            self.k.d().take_backs(&self.me(), 50).unwrap();
        }
        assert!(state.is_some());
    }

    fn request_ended(&mut self, a: &AgentId, g: u32) {
        let request = format!("r{}", self.rng.below(3));
        self.k.objects.with(|m| m.ended.insert(request.clone()));
        self.k.w.n.b.write(&self.me(), |u| self.k.d().gone(u, &workriver::delivery::Of::Request { agent: a.clone(), generation: g, request: request.clone() }, Reason::RequestEnded)).unwrap();
    }

    /// The generation is known dead: its file decides, its close is the daemon's, and the
    /// agent comes back at the next generation.
    fn restart(&mut self, a: &AgentId, g: u32) {
        let files = [FileShows::NoMark, FileShows::Mark, FileShows::Echo, FileShows::Unreadable];
        let f = files[self.rng.below(4)];
        let done = self.k.d().dead(&self.me(), a, g, &|_| f).unwrap();
        self.k.w.n.b.write(&self.me(), |u| self.k.d().died(u, a, g)).unwrap();
        for (agent, generation) in done.sweep {
            self.k.d().swept(&self.me(), &agent, generation).unwrap();
        }
        self.k.objects.with(|m| {
            m.present.insert(a.clone(), g + 1);
            m.fenced.retain(|(x, _)| x != a);
            m.closed.retain(|(x, _)| x != a);
        });
        if *a == self.c.team.lead.id {
            self.k.d().claim(&self.me(), &Recipient::Teamlead, &self.k.w.project, Some(&self.c.team.intent)).unwrap();
        }
    }

    /// Checks the invariants against the rows before the step, then keeps the new ones.
    fn check(&mut self) {
        let now = snapshot(&self.k);
        for (t, r) in &now {
            let before = self.rows.get(t);
            if let Some(b) = before {
                assert_eq!((b.kind, b.order_no, b.arrival_no, &b.by), (r.kind, r.order_no, r.arrival_no, &r.by), "{t}: the kind and the two numbers never change");
            }
            let from = before.map(|b| b.state);
            if from != Some(r.state) {
                // 6: a row of the table.
                assert!(
                    ROWS.iter().any(|row| row.kinds.contains(&r.kind) && row.from.contains(&from) && row.to.contains(&Some(r.state))),
                    "6: {t} {:?} from {from:?} to {:?} is no row",
                    r.kind,
                    r.state
                );
                if let Some(old) = from {
                    // 1: what is known only grows.
                    assert!(!is_end(old) || (old == State::Unknown && r.state == State::Effect), "1: {t} left the end {old:?} for {:?}", r.state);
                    if matches!(old, State::Handed | State::Taken) && r.state == State::Waiting {
                        assert_eq!(r.not_made, before.unwrap().not_made + 1, "1: {t} back to waiting without the count");
                    }
                }
                if r.state == State::Handed {
                    // 2: at most one attempt that may have reached the object.
                    let n = self.hands.entry(t.clone()).or_insert(0);
                    assert_eq!(*n, r.not_made, "2: {t} handed again though an attempt was not shown not made");
                    assert!(before.and_then(|b| b.handed_to).is_none_or(|h| Some(h) < r.handed_to), "2: {t} handed again to the same generation");
                    *n += 1;
                }
            }
        }
        // 4: one attempt of a kind on an object.
        let mut busy: HashMap<_, Vec<&String>> = HashMap::new();
        for (t, r) in &now {
            if r.state == State::Handed || (r.kind == Kind::Message && r.state == State::Taken) {
                busy.entry(object(r)).or_default().push(t);
            }
        }
        for (o, ts) in &busy {
            assert!(ts.len() <= 1, "4: {o:?} has {} attempts in progress: {ts:?}", ts.len());
        }
        // 7: the sender of what did not get through is told once, and not again when an
        // `unknown` later becomes `effect`; nobody else.
        let told = notices(&self.k);
        for (t, r) in &now {
            if matches!(r.state, State::NoEffect | State::Unknown | State::Moot) {
                self.failed.insert(t.clone());
            }
            let tell = self.failed.contains(t) && r.by != "workriver";
            assert_eq!(told.get(t).copied().unwrap_or(0), usize::from(tell), "7: {t} {:?} by {}", r.state, r.by);
        }
        self.rows = now;
    }
}

fn run(seed: u64, steps: usize) {
    let k = Keeper::new();
    let c = k.crew();
    let mut sim = Sim { k, c, rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), rows: BTreeMap::new(), hands: HashMap::new(), void: HashSet::new(), failed: HashSet::new() };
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
    // The model itself: the first by (order number, arrival number), whatever came first.
    let a = AgentId::parse("0193a000-0000-7000-8000-0000000000a1").unwrap();
    let row = |order_no, arrival_no| Snap {
        kind: Kind::Message,
        state: State::Waiting,
        by: "human".into(),
        recipient: Some(format!("agent:{a}")),
        agent: Some(a.to_string()),
        generation: None,
        turn: None,
        request: None,
        order_no,
        arrival_no,
        handed_to: None,
        not_made: 0,
    };
    let rows: BTreeMap<String, Snap> = [("t1".to_string(), row(4000, 1)), ("t2".to_string(), row(1000, 3)), ("t3".to_string(), row(1000, 2))].into_iter().collect();
    let carries = Carries { what: vec!["prompt".into()], answers: Vec::new() };
    let free = Situation { free: true, turn: None, open: Vec::new() };
    assert_eq!(expected(&rows, &HashSet::new(), &a, 1, &free, &carries), Some(format!("prompt:t3/agent:{a}")));
}
