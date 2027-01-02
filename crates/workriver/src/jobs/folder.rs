//! The backup's folder (runtime.md 6.2; security.md): `workriver-backup/` in the folder the user
//! chose, maybe one that another program synchronises, maybe on a disk that comes and goes.
//!
//! - **It is the one that was set up, or it is not there**: `about.json` names the set. So the
//!   mount point of a disk that is away, an empty folder, never gets a backup.
//! - **It is this account's alone each time it is used**, by the rule of the data directory.
//! - **Every file is reached from the opened directory**, never by its path again; a link is not
//!   followed, and no file is opened for writing that was there.
//! - **Only names of workriver's own form are ever changed or removed**, and before each change
//!   the caller is asked ([`Go`]).

use std::fs::{File, Metadata};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, mkdirat, openat, renameat, renameat_with, statat, unlinkat};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use workriver_sidecar::dir::{self, Refused};

use super::store::{Backup, Disk, Failed};
use super::{JobsStore, Place};
use crate::access::{Action, Caller, Error, Target, Why, authorize};
use crate::ids;

/// The one directory workriver has in the user's folder.
const ROOT: &str = "workriver-backup";
const ABOUT: &str = "about.json";
const DATABASE: &str = "database";
const ATTACHMENTS: &str = "attachments";
/// What a file is called until it is whole.
const PART: &str = ".part";
/// The one format of the folder.
const FORMAT: u32 = 1;
/// How much is read and written at a time: between two such pieces the caller is asked.
const PIECE: usize = 1 << 20;

