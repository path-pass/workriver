//! Stand-ins for the modules not built yet (moved here from the tests, page.md 21.3, A0):
//! `inputs` (a pending approval, the counter of `ord`, whether an agent waits on the user),
//! and `sync` (project state current, a copy not based). The tests and the development
//! daemon (`workriver-next serve`) give them to `node` alike; A2 deletes them. They keep their
//! records in local tables of the node's own database (`stand_flag`, `stand_counter`), written
//! in the caller's unit, so a unit that rolls back takes them with it. What `work` asks of
//! chat ([`work::Others::ordered_in`], [`work::Others::texts`]) the real chat answers.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use workriver_chat::{self as wc, Chat, Ord};
use workriver_store::rusqlite::{self, OptionalExtension, Result as SqlResult};
use workriver_store::{Sqlite, Unit, View, fault};
use workriver_unit::{Backend, Fault, FaultKind, Read};

use crate::access::chat::{self, Place, Scope};
use crate::access::{AgentRow, BlindTask, Error, Facts, Principal, Row};
use crate::agents::{self, AccessFacts};
use crate::delivery::{Answer, Delivery, Reason};
use crate::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId, TaskId};
use crate::inputs::Counter;
use crate::projects::Model;
use crate::work::{self, AgentFacts};

/// The stand-ins' tables, local and unsynced: a step of version 1 beside the modules'.
pub fn v1(conn: &rusqlite::Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE stand_flag(name TEXT NOT NULL PRIMARY KEY);
         CREATE TABLE stand_counter(k INTEGER NOT NULL PRIMARY KEY, n INTEGER NOT NULL);",
    )
}

pub struct Stand {
    pub b: &'static Sqlite,
    pub chat: &'static Chat<Sqlite>,
    /// The data directory the node's agents work under.
    pub data: PathBuf,
    /// While set, the next `agents::Others::current` panics (in the unit that asks it): a
    /// panic inside a unit of the agents' consumer.
    pub panic_once: AtomicBool,
    /// While above 0, the next post's order number panics (in the unit that posts) and the
    /// count goes down by one: a report whose unit panics every time.
    pub panic_posts: AtomicU32,
}

impl Stand {
    pub fn new(b: &'static Sqlite, chat: &'static Chat<Sqlite>, data: PathBuf) -> Stand {
        Stand { b, chat, data, panic_once: AtomicBool::new(false), panic_posts: AtomicU32::new(0) }
    }

    /// Whether a flag is set: `gate_closed`, `pending:<intent>`, `stale:<machine>`,
    /// `waits:<agent>`, `void:<thing>`, `answered:<n>`, `ended:<n>`.
    pub fn flag(&self, view: &View<'_>, name: &str) -> Result<bool, Fault> {
        Ok(view.conn().query_row("SELECT 1 FROM stand_flag WHERE name = ?1", [name], |_| Ok(())).optional().map_err(fault)?.is_some())
    }

    /// Sets or clears a flag, in the caller's unit.
    pub fn set_flag(&self, unit: &mut Unit<'_>, name: &str, on: bool) -> Result<(), Fault> {
        let sql = if on { "INSERT OR IGNORE INTO stand_flag(name) VALUES (?1)" } else { "DELETE FROM stand_flag WHERE name = ?1" };
        unit.conn().execute(sql, [name]).map(|_| ()).map_err(fault)
    }
}

/// A refusal of chat, or an error of `access`, as the fault `Others` answers with.
fn fault_of(e: impl std::fmt::Display) -> Fault {
    Fault::new(FaultKind::Refused, e.to_string())
}

impl Facts<Sqlite> for Stand {
    fn agent(&self, view: &View<'_>, id: &AgentId) -> Result<Read<AgentRow>, Fault> {
        AccessFacts { b: self.b }.agent(view, id)
    }

    fn blind(&self, view: &View<'_>, agent: &AgentId) -> Result<Read<Option<BlindTask>>, Fault> {
        AccessFacts { b: self.b }.blind(view, agent)
    }

    fn registered(&self, view: &View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        AccessFacts { b: self.b }.registered(view, machine)
    }

    fn live_token(&self, view: &View<'_>, secret: &str) -> Result<bool, Fault> {
        AccessFacts { b: self.b }.live_token(view, secret)
    }
}

impl agents::Others<Sqlite> for Stand {
    fn current(&self, view: &View<'_>) -> Result<bool, Fault> {
        if self.panic_once.swap(false, Ordering::SeqCst) {
            panic!("the stand was told to panic in a unit");
        }
        Ok(!self.flag(view, "gate_closed")?)
    }

    fn waits_on_user(&self, view: &View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        self.flag(view, &format!("waits:{agent}"))
    }

    /// The stand-in `inputs`: a take-back asked of a thing with a row (`void:<thing>`).
    fn void(&self, view: &View<'_>, d: &Delivery) -> Result<bool, Fault> {
        self.flag(view, &format!("void:{}", d.thing))
    }

