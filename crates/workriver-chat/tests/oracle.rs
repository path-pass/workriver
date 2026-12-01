//! The hand-over lookup against a naive reference. Random histories on three machines (H the
//! page machine, X the team machine, G a second page machine whose P diverges), built through
//! the real store and chat's outward functions only: posts for an agent's id and for its role
//! in several channels and threads, written in P and in machine streams; placement by the
//! orderer, some late, some never; acceptance, confirmation, ends and turns' ends on the side
//! the message names and on another; increments carried in different orders and in part;
//! whole contents of P and of a machine stream replacing a copy (rows removed, added again in
//! another order, a P of another history); the orderer changed or lost (P's delegation rows);
//! a unit rolled back; a new generation of the agent.
//!
//! After every step, on every machine, `next_for` (each agent, inputs open and held),
//! `waiting` and `in_progress` (each side) are compared with what a reference computes by
//! scanning every row of chat's tables: no bound, no cache, nothing derived.
//!
//! `ORACLE_HISTORIES` sets how many histories run (default below); `ORACLE_SEED` runs one.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use workriver_chat::*;
use workriver_store::rusqlite::{Connection, OpenFlags, params};
use workriver_store::{Replace, Stream};
use workriver_unit::Side;

const DEFAULT_HISTORIES: u64 = 400;
const STEPS: usize = 80;

/// A small deterministic generator (xorshift64*), so a seed names one history.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

/// A side's `owner` as stored.
fn owner(side: &Side) -> String {
    match side {
        Side::Project => "hub".into(),
        Side::Machine(m) => m.to_string(),
    }
}

fn code(r: &Recipient) -> String {
    match r {
        Recipient::Human => "human".into(),
        Recipient::Agent(id) => format!("agent:{id}"),
        Recipient::Manager => "manager".into(),
        Recipient::Teamlead => "teamlead".into(),
    }
}

// ---------------------------------------------------------------------------------------
// The reference: every row read, the rules applied by hand.
// ---------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Row {
    id: String,
    created_at: String,
    project: String,
    intent: Option<String>,
    recipient: Option<String>,
    side: Option<String>,
    ord: Option<i64>,
}

#[derive(Clone, Debug)]
struct Receipt {
    message: String,
    recipient: String,
    owner: String,
    agent: Option<String>,
    progress: String,
    reason: Option<String>,
}

/// One machine's chat records as they are.
struct Records {
    messages: BTreeMap<String, Row>,
    /// (message, owner) -> pos.
    order: BTreeMap<(String, String), i64>,
    receipts: Vec<Receipt>,
    /// intent -> (project, team).
    delegation: BTreeMap<String, (String, String)>,
}

fn records(c: &Connection) -> Records {
    let mut st = c.prepare("SELECT id, created_at, project_id, intent_id, recipient, recipient_side, ord FROM message").unwrap();
    let messages = st
        .query_map([], |r| {
            Ok(Row { id: r.get(0)?, created_at: r.get(1)?, project: r.get(2)?, intent: r.get(3)?, recipient: r.get(4)?, side: r.get(5)?, ord: r.get(6)? })
        })
        .unwrap()
        .map(|r| r.unwrap())
        .map(|r| (r.id.clone(), r))
        .collect();
    let mut st = c.prepare("SELECT message_id, owner, pos FROM chat_order").unwrap();
    let order = st.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?))).unwrap().map(|r| r.unwrap()).collect();
    let mut st = c.prepare("SELECT message_id, recipient, owner, agent_id, progress, reason FROM chat_delivery").unwrap();
    let receipts = st
        .query_map([], |r| Ok(Receipt { message: r.get(0)?, recipient: r.get(1)?, owner: r.get(2)?, agent: r.get(3)?, progress: r.get(4)?, reason: r.get(5)? }))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let mut st = c.prepare("SELECT id, project_id, team FROM delegation").unwrap();
    let delegation = st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?)))).unwrap().map(|r| r.unwrap()).collect();
    Records { messages, order, receipts, delegation }
}

impl Records {
    /// The receipt of the side the message names.
    fn receipt(&self, m: &Row) -> Option<&Receipt> {
        let (r, s) = (m.recipient.as_ref()?, m.side.as_ref()?);
        self.receipts.iter().find(|d| d.message == m.id && d.recipient == *r && d.owner == *s)
    }

