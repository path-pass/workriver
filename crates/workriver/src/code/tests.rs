//! What a machine's card says of the code ([`card`]).
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use super::*;

const LONG: Duration = Duration::from_secs(60);

/// A directory on another disk, which the user named by a link, is measured there; a link in it
/// leads nowhere, and what else the user keeps in it is not a copy.
#[test]
fn the_copies_are_measured_where_they_are_and_nothing_else_is() {
    let dir = tempfile::tempdir().unwrap();
    let (far, named, other) = (dir.path().join("far"), dir.path().join("named"), dir.path().join("other"));
    let copy = far.join(format!("{}.git", RepositoryId::new()));
    let objects = copy.join("objects");
    std::fs::create_dir_all(&objects).unwrap();
    std::fs::write(objects.join("pack"), vec![7; 100_000]).unwrap();
    std::fs::write(copy.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    for beside in [&other, &far.join("backup"), &far.join("notes.git")] {
        std::fs::create_dir(beside).unwrap();
        std::fs::write(beside.join("large"), vec![7; 3_000_000]).unwrap();
    }
    std::fs::write(far.join("large"), vec![7; 3_000_000]).unwrap();
    symlink(&other, copy.join("other")).unwrap();
    symlink(other.join("large"), objects.join("large")).unwrap();
    symlink(&far, objects.join("round")).unwrap();
    symlink(&far, &named).unwrap();
    let on_disk = |path: &Path| path.symlink_metadata().unwrap().blocks() * 512;
    let all = ["", "HEAD", "other", "objects", "objects/pack", "objects/large", "objects/round"];
    let bytes = all.iter().map(|p| on_disk(&copy.join(p))).sum();
    assert!((100_000..1_000_000).contains(&bytes), "{bytes}");
    assert_eq!(Disk::named(named.clone()).measure(Instant::now() + LONG), Taken::Measured { bytes });
    assert_eq!(Disk::named(named).measure(Instant::now()), Taken::Unfinished);
}

/// Nothing was copied yet, and a disk that is not attached, are not the same.
#[test]
fn a_place_that_is_away_is_not_an_empty_one() {
    let dir = tempfile::tempdir().unwrap();
    let measured = |disk: Disk| disk.measure(Instant::now() + LONG);
    assert_eq!(measured(Disk::own(dir.path().join("mirror"))), Taken::Measured { bytes: 0 });
    assert_eq!(measured(Disk::named(dir.path().join("away"))), Taken::Unreadable);
}

/// Something that does not answer holds one thread, is waited for once however often a card is
/// read, and is asked anew after it ended.
#[test]
fn what_does_not_answer_is_asked_once_and_waited_for_once() {
    let asked = Arc::new(card::Asked::new());
    let (go, goes) = mpsc::channel::<()>();
    let short = Duration::from_millis(100);
    assert_eq!(asked.get(short, move || { goes.recv().unwrap(); 1 }), None);
    // Its time is over: with a wait of their own these would take twenty seconds.
    let again = Instant::now();
    for _ in 0..200 {
        assert_eq!(asked.get(short, || 2), None);
    }
    assert!(again.elapsed() < Duration::from_secs(10), "{:?}", again.elapsed());
    let found = asked.0.lock().unwrap().as_ref().unwrap().2.clone();
    let waits = { let asked = asked.clone(); std::thread::spawn(move || asked.get(LONG, || 3)) };
    // Held by what finds it, by the one that is on, by this test, and by who waits.
    while Arc::strong_count(&found) < 4 { std::thread::yield_now() }
    go.send(()).unwrap();
    assert_eq!(waits.join().unwrap(), Some(1));
    let until = Instant::now() + LONG;
    while asked.get(LONG, || 4) != Some(4) { assert!(Instant::now() < until) }
}

/// The two services are not upgraded at once: each goes on with the answers of the other from
/// before a merge was told of.
#[test]
fn an_arrival_is_read_with_and_without_the_merge_it_may_tell_of() {
    /// The answer as the services knew it before.
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Before { Arrived { line: String, ended: Option<String> } }

    let now = |merged: Option<&str>| Outcome::Arrived { line: "l".into(), ended: None, merged: merged.map(Into::into) };
    let before = || Before::Arrived { line: "l".into(), ended: None };
    let text = |v: &Before| serde_json::to_string(v).unwrap();
    assert_eq!(serde_json::from_str::<Outcome>(&text(&before())).unwrap(), now(None));
    assert_eq!(serde_json::to_string(&now(None)).unwrap(), text(&before()));
    let tells = serde_json::to_string(&now(Some("c"))).unwrap();
    assert_eq!(tells, r#"{"arrived":{"line":"l","ended":null,"merged":"c"}}"#);
    assert_eq!(serde_json::from_str::<Before>(&tells).unwrap(), before());
    assert_eq!(serde_json::from_str::<Outcome>(&tells).unwrap(), now(Some("c")));
}