/// What is about to be done, for the one who is asked first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step<'a> {
    /// The copy of the database is made; nothing in the folder was changed yet.
    Copied,
    /// A directory of ours, missing, is made.
    Make(&'a str),
    /// What a stopped run left is removed.
    Leftover(&'a str),
    /// An attachment that is there is left as it is.
    Kept(&'a str),
    /// A file is begun under its `.part` name.
    Begin(&'a str),
    /// The next piece of it is written.
    Piece(&'a str),
    /// It is whole, flushed and read again, and gets its name.
    Name(&'a str),
    /// An old copy is removed.
    Old(&'a str),
}

/// Asked before each step: an error stops the work there.
pub(super) type Go<'a> = &'a dyn Fn(Step<'_>) -> Result<(), Failed>;

/// Which folder it is; not that its content is good.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct About {
    format: u32,
    machine: String,
    set: String,
}

/// What the system refused in the folder.
pub(super) fn failed(e: impl Into<io::Error>) -> Failed {
    let e = e.into();
    tracing::warn!(error = %e, "the backup's folder");
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Failed::DiskFull { disk: Disk::Folder },
        kind => Failed::Folder { error: format!("{kind:?}") },
    }
}

fn open_at(dir: &File, name: &str, flags: OFlags) -> Result<File, Errno> {
    openat(dir, name, flags | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::from_raw_mode(0o600)).map(File::from)
}

/// The size of the regular file `name`; `None` if there is nothing of that name.
fn size_of(dir: &File, name: &str) -> Result<Option<u64>, Failed> {
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(s) if FileType::from_raw_mode(s.st_mode) == FileType::RegularFile => Ok(Some(s.st_size as u64)),
        Ok(_) => Err(Failed::NotOurs { name: name.into() }),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(failed(e)),
    }
}

/// The regular files of `dir` whose names `ours` knows; anything else is as if it were not there.
fn files(dir: &File, ours: fn(&str) -> bool) -> Result<Vec<(String, u64)>, Failed> {
    let mut out = Vec::new();
    for entry in Dir::read_from(dir).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let Some(name) = entry.file_name().to_str().ok().filter(|n| ours(n)) else { continue };
        let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map_err(failed)?;
        if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile {
            out.push((name.to_string(), stat.st_size as u64));
        }
    }
    Ok(out)
}

// --- the names ---

/// The name of a copy of the database made at `t`: `2027-01-03T033000Z.sqlite`.
fn copy_name(t: SystemTime) -> String {
    format!("{}.sqlite", humantime::format_rfc3339_seconds(t).to_string().replace(':', ""))
}

fn is_copy(name: &str) -> bool {
    let time = |n: &str| Some(format!("{}:{}:{}", n.get(..13)?, n.get(13..15)?, n.get(15..18)?));
    name.strip_suffix(".sqlite").and_then(time).and_then(|t| humantime::parse_rfc3339(&t).ok()).is_some_and(|t| copy_name(t) == name)
}

fn is_hash(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_left_copy(name: &str) -> bool {
    name.strip_suffix(PART).is_some_and(is_copy)
}

fn is_left_attachment(name: &str) -> bool {
    name.strip_suffix(PART).is_some_and(is_hash)
}

// --- the folder the user chooses (W45, W46) ---

fn refused(code: &'static str, folder: &str, what: impl std::fmt::Display) -> Error {
    Error::Invalid(Why::new(code, format!("{folder}: {what}")).with("folder", folder))
}

/// Whether `outer` is `inner` or a directory above it, by what they are and not by their names:
/// one directory can have several paths.
fn holds(outer: &Path, inner: &Path) -> io::Result<bool> {
    let id = |m: Metadata| (m.dev(), m.ino());
    let outer = id(outer.metadata()?);
    for dir in inner.ancestors() {
        if id(dir.metadata()?) == outer {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A folder the user gave: its path, resolved; `workriver-backup/` in it, if it is there; and the
/// id of its set, if that is this machine's and not only begun.
struct Looked {
    folder: String,
    root: Option<File>,
    set: Option<String>,
}

/// The folder as it is, or why it is refused for a backup. Nothing is changed.
fn look(place: Place<'_>, given: &str) -> Result<Looked, Error> {
    if !Path::new(given).is_absolute() {
        return Err(refused("jobs.folder_path", given, "it is not an absolute path"));
    }
    let unread = |e: io::Error| match e.kind() {
        ErrorKind::NotFound | ErrorKind::NotADirectory => refused("jobs.folder_absent", given, "there is no such folder"),
        _ => refused("jobs.folder_unread", given, format!("it cannot be read: {e}")),
    };
    let path = Path::new(given).canonicalize().map_err(unread)?;
    if !path.is_dir() {
        return Err(refused("jobs.folder_absent", given, "it is not a folder"));
    }
    let data = place.data.canonicalize().map_err(unread)?;
    if holds(&data, &path).map_err(unread)? || holds(&path, &data).map_err(unread)? {
        return Err(refused("jobs.folder_data", given, "it is in workriver's data directory or holds it: choose another"));
    }
    let Some(folder) = path.to_str().map(String::from) else { return Err(refused("jobs.folder_path", given, "its name is not text")) };
    let root = match dir::open(&path.join(ROOT)) {
        Ok(root) => root,
        Err(Refused::Unread(e)) if e.kind() == ErrorKind::NotFound => return Ok(Looked { folder, root: None, set: None }),
        Err(Refused::Unread(e)) => return Err(unread(e)),
        Err(Refused::Other(why)) => return Err(refused("jobs.folder_not_private", given, why)),
    };
    let foreign = || refused("jobs.folder_foreign", given, format!("its {ROOT} is not this workriver's"));
    let about = about(&root).map_err(|why| match why {
        Failed::NotOurs { .. } => foreign(),
        why => refused("jobs.folder_unread", given, format!("its {ROOT}/{ABOUT} cannot be read ({why:?})")),
    })?;
    let set = match about {
        Some(about) if about.format == FORMAT && about.machine == place.me.as_str() => Some(about.set),
        Some(_) => return Err(foreign()),
        None => None,
    };
    // Copies or attachments that nobody's `about.json` names: one that is not there yet, maybe.
    let begun = |name| !matches!(statat(&root, name, AtFlags::SYMLINK_NOFOLLOW), Err(Errno::NOENT));
    if set.is_none() && (begun(DATABASE) || begun(ATTACHMENTS)) {
        return Err(foreign());
    }
    Ok(Looked { folder, root: Some(root), set })
}

/// What is in `about.json`; `None` if it is not there.
fn about(root: &File) -> Result<Option<About>, Failed> {
    let other = || Failed::NotOurs { name: ABOUT.into() };
    if size_of(root, ABOUT)?.is_none() {
        return Ok(None);
    }
    let mut text = String::new();
    open_at(root, ABOUT, OFlags::RDONLY).map_err(failed)?.take(4096).read_to_string(&mut text).map_err(failed)?;
    serde_json::from_str(&text).map(Some).map_err(|_| other())
}

/// What the folder is that the user tries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tried {
    /// Its path, resolved.
    pub folder: String,
    /// The copies of this workriver's that are there already, oldest first: a backup set up there
    /// goes on with them.
    pub copies: Vec<String>,
}

/// W46: the user tries a folder. It is looked at and nothing is changed.
pub fn try_folder<B: JobsStore>(b: &B, caller: &Caller<'_, B>, place: Place<'_>, given: &str) -> Result<Tried, Error> {
    b.read(|view| authorize(&caller.principal(view)?, Action::JobTryFolder, &Target::none()).map(|_| ()))?;
    let Looked { folder, root, set } = look(place, given)?;
    let unread = |_| refused("jobs.folder_unread", given, "the copies in it cannot be read");
    let mut copies = Vec::new();
    if let Some(root) = root.filter(|_| set.is_some()) {
        match open_at(&root, DATABASE, OFlags::RDONLY | OFlags::DIRECTORY) {
            Ok(dir) => copies = files(&dir, is_copy).map_err(unread)?.into_iter().map(|(name, _)| name).collect(),
            Err(Errno::NOENT) => {}
            Err(e) => return Err(unread(failed(e))),
        }
    }
    copies.sort();
    Ok(Tried { folder, copies })
}

/// Makes `workriver-backup/` ready in the folder the user chose, if it is not, and returns the
/// folder's path and its set's id. One of this machine's is gone on with, be it the one this
/// installation was restored from, which keeps the machine's id: the old copies there are then
/// this one's to remove, by their number and by names of workriver's own form only.
pub(super) fn prepare(place: Place<'_>, given: &str) -> Result<(String, String), Error> {
    let Looked { folder, root, set } = look(place, given)?;
    if let Some(set) = set {
        return Ok((folder, set));
    }
    let unwritten = |why: Failed| refused("jobs.folder_unwritten", given, format!("it cannot be written to ({why:?})"));
    let root = match root {
        Some(root) => root,
        None => {
            let parent = File::open(&folder).map_err(|e| unwritten(failed(e)))?;
            mkdirat(&parent, ROOT, Mode::from_raw_mode(0o700)).map_err(|e| unwritten(failed(e)))?;
            parent.sync_all().map_err(|e| unwritten(failed(e)))?;
            dir::open(&Path::new(&folder).join(ROOT)).map_err(|why| refused("jobs.folder_not_private", given, why))?
        }
    };
    let mut set = [0u8; 16];
    ids::random(&mut set);
    let about = About { format: FORMAT, machine: place.me.to_string(), set: ids::hex(&set) };
    let text = serde_json::to_vec(&about).expect("three plain fields");
    let left = |name: &str| name.strip_suffix(PART) == Some(ABOUT);
    clear(&root, left, &|_| Ok(())).map_err(unwritten)?;
    put(&root, ABOUT, &mut &text[..], Put::New, failed, &|_| Ok(())).map_err(unwritten)?;
    Ok((folder, about.set))
}

// --- a run (runtime.md 6.2) ---

/// The folder of a run, found and opened.
pub(super) struct Folder {
    root: File,
}

/// How a file gets its name.
enum Put<'a> {
    /// Its name is free.
    New,
    /// An attachment: its bytes are these. `replace`: one of another size has its name.
    Attachment { sha256: &'a str, replace: bool },
}

impl Folder {
    /// The folder of `what`, if it is there and is the one that was set up. Nothing is changed.
    pub(super) fn open(what: &Backup, me: &ids::MachineId) -> Result<Folder, Failed> {
        let folder = Path::new(&what.folder);
        // It was resolved when it was set up: another way to it now is another folder.
        if !folder.canonicalize().is_ok_and(|now| now == folder) {
            return Err(Failed::FolderMissing);
        }
        let root = dir::open(&folder.join(ROOT)).map_err(|why| match why {
            Refused::Unread(e) if e.kind() == ErrorKind::NotFound => Failed::FolderMissing,
            Refused::Unread(e) => failed(e),
            Refused::Other(_) => Failed::FolderNotPrivate,
        })?;
        match about(&root)? {
            Some(about) if about == (About { format: FORMAT, machine: me.to_string(), set: what.set.clone() }) => Ok(Folder { root }),
            _ => Err(Failed::FolderMissing),
        }
    }

    /// One of its two directories, made if it is missing.
    fn directory(&self, name: &str, go: Go<'_>) -> Result<File, Failed> {
        let open = || open_at(&self.root, name, OFlags::RDONLY | OFlags::DIRECTORY);
        let dir = match open() {
            Err(Errno::NOENT) => {
                go(Step::Make(name))?;
                mkdirat(&self.root, name, Mode::from_raw_mode(0o700)).map_err(failed)?;
                self.root.sync_all().map_err(failed)?;
                open()
            }
            there => there,
        };
        dir.map_err(|e| match e {
            Errno::LOOP | Errno::NOTDIR => Failed::NotOurs { name: name.into() },
            e => failed(e),
        })
    }

    pub(super) fn attachments(&self, go: Go<'_>) -> Result<Attachments, Failed> {
        let dir = self.directory(ATTACHMENTS, go)?;
        clear(&dir, is_left_attachment, go)?;
        Ok(Attachments(dir))
    }

    pub(super) fn copies(&self, go: Go<'_>) -> Result<Copies, Failed> {
        let dir = self.directory(DATABASE, go)?;
        clear(&dir, is_left_copy, go)?;
        Ok(Copies(dir))
    }
}

pub(super) struct Attachments(File);

impl Attachments {
    /// Has the attachment in the folder, with the bytes `open` gives when they are not there in
    /// its size. Returns whether it was written.
    pub(super) fn put(&self, sha256: &str, size: u64, open: impl FnOnce() -> io::Result<File>, unread: impl Fn(io::Error) -> Failed, go: Go<'_>) -> Result<bool, Failed> {
        let there = size_of(&self.0, sha256)?;
        if there == Some(size) {
            go(Step::Kept(sha256))?;
            return Ok(false);
        }
        let mut from = open().map_err(&unread)?;
        put(&self.0, sha256, &mut from, Put::Attachment { sha256, replace: there.is_some() }, unread, go)?;
        Ok(true)
    }

    /// The bytes of all that are there.
    pub(super) fn bytes(&self) -> Result<u64, Failed> {
        Ok(files(&self.0, is_hash)?.iter().map(|(_, size)| size).sum())
    }
}

pub(super) struct Copies(File);

impl Copies {
    /// The copy of the database made at `t` takes its name, and is in the folder from then on. A
    /// name that is taken, by a run of the same second or of a clock set back, is a second later.
    pub(super) fn put(&self, mut t: SystemTime, from: &mut File, unread: impl Fn(io::Error) -> Failed, go: Go<'_>) -> Result<String, Failed> {
        while size_of(&self.0, &copy_name(t))?.is_some() {
            t += Duration::from_secs(1);
        }
        let name = copy_name(t);
        put(&self.0, &name, from, Put::New, unread, go)?;
        Ok(name)
    }

    /// Removes the oldest beyond `most`, and never `new`, whatever a clock that was wrong named
    /// the others. Returns how many are left, and their bytes.
    pub(super) fn keep(&self, most: u32, new: &str, go: Go<'_>) -> Result<(u32, u64), Failed> {
        let mut all = files(&self.0, is_copy)?;
        // The new one first, then the newest.
        all.sort_by(|(a, _), (b, _)| (b == new).cmp(&(a == new)).then_with(|| b.cmp(a)));
        let old = all.split_off(all.len().min(most as usize));
        for (name, _) in &old {
            go(Step::Old(name))?;
            unlinkat(&self.0, name, AtFlags::empty()).map_err(failed)?;
        }
        if !old.is_empty() {
            self.0.sync_all().map_err(failed)?;
        }
        Ok((all.len() as u32, all.iter().map(|(_, size)| size).sum()))
    }
}

/// Removes what a stopped run left in `dir`: the files `left` knows by their names.
fn clear(dir: &File, left: fn(&str) -> bool, go: Go<'_>) -> Result<(), Failed> {
    for (name, _) in files(dir, left)? {
        go(Step::Leftover(&name))?;
        unlinkat(dir, &name, AtFlags::empty()).map_err(failed)?;
    }
    Ok(())
}

/// Writes `name` into `dir` whole or not at all: under its `.part` name, a new file; flushed;
/// read again and compared; then named, and the directory flushed.
fn put(dir: &File, name: &str, from: &mut dyn Read, how: Put<'_>, unread: impl Fn(io::Error) -> Failed, go: Go<'_>) -> Result<(), Failed> {
    let part = format!("{name}{PART}");
    go(Step::Begin(name))?;
    let mut to = open_at(dir, &part, OFlags::RDWR | OFlags::CREATE | OFlags::EXCL).map_err(failed)?;
    let written = (|| {
        let sha256 = copy(from, Some((&mut to, name)), &unread, go)?;
        if let Put::Attachment { sha256: right, .. } = how
            && sha256 != right
        {
            return Err(unread(io::Error::new(ErrorKind::InvalidData, "its bytes are not those of its hash")));
        }
        to.sync_all().map_err(failed)?;
        to.rewind().map_err(failed)?;
        if copy(&mut to, None, &failed, &|_| go(Step::Piece(name)))? != sha256 {
            return Err(Failed::Damaged { name: name.into() });
        }
        go(Step::Name(name))?;
        match how {
            Put::Attachment { replace: true, .. } => renameat(dir, &part, dir, name),
            _ => renameat_with(dir, &part, dir, name, RenameFlags::NOREPLACE),
        }
        .map_err(failed)?;
        dir.sync_all().map_err(failed)
    })();
    // A part has no worth, and its room is wanted. Left if the run is not its worker's any more.
    if written.is_err() && go(Step::Leftover(&part)).is_ok() {
        let _ = unlinkat(dir, &part, AtFlags::empty());
    }
    written
}

/// Reads `from` to its end, writes it into the file `to`, if one is given, and returns its hash.
fn copy(from: &mut dyn Read, mut to: Option<(&mut File, &str)>, unread: &dyn Fn(io::Error) -> Failed, go: Go<'_>) -> Result<String, Failed> {
    let (mut hash, mut piece) = (Sha256::new(), vec![0u8; PIECE]);
    loop {
        let n = match from.read(&mut piece) {
            Ok(0) => return Ok(ids::hex(&hash.finalize())),
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(unread(e)),
        };
        hash.update(&piece[..n]);
        go(Step::Piece(to.as_ref().map_or("", |(_, name)| name)))?;
        if let Some((to, _)) = &mut to {
            to.write_all(&piece[..n]).map_err(failed)?;
        }
    }
}
