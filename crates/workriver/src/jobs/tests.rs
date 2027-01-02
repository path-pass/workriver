//! The rules of the jobs over the real store, with the time given to them; and the bench of the
//! tests beside this file.

use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use tempfile::TempDir;

use super::*;
use crate::access::Role;
use crate::commands::node::{self, Calling, Node, store};
use crate::files::{self, Owner, Posted, Stored};
use crate::ids::{Fresh, IntentId, ProjectId};
use crate::store::Sqlite;
use workriver_unit::Backend;

pub(super) const DAY: Duration = Duration::from_secs(86_400);

/// A store in a data directory of its own, its user, and a folder the user chose.
pub(super) struct Bench {
    pub n: Node,
    pub user: Calling,
    pub folder: PathBuf,
    _chosen: TempDir,
}

pub(super) fn code<T: std::fmt::Debug>(r: Result<T, Error>) -> String {
    r.unwrap_err().code().to_string()
}

impl Bench {
    pub fn new() -> Bench {
        let n = Node::new(node::A);
        let chosen = tempfile::tempdir().unwrap();
        // Its path as a run resolves it: the temporary directory of macOS is reached by a link.
        Bench { user: n.user_caller(), folder: chosen.path().canonicalize().unwrap(), _chosen: chosen, n }
    }

    pub fn place(&self) -> Place<'_> {
        Place { data: &self.n.data, me: &self.n.me }
    }

    pub fn new_backup(&self, copies: u32) -> NewBackup {
        NewBackup { folder: self.folder.to_str().unwrap().into(), at: "03:30".into(), zone: "UTC".into(), copies }
    }

    pub fn set_up(&self, copies: u32) -> Job {
        set_up(self.n.b, &self.user, self.place(), &self.new_backup(copies)).unwrap();
        self.job()
    }

    pub fn job(&self) -> Job {
        self.shown().unwrap().job
    }

    pub fn shown(&self) -> Option<Shown> {
        self.n.b.read(|v| read(self.n.b, v, &self.user)).unwrap()
    }

    /// The newest first.
    pub fn runs(&self) -> Vec<Run> {
        self.shown().unwrap().runs
    }

    pub fn states(&self) -> Vec<RunState> {
        self.runs().into_iter().map(|r| r.state).collect()
    }

    pub fn order(&self, order: Order) -> Result<(), Error> {
        super::order(self.n.b, &self.user, &self.job().id, &order)
    }

    pub fn run_now(&self) -> Result<(), Error> {
        self.order(Order::RunNow { last: self.runs().first().map(|r| r.id.clone()) })
    }

    /// A message with `bytes` under each of `names`, and the hash they are stored under.
    pub fn post(&self, names: &[&str], bytes: &[u8]) -> String {
        let stored = files::store(&files::dir(&self.n.data), bytes).unwrap();
        post(self.n.b, names, &stored);
        stored.sha256().into()
    }

    /// `workriver-backup/` in the folder.
    pub fn root(&self) -> PathBuf {
        self.folder.join("workriver-backup")
    }
}

/// A message with the same file under each of `names`.
pub(super) fn post(b: &Sqlite, names: &[&str], stored: &Stored) {
    let posted: Vec<Posted> = names.iter().map(|name| Posted { name: name.to_string(), stored: stored.clone() }).collect();
    b.write(|u| files::attach(b, u, &Owner::Message(node::message_id()), &posted)).unwrap();
}

/// All that is under `dir`, by its path there: of a file its bytes, of a link where it goes.
pub(super) fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn add(dir: &Path, under: &str, all: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{under}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                all.insert(format!("{name}/"), Vec::new());
                add(&entry.path(), &format!("{name}/"), all);
            } else if kind.is_symlink() {
                all.insert(name, std::fs::read_link(entry.path()).unwrap().to_string_lossy().into_owned().into_bytes());
            } else {
                all.insert(name, std::fs::read(entry.path()).unwrap());
            }
        }
    }
    let mut all = BTreeMap::new();
    add(dir, "", &mut all);
    all
}

