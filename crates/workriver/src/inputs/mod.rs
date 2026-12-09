//! `inputs` (code.md 4.3): what the user does on the page that acts on a task or an agent,
//! and the requests an agent's harness asks the user (inputs.md).
//!
//! It owns `approval`, `approval_answer`, `gate_answer` and `sweep`. What is sent to an agent
//! (a message, an answer, a stop, a close) is a delivery, `delivery`'s row, written in the
//! input's own unit; a gate answer and a sweep carry their receipt in their own row
//! (inputs.md 1.1).

pub mod sqlite;
mod store;

use store::{Own, Port};

/// `inputs`' storage port, as a bound: every backend that implements the port, inside
/// `inputs`, has it. Its methods are not reachable through it (code.md 4.5 item 2): each
/// takes a witness whose constructor is visible only inside `inputs`.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::inputs::InputsStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|| {}));
/// }
/// ```
pub trait InputsStore: Port {}

impl<B: Port> InputsStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// Calls `f` after every committed change to `inputs`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: InputsStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}
