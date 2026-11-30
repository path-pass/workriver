//! Ids of the model's records (data.md section 3): UUIDv7 as lower-case text, made by the
//! writing machine. The command line and the API take full ids only, in that one spelling,
//! so two different ids are never equal as text.
//!
//! An id carries no right (permissions.md section 1 rule 4): it only names a record.

use std::fmt;
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

pub use workriver_unit::MachineId;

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

id!(ProjectId);
id!(RepositoryId);
id!(TodoId);
id!(HubId);
id!(IntentId);
id!(TaskId);
id!(AgentId);
id!(MessageId);
id!(
    /// A finding, an approval, a merge request, an input: any other record a target names.
    RecordId
);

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

/// A UUIDv7 (RFC 9562): 48 bits of Unix milliseconds, then random bits.
fn uuid_v7() -> String {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut b = [0u8; 16];
    random(&mut b[6..]);
    b[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    b[6] = (b[6] & 0x0f) | 0x70;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex = hex(&b);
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
        let id = ProjectId::new();
        assert!(canonical(id.as_str()), "{id}");
        assert_eq!(&id.as_str()[14..15], "7");
        assert!(matches!(&id.as_str()[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(ProjectId::new(), id);
        assert_eq!(ProjectId::parse(id.as_str()), Ok(id));
    }

    #[test]
    fn only_the_canonical_spelling_parses() {
        assert!(ProjectId::parse("0193A000-0000-7000-8000-00000000000A").is_err());
        assert!(ProjectId::parse("0193a000000070008000000000000000").is_err());
        assert!(ProjectId::parse("").is_err());
        let long = "x".repeat(500);
        assert_eq!(ProjectId::parse(&long).unwrap_err().0.chars().count(), 64);
    }
}
