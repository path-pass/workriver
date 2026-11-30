//! An example owner, `notes`: its port and its rules. Like an owner's logic it names
//! workriver-unit alone; workriver-unit's test `second_backend` compiles this file where no
//! other crate is reachable.

use workriver_unit::{Backend, Fault, Side};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub text: String,
}

pub fn note(id: &str, text: &str) -> Note {
    Note { id: id.to_string(), text: text.to_string() }
}

/// The port of `notes`: its reads and writes, in its own terms.
pub trait NotesStore: Backend {
    fn put_note(&self, unit: &mut Self::Unit<'_>, note: &Note) -> Result<(), Fault>;
    fn note(&self, view: &Self::View<'_>, id: &str) -> Result<Option<Note>, Fault>;
}

/// The rule: a note is written once; false when it already was.
/// Needs: the note read cannot change before the unit commits.
pub fn add<B: NotesStore>(b: &B, unit: &mut B::Unit<'_>, note: &Note) -> Result<bool, Fault> {
    if b.note(B::view(unit), &note.id)?.is_some() {
        return Ok(false);
    }
    b.put_note(unit, note)?;
    Ok(true)
}

/// A command of its own: one unit for the side.
pub fn write<B: NotesStore>(b: &B, side: &Side, note: &Note) -> Result<bool, Fault> {
    b.write(side, |unit| add(b, unit, note))
}

pub fn read<B: NotesStore>(b: &B, id: &str) -> Result<Option<Note>, Fault> {
    b.read(|view| b.note(view, id))
}
