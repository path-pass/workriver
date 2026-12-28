//! `delivery` over a [`World`], with its seams as `node` puts them together (`agents`' rows
//! and `inputs`) and its notices through chat. The world's posts write their
//! delivery rows through it too. A switch makes a unit that reads a thing's place panic.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use workriver::agents::AgentThings;
use workriver::delivery::{self, Answer, Deliveries, Delivery, State, Things};
use workriver::ids::{AgentId, MessageId, ThingId};
use workriver_chat::{Place, Recipient};
use workriver::store::{Sqlite, Unit, View};
use workriver_unit::{Backend, Fault};

use super::world::World;

/// While above 0, the next read of where a thing is told (a failure's notice) panics, in the
/// unit that reads it, and the count goes down by one: a unit that panics every time.
#[derive(Default)]
pub struct Panics(pub AtomicU32);

impl Panics {
    /// Panics while armed, counting down by one.
    pub fn hit(&self) {
        if self.0.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            panic!("the test's things were told to panic as a place is read");
        }
    }
}

/// While above 0, the next read of where a thing is told fails, and the count goes down by
/// one: a unit that fails every time.
#[derive(Default)]
pub struct Fails(pub AtomicU32);

impl Fails {
    pub fn hit(&self) -> Result<(), Fault> {
        match self.0.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)) {
            Ok(_) => Err(Fault::new(workriver_unit::FaultKind::Broken, "the test's things were told to fail as a place is read")),
            Err(_) => Ok(()),
        }
    }
}

/// `agents`' things, with the panic and failure switches in front of every place read.
pub struct Armed {
    pub things: AgentThings<'static, Sqlite>,
    pub panics: Panics,
    pub fails: Fails,
}

impl Things<Sqlite> for Armed {
    fn answer(&self, view: &View<'_>, thing: &ThingId) -> Result<Answer, Fault> {
        self.things.answer(view, thing)
    }

    fn card(&self, view: &View<'_>, thing: &ThingId) -> Result<MessageId, Fault> {
        self.panics.hit();
        self.fails.hit()?;
        self.things.card(view, thing)
    }

    fn said_with(&self, view: &View<'_>, message: &MessageId, to: &workriver_chat::Recipient, record: &workriver_chat::RecordRef) -> Result<Option<String>, Fault> {
        self.things.said_with(view, message, to, record)
    }

    fn files(&self, view: &View<'_>, message: &MessageId) -> Result<usize, Fault> {
        self.things.files(view, message)
    }

    fn place_for(&self, view: &View<'_>, agent: &AgentId) -> Result<Place, Fault> {
        self.panics.hit();
        self.fails.hit()?;
        self.things.place_for(view, agent)
    }
}

/// A world with `delivery` over it: the objects the test sets and the notices through chat.
pub struct Keeper {
    pub w: World,
    pub things: &'static Armed,
    pub notices: &'static delivery::ChatNotices<'static, Sqlite>,
    /// The things the committed units raised to be given, as the store handed them on.
    pub told: Arc<Mutex<BTreeSet<ThingId>>>,
}

impl Keeper {
    pub fn new() -> Keeper {
        Keeper::over(World::new())
    }

    /// `delivery` over a world the caller made.
    pub fn over(w: World) -> Keeper {
        let things: &'static Armed = Box::leak(Box::new(Armed { things: AgentThings { b: w.n.b }, panics: Panics::default(), fails: Fails::default() }));
        let notices = Box::leak(Box::new(delivery::ChatNotices { b: w.n.b, chat: w.n.chat, facts: w.n.access, things }));
        let d: &'static Deliveries<'static, Sqlite> = Box::leak(Box::new(Deliveries { b: w.n.b, chat: w.n.chat, things, notices, facts: w.n.access }));
        let told = Arc::new(Mutex::new(BTreeSet::new()));
        let t = Arc::clone(&told);
        d.on_given(Box::new(move |things| t.lock().unwrap().extend(things.into_iter().map(|(thing, _)| thing))));
        Keeper { w, things, notices, told }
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
        Deliveries { b: self.w.n.b, chat: self.w.n.chat, things: self.things, notices: self.notices, facts: self.w.n.access }
    }
}

/// The team the deliveries go to, on this machine, and its workers.
pub struct Crew {
    pub team: super::world::Team,
    pub x: workriver::access::AgentRef,
    pub y: workriver::access::AgentRef,
}

impl Keeper {
    /// A team of this machine with two workers, each at generation 1.
    pub fn crew(&self) -> Crew {
        let team = self.w.team("delivered");
        let (x, _) = self.w.worker(&team, &super::world::model("codex", None));
        let (y, _) = self.w.worker(&team, &super::world::model("codex", None));
        Crew { team, x, y }
    }

    /// Posts `text` in the team's channel as `who`, to `to`, with its delivery row.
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

    /// The things raised since the last look, as the store handed them on after their commits.
    pub fn told(&self) -> BTreeSet<ThingId> {
        std::mem::take(&mut *self.told.lock().unwrap())
    }

    /// The same, giving the things its commit raised.
    pub fn post_done(
        &self,
        intent: &workriver::ids::IntentId,
        root: Option<&workriver::ids::MessageId>,
        who: workriver_chat::Who,
        to: Recipient,
        text: &str,
    ) -> (workriver::ids::MessageId, BTreeSet<ThingId>) {
        self.told();
        let m = self.try_post(intent, root, who, to, text).unwrap();
        (m, self.told())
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
    ) -> Result<workriver::ids::MessageId, workriver::access::Error> {
        use workriver_chat::{Channel, Place, Places, Scope};
        let n = &self.w.n;
        let scope = Scope { who, read: Places::All, post: Places::All };
        let place = Place { channel: Channel::Intent(intent.clone()), root: root.cloned() };
        n.b.write(|u| {
            Ok(super::post_to(n.chat, u, &scope, place.clone(), text, to.clone())?)
        })
    }

    /// Runs a delivery entry in one unit, as the consumer does after checking its binding.
    pub fn on<T>(&self, f: impl Fn(&Deliveries<'_, Sqlite>, &mut Unit<'_>) -> Result<T, Fault>) -> T {
        self.try_on(f).unwrap()
    }

    /// The same, giving what the entry answered: a fault rolls the unit back.
    pub fn try_on<T>(&self, f: impl Fn(&Deliveries<'_, Sqlite>, &mut Unit<'_>) -> Result<T, Fault>) -> Result<T, Fault> {
        self.w.n.b.write(|u| f(&self.d(), u))
    }

    pub fn row(&self, thing: &ThingId) -> Delivery {
        self.w.n.b.read(|v| self.d().delivery(v, thing)).unwrap().unwrap_or_else(|| panic!("no delivery of {thing}"))
    }
}

pub fn thing(m: &workriver::ids::MessageId) -> ThingId {
    ThingId::parse(m.as_str()).unwrap()
}