#[test]
fn the_tables_hold_one_backup_and_one_open_run() {
    let b = Bench::new();
    let raw = b.n.raw();
    for (state, daily_at, next_at, held) in [
        ("'active'", "'03:30'", "NULL", false), ("'paused'", "'03:30'", "'t'", false), ("'deleted'", "'03:30'", "'t'", false), ("'active'", "NULL", "'t'", false),
        ("'ended'", "'03:30'", "NULL", false), ("'deleted'", "'03:30'", "NULL", true), ("'deleted'", "'03:30'", "NULL", true), ("'active'", "'03:30'", "'t'", true),
        // There is one that is not deleted.
        ("'paused'", "'03:30'", "NULL", false),
    ] {
        assert_eq!(store::job_taken(&raw, "'backup'", state, daily_at, next_at), held, "{state} {daily_at} {next_at}");
    }
    for (no, state, begun_at, ended_at, said, held) in [
        (1, "'waiting'", "'t'", "NULL", "NULL", false), (1, "'waiting'", "NULL", "'t'", "'{}'", false), (1, "'running'", "NULL", "NULL", "NULL", false),
        (1, "'done'", "'t'", "NULL", "NULL", false), (1, "'done'", "'t'", "'t'", "NULL", false), (1, "'done'", "NULL", "'t'", "'{}'", false), (1, "'other'", "'t'", "'t'", "'{}'", false),
        (1, "'done'", "'t'", "'t'", "'{}'", true), (1, "'failed'", "'t'", "'t'", "'{}'", false), (2, "'failed'", "NULL", "'t'", "'{}'", true), (3, "'running'", "'t'", "NULL", "NULL", true),
        // There is one that has not ended.
        (4, "'waiting'", "NULL", "NULL", "NULL", false),
    ] {
        assert_eq!(store::job_run_taken(&raw, no, state, begun_at, ended_at, said), held, "{no} {state} {begun_at} {ended_at} {said}");
    }
}

#[test]
fn what_is_set_up_is_checked_and_makes_the_folder_ready() {
    let b = Bench::new();
    let set = |new: NewBackup| set_up(b.n.b, &b.user, b.place(), &new);
    assert_eq!(code(set(NewBackup { copies: 0, ..b.new_backup(1) })), "jobs.copies");
    assert_eq!(code(set(NewBackup { at: "3:30".into(), ..b.new_backup(1) })), "projects.schedule_time");
    assert_eq!(code(set(NewBackup { zone: "Nowhere/Else".into(), ..b.new_backup(1) })), "projects.schedule_zone");
    assert!(b.shown().is_none() && tree(&b.folder).is_empty(), "nothing is made for what is refused");

    let before = ids::now();
    let job = b.set_up(14);
    assert_eq!((job.state, job.at.as_str(), job.zone.as_str(), job.what.copies), (JobState::Active, "03:30", "UTC", 14));
    let next = job.next_at.unwrap();
    assert!(next > before && next <= before + DAY && next.duration_since(UNIX_EPOCH).unwrap().as_secs() % 86_400 == 12_600, "{next:?}");
    assert_eq!(Path::new(&job.what.folder), b.folder);
    let about: serde_json::Value = serde_json::from_slice(&tree(&b.folder)["workriver-backup/about.json"]).unwrap();
    assert_eq!(about, serde_json::json!({"format": 1, "machine": b.n.me.as_str(), "set": job.what.set}));
    assert_eq!(job.what.set.len(), 32);
    let mode = |p: PathBuf| p.metadata().unwrap().mode() & 0o7777;
    assert_eq!((mode(b.root()), mode(b.root().join("about.json"))), (0o700, 0o600));
    assert_eq!(code(set(b.new_backup(1))), "jobs.set_up");
}

