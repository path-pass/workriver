//! Random histories against `delivery` over the real backend and chat, checked after every
//! step against R6's model (delivery.md): a row not ended takes what its agent's sidecar
//! states, an ended row never changes, and an agent's statement of a row it does not have
//! changes nothing. The steps: posts to an agent or a role, orders written, take-backs, the
//! statements of each agent's sidecar (of its own rows mostly; of ended rows, of another's
//! rows and of no row at all too), and sweeps of closes.
//! Invariants after each step:
//!
//! 1. Every row is the model's: its state, its reason, and a message's start and turn as last
//!    stated.
//! 2. Every message to an agent or a role has its row, written in the unit of its post; the
//!    only other rows are the notices of section 9, posted by the system.
//! 3. Whoever sent a delivery that ended `not_done` or `unknown` is told once, and nobody else
//!    and of nothing else (the system as sender is nobody; a stop of a turn already over tells nobody).
//! 4. What a `give` carries to an agent is each of its rows not ended, by (order number,
//!    written number), void where its take-back was asked, `begun` where it is.
//!
//! `DELIVERY_SEEDS` sets how many histories run (default 12), `DELIVERY_STEPS` their length.

mod node;

use std::collections::{BTreeMap, HashMap};

use node::deliver::{Crew, Keeper, thing};
use workriver::access::Role;
use workriver::delivery::{Kind, New, Order, Origin, Sender, State, Statement, close_id, order_id, prompt_id, reason};
use workriver::ids::{AgentId, ThingId};
use workriver_chat::{Recipient, Who};
use workriver_unit::Backend;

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

/// One row as the model holds it.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    id: String,
    agent: AgentId,
    kind: Kind,
    /// Who is told of its failure; none for the system.
    told: Option<String>,
    state: State,
    reason: Option<String>,
    generation: Option<u32>,
    turn: Option<u32>,
    void: bool,
    /// A message the user wrote (a take-back may be asked).
    by_user: bool,
}

/// One row as the store holds it, read behind the module's back.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    agent: String,
    state: State,
    reason: Option<String>,
    generation: Option<u32>,
    turn: Option<u32>,
    order_no: u32,
    no: i64,
}

fn snapshot(k: &Keeper) -> BTreeMap<String, Snap> {
    let raw = k.w.n.raw();
    let mut st = raw.prepare("SELECT thing_id, agent_id, state, reason, generation, turn, order_no, no FROM delivery").unwrap();
    st.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, Snap {
            agent: r.get(1)?,
            state: State::from_code(&r.get::<_, String>(2)?).unwrap(),
            reason: r.get(3)?,
            generation: r.get(4)?,
            turn: r.get(5)?,
            order_no: r.get(6)?,
            no: r.get(7)?,
        }))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// The notices of section 9 by the thing they are of: (how many, to whom).
fn notices(k: &Keeper) -> HashMap<String, (usize, Option<String>)> {
    let mut n: HashMap<String, (usize, Option<String>)> = HashMap::new();
    for m in k.w.n.messages().into_iter().filter(|m| m.kind == "delivery_failed") {
        let e = n.entry(m.record.unwrap()).or_default();
        e.0 += 1;
        e.1 = m.recipient;
    }
    n
}

fn is_notice(k: &Keeper, thing: &str) -> bool {
    k.w.n.raw().query_row("SELECT record_kind = 'delivery_failed' AND author = 'system' FROM message WHERE id = ?1", [thing], |r| r.get(0)).unwrap()
}

struct Sim {
    k: Keeper,
    c: Crew,
    rng: Rng,
    rows: BTreeMap<String, Row>,
}

const STATES: [State; 6] = [State::Waiting, State::Begun, State::Effect, State::NotDone, State::Unknown, State::TakenBack];
const REASONS: [&str; 6] = [reason::REFUSED, reason::NO_OUTPUT, reason::TURN_ENDED, reason::REQUEST_ENDED, reason::CANNOT_READ, reason::NOT_VISIBLE];

