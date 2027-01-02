//! `files` (code.md 4.3, page.md 21.2): the `attachment` table and the bytes on disk.
//!
//! A post's files are written in two steps (page.md 21.2, "Writes"): the bytes first, under
//! their hash, by [`store`], before the post's unit; then, in that unit, after its message,
//! the rows by [`attach`]. A post refused or lost leaves bytes no row names, which nobody can
//! read (R16 reads rows) and the next start removes ([`remove_unnamed`]). The same bytes under
//! two messages are two rows and one file. No row is ever removed (data.md 1), so a named file
//! stays.

pub(crate) mod store;

pub use store::{Attachment, Owner};

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use store::{Own, Port};
use workriver_unit::{Fault, FaultKind};

use crate::access::{Error, Why};
use crate::ids::{AttachmentId, MessageId};

/// `files`' storage port, as a bound: every backend that implements the port, inside `files`,
/// has it. Its methods are not reachable through it (code.md 4.5 item 2): each takes a
/// witness whose constructor is visible only inside `files`.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::files::FilesStore>(b: &B, v: &B::View<'_>) {
///     b.named(Default::default(), v, "");
/// }
/// ```
pub trait FilesStore: Port {}

impl<B: Port> FilesStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// The directory of the bytes, beside the store's files in the data directory `data`
/// (data.md 1).
pub fn dir(data: &Path) -> PathBuf {
    data.join("attachments")
}

/// Bytes written under their hash by [`store`]: only it makes one, so a row is written only
/// for bytes that are on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    sha256: String,
    size: u64,
}

impl Stored {
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn size(&self) -> u64 {
        self.size
    }
}

/// Writes `bytes` into `dir` as `<sha256 hex>`, unless that file is there: written whole
/// under a temporary name of its own in `dir`, synced and renamed into place, so a reader
/// never sees a part of it and two posts of the same bytes at once each land the same file.
/// Whatever was written now, `dir` and its entry in its parent are synced before `Stored` is
/// answered: the name outlives a power loss before the post's row is written, also when
/// another post wrote the bytes a moment before, or made the directory.
pub fn store(dir: &Path, bytes: &[u8]) -> std::io::Result<Stored> {
    let sha256 = crate::ids::hex(&Sha256::digest(bytes));
    let target = dir.join(&sha256);
    std::fs::create_dir_all(dir)?;
    if !target.exists() {
        let mut f = tempfile::Builder::new().prefix(TMP).tempfile_in(dir)?;
        f.write_all(bytes)?;
        f.as_file().sync_all()?;
        f.persist(&target).map_err(|e| e.error)?;
    }
    let parent = dir.parent().ok_or_else(|| std::io::Error::other(format!("{} has no parent directory", dir.display())))?;
    for d in [dir, parent] {
        std::fs::File::open(d)?.sync_all()?;
    }
    Ok(Stored { sha256, size: bytes.len() as u64 })
}

/// A file of a post: the name it was posted under and its bytes, stored.
#[derive(Clone, Debug)]
pub struct Posted {
    pub name: String,
    pub stored: Stored,
}

/// What a file is shown as: taken from its name's extension, never from what the poster
/// claims (data.md 6.1); an extension not known is `application/octet-stream`.
pub fn mime(name: &str) -> String {
    mime_guess::from_path(name).first_or_octet_stream().essence_str().to_string()
}

/// The rows of `files`, given with the record `owner`, in the unit that writes it (page.md
/// 21.2: "the rows and the message are one unit"). In the order given.
pub fn attach<B: FilesStore>(b: &B, unit: &mut B::Unit<'_>, owner: &Owner, files: &[Posted]) -> Result<Vec<Attachment>, Fault> {
    files
        .iter()
        .enumerate()
        .map(|(no, f)| {
            let a = Attachment {
                id: AttachmentId::new(),
                owner: owner.clone(),
                no: u32::try_from(no).map_err(|_| Fault::new(FaultKind::Broken, format!("{owner:?} has more files than a row counts")))?,
                sha256: f.stored.sha256.clone(),
                name: f.name.clone(),
                mime: mime(&f.name),
                size: f.stored.size,
            };
            b.insert(O, unit, &a)?;
            Ok(a)
        })
        .collect()
}

