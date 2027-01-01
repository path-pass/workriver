//! What stands in the place of the data service's two databases, for `check-data`.

use std::path::Path;

use super::{Error, Result, Schema, database, local, output, projects, read};

/// What a start of this program would find in the place of one of them.
#[derive(Debug, PartialEq)]
pub enum Found {
    /// No file, or one that a first start left before it was at a version.
    Nothing,
    /// The newest version this program knows.
    Newest(i64),
    Older { at: i64, newest: i64 },
    Newer { at: i64, newest: i64 },
    /// The start would fail on it, and why.
    Unusable(String),
}

/// What one data directory has.
pub struct Databases {
    pub main: Found,
    pub output: Found,
    /// The version of workriver that last ran there, if the main one says it.
    pub last_used_by: Option<String>,
}

pub(crate) fn databases(data: &Path) -> Result<Databases> {
    Ok(databases_by(data, &super::schema(), &output::schema()?))
}

fn databases_by(data: &Path, main: &Schema, output: &Schema) -> Databases {
    let path = data.join("workriver.sqlite");
    Databases {
        main: found(&path, main),
        output: found(&data.join("output.sqlite"), output),
        // It only helps the reader: a database that cannot say it is unusable above, if at all.
        last_used_by: read(&path, |conn| Ok(projects::last_version(conn)?)).unwrap_or_default(),
    }
}

fn found(path: &Path, schema: &Schema) -> Found {
    let newest = schema.latest();
    match version(path, schema) {
        Ok(None) => Found::Nothing,
        Ok(Some(at)) if at < newest => Found::Older { at, newest },
        Ok(Some(at)) => Found::Newest(at),
        Err(Error::SchemaTooNew { stored, known }) => Found::Newer { at: stored, newest: known },
        Err(e) => Found::Unusable(e.to_string()),
    }
}

fn version(path: &Path, schema: &Schema) -> Result<Option<i64>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    read(path, |conn| {
        if local::not_begun(conn)? {
            return Ok(None);
        }
        match database::stored(conn, schema)? {
            0 => Err(Error::BadMeta(local::VERSION_KEY)),
            version => Ok(Some(version)),
        }
    })
}

