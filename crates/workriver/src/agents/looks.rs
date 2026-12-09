//! What the agent's machine last showed of a start the consumer holds no binding for
//! (sidecar.md 2.6; services.md 5.2: an observation is stored nowhere): the consumer notes
//! it as it handles each look, at the loop's time, and the page's reads take it beside the
//! agent's row (page.md 5.3 rows 1 to 3, 8 and 9). Kept for this process's life; after a
//! restart the first look notes it again.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::runtime::Unknown;
use crate::ids::AgentId;

/// How long a start may have no binding while its lock is held before its sidecar is said not
/// to answer (sidecar.md 2.6: the silence bound of 3.1).
pub const SILENCE: Duration = Duration::from_secs(45);

/// What a start showed since its binding ended: the last look that could not say it is dead,
/// from when the first such look was made, and whether its machine could not end its sidecar
/// at the launch's deadline (services.md 6.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub seen: Option<(Unknown, Instant)>,
    pub cannot_end: bool,
}

impl Look {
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
    /// A look at `generation` answered `NotKnown`, having seen `u`, at `now`.
    pub fn saw(&self, agent: &AgentId, generation: u32, u: Unknown, now: Instant) {
        self.with(agent, generation, |l| l.seen = Some((u, l.seen.map_or(now, |(_, since)| since))));
    }

    /// The launch deadline of `generation` passed and its sidecar could not be ended now.
    pub fn cannot_end(&self, agent: &AgentId, generation: u32) {
        self.with(agent, generation, |l| l.cannot_end = true);
    }

    /// The agent's start bound, or is known dead: nothing of what was seen holds.
    pub fn forget(&self, agent: &AgentId) {
        self.map().remove(agent);
    }

    /// What `generation` of `agent` showed; nothing for another start.
    pub fn of(&self, agent: &AgentId, generation: u32) -> Look {
        self.map().get(agent).filter(|(g, _)| *g == generation).map(|(_, l)| *l).unwrap_or_default()
    }

    fn with(&self, agent: &AgentId, generation: u32, f: impl FnOnce(&mut Look)) {
        let mut m = self.map();
        let e = m.entry(agent.clone()).or_insert((generation, Look::default()));
        if e.0 != generation {
            *e = (generation, Look::default());
        }
        f(&mut e.1);
    }

    fn map(&self) -> MutexGuard<'_, HashMap<AgentId, (u32, Look)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
