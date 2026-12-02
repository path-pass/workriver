//! The unit of work every storage port names (docs/design/next/code.md section 4.5), and
//! the ids two crates name (code.md section 4.2).
//!
//! An owner of tables defines its port as a trait on [`Backend`] and writes its rules
//! against that trait alone; each backend implements every port once. What a port's method
//! gets is a [`Backend::Unit`] (one atomic write) or a [`Backend::View`] (one consistent
//! read): opaque handles, so an owner's logic can do nothing with them but hand them to a
//! port. Two owners write in one unit by passing the same `&mut Unit` along.
//!
//! This crate generates UUIDv7 ids with the `uuid` crate. It has no storage dependency.

use std::fmt;

/// A new canonical UUIDv7. The shared process context keeps sequential calls in order
/// across a clock step-back. A restart starts a new context.
pub fn new_id() -> String {
    id_text(uuid::Uuid::now_v7())
}

fn id_text(id: uuid::Uuid) -> String {
    id.hyphenated().to_string()
}

/// A storage backend: a database and the way to open units and views on it.
pub trait Backend: Send + Sync + 'static {
    /// One atomic write: all of it commits, or none.
    type Unit<'a>;
    /// One consistent read.
    type View<'a>;

    /// Runs `f` in one unit opened for `side` and commits it when `f` succeeds; on an error
    /// nothing of it is written.
    ///
    /// `f` may be run more than once, each time on a fresh unit after the one before was
    /// rolled back whole: a backend reruns a run it lost (a serialization failure, a
    /// deadlock), whatever `f` returned, and returns the result of a run it did not lose
    /// without retrying. So `f` has no effect outside its unit: it sends nothing, starts
    /// nothing, changes nothing it captured, and opens no other unit or view. A backend that
    /// gave up running it again answers [`FaultKind::Unavailable`].
    fn write<T, E: From<Fault>>(&self, side: &Side, f: impl Fn(&mut Self::Unit<'_>) -> Result<T, E>) -> Result<T, E>;

    /// Runs `f` on one consistent view; the same rule as [`Backend::write`] holds for `f`.
    fn read<T, E: From<Fault>>(&self, f: impl Fn(&Self::View<'_>) -> Result<T, E>) -> Result<T, E>;

    /// A unit reads its own writes: the state check runs in the unit that writes.
    fn view<'u>(unit: &'u Self::Unit<'_>) -> &'u Self::View<'u>;
}

/// What a unit is opened for: whose records it writes. `Project` is the page machine's side
/// (the user's and the managers' decisions); `Machine` a team's machine. A backend with one
/// shared database accepts any side.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Project,
    Machine(MachineId),
}

/// A machine's id in its one canonical spelling, a lower-case UUID, so that two different
/// machines are never equal as text. Only [`MachineId::parse`] makes one.
///
/// ```compile_fail,E0603
/// let _ = workriver_unit::MachineId(String::new());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MachineId(String);

impl MachineId {
    pub fn parse(id: &str) -> Result<MachineId, BadMachineId> {
        if !canonical(id) {
            return Err(BadMachineId(bounded(id)));
        }
        Ok(MachineId(id.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MachineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether `id` is a UUID in its one canonical spelling: lower case, hyphenated.
fn canonical(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// At most 64 characters of `id`, even when the input is much larger.
fn bounded(id: &str) -> String {
    match id.char_indices().nth(63) {
        Some((end, last)) if end + last.len_utf8() < id.len() => format!("{}…", &id[..end]),
        _ => id.to_owned(),
    }
}

/// `id` itself when it is a UUID in its one canonical spelling (lower case, hyphenated);
/// else the refusal, which names `what` and keeps at most 64 characters of `id`. Every id of
/// the model parses through this one function, here and in the binary.
pub fn canonical_id<'a>(what: &'static str, id: &'a str) -> Result<&'a str, BadId> {
    if canonical(id) { Ok(id) } else { Err(BadId { what, given: bounded(id) }) }
}

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident: $what:literal;)*) => {$(
        $(#[$doc])*
        /// One canonical spelling, a lower-case UUID, so that two different records are never
        /// equal as text. Only `parse` makes one.
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            pub fn parse(id: &str) -> Result<$name, BadId> {
                canonical_id($what, id).map(|id| $name(id.to_string()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}

ids! {
    /// An agent's id, stable for its whole life (data.md section 3).
    AgentId: "agent id";
    /// A chat message's id.
    MessageId: "message id";
    /// A project's id; it names the project's channel.
    ProjectId: "project id";
    /// An intent's id; it names the intent's channel.
    IntentId: "intent id";
}

/// A text that is not the id it was read as. [`BadId::given`] keeps at most 64 characters
/// of diagnostic text, including a trailing ellipsis for a shortened input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadId {
    what: &'static str,
    given: String,
}

impl BadId {
    pub fn given(&self) -> &str {
        &self.given
    }
}

impl fmt::Display for BadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a {} in its canonical spelling (a lower-case UUID)", self.what)
    }
}

impl std::error::Error for BadId {}

/// A text that is not a machine id. [`BadMachineId::given`] keeps at most 64 characters
/// of diagnostic text, including a trailing ellipsis for a shortened input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadMachineId(String);

impl BadMachineId {
    pub fn given(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BadMachineId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a machine id in its canonical spelling (a lower-case UUID)")
    }
}

impl std::error::Error for BadMachineId {}

/// A failure of storage, as a port reports it. No backend's type is in it, and none of its
/// kinds is ever replaced by a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub kind: FaultKind,
    /// What happened, for a log or an answer; not for a rule to read.
    pub detail: String,
}

impl Fault {
    pub fn new(kind: FaultKind, detail: impl Into<String>) -> Fault {
        Fault { kind, detail: detail.into() }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.detail)
    }
}

impl std::error::Error for Fault {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaultKind {
    /// It did not happen and nothing was written; the same call may succeed later.
    Unavailable,
    /// The storage itself is wrong: damaged, of a schema this code does not know, or
    /// holding a row that is not its record. Trying again does not help.
    Broken,
    /// The store refused the operation the caller attempted.
    Refused,
}

impl fmt::Display for FaultKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FaultKind::Unavailable => "unavailable",
            FaultKind::Broken => "broken",
            FaultKind::Refused => "refused",
        })
    }
}

#[cfg(test)]
mod id_tests {
    use super::*;

    #[test]
    fn fixed_bytes_have_the_exact_spelling_already_stored() {
        let bytes = [0x01, 0x93, 0xa0, 0x00, 0x12, 0x34, 0x7a, 0xbc, 0x8d, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab];
        let text = id_text(uuid::Uuid::from_bytes(bytes));
        assert_eq!(text, "0193a000-1234-7abc-8def-0123456789ab");
        assert_eq!(MessageId::parse(&text).unwrap().as_str(), text);
    }

    #[test]
    fn successive_ids_sort_in_creation_order_as_text() {
        let mut previous = new_id();
        for _ in 0..1024 {
            let id = new_id();
            assert!(previous < id);
            previous = id;
        }
    }
}

/// What a read of a record another stream writes answers (data.md 5.5): the record is here,
/// or it is not here yet. A record that is here and wrong is not an answer of the read but
/// its fault (the `Err` beside it). So "not here" is never "no": a caller that needs the
/// record either has it or knows it does not have it yet.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum Read<T> {
    Here(T),
    /// What is not here yet, in words for a log.
    NotHere(String),
}

impl<T> Read<T> {
    /// The record, or what `not_here` makes of its absence.
    pub fn here_or<E>(self, not_here: impl FnOnce(String) -> E) -> Result<T, E> {
        match self {
            Read::Here(t) => Ok(t),
            Read::NotHere(what) => Err(not_here(what)),
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Read<U> {
        match self {
            Read::Here(t) => Read::Here(f(t)),
            Read::NotHere(what) => Read::NotHere(what),
        }
    }

    /// A read of what this record names, when it is here.
    pub fn and_then<U, E>(self, f: impl FnOnce(T) -> Result<Read<U>, E>) -> Result<Read<U>, E> {
        match self {
            Read::Here(t) => f(t),
            Read::NotHere(what) => Ok(Read::NotHere(what)),
        }
    }
}
