//! Ids of the model's records (data.md section 3): UUIDv7 as lower-case text, made by the
//! writing machine. The command line and the API take full ids only, in that one spelling,
//! so two different ids are never equal as text.
//!
//! An id carries no right (permissions.md section 1 rule 4): it only names a record.
//!
//! The ids two crates name (`MachineId`, `AgentId`, `MessageId`, `ProjectId`, `IntentId`)
//! are `workriver-unit`'s, one type each for the chat crate and this one (code.md 4.2);
//! they only parse there, and [`Fresh`] makes new ones here. The ids only this crate names
//! are its own, below.

use std::fmt;
use std::io::Read;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

pub use workriver_unit::{AgentId, IntentId, MachineId, MessageId, ProjectId};

/// A text that is not an id in its canonical spelling.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadId(pub String);

impl fmt::Display for BadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not an id in its canonical spelling (a lower-case UUID)", self.0)
    }
}

impl std::error::Error for BadId {}

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            /// A new id, made by this machine.
            pub fn new() -> $name {
                $name(uuid_v7())
            }

            /// The id in its one canonical spelling; anything else is refused.
            pub fn parse(s: &str) -> Result<$name, BadId> {
                if canonical(s) { Ok($name(s.to_string())) } else { Err(BadId(shorten(s))) }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl Default for $name {
            fn default() -> $name {
                $name::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id!(RepositoryId);
id!(TodoId);
id!(HubId);
id!(TaskId);
id!(TeamId);
id!(LineId);
id!(FindingId);
id!(EvidenceId);
id!(NoteId);
id!(MergeRequestId);
id!(MergeId);
id!(
    /// An input's id (inputs.md 1.1): a gate's answer names it.
    InputId
);

/// A new id of a record this machine writes, for the ids `workriver-unit` holds (which
/// only parse there): `AgentId::new()` with this trait in scope.
pub trait Fresh: Sized {
    fn new() -> Self;
}

macro_rules! fresh {
    ($($name:ident),*) => {$(
        impl Fresh for $name {
            fn new() -> $name {
                // A UUIDv7 as made here is always in the canonical spelling.
                $name::parse(&uuid_v7()).expect("a new UUIDv7 is canonical")
            }
        }
    )*};
}

fresh!(AgentId, IntentId, MessageId, ProjectId);

fn canonical(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// At most 64 characters of a refused text, for the refusal.
fn shorten(s: &str) -> String {
    match (s.char_indices().nth(63), s.chars().nth(64)) {
        (Some((end, _)), Some(_)) => format!("{}…", &s[..end]),
        _ => s.to_string(),
    }
}

/// A UUIDv7 (RFC 9562): 48 bits of Unix milliseconds, then random bits. Ids this process
/// makes one after another sort in that order (RFC 9562 section 6.2, method 3: within one
/// millisecond, or when the clock steps back, the last id plus a random step), so that a
/// list ordered by time, then id, is in the order its rows were written.
fn uuid_v7() -> String {
    static LAST: Mutex<u128> = Mutex::new(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut r = [0u8; 10];
    random(&mut r);
    let rand = u128::from_be_bytes([0, 0, 0, 0, 0, 0, r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[8], r[9]]);
    // The 74 bits after the time that are not version or variant.
    let fresh = (u128::from(ms & 0xffff_ffff_ffff) << 74) | (rand & ((1 << 74) - 1));
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let step = 1 + (rand >> 74 & 0xffff);
    let value = if fresh > *last { fresh } else { *last + step };
    *last = value;
    let (time, rest) = (value >> 74, value & ((1 << 74) - 1));
    let (a, b) = (rest >> 62, rest & ((1 << 62) - 1));
    let bits: u128 = (time << 80) | (0x7 << 76) | (a << 64) | (0b10 << 62) | b;
    let hex = hex(&bits.to_be_bytes());
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// Fills `buf` from the system's random source. Without it nothing safe can be made, so a
/// failure to read it is a panic, not a value.
pub(crate) fn random(buf: &mut [u8]) {
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf)).expect("the system's random source /dev/urandom");
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_id_is_a_canonical_uuid_v7() {
        let id = TaskId::new();
        assert!(canonical(id.as_str()), "{id}");
        assert_eq!(&id.as_str()[14..15], "7");
        assert!(matches!(&id.as_str()[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(TaskId::new(), id);
        assert_eq!(TaskId::parse(id.as_str()), Ok(id));
    }

    #[test]
    fn workriver_unit_s_ids_are_made_here_the_same_way() {
        let id = ProjectId::new();
        assert!(canonical(id.as_str()), "{id}");
        assert_eq!(&id.as_str()[14..15], "7");
        assert_ne!(ProjectId::new(), id);
        assert_eq!(ProjectId::parse(id.as_str()), Ok(id));
        assert!(canonical(AgentId::new().as_str()) && canonical(IntentId::new().as_str()) && canonical(MessageId::new().as_str()));
    }

    #[test]
    fn only_the_canonical_spelling_parses() {
        assert!(TaskId::parse("0193A000-0000-7000-8000-00000000000A").is_err());
        assert!(TaskId::parse("0193a000000070008000000000000000").is_err());
        assert!(TaskId::parse("").is_err());
        let long = "x".repeat(500);
        assert_eq!(TaskId::parse(&long).unwrap_err().0.chars().count(), 64);
    }
}