#[test]
fn a_change_takes_what_it_names_and_counts_from_now() {
    let b = Bench::new();
    let was = b.set_up(14);
    let change = |edit: BackupEdit| change(b.n.b, &b.user, b.place(), &was.id, &edit);
    change(BackupEdit { copies: Some(3), ..BackupEdit::default() }).unwrap();
    assert_eq!(b.job(), Job { what: Backup { copies: 3, ..was.what.clone() }, ..was.clone() });
    assert_eq!(code(change(BackupEdit { copies: Some(0), ..BackupEdit::default() })), "jobs.copies");

    // The folder that is there is gone on with; another gets its own.
    change(BackupEdit { folder: Some(was.what.folder.clone()), ..BackupEdit::default() }).unwrap();
    assert_eq!(b.job().what.set, was.what.set);
    let other = tempfile::tempdir().unwrap();
    change(BackupEdit { folder: Some(other.path().to_str().unwrap().into()), ..BackupEdit::default() }).unwrap();
    let job = b.job();
    assert_eq!(Path::new(&job.what.folder), other.path().canonicalize().unwrap());
    assert_ne!(job.what.set, was.what.set);
    assert_eq!((job.next_at, job.what.copies), (was.next_at, 3));

    let daily = |at: &str, zone: &str| BackupEdit { daily: Some((at.into(), zone.into())), ..BackupEdit::default() };
    change(daily("04:45", "etc/gmt+4")).unwrap();
    let job = b.job();
    assert_eq!((job.at.as_str(), job.zone.as_str()), ("04:45", "Etc/GMT+4"));
    assert_eq!(job.next_at.unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs() % 86_400, (8 * 60 + 45) * 60);

    // A paused one has no time, a new one neither, until it is resumed.
    b.order(Order::Pause).unwrap();
    assert_eq!((b.job().state, b.job().next_at), (JobState::Paused, None));
    change(daily("05:00", "UTC")).unwrap();
    assert_eq!((b.job().state, b.job().next_at), (JobState::Paused, None));
    assert_eq!(code(b.run_now()), "jobs.paused");
    b.order(Order::Resume).unwrap();
    assert_eq!((b.job().state, b.job().next_at.unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs() % 86_400), (JobState::Active, 5 * 3600));

    b.order(Order::Delete).unwrap();
    assert!(b.shown().is_none());
    assert_eq!(code(change(BackupEdit::default())), "jobs.deleted");
    assert_eq!(code(super::order(b.n.b, &b.user, &was.id, &Order::Resume)), "jobs.deleted");
    assert_eq!(code(super::order(b.n.b, &b.user, &JobId::new(), &Order::Resume)), "not_found");
    // Another is set up, in the folder the first had.
    assert_eq!(b.set_up(2).what.set, was.what.set);
}

#[test]
fn only_the_user_reads_sets_up_and_changes_the_backup() {
    let b = Bench::new();
    let job = b.set_up(14);
    let before = (tree(&b.folder), b.job());
    let other = tempfile::tempdir().unwrap();
    let folder = other.path().to_str().unwrap();
    for role in [Role::Manager, Role::Teamlead, Role::Worker] {
        let agent = b.n.agent_caller(&node::agent(role, &ProjectId::new(), (role != Role::Manager).then(IntentId::new).as_ref(), &b.n.me), None);
        // Refused before anything is looked for: the folder too.
        let refused = [
            set_up(b.n.b, &agent, b.place(), &NewBackup { folder: folder.into(), ..b.new_backup(1) }).map(|_| ()),
            change(b.n.b, &agent, b.place(), &job.id, &BackupEdit { folder: Some(folder.into()), ..BackupEdit::default() }),
            super::order(b.n.b, &agent, &job.id, &Order::RunNow { last: None }),
            super::order(b.n.b, &agent, &job.id, &Order::Pause),
            super::order(b.n.b, &agent, &job.id, &Order::Resume),
            super::order(b.n.b, &agent, &job.id, &Order::Delete),
            super::order(b.n.b, &agent, &JobId::new(), &Order::Delete),
            try_folder(b.n.b, &agent, b.place(), "/no/such/folder").map(|_| ()),
            b.n.b.read(|v| read(b.n.b, v, &agent)).map(|_| ()),
        ];
        for (i, r) in refused.into_iter().enumerate() {
            assert!(matches!(r, Err(Error::NotAllowed(_))), "{role:?} {i}: {r:?}");
        }
    }
    assert_eq!((tree(&b.folder), b.job()), before);
    assert!(tree(other.path()).is_empty() && b.runs().is_empty());
}

