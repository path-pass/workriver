//! The data of the first release under the program of today: what `check-data` says of them
//! (packaging/install.sh goes by it), and what it says once the service has opened them.
use std::fs;
use std::os::unix::fs::DirBuilderExt;

use super::*;
use workriver::store::rusqlite::Connection;

/// Made from the saved schemas alone, and the newest versions are the ones the service reaches: a
/// later version of either database changes nothing here.
#[test]
fn data_at_version_1_are_told_as_older_and_the_service_brings_them_to_the_newest() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
    let program = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_workriver")).args(args).arg("--data").arg(&data).output().unwrap();
    assert!(program(&["init", "--name", "here", "--page-port", "0"]).status.success());
    let files = ["workriver.sqlite", "output.sqlite"];
    for (file, schema) in files.iter().zip([
        include_str!("../../src/store/__fixtures__/main-schema-1.sql"),
        include_str!("../../src/store/__fixtures__/output-schema-1.sql"),
    ]) {
        let db = Connection::open(data.join(file)).unwrap();
        db.execute_batch(schema).unwrap();
        db.execute("INSERT INTO meta VALUES ('schema_version', '1')", []).unwrap();
    }
    let check = || {
        let out = program(&["check-data"]);
        (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap())
    };
    let bytes = || files.map(|file| fs::read(data.join(file)).unwrap());
    let before = bytes();
    let (status, old) = check();
    assert_eq!(status, 3, "{old}");
    assert!(bytes() == before, "changed by the question");

    drop(Serve::with_log(&data, &[], None).unwrap());
    let reached = files.map(|file| Connection::open(data.join(file)).unwrap()
        .query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |r| r.get::<_, String>(0)).unwrap());
    assert_ne!(reached[0], "1", "the main database has a second version");
    let words = |file: usize, was: &str| match &reached[file] {
        at if at == was => format!("{}: version {at}\n", files[file]),
        at => format!("{}: version {was}, to be {at}\n", files[file]),
    };
    assert_eq!(old, words(0, "1") + &words(1, "1"));
    let (status, new) = check();
    assert_eq!(status, 0, "{new}");
    assert!(new.starts_with(&(words(0, &reached[0]) + &words(1, &reached[1]))), "{new}");
}
