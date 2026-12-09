//! The port of `inputs` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. The module is private: outside `inputs` the port is the
//! bound [`super::InputsStore`] and nothing more, and every method takes [`Own`], which only
//! `inputs` can make (code.md 4.5 item 2).

use workriver_unit::Backend;

/// The witness of a call from inside `inputs`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::inputs) ());

/// `inputs`' port: its reads and writes, in its own terms. Only `inputs` names it.
pub trait Port: Backend {
    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}
