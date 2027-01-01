//! The data service's main file (data.md 6.1), version by version. The projects
//! adapter registers the last command on the machine row here. The machine
//! service opens its own unversioned record separately (data.md 6.3).

use super::{Schema, Step, Table, Version};

/// The owners' tables at schema version 1, one line an owner: what each registers with the
/// store and its step, run in this order.
const MODULES: &[(&[Table], Step)] = &[
    (super::access::V1, super::access::v1),
    (super::projects::V1, super::projects::v1),
    (super::work::V1, super::work::v1),
    (super::merges::V1, super::merges::v1),
    (super::agents::V1, super::agents::v1),
    (super::inputs::V1, super::inputs::v1),
    (super::files::V1, super::files::v1),
    (super::chat::V1, super::chat::v1),
    (super::delivery::V1, super::delivery::v1),
];

/// The tables the owners register at version 1.
pub fn tables() -> Vec<Table> {
    MODULES.iter().flat_map(|(t, _)| t.iter().copied()).collect()
}

/// Version 1's step of every owner, in [`MODULES`]' order.
pub fn v1(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    MODULES.iter().try_for_each(|(_, step)| step(conn))
}

/// The tables of `before`, with `now` in the place of the one of its name.
fn with(before: Vec<Table>, now: Table) -> Vec<Table> {
    before.into_iter().map(|t| if t.name == now.name { now } else { t }).collect()
}

/// The owners' schema: each change is the next version, and none is edited once released.
pub fn schema() -> Schema {
    let first = tables();
    let merge_yes = with(first.clone(), super::projects::PROJECT);
    Schema::new(vec![
        Version { tables: first, step: v1 },
        Version { tables: merge_yes, step: super::projects::merge_yes },
    ])
    .expect("the owners' schema is well formed")
}

#[test]
fn account_and_sessions_are_registered() {
    let dir = tempfile::tempdir().unwrap();
    let db = || super::Sqlite::open_main(dir.path());
    let account = Table { name: "account", columns: &["id", "created_at", "name", "password_hash"], key: &["id"] };
    assert!(tables().contains(&account));
    let session = Table { name: "session", columns: &["id", "created_at", "used_at", "ended_at", "end_reason"], key: &["id"] };
    assert!(tables().contains(&session));
    drop(db().unwrap());
    drop(db().unwrap());

    // Open the previous unreleased shape, which did not include the account.
    let old = tempfile::tempdir().unwrap();
    let previous = Schema::new(vec![Version {
        tables: tables().into_iter().filter(|t| !matches!(t.name, "account" | "session")).collect(),
        step: |conn| { for (_, step) in &MODULES[1..] { step(conn)?; } Ok(()) },
    }]).unwrap();
    drop(super::Sqlite::open(&old.path().join("workriver.sqlite"), &previous).unwrap());
    let db = || super::Sqlite::open_main(old.path());
    let Err(error) = db() else { panic!("accepted the old shape") };
    assert!(error.to_string().contains("account") || error.to_string().contains("session"), "{error}");
}

/// Freeze what SQLite actually created, including constraints and indexes that
/// the store does not check at open (data.md section 5): the first of each file, and each
/// version of the main one since.
#[test]
fn first_schema_is_kept() {
    use std::{fs, path::Path};
    use rusqlite::{Connection, OpenFlags};

    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    fs::create_dir(data.join("agents")).unwrap();
    let first = Schema::new(vec![Version { tables: tables(), step: v1 }]).unwrap();
    drop(super::Sqlite::open(&data.join("first.sqlite"), &first).unwrap());
    drop(super::Sqlite::open_main(data).unwrap());
    drop(super::output::Output::open(data).unwrap());
    drop(super::machine::Record::open(data).unwrap());
    drop(workriver_sidecar::file::Writer::open(&data.join("sidecar.sqlite"), 1).unwrap());

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/store/__fixtures__");
    let save = std::env::var("WORKRIVER_SAVE_SCHEMA_1").as_deref() == Ok("1");
    if save {
        fs::create_dir_all(&fixtures).unwrap();
    }
    for (name, file) in [
        ("main-schema-1", "first.sqlite"),
        ("main-schema-2", "workriver.sqlite"),
        ("output-schema-1", "output.sqlite"),
        ("machine-schema-1", "agents/machine.sqlite"),
        ("sidecar-schema-1", "sidecar.sqlite"),
    ] {
        let conn = Connection::open_with_flags(data.join(file), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        // Implicit indexes have no SQL of their own. Their constraints are in the table SQL.
        let mut stmt = conn.prepare(
            "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type <> 'table', type, name"
        ).unwrap();
        let mut actual = String::new();
        for sql in stmt.query_map([], |r| r.get::<_, String>(0)).unwrap() {
            actual.push_str(&sql.unwrap());
            actual.push_str(";\n");
        }
        let path = fixtures.join(format!("{name}.sql"));
        if save {
            fs::write(&path, &actual).unwrap();
            continue;
        }
        let hint = "Keep the first schema. Add a new version or sidecar format (data.md section 5). \
            Only for an intentional change before cutover, regenerate with \
            WORKRIVER_SAVE_SCHEMA_1=1 cargo test -j 6 -p workriver --lib first_schema_is_kept";
        let saved = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}. {hint}", path.display()));
        if saved != actual {
            let same = saved.split_inclusive('\n').zip(actual.split_inclusive('\n')).take_while(|(a, b)| a == b).count();
            panic!("{} differs at line {}. {hint}", path.display(), same + 1);
        }
    }
    assert!(!save, "Saved the schema snapshots. Unset WORKRIVER_SAVE_SCHEMA_1 and rerun the test.");
}
