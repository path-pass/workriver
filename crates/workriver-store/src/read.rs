//! The read side, handed out by the store: what may run beside a write, from another thread.
//! It holds only what is fixed once the store is open.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use crate::error::Result;
use crate::local::{self, Packet, Progress};
use crate::registry::Table;
use crate::stream::Stream;

/// How long any connection waits for a lock before it gives up.
pub(crate) const BUSY: Duration = Duration::from_secs(5);

/// Reads of one database, beside its write connection. `Send + Clone`, no lock inside.
#[derive(Clone, Debug)]
pub struct ReadHandle {
    pub(crate) path: Arc<Path>,
    pub(crate) tables: Arc<[Table]>,
    pub(crate) version: i64,
}

impl ReadHandle {
    /// A read connection: every connection but the store's own is opened read-only, and a
    /// write on it fails in SQLite.
    pub fn reader(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(BUSY)?;
        Ok(conn)
    }

    /// How far this copy of `stream` is; none before its first packet.
    pub fn progress(&self, stream: &Stream) -> Result<Option<Progress>> {
        local::progress(&self.reader()?, "main", stream)
    }

    /// Whether this copy of `stream` is based on the present schema (data.md 5.5). A copy
    /// that is not may be shown, marked stale; nothing that must be sure of the stream's
    /// state may use it. A copy with no packet yet counts as based.
    pub fn is_based(&self, stream: &Stream) -> Result<bool> {
        Ok(self.progress(stream)?.is_none_or(|p| p.base_schema == self.version))
    }

    /// Every packet of `stream` after `seq`, when all of them are still retained; none when
    /// some are not (the receiver is sent the whole content). A copy that is not based on
    /// the present schema is not forwarded.
    pub fn packets_after(&self, stream: &Stream, seq: i64) -> Result<Option<Vec<Packet>>> {
        let conn = self.reader()?;
        conn.execute_batch("BEGIN")?;
        let Some(here) = local::progress(&conn, "main", stream)? else { return Ok(Some(Vec::new())) };
        if here.base_schema != self.version {
            return Err(crate::error::Error::NotBased(stream.clone()));
        }
        let from = seq.max(0);
        let packets = local::packets_after(&conn, stream, from)?;
        let wanted = here.mark.seq.saturating_sub(from).max(0);
        Ok((packets.len() as i64 == wanted).then_some(packets))
    }

    /// `file:<path>?mode=ro`, the path percent-encoded where a URI needs it.
    pub(crate) fn uri(&self) -> String {
        read_only_uri(&self.path)
    }
}

fn read_only_uri(path: &Path) -> String {
    let mut uri = String::from("file:");
    for b in path.as_os_str().as_encoded_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(*b as char),
            _ => uri.push_str(&format!("%{b:02X}")),
        }
    }
    uri.push_str("?mode=ro");
    uri
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_uri_encodes_what_a_uri_cannot_hold() {
        let uri = super::read_only_uri(std::path::Path::new("/tmp/a b/c?d#e%f/日.sqlite"));
        assert_eq!(uri, "file:/tmp/a%20b/c%3Fd%23e%25f/%E6%97%A5.sqlite?mode=ro");
    }
}
