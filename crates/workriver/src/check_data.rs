//! `workriver check-data`: what the installer asks a new version before it takes the old one's
//! place (packaging/install.sh), and by what a copy of the data is made and put back
//! (skills/workriver-recover). The answer is the exit status, and its words are for the person who
//! reads them. It makes no directory, no lock and no database, and no record in them changes. SQLite
//! may make or rewrite its two side files (`-wal`, `-shm`); what it writes there holds no record.
use std::io::ErrorKind;
use std::path::Path;

use anyhow::Context;
use workriver_sidecar::host::lock;

use crate::node::{self, DataDir, Found};

/// What was asked is so: the format stays, or nothing runs.
pub const YES: i32 = 0;
/// It is not so, or it cannot be told: as every error ends.
pub const NO: i32 = 1;
/// This program would change the format. 2 is clap's: a program that does not know the command.
pub const CHANGES: i32 = 3;

/// Whether this program would leave the format of the data in `given` as it is.
pub fn format(given: &Path) -> anyhow::Result<(i32, String)> {
    let Some(data) = existing(given)? else { return Ok((YES, format!("{} is not there yet", given.display()))) };
    let found = node::databases(&data)?;
    let (status, mut said) = answer(&found.main, &found.output);
    if let Some(by) = found.last_used_by {
        said += &format!("\nlast used by workriver {by}");
    }
    Ok((status, said))
}

fn answer(main: &Found, output: &Found) -> (i32, String) {
    // The data service makes the main database first: the other is never there without it.
    let lost = *main == Found::Nothing && *output != Found::Nothing;
    let words = |found: &Found| match found {
        Found::Nothing => "none yet".into(),
        Found::Newest(at) => format!("version {at}"),
        Found::Older { at, newest } => format!("version {at}, to be {newest}"),
        Found::Newer { at, newest } => format!("version {at}, and this workriver knows no newer one than {newest}"),
        Found::Unusable(why) => format!("cannot be opened: {why}"),
    };
    let status = match (main, output) {
        _ if lost => NO,
        (Found::Newer { .. } | Found::Unusable(_), _) | (_, Found::Newer { .. } | Found::Unusable(_)) => NO,
        (Found::Older { .. }, _) | (_, Found::Older { .. }) => CHANGES,
        _ => YES,
    };
    let of_main = if lost { "missing, and the other is there".into() } else { words(main) };
    (status, format!("workriver.sqlite: {of_main}\noutput.sqlite: {}", words(output)))
}

