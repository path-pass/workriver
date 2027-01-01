//! `workriver check-data`: what the installer asks a new version before it takes the old one's
//! place (packaging/install.sh), and by what a copy of the data is made and put back
//! (skills/workriver-recover). The answer is the exit status, and its words are for the person who
//! reads them. It changes nothing in the data, and makes no directory, no lock and no database. SQLite
//! may leave its two side files beside one that has none, and they hold nothing.
use std::io::ErrorKind;
use std::path::Path;

use anyhow::Context;
use workriver_sidecar::host::lock;

use crate::node::{self, DataDir};
use crate::store::{self, Error, Found};

/// What was asked is so: the format stays, or nothing runs.
pub const YES: i32 = 0;
/// It is not so, or it cannot be told: as every error ends.
pub const NO: i32 = 1;
/// This program would change the format. 2 is clap's: a program that does not know the command.
pub const CHANGES: i32 = 3;

/// Whether this program would leave the format of the data in `given` as it is.
pub fn format(given: &Path) -> anyhow::Result<(i32, String)> {
    let Some(data) = existing(given)? else { return Ok((YES, format!("{} is not there yet", given.display()))) };
    let (files, by) = store::versions(data.path())?;
    let (status, mut said) = answer(&files);
    if let Some(by) = by {
        said += &format!("\nlast used by workriver {by}");
    }
    Ok((status, said))
}

fn answer(files: &[Found; 2]) -> (i32, String) {
    // The data service makes the main database first: the other is never there without it.
    let lost = matches!(files, [Found { at: Ok(0), .. }, Found { at, .. }] if !matches!(at, Ok(0)));
    let (mut refused, mut changes) = (false, false);
    let said = files.iter().enumerate().map(|(n, Found { file, at, newest })| {
        let words = match at {
            Ok(0) if lost && n == 0 => { refused = true; "missing, and the other is there".into() }
            Ok(0) => "none yet".into(),
            Ok(at) if at < newest => { changes = true; format!("version {at}, to be {newest}") }
            Ok(at) => format!("version {at}"),
            Err(Error::SchemaTooNew { stored, known }) => { refused = true; format!("version {stored}, and this workriver knows no newer one than {known}") }
            Err(e) => { refused = true; format!("cannot be opened: {e}") }
        };
        format!("{file}: {words}")
    }).collect::<Vec<_>>().join("\n");
    (if refused { NO } else if changes { CHANGES } else { YES }, said)
}

/// Whether nothing runs on the data in `given`: neither service, and no agent. Each holds a lock
/// as long as it lives. It is another question than the format, and old data do not change it.
pub fn stopped(given: &Path) -> anyhow::Result<(i32, String)> {
    let data = existing(given)?.with_context(|| format!("{} is not there", given.display()))?;
    let data = data.path();
    let mut locks = vec![
        (data.join("serve.lock"), "the data service (`serve`)".to_owned()),
        (data.join("lock"), "the machine service (`machine`)".to_owned()),
    ];
    let agents = data.join("agents");
    match std::fs::read_dir(&agents) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        entries => for entry in entries.with_context(|| agents.display().to_string())? {
            let entry = entry.with_context(|| agents.display().to_string())?;
            if entry.file_type().with_context(|| entry.path().display().to_string())?.is_dir() {
                locks.push((entry.path().join("lock"), format!("agent {}", entry.file_name().display())));
            }
        }
    }
    let mut running = vec![];
    for (lock, who) in locks {
        if lock::held(&lock).with_context(|| format!("whether {who} runs cannot be told: {}", lock.display()))? {
            running.push(format!("  {who}"));
        }
    }
    if running.is_empty() {
        return Ok((YES, format!("nothing runs on {}", data.display())));
    }
    Ok((NO, format!("still running on {}:\n{}", data.display(), running.join("\n"))))
}