#[test]
fn all_the_times_that_passed_are_one_run() {
    let b = Bench::new();
    let first = b.set_up(14).next_at.unwrap();
    let second = Duration::from_secs(1);
    assert_eq!(due(b.n.b, first - second).unwrap(), Some(first));
    assert!(b.runs().is_empty());

    // Four days passed without workriver.
    let now = first + 4 * DAY + second;
    assert_eq!(due(b.n.b, now).unwrap(), Some(first + 5 * DAY));
    let [run] = &b.runs()[..] else { panic!("{:?}", b.runs()) };
    assert_eq!((run.no, run.due_at, run.by, &run.state, &run.what), (1, first, By::Time, &RunState::Waiting, &b.job().what));

    // It waits over two more times: they make no other, and its begin covers them.
    assert_eq!(due(b.n.b, first + 6 * DAY).unwrap(), None);
    assert_eq!(b.runs().len(), 1);
    let begun = begin(b.n.b, first + 6 * DAY + second).unwrap().unwrap();
    assert_eq!((begun.state, begun.begun_at), (RunState::Running, Some(first + 6 * DAY + second)));
    assert_eq!(b.job().next_at, Some(first + 7 * DAY));
    assert!(begin(b.n.b, now).unwrap().is_none(), "nothing else waits");

    // One that runs over its next time holds it too, and then one is made for it.
    assert_eq!(due(b.n.b, first + 8 * DAY).unwrap(), None);
    end(b.n.b, &begun.id, &RunState::Done(Counts::default()), first + 8 * DAY).unwrap();
    assert_eq!(due(b.n.b, first + 8 * DAY).unwrap(), Some(first + 9 * DAY));
    assert_eq!(b.runs().iter().map(|r| (r.no, r.due_at)).collect::<Vec<_>>(), [(2, first + 7 * DAY), (1, first)]);
}

#[test]
fn a_zone_this_version_does_not_know_pauses_the_backup() {
    let b = Bench::new();
    b.set_up(14);
    store::backup_due(&b.n.raw(), "2026-01-01T00:00:00.000000Z", "Nowhere/Else");
    assert_eq!(due(b.n.b, ids::now()).unwrap(), None);
    assert_eq!((b.job().state, b.job().next_at, b.runs().len()), (JobState::Paused, None, 0));
    assert_eq!(code(b.order(Order::Resume)), "projects.schedule_no_next");
}

#[test]
fn run_now_is_taken_once_for_what_the_page_showed() {
    let b = Bench::new();
    let next = b.set_up(14).next_at;
    b.order(Order::RunNow { last: None }).unwrap();
    let run = b.runs().remove(0);
    assert_eq!((run.no, run.by, &run.state), (1, By::User, &RunState::Waiting));
    assert_eq!(b.job().next_at, next, "its time stays");
    // The second press of a page that showed none, and one that shows the run.
    assert_eq!(code(b.order(Order::RunNow { last: None })), "jobs.ran");
    assert_eq!(code(b.run_now()), "jobs.running");
    let run = begin(b.n.b, ids::now()).unwrap().unwrap();
    assert_eq!(code(b.run_now()), "jobs.running");
    end(b.n.b, &run.id, &RunState::Done(Counts::default()), ids::now()).unwrap();
    b.run_now().unwrap();
    assert_eq!(b.runs().iter().map(|r| r.no).collect::<Vec<_>>(), [2, 1]);
}

#[test]
fn a_change_a_pause_and_a_deletion_end_a_run_that_has_not_begun() {
    let b = Bench::new();
    let job = b.set_up(14);
    let edit = |copies| change(b.n.b, &b.user, b.place(), &job.id, &BackupEdit { copies: Some(copies), ..BackupEdit::default() });
    let withdrawn = || b.runs()[0].state == RunState::Failed(Failed::Withdrawn) && b.runs()[0].ended_at.is_some();
    b.run_now().unwrap();
    edit(14).unwrap();
    assert!(!withdrawn(), "nothing was changed");
    edit(13).unwrap();
    assert!(withdrawn());
    b.run_now().unwrap();
    b.order(Order::Pause).unwrap();
    assert!(withdrawn());
    b.order(Order::Resume).unwrap();
    b.run_now().unwrap();
    assert!(begin(b.n.b, ids::now()).unwrap().is_some());
    // What runs goes on, with what it was ordered.
    edit(12).unwrap();
    b.order(Order::Pause).unwrap();
    let run = b.runs().remove(0);
    assert_eq!((&run.state, run.what.copies), (&RunState::Running, 13));
    assert!(still(b.n.b, &run.id).unwrap());
    end(b.n.b, &run.id, &RunState::Done(Counts::default()), ids::now()).unwrap();
    b.order(Order::Resume).unwrap();
    b.run_now().unwrap();
    let waits = b.runs().remove(0).id;
    b.order(Order::Delete).unwrap();
    let run = b.n.b.read(|v| b.n.b.run(O, v, &waits)).unwrap().unwrap();
    assert_eq!(run.state, RunState::Failed(Failed::Withdrawn));
    assert_eq!(b.n.b.read(|v| failing(b.n.b, v)).unwrap(), None);
}

