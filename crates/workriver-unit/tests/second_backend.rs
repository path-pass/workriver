//! Compile the notes and tally example owners from the store tests against a backend that
//! depends only on workriver-unit. These examples exercise the generic port API and
//! propagate a backend failure through their rules.

#[path = "../../workriver-store/tests/port/notes.rs"]
mod notes;
#[path = "../../workriver-store/tests/port/tally.rs"]
mod tally;

use notes::{Note, NotesStore};
use tally::TallyStore;
use workriver_unit::{Backend, Fault, FaultKind, Side};

/// A backend with a shared database of some other kind, which accepts any side.
struct Elsewhere;

struct Unit {
    view: View,
}

struct View;

impl Backend for Elsewhere {
    type Unit<'a> = Unit;
    type View<'a> = View;

    fn write<T, E: From<Fault>>(&self, _side: &Side, f: impl Fn(&mut Unit) -> Result<T, E>) -> Result<T, E> {
        f(&mut Unit { view: View })
    }

    fn read<T, E: From<Fault>>(&self, f: impl Fn(&View) -> Result<T, E>) -> Result<T, E> {
        f(&View)
    }

    fn view(unit: &Unit) -> &View {
        &unit.view
    }
}

fn unreachable() -> Fault {
    Fault::new(FaultKind::Unavailable, "nothing is behind this backend")
}

impl NotesStore for Elsewhere {
    fn put_note(&self, _unit: &mut Unit, _note: &Note) -> Result<(), Fault> {
        Err(unreachable())
    }

    fn note(&self, _view: &View, _id: &str) -> Result<Option<Note>, Fault> {
        Err(unreachable())
    }
}

impl TallyStore for Elsewhere {
    fn bump(&self, _unit: &mut Unit, _name: &str) -> Result<i64, Fault> {
        Err(unreachable())
    }

    fn tally(&self, _view: &View, _name: &str) -> Result<Option<i64>, Fault> {
        Err(unreachable())
    }
}

#[test]
fn the_example_owners_propagate_backend_failures() {
    let b = Elsewhere;
    let n = notes::note("n1", "one");
    assert_eq!(notes::write(&b, &Side::Project, &n), Err(unreachable()));
    assert_eq!(notes::read(&b, "n1"), Err(unreachable()));
    assert_eq!(tally::read(&b, "n1"), Err(unreachable()));
    let both = b.write(&Side::Project, |u| {
        notes::add(&b, u, &n)?;
        b.bump(u, "notes")
    });
    assert_eq!(both, Err(unreachable()));
}
