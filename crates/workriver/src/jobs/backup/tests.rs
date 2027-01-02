//! A backup at each of its steps: done, refused, and held there as a kill would leave it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use super::*;
use crate::access::Role;
use crate::commands::node::store;
use crate::ids::{self, Fresh, IntentId, ProjectId};
use crate::jobs::store::Port;
use crate::jobs::tests::{Bench, DAY, post, tree};

/// 2027-01-01T03:30:00Z and `n` days.
fn day(n: u32) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_798_774_200) + n * DAY
}

const DAYS: [&str; 5] = ["2027-01-01T033000Z.sqlite", "2027-01-02T033000Z.sqlite", "2027-01-03T033000Z.sqlite", "2027-01-04T033000Z.sqlite", "2027-01-05T033000Z.sqlite"];

fn backup(b: &Bench, begun: SystemTime, go: Go<'_>) -> Result<Counts, Failed> {
    run(b.n.b, b.place(), &b.job().what, begun, &Arc::default(), go)
}

fn done(b: &Bench, begun: SystemTime) -> Counts {
    backup(b, begun, &|_| Ok(())).unwrap()
}

/// More than one piece of it is read and written.
fn big(byte: u8) -> Vec<u8> {
    vec![byte; (1 << 20) + 1]
}

/// The copies in the folder, by name. The rule that holds at every moment: each is whole, lets
/// nobody in, and has every attachment it names, with its bytes.
fn copies(b: &Bench) -> Vec<String> {
    let all = tree(&b.root());
    let copies: Vec<String> = all.keys().filter_map(|name| name.strip_prefix("database/")).filter(|name| DAYS.contains(name)).map(String::from).collect();
    for copy in &copies {
        let (whole, ways_in, named) = store::copy_of_backup(&b.root().join("database").join(copy));
        assert_eq!((whole.as_str(), ways_in), ("ok", 0), "{copy}");
        for (sha256, size) in named {
            let bytes = all.get(&format!("attachments/{sha256}")).unwrap_or_else(|| panic!("{copy} is without {sha256}"));
            assert_eq!((ids::hex(&Sha256::digest(bytes)), bytes.len() as u64), (sha256, size), "{copy}");
        }
    }
    copies
}

/// The data directory, but for the file in which SQLite counts its readers.
fn data(b: &Bench) -> BTreeMap<String, Vec<u8>> {
    let mut all = tree(&b.n.data);
    all.retain(|name, _| !name.ends_with("-shm"));
    all
}

#[test]
fn a_backup_is_a_whole_copy_without_a_way_in_and_its_attachments() {
    let b = Bench::new();
    b.set_up(14);
    // Of each more than one page holds, and the newest in the write-ahead log alone.
    store::account(&b.n.raw(), "$argon2id$v=19$m=19456,t=2,p=1$bWFkZS11cC1zYWx0$bWFkZS11cC1oYXNoLW9mLWEtcGFzc3dvcmQ");
    let worker = || crate::commands::node::agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &b.n.me);
    let given: Vec<String> = (0..60).map(|_| { b.n.user_caller(); b.n.agent_token(&worker()) }).collect();
    let ways_in: Vec<String> = store::ways_in(&b.n.raw()).into_iter().chain(given).collect();
    assert!(ways_in.len() > 180, "{}", ways_in.len());
    let holds = |bytes: &[u8], what: &str| bytes.windows(what.len()).any(|w| w == what.as_bytes());
    let live = [std::fs::read(b.n.data.join("workriver.sqlite")).unwrap(), std::fs::read(b.n.data.join("workriver.sqlite-wal")).unwrap()].concat();
    let found = ways_in.iter().step_by(30).filter(|what| holds(&live, what)).count();
    assert!(found >= 4, "looking for them finds them where they are: {found}");

    let (one, two) = (b.post(&["one.txt", "again.txt"], b"one"), b.post(&["two.bin"], &big(2)));
    let before = data(&b);
    let counts = done(&b, day(0));
    assert_eq!(data(&b), before, "nothing in the data directory is changed, and no copy is left");

    let all = tree(&b.root());
    let mut names = vec!["about.json".into(), "attachments/".into(), format!("attachments/{one}"), format!("attachments/{two}"), "database/".into(), format!("database/{}", DAYS[0])];
    names.sort();
    assert_eq!(all.keys().cloned().collect::<Vec<_>>(), names);
    for name in &names {
        let mode = b.root().join(name).metadata().unwrap().mode() & 0o7777;
        assert_eq!(mode, if name.ends_with('/') { 0o700 } else { 0o600 }, "{name}");
    }
    assert_eq!(copies(&b), [DAYS[0]]);
    let copy = &all[&format!("database/{}", DAYS[0])];
    let attached = 3 + big(2).len() as u64;
    assert_eq!(counts, Counts { copy: DAYS[0].into(), copies: 1, attachments: 2, written: 2, bytes: copy.len() as u64 + attached });

    for what in &ways_in {
        assert!(!holds(copy, what), "the bytes of a way in are in the copy");
    }
    // One file: a reader of it needs, and leaves, nothing beside it.
    assert_eq!(copy[18..20], [1, 1], "no write-ahead log");
}