impl Sim {
    fn agents(&self) -> [AgentId; 3] {
        [self.c.x.id.clone(), self.c.y.id.clone(), self.c.team.lead.id.clone()]
    }

    fn step(&mut self) {
        match self.rng.below(100) {
            0..=24 => self.post(),
            25..=39 => self.order(),
            40..=44 => self.take_back(),
            45..=94 => self.state(),
            _ => self.sweep(),
        }
    }

    fn post(&mut self) {
        let agents = self.agents();
        let (to, agent) = match self.rng.below(4) {
            3 => (Recipient::Teamlead, self.c.team.lead.id.clone()),
            i => (Recipient::Agent(agents[i].clone()), agents[i].clone()),
        };
        let (who, told) = match self.rng.below(4) {
            0 => (Who::System, None),
            1 => (Who::Agent { id: self.c.y.id.clone(), role: Role::Worker }, Some(self.c.y.id.to_string())),
            2 => (Who::Agent { id: self.c.team.lead.id.clone(), role: Role::Teamlead }, Some(self.c.team.lead.id.to_string())),
            _ => (Who::Human, Some("user".to_string())),
        };
        let by_user = who == Who::Human;
        let m = self.k.post(&self.c, who, to.clone(), "a message");
        let row = Row { id: prompt_id(&thing(&m), &to.code()), agent, kind: Kind::Message, told, state: State::Waiting, reason: None, generation: None, turn: None, void: false, by_user };
        self.rows.insert(m.to_string(), row);
    }

    fn order(&mut self) {
        let agents = self.agents();
        let agent = agents[self.rng.below(3)].clone();
        let order = match self.rng.below(3) {
            0 => Order::Close,
            1 => Order::Stop { turn: 1 + self.rng.below(4) as u32 },
            _ => Order::Answer { request: 1 + self.rng.below(4) as u64 },
        };
        let (by, told) = match self.rng.below(3) {
            0 => (Sender::System, None),
            1 => (Sender::Agent(self.c.team.lead.id.clone()), Some(self.c.team.lead.id.to_string())),
            _ => (Sender::User, Some("user".to_string())),
        };
        let generation = 1 + self.rng.below(2) as u32;
        // An answer is the user's alone, written through W27 with its request's row.
        let (d, told) = match order {
            Order::Answer { request } => (self.k.row(&self.k.w.n.answer(&agent, generation, request, "accept")), Some("user".to_string())),
            _ => {
                let new = New { order, thing: ThingId::new(), origin: Origin::Local, by, agent: agent.clone(), generation };
                (self.k.on(|d, u| d.write(u, &new)), told)
            }
        };
        let id = match d.kind {
            Kind::Close => close_id(&d.thing),
            Kind::Answer | Kind::Stop => order_id(&d.thing),
            Kind::Message => unreachable!("an order's row is never a message's"),
        };
        let row = Row { id, agent, kind: d.kind, told, state: State::Waiting, reason: None, generation: d.generation, turn: d.turn, void: false, by_user: false };
        self.rows.insert(d.thing.to_string(), row);
    }

    fn take_back(&mut self) {
        let mine: Vec<String> = self.rows.iter().filter(|(_, r)| r.by_user).map(|(t, _)| t.clone()).collect();
        if mine.is_empty() {
            return;
        }
        let t = mine[self.rng.below(mine.len())].clone();
        let m = workriver::ids::MessageId::parse(&t).unwrap();
        workriver::inputs::take_back(self.k.w.n.b, self.k.w.n.chat, &self.k.w.n.user_caller(), &m).unwrap();
        self.rows.get_mut(&t).unwrap().void = true;
    }