/// The rows of each of `owners`, without a caller: what `views` reads for records the caller
/// read (R16 is its record's own right). A record with none has no entry.
pub fn of<B: FilesStore>(b: &B, view: &B::View<'_>, owners: &[Owner]) -> Result<BTreeMap<Owner, Vec<Attachment>>, Fault> {
    let mut out: BTreeMap<Owner, Vec<Attachment>> = BTreeMap::new();
    if !owners.is_empty() {
        for a in b.of(O, view, owners)? {
            out.entry(a.owner.clone()).or_default().push(a);
        }
    }
    Ok(out)
}

/// [`of`] for messages.
pub fn of_messages<B: FilesStore>(b: &B, view: &B::View<'_>, messages: &[MessageId]) -> Result<BTreeMap<MessageId, Vec<Attachment>>, Fault> {
    let owners: Vec<Owner> = messages.iter().cloned().map(Owner::Message).collect();
    Ok(of(b, view, &owners)?.into_iter().filter_map(|(o, files)| if let Owner::Message(m) = o { Some((m, files)) } else { None }).collect())
}

/// The row `id`, without a caller: whether one may have it is its owner's to say, which
/// `views::attachment` asks (R16). An id of no row is not here; the hash names nothing.
pub(crate) fn row<B: FilesStore>(b: &B, view: &B::View<'_>, id: &AttachmentId) -> Result<Attachment, Error> {
    b.attachment(O, view, id)?.ok_or_else(|| Error::Missing(Why::new("files.not_here", format!("attachment {id} is not here")).with("attachment", id)))
}

/// The bytes of `a`, from `dir`. A row whose file is not there is a broken store: a file is
/// written before its row and a named one is never removed.
pub fn bytes(dir: &Path, a: &Attachment) -> Result<Vec<u8>, Fault> {
    std::fs::read(dir.join(&a.sha256)).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Fault::new(FaultKind::Broken, format!("attachment {} names bytes {} that are not in {}", a.id, a.sha256, dir.display())),
        _ => Fault::new(FaultKind::Unavailable, format!("the bytes of attachment {} cannot be read: {e}", a.id)),
    })
}

/// The prefix of the temporary name [`store`] writes under before the rename.
const TMP: &str = ".tmp";