#[test]
fn what_ran_when_workriver_ended_begins_again_once() {
    let b = Bench::new();
    let job = b.set_up(14);
    let due_at = job.next_at.unwrap();
    due(b.n.b, due_at).unwrap();
    // Workriver ends before it begins: it still waits.
    settle_stopped(b.n.b, due_at).unwrap();
    assert_eq!(b.states(), [RunState::Waiting]);

    let stopped = RunState::Failed(Failed::Stopped);
    begin(b.n.b, due_at).unwrap().unwrap();
    settle_stopped(b.n.b, due_at + DAY / 2).unwrap();
    assert_eq!(b.states(), [RunState::Waiting, stopped.clone()]);
    let again = b.runs().remove(0);
    assert_eq!((again.due_at, again.by, &again.what), (due_at, By::Time, &job.what));
    // The same again: then not before its time.
    begin(b.n.b, due_at + DAY / 2).unwrap().unwrap();
    settle_stopped(b.n.b, due_at + DAY / 2).unwrap();
    assert_eq!(b.states(), [stopped.clone(), stopped.clone()]);
    assert_eq!(due(b.n.b, due_at + DAY / 2).unwrap(), Some(due_at + DAY));
    due(b.n.b, due_at + DAY).unwrap();
    let run = begin(b.n.b, due_at + DAY).unwrap().unwrap();
    end(b.n.b, &run.id, &RunState::Done(Counts::default()), due_at + DAY).unwrap();

    // Not again when the user ordered something else meanwhile, or nothing any more.
    for other in [Order::Pause, Order::Resume] {
        b.order(Order::Resume).unwrap();
        b.run_now().unwrap();
        begin(b.n.b, ids::now()).unwrap().unwrap();
        b.order(other.clone()).unwrap();
        if other == Order::Resume {
            change(b.n.b, &b.user, b.place(), &job.id, &BackupEdit { copies: Some(2), ..BackupEdit::default() }).unwrap();
        }
        let before = b.runs().len();
        settle_stopped(b.n.b, ids::now()).unwrap();
        assert_eq!((b.runs().len(), &b.states()[0]), (before, &stopped), "{other:?}");
        // One that is done lies between it and the next.
        b.order(Order::Resume).unwrap();
        b.run_now().unwrap();
        let run = begin(b.n.b, ids::now()).unwrap().unwrap();
        end(b.n.b, &run.id, &RunState::Done(Counts::default()), ids::now()).unwrap();
    }
}

#[test]
fn a_backup_fails_since_the_first_failure_after_the_last_that_was_done() {
    let b = Bench::new();
    b.set_up(14);
    let t0 = ids::now();
    let at = |n: u32| t0 + n * DAY;
    let ends = |n: u32, state: RunState| {
        b.run_now().unwrap();
        let run = begin(b.n.b, t0).unwrap().unwrap();
        end(b.n.b, &run.id, &state, at(n)).unwrap();
        // What comes later changes nothing.
        end(b.n.b, &run.id, &RunState::Done(Counts::default()), at(n + 1)).unwrap();
        assert!(!still(b.n.b, &run.id).unwrap());
    };
    // To the microsecond, as it is stored.
    let failing = || b.n.b.read(|v| failing(b.n.b, v)).unwrap().map(|f| (f.why, f.since.duration_since(t0 - Duration::from_micros(1)).unwrap().as_secs() / 86_400));
    ends(1, RunState::Failed(Failed::FolderMissing));
    ends(2, RunState::Done(Counts::default()));
    assert_eq!(failing(), None);
    ends(3, RunState::Failed(Failed::FolderMissing));
    ends(4, RunState::Failed(Failed::DiskFull { disk: Disk::Folder }));
    assert_eq!(failing(), Some((Failed::DiskFull { disk: Disk::Folder }, 3)));
    // One the user withdrew, and one that has not ended, change nothing.
    b.run_now().unwrap();
    assert_eq!(failing(), Some((Failed::DiskFull { disk: Disk::Folder }, 3)));
    change(b.n.b, &b.user, b.place(), &b.job().id, &BackupEdit { copies: Some(2), ..BackupEdit::default() }).unwrap();
    assert_eq!((b.states()[0].clone(), failing()), (RunState::Failed(Failed::Withdrawn), Some((Failed::DiskFull { disk: Disk::Folder }, 3))));
    b.order(Order::Pause).unwrap();
    assert_eq!(failing(), None);
    b.order(Order::Resume).unwrap();
    assert!(failing().is_some());
    ends(5, RunState::Done(Counts::default()));
    assert_eq!(failing(), None);
}

