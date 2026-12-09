//! The port of `files` (code.md 4.5): its record and its reads and writes, in its own terms.
//! The module is private: outside `files` the port is the bound [`super::FilesStore`] and
//! nothing more, and every method takes [`Own`], which only `files` can make (code.md 4.5
//! item 2).

use workriver_unit::{Backend, Fault};

use crate::ids::{AttachmentId, MessageId};

/// The witness of a call from inside `files`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::files) ());

/// A file posted with a message (data.md 6.1): its row. Its bytes are the file named by its
/// hash in the attachments' directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub id: AttachmentId,
    pub message: MessageId,
    /// Its place among its message's files, from 0: the order they were posted in.
    pub no: u32,
    /// The SHA-256 of its bytes, as 64 lower-case hex digits.
    pub sha256: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

/// `files`' port: its reads and writes, in its own terms. Only `files` names it.
pub trait Port: Backend {
    /// Writes a row.
    fn insert(&self, own: Own, unit: &mut Self::Unit<'_>, a: &Attachment) -> Result<(), Fault>;
    /// The row `id`.
    fn attachment(&self, own: Own, view: &Self::View<'_>, id: &AttachmentId) -> Result<Option<Attachment>, Fault>;
    /// The rows of `messages`, in one read: by message, each message's in the order posted.
    fn of_messages(&self, own: Own, view: &Self::View<'_>, messages: &[MessageId]) -> Result<Vec<Attachment>, Fault>;
    /// Whether a row names the bytes of hash `sha256`.
    fn named(&self, own: Own, view: &Self::View<'_>, sha256: &str) -> Result<bool, Fault>;
}