/// Whether `name` is one [`store`] makes: 64 lower-case hex digits, or its temporary name.
fn ours(name: &str) -> bool {
    name.starts_with(TMP) || (name.len() == 64 && name.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')))
}

/// Whether `name` is one macOS gives a file it writes by itself, unasked, into a folder somebody
/// opens: the Finder's `.DS_Store`, and `._NAME`, what a volume without extended attributes
/// cannot keep of NAME.
fn the_systems(name: &str) -> bool {
    name == ".DS_Store" || name.starts_with("._")
}

/// Removes every file of `dir` that no row names (a post refused or lost, a temporary file a
/// stop left), at a start, before anything could post: page.md 21.2, "the next start
/// removes". A directory not there holds nothing. `dir` is a directory of its own, never a
/// link, and holds only files [`store`] makes, beside which a file of the system's own
/// ([`the_systems`]) is passed over and left: anything else there (a link, a directory, a file
/// of another name) refuses the start, naming it, before anything is removed. Returns how many
/// it removed.
pub fn remove_unnamed<B: FilesStore>(b: &B, dir: &Path) -> Result<u32, Fault> {
    let io = |what: &str, e: std::io::Error| Fault::new(FaultKind::Unavailable, format!("{what} {}: {e}", dir.display()));
    let refused = |why: String| Fault::new(FaultKind::Refused, format!("the attachments' directory {} {why}: workriver keeps only its own files there", dir.display()));
    match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(io("the attachments' directory cannot be read:", e)),
        Ok(m) if !m.file_type().is_dir() => return Err(refused("is not a directory (a link or a file)".into())),
        Ok(_) => {}
    }
    let (mut mine, mut other) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(dir).map_err(|e| io("the attachments' directory cannot be read:", e))? {
        let entry = entry.map_err(|e| io("the attachments' directory cannot be read:", e))?;
        let kind = entry.file_type().map_err(|e| io("an entry cannot be read in", e))?;
        match entry.file_name().to_str() {
            Some(name) if kind.is_file() && ours(name) => mine.push((name.to_string(), entry.path())),
            Some(name) if kind.is_file() && the_systems(name) => {}
            _ => other.push(entry.file_name().to_string_lossy().into_owned()),
        }
    }
    if !other.is_empty() {
        other.sort();
        return Err(refused(format!("holds what workriver did not write there: {}", other.join(", "))));
    }
    let unnamed = b.read(|v| {
        let mut out = Vec::new();
        for (name, path) in &mine {
            if !b.named(O, v, name)? {
                out.push((name.clone(), path.clone()));
            }
        }
        Ok::<_, Fault>(out)
    })?;
    for (name, path) in &unnamed {
        std::fs::remove_file(path).map_err(|e| io(&format!("{name} cannot be removed from"), e))?;
    }
    Ok(unnamed.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Sqlite;
    use crate::store::files::with_files as store_with_files;
    use workriver_unit::Backend;

    fn message() -> MessageId {
        MessageId::parse(&workriver_unit::new_id()).unwrap()
    }

    #[test]
    fn bytes_are_stored_once_under_their_hash() {
        let d = tempfile::tempdir().unwrap();
        let a = store(d.path(), b"hello").unwrap();
        assert_eq!(a.sha256(), "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
        assert_eq!(a.size(), 5);
        assert_eq!(std::fs::read(d.path().join(a.sha256())).unwrap(), b"hello");
        assert_eq!(store(d.path(), b"hello").unwrap(), a, "the same bytes again");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1, "one file, no temporary one left");
    }

    #[test]
    fn the_type_is_the_names_never_the_posters() {
        assert_eq!(mime("shot.PNG"), "image/png");
        assert_eq!(mime("notes.md"), "text/markdown");
        assert_eq!(mime("run.log"), "text/plain");
        assert_eq!(mime("page.html"), "text/html");
        assert_eq!(mime("blob.unknownext"), "application/octet-stream");
        assert_eq!(mime("Makefile"), "application/octet-stream");
    }

    #[test]
    fn rows_are_read_in_the_order_posted_and_the_same_bytes_are_two_rows() {
        let (d, s) = store_with_files();
        let bytes = d.path().join("attachments");
        let one = store(&bytes, b"one").unwrap();
        let two = store(&bytes, b"two").unwrap();
        let (m1, m2) = (message(), message());
        let files = |names: &[(&str, &Stored)]| names.iter().map(|(n, st)| Posted { name: n.to_string(), stored: (*st).clone() }).collect::<Vec<_>>();
        let (a, b) = s
            .write(|u| Ok::<_, Fault>((attach(&s, u, &Owner::Message(m1.clone()), &files(&[("b.txt", &two), ("a.png", &one)]))?, attach(&s, u, &Owner::Message(m2.clone()), &files(&[("again.png", &one)]))?)))
            .unwrap();
        let got = s.read(|v| of_messages(&s, v, &[m1.clone(), m2.clone(), m1.clone()])).unwrap();
        assert_eq!(got.get(&m1).unwrap(), &a, "in the order posted");
        assert_eq!(got.get(&m2).unwrap(), &b);
        assert_eq!((a[0].mime.as_str(), a[1].mime.as_str(), a[1].no), ("text/plain", "image/png", 1));
        assert_ne!(a[1].id, b[0].id, "two rows");
        assert_eq!(a[1].sha256, b[0].sha256, "one file");
        let none = message();
        assert!(s.read(|v| of_messages(&s, v, std::slice::from_ref(&none))).unwrap().is_empty(), "a message with no file has no entry");
    }

    #[test]
    fn the_start_removes_what_no_row_names_and_keeps_what_one_does() {
        let (d, s) = store_with_files();
        let bytes = d.path().join("attachments");
        assert_eq!(remove_unnamed(&s, &bytes).unwrap(), 0, "no directory yet");
        let kept = store(&bytes, b"kept").unwrap();
        let lost = store(&bytes, b"lost").unwrap();
        std::fs::write(bytes.join(".tmpAbC123"), b"half").unwrap();
        let m = message();
        s.write(|u| attach(&s, u, &Owner::Message(m.clone()), &[Posted { name: "k.txt".into(), stored: kept.clone() }])).unwrap();
        assert_eq!(remove_unnamed(&s, &bytes).unwrap(), 2);
        let left: Vec<String> = std::fs::read_dir(&bytes).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec![kept.sha256().to_string()]);
        assert!(!bytes.join(lost.sha256()).exists());
    }

    /// What the start's removal finds there that `store` cannot have left: the directory as
    /// it is, every file in it, and the error naming it.
    fn refused_with(dir: &Path, s: &Sqlite, names: &str) -> Vec<String> {
        let mut before: Vec<String> = std::fs::read_dir(dir).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        before.sort();
        let e = remove_unnamed(s, dir).unwrap_err();
        assert_eq!(e.kind, FaultKind::Refused, "{e}");
        assert!(e.to_string().contains(names), "{names:?} in {e}");
        let mut after: Vec<String> = std::fs::read_dir(dir).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        after.sort();
        assert_eq!(after, before, "nothing removed");
        after
    }

    #[test]
    fn the_start_removes_only_what_store_leaves_and_refuses_anything_else_before_removing() {
        let (d, s) = store_with_files();
        let bytes = d.path().join("attachments");
        let lost = store(&bytes, b"lost").unwrap();
        // The old system's naming and a file of someone's: the start stops, naming them, and
        // removes nothing, not even what is its own.
        std::fs::write(bytes.join("9e805a5d626b4488.md"), b"old").unwrap();
        std::fs::write(bytes.join("README"), b"hand").unwrap();
        refused_with(&bytes, &s, "9e805a5d626b4488.md");
        assert!(bytes.join(lost.sha256()).exists());
        std::fs::remove_file(bytes.join("9e805a5d626b4488.md")).unwrap();
        refused_with(&bytes, &s, "README");
        std::fs::remove_file(bytes.join("README")).unwrap();
        // A directory there (the old system's `inbox`), and a name of 64 hex digits that is
        // one.
        std::fs::create_dir(bytes.join("inbox")).unwrap();
        refused_with(&bytes, &s, "inbox");
        std::fs::remove_dir(bytes.join("inbox")).unwrap();
        std::fs::create_dir(bytes.join("ab".repeat(32))).unwrap();
        refused_with(&bytes, &s, &"ab".repeat(32));
        std::fs::remove_dir(bytes.join("ab".repeat(32))).unwrap();
        // Upper-case hex is no name `store` makes.
        std::fs::write(bytes.join("AB".repeat(32)), b"x").unwrap();
        refused_with(&bytes, &s, &"AB".repeat(32));
        std::fs::remove_file(bytes.join("AB".repeat(32))).unwrap();
        assert_eq!(remove_unnamed(&s, &bytes).unwrap(), 1, "what is its own, once nothing else is there");
    }

    /// A file the system writes by itself into a folder somebody opened keeps no service from
    /// starting, and is left as it is. Only a regular file of exactly such a name is passed over.
    #[test]
    fn the_start_passes_over_a_systems_own_files_and_leaves_them() {
        let (d, s) = store_with_files();
        let bytes = d.path().join("attachments");
        let lost = store(&bytes, b"lost").unwrap();
        let system = [".DS_Store".to_string(), "._.DS_Store".to_string(), format!("._{}", lost.sha256())];
        for name in &system {
            std::fs::write(bytes.join(name), b"the system's").unwrap();
        }
        assert_eq!(remove_unnamed(&s, &bytes).unwrap(), 1, "what is its own");
        assert!(!bytes.join(lost.sha256()).exists());
        for name in &system {
            assert_eq!(std::fs::read(bytes.join(name)).unwrap(), b"the system's", "{name}");
        }
        // Beside them, another file is refused as ever, and it alone is named.
        store(&bytes, b"lost").unwrap();
        for name in [".DS_Store.txt", ".hidden", "_.DS_Store"] {
            std::fs::write(bytes.join(name), b"x").unwrap();
            refused_with(&bytes, &s, &format!("write there: {name}:"));
            std::fs::remove_file(bytes.join(name)).unwrap();
        }
        // So is a directory or a link of such a name.
        for name in [".DS_Store", "._.DS_Store"] {
            let at = bytes.join(name);
            std::fs::remove_file(&at).unwrap();
            std::fs::create_dir(&at).unwrap();
            refused_with(&bytes, &s, &format!("write there: {name}:"));
            std::fs::remove_dir(&at).unwrap();
            std::os::unix::fs::symlink(d.path().join("elsewhere"), &at).unwrap();
            refused_with(&bytes, &s, &format!("write there: {name}:"));
            std::fs::remove_file(&at).unwrap();
        }
    }

    #[test]
    fn the_attachments_directory_is_one_of_its_own_never_a_link() {
        let (d, s) = store_with_files();
        let outside = d.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("not-ours.txt"), b"theirs").unwrap();
        let bytes = d.path().join("attachments");
        std::os::unix::fs::symlink(&outside, &bytes).unwrap();
        let e = remove_unnamed(&s, &bytes).unwrap_err();
        assert_eq!(e.kind, FaultKind::Refused, "{e}");
        assert!(outside.join("not-ours.txt").exists());
        // Nor a file.
        std::fs::remove_file(&bytes).unwrap();
        std::fs::write(&bytes, b"a file").unwrap();
        assert_eq!(remove_unnamed(&s, &bytes).unwrap_err().kind, FaultKind::Refused);
    }

    /// A name that is not UTF-8 is no name `store` makes. (Linux: macOS's file systems refuse
    /// such a name.)
    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_not_utf8_is_refused_before_anything_is_removed() {
        use std::os::unix::ffi::OsStrExt;
        let (d, s) = store_with_files();
        let bytes = d.path().join("attachments");
        let lost = store(&bytes, b"lost").unwrap();
        std::fs::write(bytes.join(std::ffi::OsStr::from_bytes(b"\xff\xfe")), b"x").unwrap();
        assert_eq!(remove_unnamed(&s, &bytes).unwrap_err().kind, FaultKind::Refused);
        assert!(bytes.join(lost.sha256()).exists());
    }

    /// `dir` with only `mode`'s bits for as long as `f` runs: a directory that cannot be read
    /// cannot be opened to be synced.
    fn with_mode<T>(dir: &Path, mode: u32, f: impl FnOnce() -> T) -> T {
        use std::os::unix::fs::PermissionsExt;
        let was = std::fs::metadata(dir).unwrap().permissions();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        let out = f();
        std::fs::set_permissions(dir, was).unwrap();
        out
    }

    /// Every answer of `store` is bytes whose name outlives a power loss: the directory, and
    /// the entry of the directory in its parent, synced, whether the bytes were written now,
    /// were there already (a retry, or another post of them a moment before), or the directory
    /// was made now. A sync that fails is the store's failure, never `Stored`.
    #[test]
    fn every_stored_answer_has_its_directory_synced() {
        let d = tempfile::tempdir().unwrap();
        let bytes = d.path().join("attachments");
        store(&bytes, b"there").unwrap();
        // The bytes there already: the directory is synced all the same.
        let e = with_mode(&bytes, 0o300, || store(&bytes, b"there")).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::PermissionDenied, "{e}");
        // Made now: its entry in the data directory is synced.
        let data = d.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let e = with_mode(&data, 0o300, || store(&data.join("attachments"), b"first")).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::PermissionDenied, "{e}");
    }

    #[test]
    fn a_row_whose_bytes_are_gone_is_a_broken_store() {
        let d = tempfile::tempdir().unwrap();
        let a = Attachment { id: AttachmentId::new(), owner: Owner::Message(message()), no: 0, sha256: "00".repeat(32), name: "x".into(), mime: "text/plain".into(), size: 1 };
        assert_eq!(bytes(d.path(), &a).unwrap_err().kind, FaultKind::Broken);
    }
}
