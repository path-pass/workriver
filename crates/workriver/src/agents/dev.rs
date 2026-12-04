//! The development build's one writer of `agents`' rows in any state (page.md 21.3, A0):
//! the generator's seeded agents and the test stand's fixtures both write through it, so the
//! rows are written by `agents` itself, through its own port, never by SQL of another.
//! Nothing checks a state's history: a row put here says what it is given, and the caller
//! keeps what the state implies elsewhere (a closed agent's close row) consistent with it.

use workriver_unit::Fault;

use super::store::{Agent, Harness};
use super::{AgentsStore, O};

/// Writes `a` as its machine's record, made or replaced whole: the unit must be opened for
/// `a.machine`'s side.
pub fn put_agent<B: AgentsStore>(b: &B, unit: &mut B::Unit<'_>, a: &Agent) -> Result<(), Fault> {
    if b.agent(O, B::view(unit), &a.id)?.is_some() { b.update_agent(O, unit, a) } else { b.insert_agent(O, unit, a) }
}

/// Writes a harness row of `h.machine`, made or replaced whole.
pub fn put_harness<B: AgentsStore>(b: &B, unit: &mut B::Unit<'_>, h: &Harness) -> Result<(), Fault> {
    b.put_harness(O, unit, h)
}
