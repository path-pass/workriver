//! What keeps failing (runtime.md 12.7, page.md 7.2): how many times in a row the daemon's
//! consumer failed at the same event. It is kept for this process's life alone and changes
//! nothing of how an event is handled: no event is skipped, none is repaired. "Needs you"
//! shows one line of it. One place notes it, the loop that takes the events and catches what
//! fails (`daemon.rs`).

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use workriver_sidecar::protocol::ToDaemon;

use super::daemon::MOST_PAUSE;
use super::runtime::{Conn, Event};
use crate::ids::AgentId;

/// An event that failed this many times in a row keeps failing.
pub const KEEPS: u32 = 3;

/// An event that did not come again for this long after it failed went by: twice the longest
/// pause before the consumer is begun again, a pass runs again or an agent is looked at again.
pub const GONE: Duration = Duration::from_secs(2 * MOST_PAUSE.as_secs());

/// What stays the same of an event when it comes again, whatever connection brings it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Same(&'static str, String);

impl Same {
    /// The consumer's beginning.
    pub fn begin() -> Same {
        Same("begin", String::new())
    }

    /// An order carried out in the data service. Which one is not known where its panic is
    /// caught.
    pub fn order() -> Same {
        Same("order", String::new())
    }

    /// `event`, with the agent bound to a connection now.
    pub fn of(event: &Event, bound: impl Fn(Conn) -> Option<AgentId>) -> Same {
        let on = |conn: &Conn| bound(*conn).map(|a| a.to_string()).unwrap_or_default();
        match event {
            Event::Changed => Same("pass", String::new()),
            // Not a pass's: the one after a restart, which finds the machine not connected yet,
            // does nothing of its opening.
            Event::LinkOpened { machine } => Same("opened", machine.to_string()),
            Event::Connected { agent, .. } | Event::OtherProtocol { agent, .. } => Same("hello", agent.to_string()),
            // Said again from its position, or by its entry's id.
            Event::Frame { conn, frame: ToDaemon::Entry(e) } => Same("entry", format!("{} {}", on(conn), e.id)),
            Event::Frame { conn, frame } => Same("frame", format!("{} {:?}", on(conn), frame.seq())),
            Event::Disconnected { conn } | Event::LinkLost { conn } => Same("end", on(conn)),
            Event::ChildExited { agent, .. } => Same("exit", agent.to_string()),
            Event::Look { agent } => Same("look", agent.to_string()),
            Event::LaunchDue { agent, .. } => Same("launch", agent.to_string()),
            // A look's report is handled between two of a spawn's: another event.
            Event::Report { agent, report, .. } => Same("report", format!("{agent} {:?}", std::mem::discriminant(report))),
            Event::Swept(s) => Same("swept", s.action.to_string()),
            Event::Give { thing, .. } => Same("give", thing.to_string()),
        }
    }
}

/// An event's failures in a row.
#[derive(Clone, Copy, Debug)]
struct Row {
    times: u32,
    first: SystemTime,
    last: SystemTime,
}

impl Row {
    fn gone(&self) -> SystemTime {
        self.last + GONE
    }
}

fn keeping(rows: &HashMap<Same, Row>) -> impl Iterator<Item = &Row> {
    rows.values().filter(|r| r.times >= KEEPS)
}

/// The events whose last handling failed.
#[derive(Debug, Default)]
pub struct Failing(Mutex<HashMap<Same, Row>>);

impl Failing {
    /// `what` was handled at `now`, and `ok` or not. Whether this moved what the page shows.
    pub fn tried(&self, what: Same, ok: bool, now: SystemTime) -> bool {
        let mut rows = self.rows();
        let before = keeping(&rows).map(|r| r.first).min();
        rows.retain(|_, r| r.gone() > now);
        if ok {
            rows.remove(&what);
        } else {
            let r = rows.entry(what).or_insert(Row { times: 0, first: now, last: now });
            r.times += 1;
            r.last = now;
        }
        keeping(&rows).map(|r| r.first).min() != before
    }

    /// Since when something keeps failing at `now`: the first failure of the earliest.
    pub fn since(&self, now: SystemTime) -> Option<SystemTime> {
        keeping(&self.rows()).filter(|r| r.gone() > now).map(|r| r.first).min()
    }

    /// When each event that keeps failing will have gone by, if it does not come again.
    pub fn gone_at(&self) -> Vec<SystemTime> {
        keeping(&self.rows()).map(Row::gone).collect()
    }

    fn rows(&self) -> MutexGuard<'_, HashMap<Same, Row>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Fresh;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn look(a: &AgentId) -> Same {
        Same::of(&Event::Look { agent: a.clone() }, |_| None)
    }

    /// In a row: a success between starts the count again, another event's changes nothing.
    /// The time is the first failure's.
    #[test]
    fn an_event_keeps_failing_at_its_third_failure_in_a_row_until_it_is_handled() {
        let (f, a, b) = (Failing::default(), AgentId::new(), AgentId::new());
        assert!(!f.tried(look(&a), false, at(1)) && !f.tried(look(&a), false, at(2)));
        assert!(!f.tried(look(&a), true, at(3)));
        assert!(!f.tried(look(&a), false, at(4)) && !f.tried(look(&a), false, at(5)));
        assert!(!f.tried(look(&b), true, at(6)), "another event's");
        assert_eq!(f.since(at(6)), None);
        assert!(f.tried(look(&a), false, at(7)));
        assert_eq!(f.since(at(7)), Some(at(4)));
        assert!(!f.tried(look(&a), false, at(8)), "shown already");
        assert!(f.tried(look(&a), true, at(9)));
        assert_eq!(f.since(at(9)), None);
    }

    /// One that never comes again went by [`GONE`] after its last failure; a failure after that
    /// is the first of a new row, and tells of the end nobody was told of yet.
    #[test]
    fn an_event_that_does_not_come_again_goes_by() {
        let (f, a) = (Failing::default(), AgentId::new());
        for n in 1..=3 {
            f.tried(look(&a), false, at(n));
        }
        let gone = at(3) + GONE;
        assert_eq!(f.gone_at(), [gone]);
        assert_eq!((f.since(gone - Duration::from_secs(1)), f.since(gone)), (Some(at(1)), None));
        assert!(f.tried(look(&a), false, gone), "the row's end");
        assert_eq!((f.since(gone), f.gone_at()), (None, vec![]));
    }

    /// The same event on another connection is the same; another frame of that agent is not.
    #[test]
    fn a_frame_is_the_same_by_its_agent_and_its_position() {
        let a = AgentId::new();
        let frame = |conn, seq| Same::of(&Event::Frame { conn: Conn(conn), frame: ToDaemon::Usable { seq } }, |_| Some(a.clone()));
        assert_eq!(frame(1, 7), frame(2, 7));
        assert_ne!(frame(1, 7), frame(1, 8));
        assert_ne!(frame(1, 7), Same::of(&Event::Frame { conn: Conn(1), frame: ToDaemon::Usable { seq: 7 } }, |_| Some(AgentId::new())));
    }
}