    /// The stand-in `inputs`: an answer is the option a test set (`option:<thing>:<id>`), or
    /// `accept`.
    fn answer(&self, view: &View<'_>, d: &Delivery) -> Result<Option<Answer>, Fault> {
        let prefix = format!("option:{}:", d.thing);
        let set: Option<String> = view.conn().query_row("SELECT name FROM stand_flag WHERE substr(name, 1, length(?1)) = ?1", [&prefix], |r| r.get(0)).optional().map_err(fault)?;
        let option = set.map_or_else(|| "accept".to_string(), |n| n[prefix.len()..].to_string());
        Ok(d.request.map(|_| Answer::Option(option)))
    }

    /// The stand-in `inputs`: a request ended (`ended:<n>`) or answered (`answered:<n>`).
    fn request_gone(&self, view: &View<'_>, d: &Delivery) -> Result<Option<Reason>, Fault> {
        let Some(r) = d.request else { return Ok(None) };
        Ok(if self.flag(view, &format!("answered:{r}"))? {
            Some(Reason::AlreadyAnswered)
        } else if self.flag(view, &format!("ended:{r}"))? {
            Some(Reason::RequestEnded)
        } else {
            None
        })
    }
}

impl work::Others<Sqlite> for Stand {
    fn agent(&self, view: &View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault> {
        agents::facts(self.b, view, id)
    }

    fn agents_of(&self, view: &View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault> {
        agents::facts_of(self.b, view, intent)
    }

    fn pending_approval(&self, view: &View<'_>, intent: &IntentId) -> Result<bool, Fault> {
        self.flag(view, &format!("pending:{intent}"))
    }

    fn ordered_in(&self, view: &View<'_>, message: &MessageId, channel: &Place) -> Result<bool, Fault> {
        // A storage fault keeps its kind; only a refusal of `access` becomes a refused read.
        let scope = chat::scope(self.b, view, &Principal::workriver()).map_err(|e| match e {
            Error::Fault(f) => f,
            other => fault_of(other),
        })?;
        match self.chat.full(view, &scope, message.clone()) {
            Ok(m) => Ok(&m.place == channel && m.pos.is_some()),
            Err(wc::Error::Refused(wc::Refusal::NoSuchMessage | wc::Refusal::OutOfScope)) => Ok(false),
            Err(wc::Error::Refused(r)) => Err(fault_of(r)),
            Err(wc::Error::Fault(f)) => Err(f),
        }
    }

    fn texts(&self, view: &View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<(MessageId, String)>, Fault> {
        match self.chat.beginnings(view, scope, messages) {
            Ok(got) => Ok(got.into_iter().map(|m| (m.id, m.text)).collect()),
            Err(wc::Error::Refused(r)) => Err(fault_of(r)),
            Err(wc::Error::Fault(f)) => Err(f),
        }
    }

    fn current(&self, view: &View<'_>) -> Result<bool, Fault> {
        Ok(!self.flag(view, "gate_closed")?)
    }

    fn stale(&self, view: &View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        self.flag(view, &format!("stale:{machine}"))
    }

    fn claim_teamlead(&self, unit: &mut Unit<'_>, project: &ProjectId, intent: &IntentId, lead: &Model, agent: Option<&AgentId>) -> Result<AgentId, Fault> {
        let machine = self.delegated_to(unit, intent)?;
        agents::claim_teamlead(self.b, unit, &machine, &self.data, project, intent, lead, agent)
    }

    fn claim_worker(&self, unit: &mut Unit<'_>, row: &Row, project: &ProjectId, intent: &IntentId, new: &work::NewWorker, by: &AgentId, blind: &TaskId) -> Result<AgentId, Error> {
        let machine = self.delegated_to(unit, intent)?;
        agents::claim_worker(self.b, unit, &machine, &self.data, row, project, intent, new, by, Some(blind))
    }
}

impl Stand {
    /// The machine an intent's agents run on: the one it is delegated to (data.md 2), not
    /// the side of the unit they are claimed in. A claim for an intent not delegated here is
    /// a broken caller.
    fn delegated_to(&self, unit: &Unit<'_>, intent: &IntentId) -> Result<MachineId, Fault> {
        match work::intent(self.b, Sqlite::view(unit), intent)? {
            Some(work::Intent { machine: Some(m), .. }) => Ok(m),
            _ => Err(Fault::new(FaultKind::Broken, format!("an agent is claimed for intent {intent}, which is not delegated here"))),
        }
    }
}

impl Counter<Sqlite> for Stand {
    fn next_ord(&self, unit: &mut Unit<'_>) -> Result<Ord, Fault> {
        if self.panic_posts.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            panic!("the stand was told to panic as a post is ordered");
        }
        unit.conn().query_row("INSERT INTO stand_counter(k, n) VALUES (1, 1) ON CONFLICT(k) DO UPDATE SET n = n + 1 RETURNING n", [], |r| r.get(0)).map_err(fault)
    }
}
