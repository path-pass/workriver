//! `delivery` over a [`World`]: the facts of its objects as a small model the test sets
//! (what `agents` and `inputs` will answer: an agent's present generation, the closes that
//! arrived (the delivery rows themselves), the requests that ended, the take-backs of things that are not messages), and its notices
//! through chat, as `node` will put them together. The world's posts write their delivery
//! rows through it too.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use workriver::delivery::{self, Answer, Deliveries, Delivery, Kind, Object, Objects, Reason, State};
use workriver::ids::{AgentId, ThingId};
use workriver_chat::Recipient;
use workriver_store::rusqlite::{self, OptionalExtension};
use workriver_store::{Sqlite, Unit, View, fault};
use workriver_unit::{Backend, Fault};

use super::world::World;

/// What the objects' owners would answer, as the test sets it.
#[derive(Default)]
pub struct Model {
    /// Each agent's present generation; an agent not here is not on this side, unless
    /// `everyone` is set.
    pub present: HashMap<AgentId, u32>,
    /// Every agent not in `present` is there at generation 1 (a world whose agents the test
    /// does not list one by one).
    pub everyone: bool,
    /// The generations known closed: a close of one of them is known true at once.
    pub closed: HashSet<(AgentId, u32)>,
    /// Requests that ended or were answered.
    pub ended: HashSet<u64>,
    /// Turns that ended, of (agent, generation).
    pub turns_ended: HashSet<(AgentId, u32, u32)>,
    /// The holder of the teamlead role of the team, and of the manager role, if any.
    pub teamlead: Option<AgentId>,
    pub manager: Option<AgentId>,
}

#[derive(Default)]
pub struct TestObjects(pub Mutex<Model>, pub Panics);

/// While above 0, the next resolution of an object panics (in the unit that resolves it) and
/// the count goes down by one: a unit that panics every time.
#[derive(Default)]
pub struct Panics(pub AtomicU32);

impl Panics {
    /// Panics while armed, counting down by one.
    pub fn hit(&self) {
        if self.0.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            panic!("the test objects were told to panic as an object is resolved");
        }
    }
}

impl TestObjects {
    pub fn with<T>(&self, f: impl FnOnce(&mut Model) -> T) -> T {
        f(&mut self.0.lock().unwrap())
    }
}

fn agent_of(m: &Model, d: &Delivery) -> Option<AgentId> {
    match (&d.recipient, &d.agent) {
        (_, Some(a)) => Some(a.clone()),
        (Some(Recipient::Agent(a)), _) => Some(a.clone()),
        (Some(Recipient::Teamlead), None) => m.teamlead.clone(),
        (Some(Recipient::Manager), None) => m.manager.clone(),
        _ => None,
    }
}

/// Whether a close of that generation arrived and was not withdrawn: its own delivery row,
/// waiting, handed or carried out (there is no other record of it).
fn closed_arrived(view: &View<'_>, agent: &AgentId, generation: u32) -> Result<bool, Fault> {
    view.conn()
        .query_row(
            "SELECT 1 FROM delivery WHERE kind = 'close' AND agent_id = ?1 AND generation = ?2 AND state IN ('waiting', 'handed', 'effect') LIMIT 1",
            rusqlite::params![agent.as_str(), generation],
            |_| Ok(()),
        )
        .optional()
        .map(|r| r.is_some())
        .map_err(fault)
}

impl Objects<Sqlite> for TestObjects {
    fn object(&self, view: &View<'_>, d: &Delivery) -> Result<Object, Fault> {
        self.1.hit();
        let m = self.0.lock().unwrap();
        let Some(agent) = agent_of(&m, d) else { return Ok(Object::NoHolder) };
        let Some(present) = m.present.get(&agent).copied().or(m.everyone.then_some(1)) else { return Ok(Object::Gone(vec![Reason::NoTarget])) };
        let named = d.generation.unwrap_or(present);
        if d.kind == Kind::Close {
            return Ok(if m.closed.contains(&(agent.clone(), named)) {
                Object::Done
            } else if named != present {
                Object::Gone(vec![Reason::AgentRestarted])
            } else {
                Object::There(agent)
            });
        }
        let mut gone = Vec::new();
        if closed_arrived(view, &agent, present)? || m.closed.contains(&(agent.clone(), present)) {
            gone.push(Reason::AgentClosed);
        }
        if named != present {
            gone.push(Reason::AgentRestarted);
        }
        if d.request.as_ref().is_some_and(|r| m.ended.contains(r)) {
            gone.push(Reason::RequestEnded);
        }
        if d.kind == Kind::Stop && m.turns_ended.contains(&(agent.clone(), named, d.turn.unwrap_or(0))) {
            gone.push(Reason::TurnEnded);
        }
        if !gone.is_empty() {
            // A role whose holder is closed has no holder: the message waits unclaimed.
            if matches!(d.recipient, Some(Recipient::Teamlead | Recipient::Manager)) && gone == [Reason::AgentClosed] {
                return Ok(Object::NoHolder);
            }
            return Ok(Object::Gone(gone));
        }
        Ok(Object::There(agent))
    }