#[test]
fn the_writes_go_on_and_the_copy_is_one_moment() {
    let b = Bench::new();
    b.set_up(14);
    let db = b.n.b;
    let stored = files::store(&files::dir(&b.n.data), b"x").unwrap();
    let names: Vec<String> = (0..20_000).map(|n| n.to_string()).collect();
    post(db, &names.iter().map(String::as_str).collect::<Vec<_>>(), &stored);
    let over = AtomicBool::new(false);
    let written = std::thread::scope(|s| {
        let (began, begun) = mpsc::channel();
        let (over, stored) = (&over, &stored);
        let writer = s.spawn(move || {
            let mut n = 20_000;
            while !over.load(Ordering::SeqCst) {
                post(db, &[&n.to_string()], stored);
                n += 1;
                let _ = began.send(());
            }
            n
        });
        begun.recv().unwrap();
        done(&b, day(0));
        over.store(true, Ordering::SeqCst);
        writer.join().unwrap()
    });
    let copied = store::names_in_copy(&b.root().join("database").join(DAYS[0]));
    assert!(copied.len() > 20_000 && copied.len() <= written, "{} of {written}", copied.len());
    assert!(copied.iter().enumerate().all(|(n, name)| *name == n.to_string()), "each one up to a moment, and none after it");
    assert_eq!(store::names_in_copy(&b.n.data.join("workriver.sqlite")).len(), written, "none was lost");
}

/// A folder with one copy, and with attachments, new ones and one of a wrong size, that the next
/// backup writes before it removes that copy; and what is not workriver's.
fn ready() -> (Bench, Vec<String>) {
    let b = Bench::new();
    b.set_up(1);
    let old = b.post(&["old"], b"old");
    done(&b, day(0));
    std::fs::write(b.root().join("attachments").join(&old), "damaged").unwrap();
    std::fs::write(b.root().join("notes.txt"), "mine").unwrap();
    let new = b.post(&["new"], &big(7));
    (b, vec![old, new])
}

