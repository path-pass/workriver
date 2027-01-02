//! Ids of the model's records (data.md section 3): UUIDv7 as lower-case text, made by the
//! writing machine. The command line and the API take full ids only, in that one spelling,
//! so two different ids are never equal as text.
//!
//! An id carries no right (permissions.md section 1 rule 4): it only names a record.
//!
//! The ids two crates name (`MachineId`, `AgentId`, `MessageId`, `ProjectId`, `IntentId`)
//! are `workriver-unit`'s, one type each for the chat crate and this one (code.md 4.2);
//! they only parse there, and [`Fresh`] makes new ones here, of the records this crate
//! writes (a message's id is made by chat alone). The ids only this crate names are its
//! own, below; all of them parse through `workriver-unit`'s one rule ([`canonical_id`]),
//! and refuse with its [`BadId`].

use std::fmt;
use std::io::Read;

use workriver_unit::new_id;

pub use workriver_unit::{AgentId, BadId, IntentId, MachineId, MessageId, ProjectId, canonical_id};

macro_rules! id {
    ($(#[$doc:meta])* $name:ident: $what:literal) => {
        $(#[$doc])*
        /// On the wire, its text (wire.md 2 item 3).
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, ts_rs::TS)]
        #[serde(transparent)]
        #[ts(type = "string", export_to = "wire.ts")]
        pub struct $name(String);

        impl $name {
            /// A new id, made by this machine.
            pub fn new() -> $name {
                $name(new_id())
            }

            /// The id in its one canonical spelling; anything else is refused.
            pub fn parse(s: &str) -> Result<$name, BadId> {
                canonical_id($what, s).map(|s| $name(s.to_string()))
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

id!(RepositoryId: "repository id");
id!(TodoId: "to-do id");
id!(TaskId: "task id");
id!(TeamId: "team id");
id!(LineId: "line id");
id!(FindingId: "finding id");
id!(EvidenceId: "evidence id");
id!(NoteId: "note id");
id!(MergeRequestId: "merge request id");
id!(
    /// A version of one of a project's texts of rules, a suggestion too (data.md 6.1).
    RulesId: "rules id"
);
id!(
    /// A project's schedule, a suggested one too (data.md 6.1).
    ScheduleId: "schedule id"
);
id!(
    /// A standing order of the user's to workriver itself (data.md 6.1).
    JobId: "job id"
);
id!(
    /// One carrying out of a job (data.md 6.1).
    JobRunId: "job run id"
);
id!(
    /// A request of an agent's start, asked of the user (inputs.md 2.3).
    ApprovalId: "approval id"
);
id!(
    /// An input's id (inputs.md 1.1): a gate's answer names it.
    InputId: "input id"
);
id!(
    /// A file posted with a message (data.md 6.1): its row, never its bytes' hash.
    AttachmentId: "attachment id"
);
id!(
    /// A thing sent to an agent, as its delivery names it (delivery.md 1): the id of its
    /// message, answer or order row, or one made for a thing that has no row of its own.
    ThingId: "thing id"
);

/// The page's id of a draft (page.md P5): its author's one message. The answer to a question has
/// the id of its card, and from the question's second opening on `ID:2`, `ID:3`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftId(String);

impl DraftId {
    #[allow(clippy::new_without_default)]
    pub fn new() -> DraftId {
        DraftId(new_id())
    }

    /// One spelling of each: a number below 2, or with anything before it, is refused.
    pub fn parse(s: &str) -> Result<DraftId, BadId> {
        let id = match s.split_once(':') {
            Some((id, no)) if no.parse::<u32>().is_ok_and(|n| n > 1 && n.to_string() == no) => id,
            _ => s,
        };
        canonical_id("draft id", id).map(|_| DraftId(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The card it answers, if it is one's, and at which opening.
    pub fn opening(&self) -> (MessageId, u32) {
        let (id, no) = self.0.split_once(':').unwrap_or((&self.0, "1"));
        (MessageId::parse(id).expect("a draft begins with an id"), no.parse().expect("an opening's number"))
    }
}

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
                $name::parse(&new_id()).expect("a new UUIDv7 is canonical")
            }
        }
    )*};
}

fresh!(AgentId, IntentId, ProjectId);

/// The time a record is written at, the one clock of the model's Rust side: the system's,
/// unless the development build's generator set one (page.md 21.3, A0;
/// `workriver_unit::seeded`). What SQLite writes as `now` is the same clock in that build
/// (`store::clock`).
pub fn now() -> std::time::SystemTime {
    #[cfg(feature = "dev")]
    if let Some(t) = workriver_unit::seeded::now() {
        return t;
    }
    std::time::SystemTime::now()
}

/// The time of the notice of a machine cut off (machines.md 7.1) and of what keeps failing
/// (runtime.md 12.7), and of nothing else: when a machine was last heard or an event last
/// failed, and how long ago that is. It is [`now`], unless a test of the
/// development build holds it. Nothing that issues, renews or checks a credential reads it.
pub(crate) fn machine_now() -> std::time::SystemTime {
    #[cfg(feature = "dev")]
    if let Some(t) = machine_clock::held() {
        return t;
    }
    now()
}

/// Where a test put [`machine_now`] (`dev::serve`). `tests/product.sh` looks for this module's
/// name in the product, so neither function is inlined.
#[cfg(feature = "dev")]
pub(crate) mod machine_clock {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    static AT_MS: AtomicU64 = AtomicU64::new(0);

    #[inline(never)]
    pub(crate) fn hold(ms: u64) {
        AT_MS.store(ms, Ordering::SeqCst);
    }

    #[inline(never)]
    pub(super) fn held() -> Option<SystemTime> {
        Some(AT_MS.load(Ordering::SeqCst)).filter(|ms| *ms > 0).map(|ms| UNIX_EPOCH + Duration::from_millis(ms))
    }
}

/// Fills `buf` from the system's random source. Without it nothing safe can be made, so a
/// failure to read it is a panic, not a value.
pub(crate) fn random(buf: &mut [u8]) {
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf)).expect("the system's random source /dev/urandom");
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes [`hex`] wrote: lower-case digits in pairs, read byte by byte (text that is not
/// ASCII is bytes like any other, and refused); none for anything else.
pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    let raw = text.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return None;
    }
    raw.as_chunks::<2>().0.iter().map(|[h, l]| Some(digit(*h)? << 4 | digit(*l)?)).collect()
}

