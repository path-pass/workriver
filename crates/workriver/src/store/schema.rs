//! The schema versions of the data service's main file (data.md 5 and 6.1). The projects
//! adapter registers the last command on the machine row here. The machine
//! service opens its own unversioned record separately (data.md 6.3).

use super::{Schema, Step, Table, Version};

/// The owners' tables at schema version 1, one line an owner: what each registers with the
/// store and its step, run in this order. Released: it is not edited.
const V1: &[(&[Table], Step)] = &[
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

fn version_1() -> Version {
    Version {
        tables: V1.iter().flat_map(|(t, _)| t.iter().copied()).collect(),
        step: |conn| V1.iter().try_for_each(|(_, step)| step(conn)),
    }
}

/// Version 2 adds a project's rules. An owner it changes gives its tables as they are at it;
/// the others keep version 1's.
fn version_2() -> Version {
    Version {
        tables: [
            super::access::V1, super::projects::V2, super::work::V1, super::merges::V1, super::agents::V1,
            super::inputs::V1, super::files::V1, super::chat::V1, super::delivery::V1,
        ].concat(),
        step: super::projects::v2,
    }
}

/// Version 3 adds whose yes a merge in a project needs.
fn version_3() -> Version {
    Version {
        tables: [
            super::access::V1, super::projects::V3, super::work::V1, super::merges::V1, super::agents::V1,
            super::inputs::V1, super::files::V1, super::chat::V1, super::delivery::V1,
        ].concat(),
        step: super::projects::v3,
    }
}

/// Version 4 adds a project's schedules.
fn version_4() -> Version {
    Version {
        tables: [
            super::access::V1, super::projects::TABLES, super::work::V1, super::merges::V1, super::agents::V1,
            super::inputs::V1, super::files::V1, super::chat::V1, super::delivery::V1,
        ].concat(),
        step: super::projects::v4,
    }
}

fn versions() -> Vec<Version> {
    vec![version_1(), version_2(), version_3(), version_4()]
}

/// The owners' schema.
pub fn schema() -> Schema {
    Schema::new(versions()).expect("the owners' schema is well formed")
}

/// The owners' schema as a program knew it whose newest version is `version`.
#[cfg(test)]
pub fn schema_at(version: usize) -> Schema {
    Schema::new(versions().into_iter().take(version).collect()).unwrap()
}

#[test]
fn account_and_sessions_are_registered() {
    if crate::alone::in_parent() { return }
    let dir = tempfile::tempdir().unwrap();
    let db = || super::Sqlite::open_main(dir.path());
    let account = Table { name: "account", columns: &["id", "created_at", "name", "password_hash"], key: &["id"] };
    let tables = version_1().tables;
    assert!(tables.contains(&account));
    let session = Table { name: "session", columns: &["id", "created_at", "used_at", "ended_at", "end_reason"], key: &["id"] };
    assert!(tables.contains(&session));
    drop(db().unwrap());
    drop(db().unwrap());

    // Open the previous unreleased shape, which did not include the account.
    let old = tempfile::tempdir().unwrap();
    let previous = Schema::new(vec![Version {
        tables: tables.into_iter().filter(|t| !matches!(t.name, "account" | "session")).collect(),
        step: |conn| { for (_, step) in &V1[1..] { step(conn)?; } Ok(()) },
    }]).unwrap();
    drop(super::Sqlite::open(&old.path().join("workriver.sqlite"), &previous).unwrap());
    let db = || super::Sqlite::open_main(old.path());
    let Err(error) = db() else { panic!("accepted the old shape") };
    assert!(error.to_string().contains("account") || error.to_string().contains("session"), "{error}");
}

/// The SQL SQLite keeps of a file: tables, indexes, triggers and views, in a fixed order.
/// Implicit indexes have no SQL of their own. Their constraints are in the table SQL.
#[cfg(test)]
fn sql_of(file: &std::path::Path) -> String {
    let conn = rusqlite::Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut stmt = conn.prepare(
        "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type <> 'table', type, name"
    ).unwrap();
    stmt.query_map([], |r| r.get::<_, String>(0)).unwrap().map(|sql| sql.unwrap() + ";\n").collect()
}

/// `actual` is the SQL kept in the fixture `name`, byte for byte.
#[cfg(test)]
fn assert_kept(name: &str, actual: &str, hint: &str) {
    let path = fixture(name);
    let saved = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}. {hint}", path.display()));
    if saved != actual {
        let same = saved.split_inclusive('\n').zip(actual.split_inclusive('\n')).take_while(|(a, b)| a == b).count();
        panic!("{} differs at line {}. {hint}", path.display(), same + 1);
    }
}

#[cfg(test)]
fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/store/__fixtures__").join(name)
}

/// Freeze what SQLite actually created, including constraints and indexes that
/// the store does not check at open (data.md section 5).
#[test]
fn first_schema_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    std::fs::create_dir(data.join("agents")).unwrap();
    drop(super::Sqlite::open(&data.join("workriver.sqlite"), &Schema::new(vec![version_1()]).unwrap()).unwrap());
    drop(super::output::Output::open(data).unwrap());
    drop(super::machine::Record::open(data).unwrap());
    drop(workriver_sidecar::file::Writer::open(&data.join("sidecar.sqlite"), 1).unwrap());
    for (name, file) in [
        ("main", "workriver.sqlite"),
        ("output", "output.sqlite"),
        ("machine", "agents/machine.sqlite"),
        ("sidecar", "sidecar.sqlite"),
    ] {
        assert_kept(&format!("{name}-schema-1.sql"), &sql_of(&data.join(file)), "It is released. Add a new version or sidecar format (data.md section 5).");
    }
}

