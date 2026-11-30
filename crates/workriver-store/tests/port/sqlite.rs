//! The SQLite adapter of both example owners: the only test code that names the store,
//! SQL, a table or a column. Their tables are `note` and `counter` of the tests' schema.

use workriver_store::rusqlite::{OptionalExtension, params};
use workriver_store::{Error, Sqlite, Unit, View};
use workriver_unit::Fault;

use super::notes::{Note, NotesStore};
use super::tally::TallyStore;

fn fault(e: impl Into<Error>) -> Fault {
    Fault::from(e.into())
}

impl NotesStore for Sqlite {
    fn put_note(&self, unit: &mut Unit<'_>, note: &Note) -> Result<(), Fault> {
        unit.conn().execute("INSERT INTO note(id, owner, text) VALUES (?1, ?2, ?3)", params![note.id, unit.owner(), note.text]).map_err(fault)?;
        Ok(())
    }

    fn note(&self, view: &View<'_>, id: &str) -> Result<Option<Note>, Fault> {
        view.conn()
            .query_row("SELECT id, text FROM note WHERE id = ?1", [id], |r| Ok(Note { id: r.get(0)?, text: r.get(1)? }))
            .optional()
            .map_err(fault)
    }
}

impl TallyStore for Sqlite {
    fn bump(&self, unit: &mut Unit<'_>, name: &str) -> Result<i64, Fault> {
        unit.conn()
            .query_row(
                "INSERT INTO counter(name, owner, next) VALUES (?1, ?2, 1)
                 ON CONFLICT(name, owner) DO UPDATE SET next = next + 1 RETURNING next",
                params![name, unit.owner()],
                |r| r.get(0),
            )
            .map_err(fault)
    }

    fn tally(&self, view: &View<'_>, name: &str) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT sum(next) FROM counter WHERE name = ?1", [name], |r| r.get(0)).map_err(fault)
    }
}