    fn state(&mut self) {
        let agents = self.agents();
        let agent = agents[self.rng.below(3)].clone();
        let all: Vec<String> = self.rows.keys().cloned().collect();
        let own: Vec<String> = self.rows.iter().filter(|(_, r)| r.agent == agent && !r.state.ended()).map(|(t, _)| t.clone()).collect();
        // The one id made to name no delivery is marked here, by the generator: what to expect
        // of it is never asked of the code under test.
        let (id, malformed) = match self.rng.below(10) {
            0 => ("prompt:nothing".to_string(), true),
            1 if !all.is_empty() => (self.rows[&all[self.rng.below(all.len())]].id.clone(), false),
            _ if !own.is_empty() => (self.rows[&own[self.rng.below(own.len())]].id.clone(), false),
            _ => (close_id(&ThingId::new()), false),
        };
        let state = STATES[self.rng.below(STATES.len())];
        let reason = (state == State::NotDone).then(|| REASONS[self.rng.below(REASONS.len())].to_string());
        let s = Statement {
            id: id.clone(),
            state,
            reason: reason.clone(),
            generation: Some(1 + self.rng.below(2) as u32),
            turn: self.rng.chance(60).then(|| 1 + self.rng.below(5) as u32),
        };
        if malformed {
            let r = self.k.try_on(|d, u| d.stated(u, &agent, &s));
            assert!(matches!(&r, Err(f) if f.kind == workriver_unit::FaultKind::Broken), "[R6] an id that names no delivery is a fault: {r:?}");
            return;
        }
        self.k.on(|d, u| d.stated(u, &agent, &s));
        if let Some(r) = self.rows.values_mut().find(|r| r.id == id && r.agent == agent && !r.state.ended()) {
            r.state = state;
            r.reason = reason;
            if r.kind == Kind::Message {
                (r.generation, r.turn) = (s.generation, s.turn);
            }
        }
    }

    fn sweep(&mut self) {
        let closes: Vec<String> = self.rows.iter().filter(|(_, r)| r.kind == Kind::Close).map(|(t, _)| t.clone()).collect();
        if closes.is_empty() {
            return;
        }
        let t = closes[self.rng.below(closes.len())].clone();
        let r = &self.rows[&t];
        let (agent, g) = (r.agent.clone(), r.generation.expect("a close names its start"));
        // As the consumer does: a sweep for an open close accounts for its start (R8).
        let open = self.k.on(|d, u| {
            let open = d.swept(workriver::store::Sqlite::view(u), &agent, g, &ThingId::parse(&t).unwrap())?;
            if open {
                d.start_over(u, &agent, g)?;
            }
            Ok(open)
        });
        assert_eq!(open, !r.state.ended(), "[R8] a sweep's close is open while it is not ended");
        if open {
            for r in self.rows.values_mut().filter(|r| r.kind == Kind::Close && r.agent == agent && r.generation == Some(g) && !r.state.ended()) {
                (r.state, r.reason) = (State::Effect, None);
            }
        }
    }