#[test]
fn a_stop_at_any_step_leaves_only_whole_copies_and_the_next_run_goes_on() {
    let (b, _) = ready();
    let steps = RefCell::new(Vec::new());
    backup(&b, day(1), &|step| { steps.borrow_mut().push(format!("{step:?}")); Ok(()) }).unwrap();
    let steps = steps.into_inner();
    drop(b);

    for (n, at) in steps.iter().enumerate() {
        let (b, hashes) = ready();
        let was = data(&b);
        let (db, place, what) = (b.n.b, b.place(), b.job().what);
        let (there, reached) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let after = std::thread::scope(|s| {
            let held = s.spawn(move || {
                let count = Cell::new(0);
                run(db, place, &what, day(1), &Arc::default(), &|_| {
                    count.set(count.get() + 1);
                    if count.get() <= n {
                        return Ok(());
                    }
                    if count.get() == n + 1 {
                        there.send(()).unwrap();
                        let _ = released.recv();
                    }
                    Err(Failed::NoProgress)
                })
            });
            reached.recv().unwrap();

            // What a kill would leave here: in the data directory nothing.
            assert_eq!(data(&b), was, "{at}");
            let now = tree(&b.root());
            let attached = |sha256: &String| now.get(&format!("attachments/{sha256}")).is_some_and(|bytes| ids::hex(&Sha256::digest(bytes)) == *sha256);
            let new = now.contains_key(&format!("database/{}", DAYS[1]));
            assert!(!new || hashes.iter().all(attached), "{at}: a copy without its attachments");
            assert!(new || now.contains_key(&format!("database/{}", DAYS[0])), "{at}: no copy is left");

            // The next start.
            assert_eq!(done(&b, day(2)).copies, 1, "{at}");
            assert_eq!(copies(&b), [DAYS[2]], "{at}");
            let after = tree(&b.root());
            assert!(!after.keys().any(|name| name.contains(".part")), "{at}: {:?}", after.keys());
            assert_eq!(after["notes.txt"], b"mine", "{at}");
            assert_eq!(data(&b), was, "{at}");

            // The one that was held comes back late, and changes nothing any more.
            drop(release);
            assert_eq!(held.join().unwrap(), Err(Failed::NoProgress), "{at}");
            after
        });
        assert_eq!(tree(&b.root()), after, "{at}");
        assert_eq!(data(&b), was, "{at}");
    }

    // Each kind of step was among them, in the order that keeps the rule.
    let place = |what: &str| steps.iter().position(|s| s.starts_with(what)).unwrap_or_else(|| panic!("no {what} in {steps:?}"));
    let last = |what: &str| steps.iter().rposition(|s| s.starts_with(what)).unwrap();
    assert_eq!(place("Copied"), 0);
    let copy = format!("Name(\"{}\")", DAYS[1]);
    let named: Vec<usize> = steps.iter().enumerate().filter(|(_, s)| s.starts_with("Name(")).map(|(i, _)| i).collect();
    assert_eq!((named.len(), named[2]), (3, place(&copy)));
    assert!(named[1] < place(&format!("Begin(\"{}\")", DAYS[1])) && place(&copy) < place("Old(") && place("Old(") == last("Old("));
    assert!(steps.iter().filter(|s| s.starts_with("Piece(")).count() >= 7, "{steps:?}");
}