    fn answer(&self, _: &View<'_>, d: &Delivery) -> Result<Option<Answer>, Fault> {
        Ok(d.request.as_ref().map(|_| Answer::Option("accept".into())))
    }

    fn start_try(&self, _: &View<'_>, _: &Delivery) -> Result<Option<i64>, Fault> {
        Ok(None)
    }
}

/// A world with `delivery` over it: the objects the test sets and the notices through chat.
pub struct Keeper {
    pub w: World,
    pub objects: &'static TestObjects,
    pub notices: &'static delivery::ChatNotices<'static, Sqlite>,
}

impl Keeper {
    pub fn new() -> Keeper {
        Keeper::over(World::new())
    }

    /// `delivery` over a world the caller made; the world's posts write their rows through it.
    pub fn over(mut w: World) -> Keeper {
        let objects: &'static TestObjects = Box::leak(Box::default());
        let notices = Box::leak(Box::new(delivery::ChatNotices { b: w.n.b, chat: w.n.chat, facts: w.n.stand }));
        w.n.deliver_with(Box::leak(Box::new(Deliveries { b: w.n.b, chat: w.n.chat, objects, notices, facts: w.n.stand })));
        objects.with(|m| {
            m.present.insert(w.manager.id.clone(), 1);
            m.manager = Some(w.manager.id.clone());
        });
        Keeper { w, objects, notices }
    }

    /// Record each inserted state and each subsequent change, including intermediate states in one transaction.
    pub fn watch_moves(&self) {
        self.w.n.raw().execute_batch(
            "CREATE TABLE IF NOT EXISTS stand_moves(seq INTEGER PRIMARY KEY, thing TEXT NOT NULL, kind TEXT NOT NULL, from_state TEXT, to_state TEXT NOT NULL);
             CREATE TRIGGER IF NOT EXISTS stand_moved_in AFTER INSERT ON delivery BEGIN
               INSERT INTO stand_moves(thing, kind, from_state, to_state) VALUES (new.thing_id, new.kind, NULL, new.state); END;
             CREATE TRIGGER IF NOT EXISTS stand_moved AFTER UPDATE OF state ON delivery WHEN old.state IS NOT new.state BEGIN
               INSERT INTO stand_moves(thing, kind, from_state, to_state) VALUES (new.thing_id, new.kind, old.state, new.state); END;",
        )
        .unwrap();
    }

