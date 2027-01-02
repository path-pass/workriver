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

/// Version 5 adds the state of a question to the user. Each owner gives or takes what is its own.
fn version_5() -> Version {
    Version {
        tables: [
            super::access::V1, super::projects::TABLES, super::work::V1, super::merges::V1, super::agents::V1,
            super::inputs::TABLES, super::files::V1, super::chat::V1, super::delivery::V1,
        ].concat(),
        step: |conn| {
            let cards = super::chat::v5(conn)?.into_iter().map(|card| {
                let nothing = card.answer.as_deref().map_or(Ok(false), |a| super::delivery::came_to_nothing(conn, a))?;
                Ok((card, nothing))
            });
            super::inputs::v5(conn, &cards.collect::<rusqlite::Result<Vec<_>>>()?)
        },
    }
}

/// The newest version adds the jobs. Its number is its place in [`versions`] and nowhere else.
fn version_jobs() -> Version {
    Version {
        tables: [
            super::access::V1, super::projects::TABLES, super::work::V1, super::merges::V1, super::agents::V1,
            super::inputs::TABLES, super::files::V1, super::chat::V1, super::delivery::V1, super::jobs::TABLES,
        ].concat(),
        step: super::jobs::first,
    }
}

fn versions() -> Vec<Version> {
    vec![version_1(), version_2(), version_3(), version_4(), version_5(), version_jobs()]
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

/// The main file's fourth version, in the branch `main` too, and so kept as the first.
#[test]
fn fourth_schema_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workriver.sqlite");
    drop(super::Sqlite::open(&file, &schema_at(4)).unwrap());
    assert_kept("main-schema-4.sql", &sql_of(&file), "It is in the branch `main`. Add a new version (data.md section 5).");
}

/// The main file's fifth version, in the branch `main` too, and so kept as the first.
#[test]
fn fifth_schema_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workriver.sqlite");
    drop(super::Sqlite::open(&file, &schema_at(5)).unwrap());
    assert_kept("main-schema-5.sql", &sql_of(&file), "It is in the branch `main`. Add a new version (data.md section 5).");
}

/// What the newest version is kept as, until it is in the branch `main`: then it gets its number.
#[cfg(test)]
const NEWEST: &str = "main-schema-newest.sql";

/// The main file's newest version, as a new directory gets it. Until it is in the branch `main` a
/// change may still edit it; then it is kept as the first.
#[test]
fn newest_schema_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(super::Sqlite::open_main(dir.path()).unwrap().schema_version(), schema().latest());
    let actual = sql_of(&dir.path().join("workriver.sqlite"));
    let save = std::env::var("WORKRIVER_SAVE_SCHEMA").as_deref() == Ok("1");
    if save {
        std::fs::write(fixture(NEWEST), &actual).unwrap();
    }
    assert!(!save, "Saved. Unset WORKRIVER_SAVE_SCHEMA and rerun the test.");
    assert_kept(NEWEST, &actual, "Only before it is in the branch `main`, save it again with \
        WORKRIVER_SAVE_SCHEMA=1 cargo test -p workriver --lib newest_schema_is_kept");
}