/// An id of another crate as its text on the wire (`#[serde(serialize_with)]`).
pub fn text<S: serde::Serializer>(id: &impl std::fmt::Display, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_id_is_a_canonical_uuid_v7() {
        let id = TaskId::new();
        assert!(canonical_id("id", id.as_str()).is_ok(), "{id}");
        assert_eq!(&id.as_str()[14..15], "7");
        assert!(matches!(&id.as_str()[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(TaskId::new(), id);
        assert_eq!(TaskId::parse(id.as_str()), Ok(id));
    }

    #[test]
    fn workriver_unit_s_ids_are_made_here_the_same_way() {
        let id = ProjectId::new();
        assert!(canonical_id("id", id.as_str()).is_ok(), "{id}");
        assert_eq!(&id.as_str()[14..15], "7");
        assert_ne!(ProjectId::new(), id);
        assert_eq!(ProjectId::parse(id.as_str()), Ok(id));
        assert!(canonical_id("id", AgentId::new().as_str()).is_ok() && canonical_id("id", IntentId::new().as_str()).is_ok());
    }

    #[test]
    fn a_draft_is_an_id_and_from_the_second_opening_on_its_number() {
        let id = TaskId::new();
        for (draft, opening) in [(id.to_string(), 1), (format!("{id}:2"), 2), (format!("{id}:30"), 30)] {
            let parsed = DraftId::parse(&draft).unwrap();
            let (card, no) = parsed.opening();
            assert_eq!((parsed.as_str(), card.as_str(), no), (draft.as_str(), id.as_str(), opening));
        }
        for bad in ["", ":", ":1", ":0", ":02", ":+2", ":-2", ":2:2", ":2 ", ":99999999999"] {
            assert!(DraftId::parse(&format!("{id}{bad}")).is_err() || bad.is_empty(), "{bad:?}");
        }
        assert!(DraftId::parse(":2").is_err());
    }

    #[test]
    fn only_the_canonical_spelling_parses() {
        assert!(TaskId::parse("0193A000-0000-7000-8000-00000000000A").is_err());
        assert!(TaskId::parse("0193a000000070008000000000000000").is_err());
        assert!(TaskId::parse("").is_err());
        let long = "x".repeat(500);
        let refused = TaskId::parse(&long).unwrap_err();
        assert_eq!((refused.given().chars().count(), refused.to_string().contains("task id")), (64, true));
    }
}