/// The main file's second version. It is in the branch `main` and so kept as the first: a trial
/// version made from there may have taken a user's file through it (data.md section 5).
#[test]
fn second_schema_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workriver.sqlite");
    drop(super::Sqlite::open(&file, &schema_at(2)).unwrap());
    let actual = sql_of(&file);
    let save = std::env::var("WORKRIVER_SAVE_SCHEMA_2").as_deref() == Ok("1");
    if save {
        std::fs::write(fixture("main-schema-2.sql"), &actual).unwrap();
    }
    assert!(!save, "Saved. Unset WORKRIVER_SAVE_SCHEMA_2 and rerun the test.");
    assert_kept("main-schema-2.sql", &actual, "Only before it is in the branch `main`, save it again with \
        WORKRIVER_SAVE_SCHEMA_2=1 cargo test -p workriver --lib second_schema_is_kept");
}

/// The main file's third version, in the branch `main` too, and so kept as the first.
#[test]
fn third_schema_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workriver.sqlite");
    drop(super::Sqlite::open(&file, &schema_at(3)).unwrap());
    assert_kept("main-schema-3.sql", &sql_of(&file), "It is in the branch `main`. Add a new version (data.md section 5).");
}

/// The main file's fourth version, as a new directory gets it. Until it is in the branch
/// `main` a change may still edit it; then it is kept as the first.
#[test]
fn fourth_schema_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(super::Sqlite::open_main(dir.path()).unwrap().schema_version(), 4);
    let actual = sql_of(&dir.path().join("workriver.sqlite"));
    let save = std::env::var("WORKRIVER_SAVE_SCHEMA_4").as_deref() == Ok("1");
    if save {
        std::fs::write(fixture("main-schema-4.sql"), &actual).unwrap();
    }
    assert!(!save, "Saved. Unset WORKRIVER_SAVE_SCHEMA_4 and rerun the test.");
    assert_kept("main-schema-4.sql", &actual, "Only before it is in the branch `main`, save it again with \
        WORKRIVER_SAVE_SCHEMA_4=1 cargo test -p workriver --lib fourth_schema_is_kept");
}

/// A main file at `version`, made from the kept SQL alone, with a row in every table.
#[cfg(test)]
fn released_file(file: &std::path::Path, version: usize) {
    let conn = rusqlite::Connection::open(file).unwrap();
    conn.execute_batch(&std::fs::read_to_string(fixture(&format!("main-schema-{version}.sql"))).unwrap()).unwrap();
    conn.execute("INSERT INTO meta VALUES ('schema_version', ?1)", [version.to_string()]).unwrap();
    // The rows are to come through as they are, so they need not be ones an owner writes.
    conn.pragma_update(None, "ignore_check_constraints", true).unwrap();
    for t in &versions()[version - 1].tables {
        let values: Vec<String> = t.columns.iter().enumerate().map(|(i, c)| {
            let integer: bool = conn.query_row("SELECT type = 'INTEGER' FROM pragma_table_info(?1) WHERE name = ?2", [t.name, c], |r| r.get(0)).unwrap();
            if integer { i.to_string() } else { format!("'{} {c}'", t.name) }
        }).collect();
        conn.execute(&format!("INSERT INTO \"{}\" VALUES ({})", t.name, values.join(", ")), []).unwrap();
    }
}

/// Every row of the tables of `version`, in the columns they have at it, with its table's name.
#[cfg(test)]
fn rows_of(file: &std::path::Path, version: usize) -> Vec<String> {
    let conn = rusqlite::Connection::open(file).unwrap();
    versions()[version - 1].tables.iter().flat_map(|t| {
        let columns = t.columns.iter().map(|c| format!("quote(\"{c}\")")).collect::<Vec<_>>().join(" || ', ' || ");
        conn.prepare(&format!("SELECT '{0}: ' || {columns} FROM \"{0}\"", t.name)).unwrap()
            .query_map([], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>()
    }).collect()
}

#[test]
fn a_released_file_is_upgraded_with_its_rows_as_they_were() {
    for version in [1, 2, 3] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("workriver.sqlite");
        released_file(&file, version);
        let before = rows_of(&file, version);
        assert_eq!(before.len(), versions()[version - 1].tables.len());
        assert_eq!(super::Sqlite::open_main(dir.path()).unwrap().schema_version(), 4);
        assert_eq!(rows_of(&file, version), before);
        assert_kept("main-schema-4.sql", &sql_of(&file), "An upgraded file is as a new one.");
    }
}

#[test]
fn a_step_that_fails_leaves_the_released_file() {
    if crate::alone::in_parent() { return }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workriver.sqlite");
    released_file(&file, 1);
    let before = rows_of(&file, 1);
    // The whole step is done, then fails.
    let failing = Schema::new(vec![version_1(), Version {
        step: |conn| { (version_2().step)(conn)?; conn.execute_batch("the disk is full") },
        ..version_2()
    }]).unwrap();
    let Err(error) = super::Sqlite::open(&file, &failing) else { panic!("a failed step was taken") };
    assert!(error.to_string().contains("disk"), "{error}");
    assert_kept("main-schema-1.sql", &sql_of(&file), "The step is rolled back.");
    assert_eq!(rows_of(&file, 1), before);
    // The program before opens it, and the next start of this one runs the step.
    assert_eq!(super::Sqlite::open(&file, &Schema::new(vec![version_1()]).unwrap()).unwrap().schema_version(), 1);
    assert_eq!(super::Sqlite::open_main(dir.path()).unwrap().schema_version(), 4);
    assert_eq!(rows_of(&file, 1), before);
}