    /// Each recorded change after the first `checked`: (thing, kind, from, to), in order.
    pub fn moves_after(&self, checked: usize) -> Vec<(String, delivery::Kind, Option<State>, State)> {
        let raw = self.w.n.raw();
        let mut st = raw.prepare("SELECT thing, kind, from_state, to_state FROM stand_moves WHERE seq > ?1 ORDER BY seq").unwrap();
        st.query_map([i64::try_from(checked).unwrap()], |r| {
            let from: Option<String> = r.get(2)?;
            Ok((r.get::<_, String>(0)?, delivery::Kind::from_code(&r.get::<_, String>(1)?).unwrap(), from.map(|f| State::from_code(&f).unwrap()), State::from_code(&r.get::<_, String>(3)?).unwrap()))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    pub fn d(&self) -> Deliveries<'_, Sqlite> {
        Deliveries { b: self.w.n.b, chat: self.w.n.chat, objects: self.objects, notices: self.notices, facts: self.w.n.stand }
    }
}

/// The team the deliveries go to, on this machine, and its workers.
pub struct Crew {
    pub team: super::world::Team,
    pub x: workriver::access::AgentRef,
    pub y: workriver::access::AgentRef,
}

impl Keeper {
    /// A team of this machine with two workers, each at generation 1 in the model.
    pub fn crew(&self) -> Crew {
        let team = self.w.team("delivered");
        let (x, _) = self.w.worker(&team, &super::world::model("codex", None));
        let (y, _) = self.w.worker(&team, &super::world::model("codex", None));
        self.objects.with(|m| {
            for a in [&x.id, &y.id, &team.lead.id] {
                m.present.insert(a.clone(), 1);
            }
            m.teamlead = Some(team.lead.id.clone());
        });
        Crew { team, x, y }
    }

    pub fn me(&self) -> workriver_unit::Side {
        workriver_unit::Side::Machine(self.w.n.me.clone())
    }

    /// Posts `text` in the team's channel as `who`, to `to`, from the side a post of that
    /// author is written on (the user's and the manager's in P, with an `ord`).
    pub fn post(&self, crew: &Crew, who: workriver_chat::Who, to: Recipient, text: &str) -> workriver::ids::MessageId {
        self.post_at(&crew.team.intent, None, who, to, text)
    }

    /// Posts `text` in an intent's channel, in the thread of `root` if one, as `who`, to
    /// `to`, with its delivery row.
    pub fn post_at(
        &self,
        intent: &workriver::ids::IntentId,
        root: Option<&workriver::ids::MessageId>,
        who: workriver_chat::Who,
        to: Recipient,
        text: &str,
    ) -> workriver::ids::MessageId {
        self.post_done(intent, root, who, to, text).0
    }

    /// The same, giving what the unit of the post left to do after its commit.
    pub fn post_done(
        &self,
        intent: &workriver::ids::IntentId,
        root: Option<&workriver::ids::MessageId>,
        who: workriver_chat::Who,
        to: Recipient,
        text: &str,
    ) -> (workriver::ids::MessageId, delivery::Done) {
        self.try_post(intent, root, who, to, text).unwrap()
    }

    /// The same, giving the error that rolled the post's unit back. The row is written by the
    /// `delivery` the world's posts write through.
    pub fn try_post(
        &self,
        intent: &workriver::ids::IntentId,
        root: Option<&workriver::ids::MessageId>,
        who: workriver_chat::Who,
        to: Recipient,
        text: &str,
    ) -> Result<(workriver::ids::MessageId, delivery::Done), workriver::access::Error> {
        use workriver_chat::{Channel, Place, Places, Routing, Scope, Who};
        use workriver_unit::Side;
        let n = &self.w.n;
        let side = match &who {
            Who::Human | Who::Agent { role: workriver::access::Role::Manager, .. } => Side::Project,
            _ => self.me(),
        };
        let at = match &to {
            Recipient::Manager => Side::Project,
            Recipient::Agent(a) if *a == self.w.manager.id => Side::Project,
            Recipient::Human => side.clone(),
            _ => self.me(),
        };
        let scope = Scope { who, read: Places::All, post: Places::All };
        let place = Place { channel: Channel::Intent(intent.clone()), root: root.cloned() };
        n.b.write(&side, |u| {
            let routing = Routing { side: (to != Recipient::Human).then(|| at.clone()), recipient: Some(to.clone()) };
            let posted = n.chat.post(u, &scope, place.clone(), text, routing, None)?;
            Ok(n.posts.deliveries.arrive_posted(u, posted)?)
        })
    }

    /// Runs a delivery entry in one unit of `side`, as the consumer does after checking its
    /// binding there.
    pub fn on<T>(&self, side: &workriver_unit::Side, f: impl Fn(&Deliveries<'_, Sqlite>, &mut Unit<'_>) -> Result<T, delivery::Error>) -> T {
        self.try_on(side, f).unwrap()
    }

    /// The same, giving what the entry answered: a [`delivery::Error::NotYet`] rolls the
    /// unit back.
    pub fn try_on<T>(&self, side: &workriver_unit::Side, f: impl Fn(&Deliveries<'_, Sqlite>, &mut Unit<'_>) -> Result<T, delivery::Error>) -> Result<T, delivery::Error> {
        self.w.n.b.write(side, |u| f(&self.d(), u))
    }

    pub fn row(&self, side: &workriver_unit::Side, thing: &ThingId) -> Delivery {
        self.w.n.b.read(|v| self.d().delivery(v, side, thing)).unwrap().unwrap_or_else(|| panic!("no delivery of {thing}"))
    }
}

pub fn thing(m: &workriver::ids::MessageId) -> ThingId {
    ThingId::parse(m.as_str()).unwrap()
}