#[test]
fn a_folder_that_is_not_the_one_set_up_gets_nothing() {
    type Change = fn(&Bench);
    let cases: [(&str, Change, Failed); 8] = [
        ("gone", |b| std::fs::rename(&b.folder, b.folder.with_extension("away")).unwrap(), Failed::FolderMissing),
        // The mount point of a disk that is away: an empty folder.
        ("empty", |b| std::fs::remove_dir_all(b.root()).unwrap(), Failed::FolderMissing),
        ("no about.json", |b| std::fs::remove_file(b.root().join("about.json")).unwrap(), Failed::FolderMissing),
        ("another set", |b| std::fs::write(b.root().join("about.json"), format!(r#"{{"format":1,"machine":"{}","set":"other"}}"#, b.n.me)).unwrap(), Failed::FolderMissing),
        ("no JSON", |b| std::fs::write(b.root().join("about.json"), "x").unwrap(), Failed::NotOurs { name: "about.json".into() }),
        ("open to others", |b| std::fs::set_permissions(b.root(), std::fs::Permissions::from_mode(0o755)).unwrap(), Failed::FolderNotPrivate),
        ("a link in its place", |b| {
            let real = b.folder.join("real");
            std::fs::rename(b.root(), &real).unwrap();
            symlink(&real, b.root()).unwrap();
        }, Failed::FolderNotPrivate),
        ("another way to it", |b| {
            let real = b.folder.with_extension("away");
            std::fs::rename(&b.folder, &real).unwrap();
            symlink(&real, &b.folder).unwrap();
        }, Failed::FolderMissing),
    ];
    for (what, change, why) in cases {
        let b = Bench::new();
        b.set_up(1);
        b.post(&["one"], b"one");
        change(&b);
        let parent = b.folder.parent().unwrap();
        let away = b.folder.with_extension("away");
        let all = || [&b.folder, &away].map(|dir| dir.exists().then(|| tree(dir)));
        let (before, was) = (all(), data(&b));
        assert_eq!(backup(&b, day(0), &|step| panic!("{what}: {step:?}")), Err(why), "{what}");
        assert_eq!((all(), data(&b)), (before, was), "{what}");
        assert!(parent.exists());
        let _ = std::fs::remove_dir_all(&away);
    }
}

#[test]
fn nothing_that_is_not_workrivers_is_changed_or_followed() {
    let b = Bench::new();
    b.set_up(1);
    let one = b.post(&["one"], b"one");
    done(&b, day(0));
    let (database, attachments) = (b.root().join("database"), b.root().join("attachments"));
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("theirs"), "theirs").unwrap();
    let hash = "0".repeat(64);
    // Of no form of ours, or of its form and no file.
    for name in ["mine.sqlite", "2020-01-01T00:00:00Z.sqlite", "2020-01-01T000000Z.sqlite-wal", "2020-13-01T000000Z.sqlite", "2020-01-01T000000Z.sqlite.part.old", "mine.part", ".DS_Store"] {
        std::fs::write(database.join(name), "mine").unwrap();
        std::fs::write(attachments.join(name), "mine").unwrap();
    }
    std::fs::write(attachments.join(format!("{hash}.txt")), "mine").unwrap();
    std::fs::create_dir(database.join("2020-01-02T000000Z.sqlite")).unwrap();
    std::fs::create_dir(attachments.join(format!("{hash}.part"))).unwrap();
    symlink(other.path().join("theirs"), database.join("2020-01-03T000000Z.sqlite")).unwrap();
    symlink(other.path().join("theirs"), database.join("2020-01-03T000000Z.sqlite.part")).unwrap();
    let mut before = tree(&b.root());
    assert_eq!(done(&b, day(1)).copies, 1);
    let after = tree(&b.root());
    before.remove(&format!("database/{}", DAYS[0])).unwrap();
    before.insert(format!("database/{}", DAYS[1]), after[&format!("database/{}", DAYS[1])].clone());
    assert_eq!(after, before);

    // Something else has the name of a file, or of a directory, that a backup needs.
    let refused = |name: &str| {
        let before = tree(&b.root());
        assert_eq!(backup(&b, day(2), &|_| Ok(())), Err(Failed::NotOurs { name: name.into() }));
        assert_eq!(tree(&b.root()), before, "{name}");
    };
    std::fs::remove_file(attachments.join(&one)).unwrap();
    symlink(other.path().join("theirs"), attachments.join(&one)).unwrap();
    refused(&one);
    std::fs::remove_file(attachments.join(&one)).unwrap();
    std::fs::rename(&database, other.path().join("database")).unwrap();
    symlink(other.path().join("database"), &database).unwrap();
    refused("database");
    std::fs::remove_file(&database).unwrap();
    std::fs::write(&database, "mine").unwrap();
    refused("database");
    assert_eq!(std::fs::read(other.path().join("theirs")).unwrap(), b"theirs");
}

#[test]
fn an_attachment_is_written_once_and_one_of_another_size_anew() {
    let b = Bench::new();
    b.set_up(14);
    let (one, two) = (b.post(&["one.txt"], b"one"), b.post(&["two.txt"], b"two"));
    assert_eq!(done(&b, day(0)).written, 2);
    let file = |sha256: &str| b.root().join("attachments").join(sha256);
    // One of its size is not read again, which a restore does; one of another is damaged.
    std::fs::write(file(&one), "0ne").unwrap();
    std::fs::write(file(&two), "tw").unwrap();
    let counts = done(&b, day(1));
    assert_eq!((counts.attachments, counts.written, counts.copies), (2, 1, 2));
    assert_eq!((std::fs::read(file(&one)).unwrap(), std::fs::read(file(&two)).unwrap()), (b"0ne".to_vec(), b"two".to_vec()));
    // What the folder has need not be in the store any more.
    std::fs::remove_file(files::dir(&b.n.data).join(&two)).unwrap();
    assert_eq!(done(&b, day(2)).written, 0);
}

#[test]
fn an_attachment_that_cannot_be_backed_up_fails_the_run_by_its_name() {
    let b = Bench::new();
    b.set_up(1);
    b.post(&["old.txt"], b"old");
    done(&b, day(0));
    let bad = b.post(&["bad.txt"], &big(1));
    let stored = files::dir(&b.n.data).join(&bad);
    let before = tree(&b.root());
    for damage in ["gone", "other bytes"] {
        std::fs::remove_file(&stored).unwrap();
        if damage != "gone" {
            std::fs::write(&stored, big(9)).unwrap();
        }
        assert_eq!(backup(&b, day(1), &|_| Ok(())), Err(Failed::Attachment { name: "bad.txt".into() }), "{damage}");
        // The copy of before stays, and nothing that is begun.
        assert_eq!(tree(&b.root()), before, "{damage}");
        assert!(!scratch(&b.n.data).exists(), "{damage}");
        std::fs::write(&stored, big(1)).unwrap();
    }

    // The disk gives back other bytes than were written: found before the file has its name.
    let (part, pieces) = (b.root().join("attachments").join(format!("{bad}.part")), Cell::new(0));
    let damaged = backup(&b, day(1), &|step| {
        if step == Step::Piece(&bad) {
            pieces.set(pieces.get() + 1);
            if pieces.get() == 3 {
                // Both pieces are written, and the first is read again.
                let mut bytes = std::fs::read(&part).unwrap();
                *bytes.last_mut().unwrap() ^= 1;
                std::fs::write(&part, bytes).unwrap();
            }
        }
        Ok(())
    });
    assert_eq!(damaged, Err(Failed::Damaged { name: bad.clone() }));
    assert_eq!(tree(&b.root()), before);
}

#[test]
fn old_copies_go_by_their_number_and_never_the_new_one() {
    let b = Bench::new();
    b.set_up(2);
    for n in [0, 2, 3] {
        done(&b, day(n));
    }
    assert_eq!(copies(&b), [DAYS[2], DAYS[3]]);
    // By a clock that was set back the new one is the oldest.
    assert_eq!(done(&b, day(1)).copies, 2);
    assert_eq!(copies(&b), [DAYS[1], DAYS[3]]);
    // A second run of one second has the name of the next.
    let counts = done(&b, day(1));
    assert_eq!((counts.copy.as_str(), counts.copies), ("2027-01-02T033001Z.sqlite", 2));
    assert!(!b.root().join("database").join(DAYS[1]).exists(), "it is older than the one of the wrong clock");
}

#[test]
fn a_full_disk_is_found_before_the_copy_and_says_which_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let main = File::create(dir.path().join("workriver.sqlite")).unwrap();
    main.set_len(1 << 20).unwrap();
    assert_eq!(room(dir.path()), Ok(()));
    // No bytes are on the disk: 8 TiB in name.
    main.set_len(8 << 40).unwrap();
    assert_eq!(room(dir.path()), Err(Failed::DiskFull { disk: Disk::Data }));
    let full = || io::Error::from(io::ErrorKind::StorageFull);
    assert_eq!(unmade(full()), Failed::DiskFull { disk: Disk::Data });
    assert_eq!(super::super::folder::failed(full()), Failed::DiskFull { disk: Disk::Folder });
}

/// Not a test of CI's: the longest a write waited while a copy was made, and while none was.
/// `cargo test -p workriver --lib how_long_a_write_waits -- --ignored --nocapture`
#[test]
#[ignore]
fn how_long_a_write_waits() {
    for megabytes in [20, 200] {
        let b = Bench::new();
        b.set_up(1);
        let db = b.n.b;
        let stored = files::store(&files::dir(&b.n.data), b"x").unwrap();
        let long = "n".repeat(900);
        let names = vec![long.as_str(); 1000];
        while b.n.data.join("workriver.sqlite").metadata().unwrap().len() < megabytes << 20 {
            post(db, &names, &stored);
        }
        let size = b.n.data.join("workriver.sqlite").metadata().unwrap().len() >> 20;
        let copying = AtomicBool::new(true);
        let waits = |on: &AtomicBool| {
            let mut waits = Vec::new();
            while on.load(Ordering::SeqCst) {
                let begun = Instant::now();
                post(db, &["one"], &stored);
                waits.push(begun.elapsed());
            }
            waits.sort();
            (waits.len(), waits[waits.len() / 2], waits[waits.len() - 1])
        };
        let (took, during) = std::thread::scope(|s| {
            let writer = s.spawn(|| waits(&copying));
            let begun = Instant::now();
            let to = scratch(&b.n.data);
            File::create(&to).unwrap();
            b.n.b.copy(O, &to, &Arc::default()).unwrap();
            let took = begun.elapsed();
            copying.store(false, Ordering::SeqCst);
            (took, writer.join().unwrap())
        });
        copying.store(true, Ordering::SeqCst);
        let alone = std::thread::scope(|s| {
            let writer = s.spawn(|| waits(&copying));
            std::thread::sleep(took.clamp(Duration::from_secs(1), Duration::from_secs(5)));
            copying.store(false, Ordering::SeqCst);
            writer.join().unwrap()
        });
        println!("{size} MB: the copy took {took:?}; writes, their median and longest wait: {during:?} during it, {alone:?} without one");
    }
}