    fn in_progress(d: &Receipt) -> bool {
        d.progress == "accepted" || (d.progress == "unconfirmed" && d.reason.is_none())
    }

    fn busy(&self, agent: &str) -> bool {
        self.receipts.iter().any(|d| {
            d.agent.as_deref() == Some(agent)
                && Self::in_progress(d)
                && match self.messages.get(&d.message) {
                    None => true,
                    Some(m) => m.side.as_deref() == Some(d.owner.as_str()),
                }
        })
    }

    /// The channel `(project, intent)`'s orderer now, or none.
    fn orderer(&self, project: &str, intent: Option<&str>) -> Option<String> {
        match intent {
            None => Some("hub".into()),
            Some(i) => self.delegation.get(i).filter(|(p, _)| p == project).map(|(_, t)| t.clone()),
        }
    }

    fn readable(&self, scope: &Scope, m: &Row) -> bool {
        if self.orderer(&m.project, m.intent.as_deref()).is_none() {
            return false;
        }
        match &scope.read {
            Places::All => true,
            Places::Project(p) => p.as_str() == m.project,
            Places::Intent(i) => m.intent.as_deref() == Some(i.as_str()),
            Places::Thread { .. } => unreachable!(),
        }
    }

    /// `next_for`, by scanning.
    fn next_for(&self, scope: &Scope, inputs: Inputs) -> Option<(String, String, bool, Option<i64>, bool)> {
        let Who::Agent { id, role } = &scope.who else { panic!("an agent's scope") };
        let agent = id.to_string();
        if self.busy(&agent) {
            return None;
        }
        // (code, project filter, intent filter, the side that answers for it now): a role's
        // message waits here only when it names that side (chat.md 3.2).
        type Wants = (String, Option<String>, Option<String>, Option<String>);
        let mut who: Vec<Wants> = vec![(format!("agent:{agent}"), None, None, None)];
        match (role, &scope.read) {
            (Role::Manager, Places::Project(p)) => who.push(("manager".into(), Some(p.to_string()), None, Some("hub".into()))),
            (Role::Teamlead, Places::Intent(i)) => {
                if let Some((p, team)) = self.delegation.get(i.as_str()) {
                    who.push(("teamlead".into(), Some(p.clone()), Some(i.to_string()), Some(team.clone())));
                }
            }
            _ => {}
        }
        let covers = |w: &Wants, m: &Row| {
            m.recipient.as_deref() == Some(w.0.as_str())
                && w.1.as_ref().is_none_or(|p| *p == m.project)
                && w.2.as_ref().is_none_or(|i| m.intent.as_ref() == Some(i))
                && w.3.as_ref().is_none_or(|side| m.side.as_ref() == Some(side))
        };
        let waiting = |m: &&Row| self.receipt(m).is_none();
        let pending = |m: &Row| (m.id.clone(), m.recipient.clone().unwrap(), m.ord.is_some(), m.ord, self.readable(scope, m));
        if inputs == Inputs::Open {
            let mut best: Option<&Row> = None;
            for w in &who {
                let first = self.messages.values().filter(|m| m.ord.is_some() && covers(w, m)).filter(waiting).min_by_key(|m| m.ord);
                if let Some(c) = first
                    && best.is_none_or(|b| c.ord < b.ord)
                {
                    best = Some(c);
                }
            }
            if let Some(b) = best {
                return Some(pending(b));
            }
        }
        let spoken: Vec<&Row> = self.messages.values().filter(|m| m.ord.is_none() && who.iter().any(|w| covers(w, m))).collect();
        let channels: BTreeSet<(String, Option<String>)> = spoken.iter().map(|m| (m.project.clone(), m.intent.clone())).collect();
        let mut heads: Vec<&Row> = Vec::new();
        for (project, intent) in channels {
            let codes: Vec<&Wants> =
                who.iter().filter(|w| w.1.as_ref().is_none_or(|p| *p == project) && w.2.as_ref().is_none_or(|i| intent.as_ref() == Some(i))).collect();
            let open: Vec<&Row> = spoken.iter().copied().filter(|m| m.project == project && m.intent == intent && codes.iter().any(|w| covers(w, m))).filter(waiting).collect();
            fn by_unplaced<'r>(of: &[&'r Row]) -> Option<&'r Row> {
                of.iter().copied().min_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)))
            }
            let head = match self.orderer(&project, intent.as_deref()) {
                Some(o) => {
                    let placed = open.iter().copied().filter_map(|m| self.order.get(&(m.id.clone(), o.clone())).map(|p| (*p, m))).min_by_key(|(p, _)| *p);
                    match placed {
                        Some((_, m)) => Some(m),
                        None => by_unplaced(&open.iter().copied().filter(|m| !self.order.contains_key(&(m.id.clone(), o.clone()))).collect::<Vec<_>>()),
                    }
                }
                None => by_unplaced(&open),
            };
            heads.extend(head);
        }
        heads.into_iter().min_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id))).map(pending)
    }

    /// `waiting`, by scanning: the side's inputs with no receipt, by `ord`.
    fn waiting(&self, side: &str, limit: usize) -> Vec<(String, i64)> {
        let mut w: Vec<(i64, String)> =
            self.messages.values().filter(|m| m.side.as_deref() == Some(side) && m.ord.is_some() && self.receipt(m).is_none()).map(|m| (m.ord.unwrap(), m.id.clone())).collect();
        w.sort();
        w.into_iter().take(limit).map(|(o, id)| (id, o)).collect()
    }

    /// `in_progress`, by scanning.
    fn in_progress_of(&self, side: &str) -> Vec<(String, String, String, bool)> {
        let mut v: Vec<(String, String, String, bool)> = self
            .receipts
            .iter()
            .filter(|d| d.owner == side && Self::in_progress(d))
            .filter_map(|d| match self.messages.get(&d.message) {
                None => Some((d.message.clone(), d.recipient.clone(), d.progress.clone(), false)),
                Some(m) if m.side.as_deref() == Some(side) => Some((d.message.clone(), d.recipient.clone(), d.progress.clone(), true)),
                Some(_) => None,
            })
            .collect();
        v.sort();
        v
    }
}

