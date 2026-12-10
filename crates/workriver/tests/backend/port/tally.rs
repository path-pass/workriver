//! A second example owner, `tally`, so that two owners can write in one unit. Like `notes`
//! it names workriver-unit alone.

use workriver_unit::{Backend, Fault};

/// The port of `tally`.
pub trait TallyStore: Backend {
    /// Counts one more under `name` and returns the new count.
    /// Needs: serial with every other `bump` of the same name.
    fn bump(&self, unit: &mut Self::Unit<'_>, name: &str) -> Result<i64, Fault>;
    fn tally(&self, view: &Self::View<'_>, name: &str) -> Result<Option<i64>, Fault>;
}

pub fn read<B: TallyStore>(b: &B, name: &str) -> Result<Option<i64>, Fault> {
    b.read(|view| b.tally(view, name))
}