/// Whether nothing runs on the data in `given`: neither service, and no agent. Each holds a lock
/// as long as it lives. All of them are tried, so that one answer names all that is to be ended.
/// It is another question than the format, and old data do not change it.
pub fn stopped(given: &Path) -> anyhow::Result<(i32, String)> {
    let data = existing(given)?.with_context(|| format!("{} is not there", given.display()))?;
    let data = data.path();
    let mut locks = vec![
        (data.join("serve.lock"), "the data service (`serve`)".to_owned()),
        (data.join("lock"), "the machine service (`machine`)".to_owned()),
    ];
    let (mut running, mut untold) = (vec![], vec![]);
    let agents = data.join("agents");
    match std::fs::read_dir(&agents) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => untold.push(format!("  the agents: {}: {e}", agents.display())),
        Ok(entries) => for entry in entries {
            match entry.and_then(|e| Ok((e.file_type()?.is_dir(), e))) {
                Ok((true, e)) => locks.push((e.path().join("lock"), format!("agent {}", e.file_name().display()))),
                Ok((false, _)) => {}
                Err(e) => untold.push(format!("  an agent: {}: {e}", agents.display())),
            }
        }
    }
    for (lock, who) in locks {
        match lock::held(&lock) {
            Ok(true) => running.push(format!("  {who}")),
            Ok(false) => {}
            Err(e) => untold.push(format!("  {who}: {}: {e}", lock.display())),
        }
    }
    let said: Vec<_> = [(running, "still running on"), (untold, "cannot be told on")].into_iter()
        .filter(|(who, _)| !who.is_empty())
        .map(|(who, what)| format!("{what} {}:\n{}", data.display(), who.join("\n")))
        .collect();
    if said.is_empty() {
        return Ok((YES, format!("nothing runs on {}", data.display())));
    }
    Ok((NO, said.join("\n")))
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

    use super::Found::*;
    use super::*;

    fn data() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        tmp
    }

    #[test]
    fn each_file_is_told_and_the_worst_of_them_is_the_answer() {
        let (old, newer, bad) = (Older { at: 1, newest: 2 }, Newer { at: 3, newest: 2 }, Unusable("it is text".into()));
        for (main, output, status, words) in [
            (&old, &old, CHANGES, ["version 1, to be 2", "version 1, to be 2"]),
            (&old, &Newest(2), CHANGES, ["version 1, to be 2", "version 2"]),
            (&Newest(2), &old, CHANGES, ["version 2", "version 1, to be 2"]),
            (&Newest(2), &Newest(1), YES, ["version 2", "version 1"]),
            (&newer, &Newest(2), NO, ["version 3, and this workriver knows no newer one than 2", "version 2"]),
            (&old, &newer, NO, ["version 1, to be 2", "version 3, and this workriver knows no newer one than 2"]),
            (&bad, &old, NO, ["cannot be opened: it is text", "version 1, to be 2"]),
            (&old, &bad, NO, ["version 1, to be 2", "cannot be opened: it is text"]),
            (&Nothing, &Nothing, YES, ["none yet", "none yet"]),
            // Stopped in its first start; and the one with the record is lost.
            (&Newest(2), &Nothing, YES, ["version 2", "none yet"]),
            (&old, &Nothing, CHANGES, ["version 1, to be 2", "none yet"]),
            (&Nothing, &Newest(2), NO, ["missing, and the other is there", "version 2"]),
            (&Nothing, &bad, NO, ["missing, and the other is there", "cannot be opened: it is text"]),
        ] {
            assert_eq!(answer(main, output), (status, format!("workriver.sqlite: {}\noutput.sqlite: {}", words[0], words[1])));
        }
    }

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
        assert_eq!(format(&real).unwrap(), (YES, "workriver.sqlite: none yet\noutput.sqlite: none yet".into()));
        assert_eq!(fs::read_dir(&real).unwrap().count(), 0);
        // The last name may be no link, as for the services; one above it may.
        std::os::unix::fs::symlink(&real, tmp.path().join("link")).unwrap();
        std::os::unix::fs::symlink(tmp.path(), tmp.path().join("above")).unwrap();
        for bad in [tmp.path().join("link"), tmp.path().join("link/"), PathBuf::from("/")] {
            assert!(format(&bad).is_err() && stopped(&bad).is_err(), "{}", bad.display());
        }
        fs::write(real.join("workriver.sqlite"), "not a database, and longer than its header".repeat(9)).unwrap();
        for at in [real.clone(), tmp.path().join("above/data")] {
            assert_eq!(format(&at).unwrap().0, NO);
            // Whether the services run is another question than what their files are.
            assert_eq!(stopped(&at).unwrap().0, YES);
        }
    }

    #[test]
    fn who_holds_a_lock_is_named_and_what_cannot_be_tried_is_no_yes() {
        if crate::alone::in_parent() { return }
        let tmp = data();
        fs::create_dir_all(tmp.path().join("agents/a1")).unwrap();
        fs::create_dir(tmp.path().join("agents/a2")).unwrap();
        fs::write(tmp.path().join("agents/.DS_Store"), "").unwrap();
        assert_eq!(stopped(tmp.path()).unwrap().0, YES);
        assert!(!tmp.path().join("lock").exists() && !tmp.path().join("agents/a1/lock").exists(), "made by the question");
        let locks = ["serve.lock", "lock", "agents/a2/lock"].map(|f| lock::open_file(&tmp.path().join(f)).unwrap());
        assert_eq!(stopped(tmp.path()).unwrap().0, YES);
        for (n, who) in [(0, "`serve`"), (1, "`machine`"), (2, "agent a2")] {
            locks[n].try_lock().unwrap();
            let (status, words) = stopped(tmp.path()).unwrap();
            assert!(status == NO && words.contains(who) && words.lines().count() == 2, "{words}");
            locks[n].unlock().unwrap();
        }
        for l in &locks { l.try_lock().unwrap(); }
        assert_eq!(stopped(tmp.path()).unwrap().1.lines().count(), 4);
        // One that cannot be tried hides none of them, and is no yes by itself.
        fs::create_dir(tmp.path().join("agents/a1/lock")).unwrap();
        let (status, words) = stopped(tmp.path()).unwrap();
        assert!(status == NO && ["`serve`", "`machine`", "agent a2", "agent a1"].iter().all(|who| words.contains(who)), "{words}");
        drop(locks);
        let (status, words) = stopped(tmp.path()).unwrap();
        assert!(status == NO && words.contains("agent a1") && !words.contains("still running"), "{words}");
        fs::remove_dir(tmp.path().join("agents/a1/lock")).unwrap();
        assert_eq!(stopped(tmp.path()).unwrap().0, YES);
        fs::remove_dir_all(tmp.path().join("agents")).unwrap();
        fs::write(tmp.path().join("agents"), "").unwrap();
        let (status, words) = stopped(tmp.path()).unwrap();
        assert!(status == NO && words.contains("agents"), "{words}");
    }
}