    fn check(&mut self) {
        let store = snapshot(&self.k);
        // 2: what the store has that the model does not is a notice, written waiting.
        for (t, s) in &store {
            if !self.rows.contains_key(t) {
                assert!(is_notice(&self.k, t), "[2] a row nobody wrote: {t} {s:?}");
                let agent = AgentId::parse(&s.agent).unwrap();
                let id = prompt_id(&ThingId::parse(t).unwrap(), &Recipient::Agent(agent.clone()).code());
                self.rows.insert(t.clone(), Row { id, agent, kind: Kind::Message, told: None, state: s.state, reason: s.reason.clone(), generation: None, turn: None, void: false, by_user: false });
                assert_eq!(s.state, State::Waiting, "[2] a notice is written waiting");
            }
        }
        // 1: every row is the model's.
        assert_eq!(store.len(), self.rows.len(), "[2] every message and order has its row");
        for (t, r) in &self.rows {
            let s = &store[t];
            assert_eq!((s.agent.as_str(), s.state, &s.reason), (r.agent.as_str(), r.state, &r.reason), "[1] {t} {r:?}");
            if r.kind == Kind::Message {
                assert_eq!((s.generation, s.turn), (r.generation, r.turn), "[1] the start and turn last stated of {t}");
            }
        }
        // 3: the notices.
        let told = notices(&self.k);
        for (t, r) in &self.rows {
            let failed = match r.state {
                State::Unknown => true,
                State::NotDone => r.kind != Kind::Stop || r.reason.as_deref() != Some(reason::TURN_ENDED),
                _ => false,
            };
            let want = match (&r.told, failed) {
                (Some(who), true) => Some((1, Some(who.clone()))),
                _ => None,
            };
            assert_eq!(told.get(t).cloned(), want, "[3] the notice of {t} {r:?}");
        }
        assert!(told.keys().all(|t| self.rows.contains_key(t)), "[3] a notice of nothing");
        // 4: what a give carries.
        for a in self.agents() {
            let given = self.k.w.n.b.read(|v| self.k.d().given(v, &a)).unwrap();
            let mut want: Vec<(&String, &Row)> = self.rows.iter().filter(|(_, r)| r.agent == a && !r.state.ended()).collect();
            want.sort_by_key(|(t, _)| (store[*t].order_no, store[*t].no));
            let want: Vec<(String, bool, bool)> = want.iter().map(|(_, r)| (r.id.clone(), r.void, r.state == State::Begun)).collect();
            let got: Vec<(String, bool, bool)> = given.iter().map(|g| (g.id.clone(), g.void, g.begun)).collect();
            assert_eq!(got, want, "[4] the give of {a}");
        }
    }
}

fn run(seed: u64, steps: usize) {
    let k = Keeper::new();
    let c = k.crew();
    // Before the history, the one row the team's making wrote: W12's notice to the teamlead
    // (agents-cli.md 5.2), a system message, waiting.
    let mut rows = BTreeMap::new();
    for (t, s) in snapshot(&k) {
        let text: String = k.w.n.raw().query_row("SELECT text FROM message WHERE id = ?1", [t.as_str()], |r| r.get(0)).unwrap();
        assert_eq!((text.as_str(), s.agent.as_str(), s.state), ("This intent is delegated to you.", c.team.lead.id.as_str(), State::Waiting));
        let id = prompt_id(&ThingId::parse(&t).unwrap(), &Recipient::Teamlead.code());
        rows.insert(t, Row { id, agent: c.team.lead.id.clone(), kind: Kind::Message, told: None, state: s.state, reason: None, generation: None, turn: None, void: false, by_user: false });
    }
    let mut sim = Sim { k, c, rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), rows };
    for i in 0..steps {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sim.step();
            sim.check();
        }));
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

/// The model is the store's rule, not a copy of it: a history that states an ended row and a
/// row of another agent keeps both as they were.
#[test]
fn the_model_keeps_an_ended_row_and_another_agent_s_row() {
    let k = Keeper::new();
    let c = k.crew();
    let mut sim = Sim { k, c, rng: Rng(7), rows: BTreeMap::new() };
    sim.post();
    let (t, r) = sim.rows.iter().next().map(|(t, r)| (t.clone(), r.clone())).unwrap();
    for (agent, state) in [(r.agent.clone(), State::Effect), (r.agent.clone(), State::Unknown)] {
        let s = Statement { id: r.id.clone(), state, reason: None, generation: Some(1), turn: Some(2) };
        sim.k.on(|d, u| d.stated(u, &agent, &s));
    }
    let other = sim.agents().into_iter().find(|a| *a != r.agent).unwrap();
    let s = Statement { id: r.id.clone(), state: State::NotDone, reason: Some(reason::REFUSED.into()), generation: Some(1), turn: None };
    sim.k.on(|d, u| d.stated(u, &other, &s));
    assert_eq!(snapshot(&sim.k)[&t].state, State::Effect);
}
