//! The SQLite adapter of both example owners: the only test code that names the store,
//! SQL, a table or a column. Their tables are `note` and `counter` of the tests' schema.

use workriver::store::rusqlite::{OptionalExtension, params};
use workriver::store::{Sqlite, Unit, View, fault};
use workriver_unit::Fault;

use super::notes::{Note, NotesStore};
use super::tally::TallyStore;

impl NotesStore for Sqlite {
    fn put_note(&self, unit: &mut Unit<'_>, note: &Note) -> Result<(), Fault> {
        unit.conn().execute("INSERT INTO note(id, text) VALUES (?1, ?2)", params![note.id, note.text]).map_err(fault)?;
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
                "INSERT INTO counter(name, next) VALUES (?1, 1)
                 ON CONFLICT(name) DO UPDATE SET next = next + 1 RETURNING next",
                [name],
                |r| r.get(0),
            )
            .map_err(fault)
    }

    fn tally(&self, view: &View<'_>, name: &str) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT sum(next) FROM counter WHERE name = ?1", [name], |r| r.get(0)).map_err(fault)
    }
}
