//! Stand-ins for the modules not built yet (moved here from the tests, page.md 21.3, A0):
//! `inputs` (a pending approval, whether an agent waits on the user, an answer, a request
//! gone). The tests and the development daemon (`workriver-next serve`) give them to `node`
//! alike; A2 deletes them. They keep their records in a local table of the node's own
//! database (`stand_flag`), written in the caller's unit, so a unit that rolls back takes them
//! with it. What `work` asks of chat ([`work::Others::texts`]) the real chat answers.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use workriver_chat::{self as wc, Reader};
use workriver_store::rusqlite::{self, OptionalExtension, Result as SqlResult};
use workriver_store::{Sqlite, Unit, View, fault};
use workriver_unit::{Backend, Fault, FaultKind, Read};

use crate::access::chat::Scope;
use crate::access::{AgentRow, BlindTask, Error, Facts, Row};
use crate::agents::{self, AccessFacts};
use crate::delivery::{Answer, Delivery, Reason};
use crate::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId, TaskId};
use crate::projects::Model;
use crate::work::{self, AgentFacts};

/// The stand-ins' table, local: a step of version 1 beside the modules'.
pub fn v1(conn: &rusqlite::Connection) -> SqlResult<()> {
    conn.execute_batch("CREATE TABLE stand_flag(name TEXT NOT NULL PRIMARY KEY);")
}

pub struct Stand {
    pub b: &'static Sqlite,
    /// Chat for reading: the stand-in posts nothing.
    pub chat: &'static Reader<Sqlite>,
    /// The data directory the node's agents work under.
    pub data: PathBuf,
    /// While set, the next `agents::Others::waits_on_user` panics (in the view or unit that
    /// asks it; a pass asks it of each live agent it considers for a reminder): a panic in the
    /// agents' consumer.
    pub panic_once: AtomicBool,
}

impl Stand {
    pub fn new(b: &'static Sqlite, chat: &'static Reader<Sqlite>, data: PathBuf) -> Stand {
        Stand { b, chat, data, panic_once: AtomicBool::new(false) }
    }

    /// Whether a flag is set: `pending:<intent>`, `waits:<agent>`,
    /// `void:<thing>`, `answered:<n>`, `ended:<n>`.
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

    fn live_token(&self, view: &View<'_>, secret: &str) -> Result<bool, Fault> {
        AccessFacts { b: self.b }.live_token(view, secret)
    }
}

impl agents::Others<Sqlite> for Stand {
    fn waits_on_user(&self, view: &View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        if self.panic_once.swap(false, Ordering::SeqCst) {
            panic!("the stand was told to panic in the consumer");
        }
        self.flag(view, &format!("waits:{agent}"))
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

    fn texts(&self, view: &View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<(MessageId, String)>, Fault> {
        let mut out = Vec::new();
        for batch in messages.chunks(wc::MOST_PER_PAGE as usize) {
            match self.chat.beginnings(view, scope, batch) {
                Ok(got) => out.extend(got.into_iter().map(|m| (m.id, m.text))),
                Err(wc::Error::Refused(r)) => return Err(fault_of(r)),
                Err(wc::Error::Fault(f)) => return Err(f),
            }
        }
        Ok(out)
    }

    fn claim_teamlead(&self, unit: &mut Unit<'_>, project: &ProjectId, intent: &IntentId, lead: &Model) -> Result<AgentId, Fault> {
        let machine = self.delegated_to(unit, intent)?;
        agents::claim_teamlead(self.b, unit, &machine, &self.data, project, intent, lead)
    }

    fn make_teamlead(&self, unit: &mut Unit<'_>, project: &ProjectId, intent: &IntentId) -> Result<AgentId, Fault> {
        agents::make_role(self.b, unit, project, Some(intent), None)
    }

    fn claim_worker(&self, unit: &mut Unit<'_>, row: &Row, project: &ProjectId, intent: &IntentId, new: &work::NewWorker, by: &AgentId, blind: &TaskId) -> Result<AgentId, Error> {
        let machine = self.delegated_to(unit, intent)?;
        agents::claim_worker(self.b, unit, &machine, &self.data, row, project, intent, new, by, Some(blind))
    }
}

impl Stand {
    /// The machine an intent's agents run on: the one it is delegated to (data.md 2), not
    /// the machine of the daemon that claims them. Both callers establish the delegation
    /// invariant in the same unit before claiming an agent.
    fn delegated_to(&self, unit: &Unit<'_>, intent: &IntentId) -> Result<MachineId, Fault> {
        Ok(work::intent(self.b, Sqlite::view(unit), intent)?
            .and_then(|row| row.machine)
            .expect("a claimed agent's intent must be delegated to a machine"))
    }
}