/// The directory as the services take it, None when nothing has its name. It is looked for first:
/// the development build makes one that is not there.
fn existing(given: &Path) -> anyhow::Result<Option<DataDir>> {
    match std::fs::symlink_metadata(given.components().as_path()) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_symlink() => anyhow::bail!(
            "{} is a link, and workriver takes none as the directory of its data; a link above it is no matter. Name the directory it leads to",
            given.display()
        ),
        _ => node::data_dir(given).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use crate::store::{Schema, Sqlite, Table, Version, execute, versions_by};

    use super::*;

    const MAIN: &str = "workriver.sqlite";
    const OUTPUT: &str = "output.sqlite";

    /// A made-up schema of `versions` versions, the last of which cannot be reached when `broken`.
    fn schema(versions: usize, broken: bool) -> Schema {
        let table = |name| Table { name, columns: &["id"], key: &["id"] };
        let tables = [table("one"), table("two"), table("three")];
        let steps: [crate::store::Step; 3] = [
            |c| c.execute_batch("CREATE TABLE one(id TEXT PRIMARY KEY)"),
            |c| c.execute_batch("CREATE TABLE two(id TEXT PRIMARY KEY)"),
            |c| c.execute_batch("CREATE TABLE three(id TEXT PRIMARY KEY)"),
        ];
        Schema::new((1..=versions).map(|n| Version {
            tables: tables[..n].to_vec(),
            step: if broken && n == versions { |c| c.execute_batch("CREATE TABLE three(id TEXT PRIMARY KEY); SELECT x FROM nowhere") } else { steps[n - 1] },
        }).collect()).unwrap()
    }

    fn data() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        tmp
    }

    fn make(data: &Path, file: &str, version: usize) {
        drop(Sqlite::open(&data.join(file), &schema(version, false)).unwrap());
    }

    /// As a program that knows version 2 of both files answers.
    fn ask(data: &Path) -> (i32, String) {
        answer(&versions_by(data, &schema(2, false), &schema(2, false)).0)
    }

    #[test]
    fn each_file_is_told_and_the_worst_of_them_is_the_answer() {
        for (main, output, status, words) in [
            (1, 1, CHANGES, "workriver.sqlite: version 1, to be 2\noutput.sqlite: version 1, to be 2"),
            (1, 2, CHANGES, "workriver.sqlite: version 1, to be 2\noutput.sqlite: version 2"),
            (2, 1, CHANGES, "workriver.sqlite: version 2\noutput.sqlite: version 1, to be 2"),
            (2, 2, YES, "workriver.sqlite: version 2\noutput.sqlite: version 2"),
            (3, 2, NO, "workriver.sqlite: version 3, and this workriver knows no newer one than 2\noutput.sqlite: version 2"),
            (1, 3, NO, "workriver.sqlite: version 1, to be 2\noutput.sqlite: version 3, and this workriver knows no newer one than 2"),
            (0, 0, YES, "workriver.sqlite: none yet\noutput.sqlite: none yet"),
            // Stopped in its first start; and the one with the record is lost.
            (2, 0, YES, "workriver.sqlite: version 2\noutput.sqlite: none yet"),
            (0, 2, NO, "workriver.sqlite: missing, and the other is there\noutput.sqlite: version 2"),
        ] {
            let tmp = data();
            for (file, version) in [(MAIN, main), (OUTPUT, output)] {
                if version > 0 { make(tmp.path(), file, version) }
            }
            assert_eq!(ask(tmp.path()), (status, words.to_owned()));
        }
    }

    /// Nothing is read into what cannot be read: each in the place of a file that needs a step.
    #[test]
    fn what_is_no_database_of_this_program_is_never_taken_for_none_or_for_an_old_one() {
        let foreign = |at: &Path| execute(at, "CREATE TABLE theirs(id TEXT)");
        let no_version = |at: &Path| {
            make(at.parent().unwrap(), OUTPUT, 1);
            execute(at, "UPDATE meta SET key = 'other'");
        };
        let other_shape = |at: &Path| {
            make(at.parent().unwrap(), OUTPUT, 1);
            execute(at, "ALTER TABLE one ADD COLUMN theirs TEXT");
        };
        let closed = |at: &Path| {
            make(at.parent().unwrap(), OUTPUT, 1);
            fs::set_permissions(at, fs::Permissions::from_mode(0)).unwrap();
        };
        let cases: [(&str, &dyn Fn(&Path)); 6] = [
            ("of another program", &foreign),
            ("without its version", &no_version),
            ("of another shape", &other_shape),
            ("closed to this account", &closed),
            ("text", &|at| fs::write(at, "not a database, and longer than its header".repeat(9)).unwrap()),
            ("a directory", &|at| fs::create_dir(at).unwrap()),
        ];
        for (what, put) in cases {
            let tmp = data();
            make(tmp.path(), MAIN, 1);
            put(&tmp.path().join(OUTPUT));
            let (status, words) = ask(tmp.path());
            assert_eq!(status, NO, "{what}: {words}");
            assert!(words.starts_with("workriver.sqlite: version 1, to be 2\noutput.sqlite: "), "{what}: {words}");
        }
    }

    /// A first start that stopped (a full disk) left a file with nothing in it: none yet.
    #[test]
    fn a_file_with_nothing_in_it_is_none_yet() {
        let tmp = data();
        fs::write(tmp.path().join(MAIN), "").unwrap();
        execute(&tmp.path().join(OUTPUT), "PRAGMA journal_mode = WAL; CREATE TABLE meta(key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL)");
        assert_eq!(ask(tmp.path()), (YES, "workriver.sqlite: none yet\noutput.sqlite: none yet".into()));
    }

    /// Beside a service that runs, what it has committed counts, and its files stay as they are;
    /// after it was killed and after it has stopped too.
    #[test]
    fn it_reads_beside_a_writer_and_after_it_and_changes_no_byte() {
        let tmp = data();
        make(tmp.path(), OUTPUT, 2);
        make(tmp.path(), MAIN, 1);
        let bytes = |at: &Path| [MAIN, OUTPUT].map(|f| fs::read(at.join(f)).unwrap());
        let old = bytes(tmp.path());
        // Its version 2 is in the log only.
        let running = Sqlite::open(&tmp.path().join(MAIN), &schema(2, false)).unwrap();
        let now = (YES, "workriver.sqlite: version 2\noutput.sqlite: version 2".to_owned());
        assert_eq!(bytes(tmp.path()), old, "invalid control: the log is in the file already");
        assert_eq!(ask(tmp.path()), now);
        let killed = data();
        for f in [MAIN, "workriver.sqlite-wal", OUTPUT] { fs::copy(tmp.path().join(f), killed.path().join(f)).unwrap(); }
        assert_eq!(ask(killed.path()), now);
        assert_eq!((bytes(killed.path()), bytes(tmp.path())), (old.clone(), old));
        drop(running);
        let stopped = bytes(tmp.path());
        assert_eq!(ask(tmp.path()), now);
        assert_eq!(bytes(tmp.path()), stopped);
    }

    /// A step that fails leaves the version before it, and each program says so.
    #[test]
    fn after_a_step_that_failed_the_version_is_the_last_that_was_reached() {
        let tmp = data();
        for f in [MAIN, OUTPUT] { make(tmp.path(), f, 1); }
        assert!(Sqlite::open(&tmp.path().join(MAIN), &schema(3, true)).is_err());
        let by = |versions| answer(&versions_by(tmp.path(), &schema(versions, false), &schema(1, false)).0);
        assert_eq!(by(3), (CHANGES, "workriver.sqlite: version 2, to be 3\noutput.sqlite: version 1".into()));
        assert_eq!(by(2), (YES, "workriver.sqlite: version 2\noutput.sqlite: version 1".into()));
        assert_eq!(by(1).0, NO);
    }

    /// The program's own schemas, on the directory as a user names it.
    #[test]
    fn the_directory_is_checked_as_the_services_check_it_and_never_made() {
        let tmp = data();
        let real = tmp.path().join("data");
        assert_eq!(format(&real).unwrap().0, YES);
        assert!(stopped(&real).is_err(), "nothing is no proof that nothing runs");
        assert!(!real.exists(), "made by the question");
        fs::create_dir(&real).unwrap();
        assert!(format(&real).is_err() && stopped(&real).is_err(), "open to others");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(format(&real).unwrap().0, YES);
        assert_eq!(fs::read_dir(&real).unwrap().count(), 0);
        drop(Sqlite::open_main(&real).unwrap());
        drop(store::output::Output::open(&real).unwrap());
        let (status, words) = format(&real).unwrap();
        assert!(status == YES && words.lines().count() == 2 && !words.contains("to be") && !words.contains("none"), "{words}");
        execute(&real.join(MAIN), "INSERT INTO machine(id, created_at, updated_at, name, state, local, version)
            VALUES ('other', '', '', 'other', 'active', 0, '0.1.9'), ('this', '', '', 'this', 'active', 1, '0.2.0')");
        let words = format(&real).unwrap().1;
        assert!(words.lines().count() == 3 && words.ends_with("\nlast used by workriver 0.2.0"), "{words}");
        // The last name may be no link, as for the services; one above it may.
        std::os::unix::fs::symlink(&real, tmp.path().join("link")).unwrap();
        std::os::unix::fs::symlink(tmp.path(), tmp.path().join("above")).unwrap();
        for bad in [tmp.path().join("link"), tmp.path().join("link/"), PathBuf::from("/")] {
            assert!(format(&bad).is_err() && stopped(&bad).is_err(), "{}", bad.display());
        }
        assert_eq!(format(&tmp.path().join("above/data")).unwrap(), (status, words));
        execute(&real.join(MAIN), "UPDATE meta SET value = 99 WHERE key = 'schema_version'");
        assert_eq!(format(&real).unwrap().0, NO);
        // Whether the services run is another question than what their files are.
        assert_eq!(stopped(&real).unwrap().0, YES);
    }

    #[test]
    fn who_holds_a_lock_is_named_and_what_cannot_be_tried_is_no_yes() {
        let tmp = data();
        fs::create_dir_all(tmp.path().join("agents/a1")).unwrap();
        fs::create_dir(tmp.path().join("agents/a2")).unwrap();
        fs::write(tmp.path().join("agents/.DS_Store"), "").unwrap();
        assert_eq!(stopped(tmp.path()).unwrap().0, YES);
        assert!(!tmp.path().join("lock").exists() && !tmp.path().join("agents/a1/lock").exists(), "made by the question");
        let mut locks: Vec<_> = ["serve.lock", "lock", "agents/a2/lock"].map(|f| lock::open_file(&tmp.path().join(f)).unwrap()).into();
        assert_eq!(stopped(tmp.path()).unwrap().0, YES);
        for (n, who) in [(0, "`serve`"), (1, "`machine`"), (2, "agent a2")] {
            locks[n].try_lock().unwrap();
            let (status, words) = stopped(tmp.path()).unwrap();
            assert!(status == NO && words.contains(who) && words.lines().count() == 2, "{words}");
            locks[n].unlock().unwrap();
        }
        for l in &locks { l.try_lock().unwrap(); }
        assert_eq!(stopped(tmp.path()).unwrap().1.lines().count(), 4);
        locks.clear();
        assert_eq!(stopped(tmp.path()).unwrap().0, YES);
        fs::create_dir(tmp.path().join("agents/a1/lock")).unwrap();
        assert!(stopped(tmp.path()).is_err());
    }
}
