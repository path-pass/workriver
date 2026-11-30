//! `inputs` (code.md 4.3), as far as the posts of `work` and `merges` need it before its
//! slice is built: the one fact they take from it, the next `ord` of the inputs' counter
//! (inputs.md 1.1), for a message written on the page machine's side (chat.md 2 and 4:
//! every message written there has an `ord`, and no other has one).
//!
//! OPEN: the inputs slice owns `counter` behind its own port and replaces this trait with
//! its function; `node` then hands nothing here, and the posts call it with the unit.

use workriver_chat::Ord;
use workriver_unit::{Backend, Fault};

/// The inputs' counter, taken in the caller's unit of the page machine's side.
pub trait Counter<B: Backend>: Send + Sync {
    /// The next `ord`. Needs: serial with every other `next_ord` of the project.
    fn next_ord(&self, unit: &mut B::Unit<'_>) -> Result<Ord, Fault>;
}