/// Version 5 gives every question asked before it its state, by what its old answer came to, and
/// its card and a suggested change of the rules are to the user no more: each has a row of its own
/// in what waits. What else is there stays, a suggested schedule and a schedule's run with it. Red:
/// a card without a row, one answered that reads as open or the reverse, or a message to the user
/// that is lost from what is unread.
#[cfg(test)]
#[test]
fn a_question_asked_before_version_5_has_its_state() {
    if crate::alone::in_parent() { return }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workriver.sqlite");
    drop(super::Sqlite::open(&file, &schema_at(4)).unwrap());
    let conn = rusqlite::Connection::open(&file).unwrap();
    let (mut pos, asker) = (0, "0193a000-0000-7000-8000-0000000000aa");
    let mut message = |id: &str, author: &str, intent: Option<&str>, kind: Option<&str>, recipient: Option<&str>, draft: Option<&str>| {
        pos += 1;
        conn.execute(
            "INSERT INTO message(id, created_at, project_id, intent_id, author, kind, text, record_kind, record_id, recipient, void_at, order_no, pos, draft)
             VALUES (?1, 'at ' || ?1, 'p', ?2, ?3, 'text', 'what', ?4, 'r', ?5, CASE WHEN ?1 = 'asked back' THEN 'then' END, CASE WHEN ?5 <> 'human' THEN 1000 END, ?6, ?7)",
            rusqlite::params![id, intent, author, kind, recipient, pos, draft],
        ).unwrap();
    };
    // Each card with what its one answer came to.
    let ends = [("waiting", "waiting"), ("begun", "begun"), ("arrived", "effect"), ("unknown", "unknown"), ("asked back", "waiting"), ("taken back", "taken_back"), ("not done", "not_done")];
    message("card unanswered", asker, None, Some("question"), Some("human"), None);
    for (no, (answer, state)) in ends.iter().enumerate() {
        let card = format!("card {answer}");
        message(&card, asker, Some("i"), Some("question"), Some("human"), None);
        message(answer, "human", Some("i"), None, Some("agent:x"), Some(&card));
        conn.execute("INSERT INTO delivery(thing_id, created_at, updated_at, kind, origin, agent_id, order_no, no, state) VALUES (?1, 't', 't', 'message', 'row', 'x', 1000, ?2, ?3)", rusqlite::params![answer, no as i64, state]).unwrap();
    }
    // Not the user's, so no answer.
    message("of an agent", "another", None, None, None, Some("card unanswered"));
    message("suggested", "manager", None, Some("rules"), Some("human"), None);
    message("told", "manager", None, None, Some("human"), None);
    message("schedule suggested", "manager", None, Some("schedule_suggestion"), Some("human"), None);
    message("run", "system", None, Some("schedule"), Some("agent:manager"), None);
    conn.execute_batch(
        "INSERT INTO schedule VALUES ('s', 't', 't', 'p', 'Look.', NULL, NULL, 30, 't', 'active', NULL, NULL, 't', 'run');
         INSERT INTO schedule VALUES ('r', 't', 't', 'p', 'Look.', '08:00', 'Asia/Tokyo', NULL, NULL, 'proposed', 'manager', 'schedule suggested', NULL, NULL);",
    ).unwrap();
    let schedules = "SELECT concat_ws(' | ', id, text, daily_at, zone, every_minutes, state, message_id, next_at, last_message_id) FROM schedule ORDER BY id";
    let rows = |conn: &rusqlite::Connection, sql: &str| conn.prepare(sql).unwrap().query_map([], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect::<Vec<_>>();
    let before = rows(&conn, schedules);
    drop(conn);

    drop(super::Sqlite::open(&file, &schema_at(5)).unwrap());
    let conn = rusqlite::Connection::open(&file).unwrap();
    assert_eq!(rows(&conn, schedules), before);
    let rows = |sql: &str| rows(&conn, sql);
    let states = rows("SELECT concat_ws(' | ', id, state, opening, answer) FROM question ORDER BY rowid");
    assert_eq!(states, [
        "card unanswered | open | 1", "card waiting | answered | 1 | waiting", "card begun | answered | 1 | begun", "card arrived | answered | 1 | arrived",
        "card unknown | answered | 1 | unknown", "card asked back | answered | 1 | asked back", "card taken back | open | 2", "card not done | open | 2",
    ]);
    assert_eq!(rows("SELECT DISTINCT concat_ws(' | ', agent_id, project_id, created_at = 'at ' || id, updated_at = created_at) FROM question"), [format!("{asker} | p | 1 | 1")]);
    assert_eq!(rows("SELECT id FROM question WHERE intent_id IS NULL"), ["card unanswered"], "where its card stands");
    assert_eq!(rows("SELECT id FROM message WHERE recipient = 'human' ORDER BY pos"), ["told", "schedule suggested"]);
    assert_eq!(rows("SELECT id FROM message WHERE recipient = 'agent:manager'"), ["run"]);
    assert_eq!(rows("SELECT id FROM message WHERE recipient = 'agent:x' ORDER BY pos").len(), ends.len());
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
    for version in 1..versions().len() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("workriver.sqlite");
        released_file(&file, version);
        let before = rows_of(&file, version);
        assert_eq!(before.len(), versions()[version - 1].tables.len());
        assert_eq!(super::Sqlite::open_main(dir.path()).unwrap().schema_version(), schema().latest());
        assert_eq!(rows_of(&file, version), before);
        assert_kept(NEWEST, &sql_of(&file), "An upgraded file is as a new one.");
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
    assert_eq!(super::Sqlite::open_main(dir.path()).unwrap().schema_version(), schema().latest());
    assert_eq!(rows_of(&file, 1), before);
}