// ---------------------------------------------------------------------------------------
// The world and its steps.
// ---------------------------------------------------------------------------------------

struct World {
    nodes: [Node; 3],
    raw: [Connection; 3],
    rng: Rng,
    /// Main-line messages of the intent channel posted by X, for replies.
    roots: Vec<MessageId>,
    log: Vec<String>,
    /// The page machine that wrote P last: 0 (H) or 2 (G).
    writer: usize,
    /// This history's weights of the step kinds, in the order of `step`.
    weights: [u64; 11],
    /// A drain under way: the agent (as `agent` numbers them) and how many takes are left.
    streak: Option<(usize, usize)>,
    /// This history's weights of the recipients a post names, in the order of `post`.
    to: [u64; 10],
    /// This history syncs mostly by whole contents (a machine away past the retention limit).
    by_whole: bool,
    /// This history's weights of the kinds of post, in the order of `post`.
    kinds: [u64; 10],
}

const NAMES: [&str; 3] = ["H", "X", "G"];
const IDS: [&str; 3] = [H, X, G];

fn reader(n: &Node) -> Connection {
    Connection::open_with_flags(n.path(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn streams() -> [Stream; 3] {
    [Stream::PROJECT, Stream::machine(&mid(X)), Stream::machine(&mid(G))]
}

impl World {
    fn new(seed: u64) -> World {
        let nodes = [node_delegating(H), node_delegating(X), node_delegating(G)];
        let mut rng = Rng::new(seed);
        nodes[0].delegate(INTENT, X);
        nodes[0].delegate(OTHER_INTENT, X);
        nodes[0].delegate(HOME_INTENT, H);
        nodes[0].carry(&nodes[1], &Stream::PROJECT);
        if rng.chance(50) {
            nodes[0].carry(&nodes[2], &Stream::PROJECT);
        } else {
            // G's P is its own history, in which the team's intents are drafts: a channel
            // whose orderer is lost wherever it replaces P.
            nodes[2].delegate(HOME_INTENT, H);
            if rng.chance(50) {
                // Or one in which the team's intent is on H: a replacement moves the team
                // while messages for its teamlead wait on X's side.
                nodes[2].delegate(INTENT, H);
            }
        }
        let raw = [reader(&nodes[0]), reader(&nodes[1]), reader(&nodes[2])];
        // Each history has its own mix: posts, placing, carrying, taking the next, accepting
        // any, after the acceptance, replacing, delegating, doing one thing on both page
        // machines at once.
        // Squared, and most of them off in a third of the histories, so that some histories
        // do a few things many times.
        let focused = rng.chance(35);
        let weights = std::array::from_fn(|k| {
            let w = 1 + rng.below(10) as u64;
            if focused && ![0, 2, 3].contains(&k) && rng.chance(60) { 0 } else { w * w }
        });
        let to = std::array::from_fn(|_| if focused && rng.chance(60) { 0 } else { 1 + rng.below(6) as u64 });
        let by_whole = rng.chance(30);
        let kinds = std::array::from_fn(|k| if k > 0 && focused && rng.chance(50) { 0 } else { 1 + rng.below(4) as u64 });
        World { nodes, raw, rng, roots: Vec::new(), log: Vec::new(), writer: 0, weights, streak: None, to, by_whole, kinds }
    }

    /// Carries at most `most` packets of `stream` from `from` to `to`, stopping at the first
    /// the receiver refuses (a gap, another history).
    fn carry(&self, from: usize, to: usize, stream: &Stream, most: usize) -> usize {
        let (a, b) = (&self.nodes[from], &self.nodes[to]);
        let have = b.b.read_handle().progress(stream).unwrap().map_or(0, |p| p.mark.seq);
        let Ok(Some(packets)) = a.b.read_handle().packets_after(stream, have) else { return 0 };
        let mut n = 0;
        for p in packets.iter().take(most) {
            if b.b.apply(p).is_err() {
                break;
            }
            n += 1;
        }
        n
    }

    fn whole(&self, from: usize, to: usize, stream: &Stream, replace: Replace) -> bool {
        let Ok(w) = self.nodes[from].b.read_handle().build_whole(stream) else { return false };
        self.nodes[to].b.apply_whole(&w, replace).is_ok()
    }

    fn step(&mut self) {
        if let Some((who, left)) = self.streak {
            self.streak = (left > 1).then_some((who, left - 1));
            let what = self.take(who, Accept::NotAccepted(Reason::AgentClosed));
            self.log.push(what);
            return;
        }
        let total: u64 = self.weights.iter().sum();
        let mut roll = self.rng.next() % total;
        let mut kind = 0;
        while roll >= self.weights[kind] {
            roll -= self.weights[kind];
            kind += 1;
        }
        let what = match kind {
            0 => self.post(),
            1 => self.order(),
            2 => self.sync(),
            3 => self.take_next(),
            4 => self.accept_any(),
            5 => self.after_acceptance(),
            6 => self.replace(),
            7 => self.delegation(),
            8 => self.twin(),
            9 => self.burst(),
            _ => {
                // An agent's queue drained, one take and refusal per step.
                let who = self.rng.below(5);
                self.streak = Some((who, 2 + self.rng.below(12)));
                self.take(who, Accept::NotAccepted(Reason::AgentClosed))
            }
        };
        self.log.push(what);
    }

    /// Many messages at once from X to one recipient, in one channel: queues longer than a
    /// lookup looks at one by one.
    fn burst(&mut self) -> String {
        let (scope, place) = *self.rng.pick(&[(0, 0), (1, 0), (2, 1)]);
        let (scope, place) = ([lead(), worker(), manager()][scope].clone(), [intent_main(), project_main()][place].clone());
        let routing = self.rng.pick(&[to(WORKER, on(X)), to_lead(), to_manager(), to(MANAGER, Side::Project)]).clone();
        let k = 20 + self.rng.below(41);
        let n = &self.nodes[1];
        let posted = n
            .write(&on(X), |u| {
                let mut posted = 0;
                for _ in 0..k {
                    if n.chat.post(u, &scope, place.clone(), "m", routing.clone(), AuthorTurn(None), None).is_ok() {
                        posted += 1;
                    }
                }
                Ok(posted)
            })
            .unwrap_or(0);
        format!("X posts {posted} at once as {:?} to {:?}", scope.who, routing.recipient)
    }

    /// The same work on both page machines, back to back (their clocks may agree to the
    /// millisecond): each takes the manager's next and refuses or accepts it, or each places
    /// what arrived in P.
    fn twin(&mut self) -> String {
        let place = self.rng.chance(40);
        let outcome = self.outcome();
        let limit = 1 + self.rng.below(3) as u32;
        let mut what = Vec::new();
        if place {
            for at in [0, 2] {
                let n = &self.nodes[at];
                let k = n.write(&Side::Project, |u| n.chat.order_arrived(u, &Side::Project, limit)).unwrap_or(0);
                what.push(format!("{} places {k} in P", NAMES[at]));
            }
        } else {
            // One machine's head, taken up on both, back to back.
            let from = *self.rng.pick(&[0, 2]);
            let n = &self.nodes[from];
            if let Some(p) = n.read(|v| n.chat.next_for(v, &manager(), Inputs::Open)).unwrap() {
                for at in [from, 2 - from] {
                    let got = self.nodes[at].accept(&Side::Project, &p.key, &manager(), 1, outcome);
                    what.push(format!("{} takes {} for the manager: {got:?}", NAMES[at], p.key.message));
                }
            }
        }
        format!("both page machines: {}", what.join("; "))
    }

    fn post(&mut self) -> String {
        let r = &mut self.rng;
        let recipients = [
            to(WORKER, on(X)),
            to(WORKER, on(X)),
            to(LEAD, on(X)),
            to_lead(),
            to_manager(),
            to_manager(),
            to(MANAGER, Side::Project),
            to(WORKER, Side::Project),
            Routing::default(),
            to_user(),
        ];
        let total: u64 = self.to.iter().sum::<u64>().max(1);
        let mut roll = r.next() % total;
        let mut pick = 0;
        while pick + 1 < recipients.len() && roll >= self.to[pick] {
            roll -= self.to[pick];
            pick += 1;
        }
        let routing = recipients[pick].clone();
        let total: u64 = self.kinds.iter().sum();
        let mut roll = r.next() % total;
        let mut kind = 0;
        while roll >= self.kinds[kind] {
            roll -= self.kinds[kind];
            kind += 1;
        }
        let (who, side, scope, place) = match kind {
            // The team on X, in its two channels and in a thread.
            0..=4 => {
                let (scope, place) = match r.below(4) {
                    0 => (lead(), intent_main()),
                    1 => (worker(), intent_main()),
                    2 => (other_lead(), main_of(OTHER_INTENT)),
                    _ => match self.roots.last() {
                        Some(root) => (lead(), in_thread(root)),
                        None => (lead(), intent_main()),
                    },
                };
                (1, on(X), scope, place)
            }
            // G's agent in X's channel: placed by X once it arrives there; or an agent with
            // the project's scope writing from a team machine in the project channel, placed
            // by the page machine once it arrives in P's writer.
            5 => match r.below(3) {
                0 => (2, on(G), reviewer(), intent_main()),
                1 => (2, on(G), manager(), project_main()),
                _ => (1, on(X), manager(), project_main()),
            },
            // The user on the page machine that writes P (inputs), or the manager.
            6 | 7 => {
                let place = *r.pick(&[0, 1, 2]);
                let place = [project_main(), intent_main(), main_of(HOME_INTENT)][place].clone();
                (self.writer, Side::Project, user(), place)
            }
            8 => (self.writer, Side::Project, manager(), project_main()),
            // A unit that writes a task and its message, and fails: nothing of it stays.
            _ => {
                let _ = self.nodes[1].make_task(&on(X), "rolled back", true);
                return "a unit of X rolled back".into();
            }
        };
        let n = &self.nodes[who];
        let place_name = format!("{place:?}");
        let mut routing = routing;
        if side == Side::Project {
            // P's counter: one more than the highest `ord` of this copy of P.
            let top: i64 = self.raw[who].query_row("SELECT coalesce(max(ord), 0) FROM message WHERE owner = 'hub'", [], |r| r.get(0)).unwrap();
            routing.ord = Some(top + 1);
        }
        let got = n.post_as_is(&side, &scope, place.clone(), "m", routing.clone(), AuthorTurn(None));
        if let Ok(id) = &got
            && who == 1
            && place == intent_main()
        {
            self.roots.push(id.clone());
        }
        format!("{} posts as {:?} in {place_name} to {:?}: {}", NAMES[who], scope.who, routing.recipient, if got.is_ok() { "ok" } else { "refused" })
    }

    fn order(&mut self) -> String {
        let limit = 1 + self.rng.below(3) as u32;
        if self.rng.chance(70) {
            let n = self.nodes[1].write(&on(X), |u| self.nodes[1].chat.order_arrived(u, &on(X), limit)).unwrap_or(0);
            format!("X places {n}")
        } else {
            let w = self.writer;
            let n = self.nodes[w].write(&Side::Project, |u| self.nodes[w].chat.order_arrived(u, &Side::Project, limit)).unwrap_or(0);
            format!("{} places {n} in P", NAMES[w])
        }
    }

    fn sync(&mut self) -> String {
        let s = self.rng.below(3);
        let stream = &streams()[s];
        let from = match s {
            0 => {
                if self.rng.chance(80) {
                    self.writer
                } else {
                    self.rng.below(3)
                }
            }
            1 => 1,
            _ => 2,
        };
        let to = (from + 1 + self.rng.below(2)) % 3;
        if self.by_whole && self.rng.chance(70) {
            // From its writer, an ordinary whole; P from another copy, regardless.
            let replace = if s == 0 && from != self.writer { Replace::Regardless } else { Replace::Ordinary };
            let ok = self.whole(from, to, stream, replace);
            if ok && s == 0 && to != 1 && replace == Replace::Regardless {
                self.writer = to;
            }
            return format!("whole {} from {} to {} ({replace:?}): {ok}", stream.name(), NAMES[from], NAMES[to]);
        }
        let most = if self.rng.chance(50) { 1 } else { 1000 };
        let n = self.carry(from, to, stream, most);
        format!("carry {n} of {} from {} to {}", stream.name(), NAMES[from], NAMES[to])
    }

    /// The agents each machine may serve, with the side their receipts are written for.
    fn agent(&mut self) -> (usize, Scope, Side) {
        let who = self.rng.below(5);
        Self::agent_of(who)
    }

    fn agent_of(who: usize) -> (usize, Scope, Side) {
        match who {
            0 | 1 => (1, worker(), on(X)),
            2 => (1, lead(), on(X)),
            3 => (0, manager(), Side::Project),
            _ => (2, manager(), Side::Project),
        }
    }

    fn outcome(&mut self) -> Accept {
        if self.rng.chance(40) { Accept::Accepted } else { Accept::NotAccepted(Reason::AgentClosed) }
    }

    /// One take of the agent `who`'s next, refused, on its own side.
    fn take(&mut self, who: usize, outcome: Accept) -> String {
        let (at, scope, side) = Self::agent_of(who);
        let n = &self.nodes[at];
        let Some(p) = n.read(|v| n.chat.next_for(v, &scope, Inputs::Open)).unwrap() else { return format!("{}: nothing for {:?}", NAMES[at], scope.who) };
        let got = n.accept_with(&side, &p.key, Some(Target { scope: &scope, generation: 1 }), outcome, Inputs::Open);
        format!("{} drains {} for {:?}: {got:?}", NAMES[at], p.key.message, scope.who)
    }

    fn take_next(&mut self) -> String {
        let (at, scope, mut side) = self.agent();
        let inputs = if self.rng.chance(80) { Inputs::Open } else { Inputs::Held };
        let generation = if self.rng.chance(15) { 2 } else { 1 };
        let outcome = self.outcome();
        if self.rng.chance(5) {
            side = if side == Side::Project { on(X) } else { Side::Project };
        }
        let n = &self.nodes[at];
        let Some(p) = n.read(|v| n.chat.next_for(v, &scope, inputs)).unwrap() else { return format!("{}: nothing for {:?}", NAMES[at], scope.who) };
        let got = n.accept_with(&side, &p.key, Some(Target { scope: &scope, generation }), outcome, inputs);
        format!("{} takes {} for {:?} on {side:?}: {got:?}", NAMES[at], p.key.message, scope.who)
    }

    /// An acceptance of any message addressed to the agent, not the head.
    fn accept_any(&mut self) -> String {
        let (at, scope, side) = self.agent();
        let recs = records(&self.raw[at]);
        let Who::Agent { id, .. } = &scope.who else { unreachable!() };
        let mine: Vec<&Row> = recs
            .messages
            .values()
            .filter(|m| m.recipient.as_deref() == Some(&format!("agent:{id}")) || (m.recipient.as_deref() == Some("manager") && scope.read == Places::Project(project())))
            .collect();
        if mine.is_empty() {
            return "nothing to accept".into();
        }
        let m = (*self.rng.pick(&mine)).clone();
        let recipient = if m.recipient.as_deref() == Some("manager") { Recipient::Manager } else { Recipient::Agent(id.clone()) };
        let key = DeliveryKey { message: MessageId::parse(&m.id).unwrap(), recipient };
        let refuse = self.rng.chance(30);
        let outcome = self.outcome();
        let n = &self.nodes[at];
        let got = if refuse {
            n.accept_with(&side, &key, None, Accept::NotAccepted(Reason::NoTarget), Inputs::Open)
        } else {
            n.accept_with(&side, &key, Some(Target { scope: &scope, generation: 1 }), outcome, Inputs::Open)
        };
        format!("{} accepts {} directly: {got:?}", NAMES[at], m.id)
    }

    fn after_acceptance(&mut self) -> String {
        let at = self.rng.below(3);
        let sides = [Side::Project, on(X), on(G)];
        let side = self.rng.pick(&sides).clone();
        let n = &self.nodes[at];
        let open = n.read(|v| n.chat.in_progress(v, &side)).unwrap();
        if open.is_empty() {
            return "nothing in progress".into();
        }
        let d = self.rng.pick(&open).clone();
        let wrong = if self.rng.chance(10) { if side == Side::Project { on(X) } else { Side::Project } } else { side.clone() };
        let (agent, generation) = d.receipt.target.clone().unwrap_or((agent(WORKER), 1));
        let t = Turn { agent, generation, n: 1 + self.rng.below(4) as u32 };
        let got = match self.rng.below(4) {
            0 => n.confirm(&wrong, &d.key, &t),
            1 => n.end(&wrong, &d.key, *self.rng.pick(&[Reason::NoEcho, Reason::AgentGone, Reason::NotIssued])),
            2 => n.ended(&wrong, &t, Some(&d.key), if self.rng.chance(50) { Posts::Complete } else { Posts::Unknown }),
            _ => n.write(&wrong, |u| n.chat.reconciling(u, d.key.clone())),
        };
        format!("{} after acceptance of {} on {wrong:?}: {got:?}", NAMES[at], d.key.message)
    }

    fn replace(&mut self) -> String {
        match self.rng.below(5) {
            // Another page machine's P replaces this one's, whatever it holds.
            0 | 1 => {
                let from = *self.rng.pick(&[0, 2]);
                let to = *self.rng.pick(&[0, 1, 2]);
                if from == to {
                    return "no replacement".into();
                }
                let ok = self.whole(from, to, &Stream::PROJECT, Replace::Regardless);
                if ok && to != 1 {
                    self.writer = to;
                }
                format!("P of {} replaces P of {}: {ok}", NAMES[from], NAMES[to])
            }
            // A machine stream repaired from another machine's copy of it.
            2 => {
                let s = *self.rng.pick(&[1, 2]);
                let from = *self.rng.pick(&[0, 1, 2]);
                let to = *self.rng.pick(&[0, 1, 2]);
                if from == to || to == s {
                    return "no repair".into();
                }
                let ok = self.whole(from, to, &streams()[s], Replace::Regardless);
                format!("{}'s copy of {} repairs {}'s: {ok}", NAMES[from], NAMES[s], NAMES[to])
            }
            // A machine stream sent whole by its writer (an ordinary replacement).
            _ => {
                let from = *self.rng.pick(&[1, 2]);
                let to = (from + 1 + self.rng.below(2)) % 3;
                let ok = self.whole(from, to, &streams()[from], Replace::Ordinary);
                format!("{} whole replaces its copy on {}: {ok}", NAMES[from], NAMES[to])
            }
        }
    }

    fn delegation(&mut self) -> String {
        let w = self.writer;
        let n = &self.nodes[w];
        let intent = *self.rng.pick(&[INTENT, OTHER_INTENT]);
        let team = *self.rng.pick(&[X, H]);
        let got = n.write(&Side::Project, |u| {
            let c = u.conn();
            let r = c.execute(
                "INSERT INTO delegation(id, owner, project_id, team) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET team = excluded.team",
                params![intent, u.owner(), PROJECT, team],
            );
            r.map_err(workriver_store::fault)?;
            Ok(())
        });
        format!("{} delegates {intent} to {team:?}: {}", NAMES[w], got.is_ok())
    }

    /// Every check on every machine, each machine's in one read; the first difference.
    fn check(&self) -> Result<(), String> {
        for at in 0..3 {
            let n = &self.nodes[at];
            let recs = records(&self.raw[at]);
            n.read(|v| {
                for scope in [worker(), lead(), manager()] {
                    for inputs in [Inputs::Open, Inputs::Held] {
                        let got = n.chat.next_for(v, &scope, inputs)?.map(|p| (p.key.message.to_string(), code(&p.key.recipient), p.input, p.ord, p.message.is_some()));
                        let want = recs.next_for(&scope, inputs);
                        if got != want {
                            return Ok(Err(format!("{}: next_for {:?} {inputs:?}: got {got:?}, want {want:?}", NAMES[at], scope.who)));
                        }
                    }
                }
                for side in [Side::Project, on(X), on(G)] {
                    let got: Vec<(String, i64)> = n.chat.waiting(v, &side, Inputs::Open, None, 200)?.into_iter().map(|p| (p.key.message.to_string(), p.ord.unwrap())).collect();
                    let want = recs.waiting(&owner(&side), 200);
                    if got != want {
                        return Ok(Err(format!("{}: waiting {side:?}: got {got:?}, want {want:?}", NAMES[at])));
                    }
                    let mut got: Vec<(String, String, String, bool)> = n
                        .chat
                        .in_progress(v, &side)?
                        .into_iter()
                        .map(|p| (p.key.message.to_string(), code(&p.key.recipient), format!("{:?}", p.receipt.progress).to_lowercase(), p.message_here))
                        .collect();
                    got.sort();
                    let want = recs.in_progress_of(&owner(&side));
                    if got != want {
                        return Ok(Err(format!("{}: in_progress {side:?}: got {got:?}, want {want:?}", NAMES[at])));
                    }
                }
                Ok(Ok(()))
            })
            .unwrap()?;
        }
        Ok(())
    }
}

/// One history; the first difference with its steps.
fn history(seed: u64) -> Result<(), String> {
    let mut w = World::new(seed);
    w.check().map_err(|e| format!("seed {seed}, before any step: {e}"))?;
    for k in 0..STEPS {
        w.step();
        if let Err(e) = w.check() {
            return Err(format!("seed {seed}, step {k}: {e}\nsteps:\n  {}", w.log.join("\n  ")));
        }
    }
    let _ = IDS;
    Ok(())
}

#[test]
fn the_lookup_answers_as_a_scan_of_every_row_would() {
    if let Ok(seed) = std::env::var("ORACLE_SEED") {
        history(seed.parse().unwrap()).unwrap();
        return;
    }
    let histories = std::env::var("ORACLE_HISTORIES").map_or(DEFAULT_HISTORIES, |n| n.parse().unwrap());
    // A shard runs its seeds one after another and prints each difference.
    if let Ok(shard) = std::env::var("ORACLE_SHARD") {
        let (k, n) = shard.split_once('/').map(|(k, n)| (k.parse::<u64>().unwrap(), n.parse::<u64>().unwrap())).unwrap();
        for seed in (1..=histories).filter(|s| s % n == k) {
            if let Err(e) = history(seed) {
                println!("ORACLE-DIFF {seed}\n{e}\nORACLE-END");
            }
        }
        return;
    }
    // Shards are processes, not threads: SQLite's allocator holds one lock per process.
    let shards = std::thread::available_parallelism().map_or(4, |n| n.get()) as u64;
    let me = std::env::current_exe().unwrap();
    let children: Vec<_> = (0..shards)
        .map(|k| {
            std::process::Command::new(&me)
                .args(["--exact", "the_lookup_answers_as_a_scan_of_every_row_would", "--nocapture", "--test-threads=1"])
                .env("ORACLE_SHARD", format!("{k}/{shards}"))
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut failed: Vec<(u64, String)> = Vec::new();
    for child in children {
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "a shard failed: {}", String::from_utf8_lossy(&out.stdout));
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        for part in text.split("ORACLE-DIFF ").skip(1) {
            let (seed, rest) = part.split_once('\n').unwrap();
            failed.push((seed.trim().parse().unwrap(), rest.split("ORACLE-END").next().unwrap().to_string()));
        }
    }
    failed.sort_by_key(|(seed, _)| *seed);
    let seeds: Vec<u64> = failed.iter().map(|(s, _)| *s).collect();
    assert!(failed.is_empty(), "{} of {histories} histories differ (seeds {seeds:?}); the first:\n{}", failed.len(), failed[0].1);
}
