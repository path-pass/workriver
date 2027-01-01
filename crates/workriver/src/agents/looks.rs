//! What the agent's machine last showed of a start the consumer holds no binding for
//! (sidecar.md 2.6; services.md 5.2: an observation is stored nowhere): the consumer notes
//! it as it handles each look, at the loop's time, and the page's reads take it beside the
//! agent's row (page.md 5.3 rows 1 to 3, 8 and 9). Kept for this process's life; after a
//! restart the first look notes it again. A look that moves what the line reads says so, for
//! the page to be told (page.md 14.3: no record changes, so no owner's `watch` does).

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::runtime::Unknown;
use crate::ids::AgentId;

/// How long a start may have no binding while its lock is held before its sidecar is said not
/// to answer (sidecar.md 2.6: the silence bound of 3.1).
pub const SILENCE: Duration = Duration::from_secs(45);

/// What a start showed since its binding ended: the last look that could not say it is dead,
/// from when the first such look was made, when that last look was made, and whether its
/// machine could not end its sidecar at the launch's deadline (services.md 6.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub seen: Option<(Unknown, Instant)>,
    pub last: Option<Instant>,
    pub cannot_end: bool,
    /// The last hello offered an older copy of this start's file.
    pub file_older: bool,
}

/// What one look did to the line: whether it moved what the line reads, and, while the lock
/// is held and the bound not yet passed, how long until it is (a look is asked then: no
/// other look comes while a lock's waiter waits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saw {
    pub moved: bool,
    pub silent_in: Option<Duration>,
}

impl Look {
    /// What the line reads of the look at `at`: silent, and the harness running.
    fn reads(&self, at: Instant) -> (bool, bool) {
        (self.silent(at), self.harness_runs())
    }

    /// No binding for [`SILENCE`] while its lock is held (rows 1 and 8).
    pub fn silent(&self, now: Instant) -> bool {
        matches!(self.seen, Some((Unknown::Held, since)) if now.saturating_duration_since(since) >= SILENCE)
    }

    /// The sidecar gone and a process of that start still running (rows 2 and 9).
    pub fn harness_runs(&self) -> bool {
        matches!(self.seen, Some((Unknown::Runs, _)))
    }
}

/// The looks of this machine's agents, by agent and start.
#[derive(Debug, Default)]
pub struct Looks(Mutex<HashMap<AgentId, (u32, Look)>>);

impl Looks {
    /// A look at `generation` answered `NotKnown`, having seen `u`, at `now`: what the line
    /// read at the look before against what it reads now.
    pub fn saw(&self, agent: &AgentId, generation: u32, u: Unknown, now: Instant) -> Saw {
        self.with(agent, generation, |l| {
            let before = l.last.map(|t| l.reads(t)).unwrap_or_default();
            let since = l.seen.map_or(now, |(_, since)| since);
            l.seen = Some((u, since));
            l.last = Some(now);
            let after = l.reads(now);
            Saw { moved: after != before, silent_in: (u == Unknown::Held && !after.0).then(|| (since + SILENCE).saturating_duration_since(now)) }
        })
    }

    /// The launch deadline of `generation` passed and its sidecar could not be ended now:
    /// whether the line reads it for the first time.
    pub fn cannot_end(&self, agent: &AgentId, generation: u32) -> bool {
        self.with(agent, generation, |l| !std::mem::replace(&mut l.cannot_end, true))
    }

    /// Whether the file refusal just appeared on this start's line.
    pub(crate) fn file_older(&self, agent: &AgentId, generation: u32) -> bool {
        self.with(agent, generation, |l| !std::mem::replace(&mut l.file_older, true))
    }

    /// The agent's start bound, or is known dead: nothing of what was seen holds.
    /// Say whether a file refusal went away, even if no row changed.
    pub fn forget(&self, agent: &AgentId) -> bool {
        self.map().remove(agent).is_some_and(|(_, l)| l.file_older)
    }

    /// What `generation` of `agent` showed; nothing for another start.
    pub fn of(&self, agent: &AgentId, generation: u32) -> Look {
        self.map().get(agent).filter(|(g, _)| *g == generation).map(|(_, l)| *l).unwrap_or_default()
    }

    fn with<R>(&self, agent: &AgentId, generation: u32, f: impl FnOnce(&mut Look) -> R) -> R {
        let mut m = self.map();
        let e = m.entry(agent.clone()).or_insert((generation, Look::default()));
        if e.0 != generation {
            *e = (generation, Look::default());
        }
        f(&mut e.1)
    }

    fn map(&self) -> MutexGuard<'_, HashMap<AgentId, (u32, Look)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Fresh;

    /// A look says whether it moved what the line reads, held against the look before: the
    /// first look of a held lock does not (the line reads it only at the bound), the look at
    /// the bound does, the harness seen running does; while the lock is held the wait to the
    /// bound is said, from the stretch's first look.
    #[test]
    fn a_look_says_whether_it_moved_the_line_and_how_long_to_the_bound() {
        let (looks, a) = (Looks::default(), AgentId::new());
        let t0 = Instant::now();
        let s = Duration::from_secs;
        assert_eq!(looks.saw(&a, 1, Unknown::Unsure, t0), Saw { moved: false, silent_in: None });
        assert_eq!(looks.saw(&a, 1, Unknown::Held, t0 + s(10)), Saw { moved: false, silent_in: Some(SILENCE - s(10)) }, "counted from the first look");
        assert_eq!(looks.saw(&a, 1, Unknown::Held, t0 + s(30)), Saw { moved: false, silent_in: Some(SILENCE - s(30)) });
        assert_eq!(looks.saw(&a, 1, Unknown::Held, t0 + SILENCE), Saw { moved: true, silent_in: None }, "the bound passed");
        assert_eq!(looks.saw(&a, 1, Unknown::Held, t0 + SILENCE + s(1)), Saw { moved: false, silent_in: None });
        assert_eq!(looks.saw(&a, 1, Unknown::Runs, t0 + SILENCE + s(2)), Saw { moved: true, silent_in: None }, "its harness runs");
        assert_eq!(looks.saw(&a, 2, Unknown::Runs, t0 + SILENCE + s(3)), Saw { moved: true, silent_in: None }, "another start begins again");
        assert!(looks.cannot_end(&a, 2), "the first time");
        assert!(!looks.cannot_end(&a, 2), "nothing new");
    }
}