#[test]
fn a_folder_is_tried_and_nothing_in_it_is_changed() {
    let b = Bench::new();
    let attempt = |folder: &Path| try_folder(b.n.b, &b.user, b.place(), folder.to_str().unwrap());
    let refused = |folder: &Path, why: &str| {
        let before = tree(&b.folder);
        assert_eq!(code(attempt(folder)), why, "{}", folder.display());
        // What is refused when it is tried is refused when it is set up.
        assert_eq!(code(set_up(b.n.b, &b.user, b.place(), &NewBackup { folder: folder.to_str().unwrap().into(), ..b.new_backup(1) })), why);
        assert_eq!(tree(&b.folder), before);
    };
    assert_eq!(attempt(&b.folder).unwrap(), Tried { folder: b.folder.to_str().unwrap().into(), copies: vec![] });
    assert!(tree(&b.folder).is_empty());

    refused(Path::new("some/folder"), "jobs.folder_path");
    refused(&b.folder.join("none"), "jobs.folder_absent");
    std::fs::write(b.folder.join("file"), "x").unwrap();
    refused(&b.folder.join("file"), "jobs.folder_absent");
    // The data directory, one in it, one around it, and by another name.
    let attachments = files::dir(&b.n.data);
    std::fs::create_dir(&attachments).unwrap();
    let link = b.folder.join("link");
    std::os::unix::fs::symlink(&b.n.data, &link).unwrap();
    for folder in [&b.n.data, &attachments, b.n.data.parent().unwrap(), &link] {
        refused(folder, "jobs.folder_data");
    }

    // `workriver-backup/` is there, and is a link, open to others, or another's.
    let (root, other) = (b.root(), tempfile::tempdir().unwrap());
    std::os::unix::fs::symlink(other.path(), &root).unwrap();
    refused(&b.folder, "jobs.folder_not_private");
    std::fs::remove_file(&root).unwrap();
    std::fs::create_dir(&root).unwrap();
    let mode = |mode| std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o750);
    refused(&b.folder, "jobs.folder_not_private");
    mode(0o700);
    let about = root.join("about.json");
    for text in ["{}", "no JSON", r#"{"format":1,"machine":"0193a000-0000-7000-8000-00000000000b","set":"s"}"#, &format!(r#"{{"format":2,"machine":"{}","set":"s"}}"#, b.n.me)] {
        std::fs::write(&about, text).unwrap();
        refused(&b.folder, "jobs.folder_foreign");
    }
    std::fs::remove_file(&about).unwrap();
    std::os::unix::fs::symlink(other.path().join("about.json"), &about).unwrap();
    refused(&b.folder, "jobs.folder_foreign");
    std::fs::remove_file(&about).unwrap();
    // Copies that no `about.json` names yet: it may still be on its way.
    std::fs::create_dir(root.join("database")).unwrap();
    refused(&b.folder, "jobs.folder_foreign");
    std::fs::remove_dir(root.join("database")).unwrap();

    // Begun and stopped before its `about.json`: gone on with.
    std::fs::write(root.join("about.json.part"), "{").unwrap();
    std::fs::write(root.join("notes.txt"), "mine").unwrap();
    attempt(&b.folder).unwrap();
    let set = b.set_up(1).what.set;
    assert_eq!(tree(&root).into_keys().collect::<Vec<_>>(), ["about.json", "notes.txt"]);
    std::fs::create_dir(root.join("database")).unwrap();
    for name in ["2027-01-03T033000Z.sqlite", "2027-01-02T033000Z.sqlite", "2027-01-04T033000Z.sqlite.part", "old.sqlite"] {
        std::fs::write(root.join("database").join(name), "x").unwrap();
    }
    assert_eq!(attempt(&b.folder).unwrap().copies, ["2027-01-02T033000Z.sqlite", "2027-01-03T033000Z.sqlite"]);
    b.order(Order::Delete).unwrap();
    assert_eq!(b.set_up(1).what.set, set, "this machine's folder is gone on with");
}