/// A service leaves its log (`-wal`) at every stop, and what it committed last may be in the log
/// alone: with one beside it, SQLite reads both, and may write its index of the log (`-shm`), which
/// holds no record. Without one all is in the file itself: that is read, and nothing is written.
/// The log is looked for again after the read: a service may have started meanwhile.
fn read<T>(path: &Path, f: impl Fn(&rusqlite::Connection) -> Result<T>) -> Result<T> {
    let log = path.with_extension("sqlite-wal");
    if !log.try_exists()? {
        let found = read::immutable(path).map_err(Error::from).and_then(|conn| f(&conn));
        if !log.try_exists()? {
            return found;
        }
    }
    f(&read::read_only(path)?)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::Found::*;
    use super::*;
    use crate::store::{Sqlite, Step, Table, Version};

    const MAIN: &str = "workriver.sqlite";
    const OUTPUT: &str = "output.sqlite";

    /// A made-up schema of `versions` versions, the last of which cannot be reached when `broken`.
    fn schema(versions: usize, broken: bool) -> Schema {
        let table = |name| Table { name, columns: &["id"], key: &["id"] };
        let tables = [table("one"), table("two"), table("three")];
        let steps: [Step; 3] = [
            |c| c.execute_batch("CREATE TABLE one(id TEXT PRIMARY KEY)"),
            |c| c.execute_batch("CREATE TABLE two(id TEXT PRIMARY KEY)"),
            |c| c.execute_batch("CREATE TABLE three(id TEXT PRIMARY KEY)"),
        ];
        Schema::new((1..=versions).map(|n| Version {
            tables: tables[..n].to_vec(),
            step: if broken && n == versions { |c| c.execute_batch("CREATE TABLE three(id TEXT PRIMARY KEY); SELECT x FROM nowhere") } else { steps[n - 1] },
        }).collect()).unwrap()
    }

    fn make(data: &Path, file: &str, version: usize) {
        drop(Sqlite::open(&data.join(file), &schema(version, false)).unwrap());
    }

    /// What another program, or nobody's, would have left there.
    fn execute(path: &Path, sql: &str) {
        rusqlite::Connection::open(path).unwrap().execute_batch(sql).unwrap()
    }

    /// As a program that knows `versions` of both files finds them.
    fn by(versions: usize, data: &Path) -> (Found, Found) {
        let d = databases_by(data, &schema(versions, false), &schema(versions, false));
        (d.main, d.output)
    }

    /// Every name in `data` and its bytes.
    fn all(data: &Path) -> BTreeMap<OsString, Vec<u8>> {
        fs::read_dir(data).unwrap().map(|e| e.unwrap()).map(|e| (e.file_name(), fs::read(e.path()).unwrap())).collect()
    }

    #[test]
    fn each_file_is_found_at_its_own_version() {
        let want = |version| match version {
            0 => Nothing,
            1 => Older { at: 1, newest: 2 },
            2 => Newest(2),
            at => Newer { at, newest: 2 },
        };
        for main in 0..=3 {
            for output in 0..=3 {
                let tmp = tempfile::tempdir().unwrap();
                for (file, version) in [(MAIN, main), (OUTPUT, output)] {
                    if version > 0 { make(tmp.path(), file, version as usize) }
                }
                assert_eq!(by(2, tmp.path()), (want(main), want(output)));
            }
        }
    }

    /// Nothing is read into what a start of this program would fail on.
    #[test]
    fn what_is_no_database_of_this_program_is_never_taken_for_nothing_or_for_an_old_one() {
        let of_one = |at: &Path, sql: &str| {
            make(at.parent().unwrap(), OUTPUT, 1);
            execute(at, sql);
        };
        const META: &str = "CREATE TABLE meta(key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL);";
        type Put<'a> = &'a dyn Fn(&Path);
        let cases: [(&str, Put); 9] = [
            ("of another program", &|at| execute(at, "CREATE TABLE theirs(id TEXT)")),
            ("without its version", &|at| of_one(at, "UPDATE meta SET key = 'other'")),
            ("of another shape", &|at| of_one(at, "ALTER TABLE one ADD COLUMN theirs TEXT")),
            ("a version and no table", &|at| execute(at, &format!("{META} INSERT INTO meta VALUES ('schema_version', '1')"))),
            ("no number and no table", &|at| execute(at, &format!("{META} INSERT INTO meta VALUES ('schema_version', 'x')"))),
            ("another program's meta", &|at| execute(at, "CREATE TABLE meta(theirs TEXT)")),
            ("closed to this account", &|at| {
                of_one(at, "");
                fs::set_permissions(at, fs::Permissions::from_mode(0o000)).unwrap();
            }),
            ("text", &|at| fs::write(at, "not a database, and longer than its header".repeat(9)).unwrap()),
            ("a directory", &|at| fs::create_dir(at).unwrap()),
        ];
        for (what, put) in cases {
            let tmp = tempfile::tempdir().unwrap();
            make(tmp.path(), MAIN, 1);
            put(&tmp.path().join(OUTPUT));
            let (main, output) = by(2, tmp.path());
            assert_eq!(main, Older { at: 1, newest: 2 }, "{what}");
            assert!(matches!(&output, Unusable(why) if !why.is_empty()), "{what}: {output:?}");
        }
    }

    /// Only a first start that was cut left nothing: with a version in it, the number decides.
    #[test]
    fn a_file_is_nothing_only_while_it_has_no_version_and_no_table_of_ours() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(MAIN), "").unwrap();
        execute(&tmp.path().join(OUTPUT), "PRAGMA journal_mode = WAL; CREATE TABLE meta(key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL)");
        assert_eq!(by(2, tmp.path()), (Nothing, Nothing));
        execute(&tmp.path().join(OUTPUT), "INSERT INTO meta VALUES ('schema_version', '99')");
        assert_eq!(by(2, tmp.path()).1, Newer { at: 99, newest: 2 });
    }

    /// With no log all is in the files, and looking at them leaves no trace.
    #[test]
    fn without_a_log_a_look_leaves_every_name_and_every_byte() {
        let tmp = tempfile::tempdir().unwrap();
        // What a URI would read as its own.
        let data = tmp.path().join("50% #1?mode=rw");
        fs::create_dir(&data).unwrap();
        for f in [MAIN, OUTPUT] { make(&data, f, 2); }
        let before = all(&data);
        assert!(!before.keys().any(|name| name.to_str().unwrap().ends_with("-wal")), "invalid control: {:?}", before.keys());
        assert_eq!(by(2, &data), (Newest(2), Newest(2)));
        assert!(all(&data) == before, "{:?} became {:?}", before.keys(), all(&data).keys());
    }

    /// Beside a service that runs, and after one that has ended, what was committed last counts,
    /// though it is in the log only. The database and the log keep their bytes.
    #[test]
    fn with_a_log_beside_it_the_newest_version_in_the_log_is_read() {
        let tmp = tempfile::tempdir().unwrap();
        for f in [MAIN, OUTPUT] { make(tmp.path(), f, 1); }
        let old = fs::read(tmp.path().join(MAIN)).unwrap();
        let running = Sqlite::open(&tmp.path().join(MAIN), &schema(2, false)).unwrap();
        let log = "workriver.sqlite-wal";
        let records = |at: &Path| [MAIN, log, OUTPUT].map(|f| fs::read(at.join(f)).unwrap());
        let before = records(tmp.path());
        assert!(before[0] == old, "invalid control: the log is in the file already");
        let ended = tempfile::tempdir().unwrap();
        for f in [MAIN, log, OUTPUT] { fs::copy(tmp.path().join(f), ended.path().join(f)).unwrap(); }
        for at in [tmp.path(), ended.path()] {
            assert_eq!(by(2, at), (Newest(2), Older { at: 1, newest: 2 }));
            assert!(records(at) == before, "{}", at.display());
        }
        drop(running);
    }

    /// A step that fails leaves the version before it, and each program says so.
    #[test]
    fn after_a_step_that_failed_the_version_is_the_last_that_was_reached() {
        let tmp = tempfile::tempdir().unwrap();
        make(tmp.path(), MAIN, 1);
        assert!(Sqlite::open(&tmp.path().join(MAIN), &schema(3, true)).is_err());
        assert_eq!(by(3, tmp.path()).0, Older { at: 2, newest: 3 });
        assert_eq!(by(2, tmp.path()).0, Newest(2));
        assert_eq!(by(1, tmp.path()).0, Newer { at: 2, newest: 1 });
    }

    /// The program's own schemas.
    #[test]
    fn who_used_it_last_is_the_service_on_the_data_s_own_computer() {
        let tmp = tempfile::tempdir().unwrap();
        drop(Sqlite::open_main(tmp.path()).unwrap());
        drop(output::Output::open(tmp.path()).unwrap());
        let d = databases(tmp.path()).unwrap();
        assert!(matches!((&d.main, &d.output, &d.last_used_by), (Newest(_), Newest(_), None)));
        execute(&tmp.path().join(MAIN), "INSERT INTO machine(id, created_at, updated_at, name, state, local, version)
            VALUES ('other', '', '', 'other', 'active', 0, '0.1.9'), ('this', '', '', 'this', 'active', 1, '0.2.0')");
        assert_eq!(databases(tmp.path()).unwrap().last_used_by.as_deref(), Some("0.2.0"));
    }
}
