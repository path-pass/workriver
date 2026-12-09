//! `files` (code.md 4.3, page.md 21.2): the `attachment` table and the bytes on disk.
//!
//! A post's files are written in two steps (page.md 21.2, "Writes"): the bytes first, under
//! their hash, by [`store`], before the post's unit; then, in that unit, after its message,
//! the rows by [`attach`]. A post refused or lost leaves bytes no row names, which nobody can
//! read (R16 reads rows) and the next start removes ([`remove_unnamed`]). The same bytes under
//! two messages are two rows and one file. No row is ever removed (data.md 1), so a named file
//! stays.

pub mod sqlite;
mod store;

pub use store::Attachment;

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use store::{Own, Port};
use workriver_chat::{Chat, ChatStore};
use workriver_unit::{Fault, FaultKind};

use crate::access::chat as access_chat;
use crate::access::{Action, Caller, Error, Target, Why, authorize};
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
/// under a temporary name of its own in `dir` and renamed into place, so a reader never sees
/// a part of it and two posts of the same bytes at once each land the same file.
pub fn store(dir: &Path, bytes: &[u8]) -> std::io::Result<Stored> {
    let sha256 = crate::ids::hex(&Sha256::digest(bytes));
    let target = dir.join(&sha256);
    if !target.exists() {
        std::fs::create_dir_all(dir)?;
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        f.write_all(bytes)?;
        f.as_file().sync_all()?;
        f.persist(&target).map_err(|e| e.error)?;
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

/// The rows of `files`, posted with `message`, in the caller's unit: the post's (page.md
/// 21.2: "the rows and the message are one unit"). In the order given.
pub fn attach<B: FilesStore>(b: &B, unit: &mut B::Unit<'_>, message: &MessageId, files: &[Posted]) -> Result<Vec<Attachment>, Fault> {
    files
        .iter()
        .enumerate()
        .map(|(no, f)| {
            let a = Attachment {
                id: AttachmentId::new(),
                message: message.clone(),
                no: u32::try_from(no).map_err(|_| Fault::new(FaultKind::Broken, format!("message {message} has more files than a row counts")))?,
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

/// The rows of each of `messages`, without a caller: what `views` reads for messages the
/// caller read (R16 is its message's own right). A message with none has no entry.
pub fn of_messages<B: FilesStore>(b: &B, view: &B::View<'_>, messages: &[MessageId]) -> Result<BTreeMap<MessageId, Vec<Attachment>>, Fault> {
    let mut out = BTreeMap::new();
    for m in messages {
        if out.contains_key(m) {
            continue;
        }
        let rows = b.of_message(O, view, m)?;
        if !rows.is_empty() {
            out.insert(m.clone(), rows);
        }
    }
    Ok(out)
}

/// R16: the row `id`, when the caller may read its message (R14): the message is read
/// through the caller's chat scope first, and refuses as that read does. An id of no row is
/// not here; the hash names nothing.
pub fn read<B: FilesStore + ChatStore>(b: &B, view: &B::View<'_>, chat: &Chat<B>, c: &Caller<'_, B>, id: &AttachmentId) -> Result<Attachment, Error> {
    let p = c.principal(view)?;
    let a = b.attachment(O, view, id)?.ok_or_else(|| Error::Missing(Why::new("files.not_here", format!("attachment {id} is not here")).with("attachment", id)))?;
    let scope = access_chat::scope(&p)?;
    let m = chat.full(view, &scope, a.message.clone())?;
    authorize(&p, Action::ReadAttachment, &Target { message: Some(m.id.clone()), ..Target::place(&m.project, m.place.clone()) })?;
    Ok(a)
}

/// The bytes of `a`, from `dir`. A row whose file is not there is a broken store: a file is
/// written before its row and a named one is never removed.
pub fn bytes(dir: &Path, a: &Attachment) -> Result<Vec<u8>, Fault> {
    std::fs::read(dir.join(&a.sha256)).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Fault::new(FaultKind::Broken, format!("attachment {} names bytes {} that are not in {}", a.id, a.sha256, dir.display())),
        _ => Fault::new(FaultKind::Unavailable, format!("the bytes of attachment {} cannot be read: {e}", a.id)),
    })
}

/// Removes every file of `dir` that no row names (a post refused or lost, a temporary file a
/// stop left), at a start, before anything could post: page.md 21.2, "the next start
/// removes". A directory not there holds nothing. Returns how many it removed.
pub fn remove_unnamed<B: FilesStore>(b: &B, dir: &Path) -> Result<u32, Fault> {
    let io = |what: &str, e: std::io::Error| Fault::new(FaultKind::Unavailable, format!("{what} {}: {e}", dir.display()));
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(io("the attachments' directory cannot be read:", e)),
    };
    let names: Vec<String> = entries.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect::<Result<_, _>>().map_err(|e| io("the attachments' directory cannot be read:", e))?;
    let unnamed = b.read(|v| {
        let mut out = Vec::new();
        for n in &names {
            if !b.named(O, v, n)? {
                out.push(n.clone());
            }
        }
        Ok::<_, Fault>(out)
    })?;
    for n in &unnamed {
        std::fs::remove_file(dir.join(n)).map_err(|e| io(&format!("{n} cannot be removed from"), e))?;
    }
    Ok(unnamed.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use workriver_store::{Schema, Sqlite, Version};
    use workriver_unit::Backend;

    fn message() -> MessageId {
        MessageId::parse(&workriver_unit::new_id()).unwrap()
    }

    fn store_with_files() -> (tempfile::TempDir, Sqlite) {
        let d = tempfile::tempdir().unwrap();
        let s = Sqlite::open(&d.path().join("s.sqlite"), &Schema::new(vec![Version { tables: sqlite::V1.to_vec(), step: sqlite::v1 }]).unwrap()).unwrap();
        (d, s)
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
            .write(|u| Ok::<_, Fault>((attach(&s, u, &m1, &files(&[("b.txt", &two), ("a.png", &one)]))?, attach(&s, u, &m2, &files(&[("again.png", &one)]))?)))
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
        s.write(|u| attach(&s, u, &m, &[Posted { name: "k.txt".into(), stored: kept.clone() }])).unwrap();
        assert_eq!(remove_unnamed(&s, &bytes).unwrap(), 2);
        let left: Vec<String> = std::fs::read_dir(&bytes).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec![kept.sha256().to_string()]);
        assert!(!bytes.join(lost.sha256()).exists());
    }

    #[test]
    fn a_row_whose_bytes_are_gone_is_a_broken_store() {
        let d = tempfile::tempdir().unwrap();
        let a = Attachment { id: AttachmentId::new(), message: message(), no: 0, sha256: "00".repeat(32), name: "x".into(), mime: "text/plain".into(), size: 1 };
        assert_eq!(bytes(d.path(), &a).unwrap_err().kind, FaultKind::Broken);
    }
}
