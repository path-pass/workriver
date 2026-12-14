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
    #[cfg(feature = "seeded")]
    if let Some(id) = seeded::id() {
        return id_text(id);
    }
    id_text(uuid::Uuid::now_v7())
}

/// The development build's source of ids and of the time (page.md 21.3, A0): while a
/// generator has started it, [`new_id`] makes its ids from the time set and the seed, and
/// [`seeded::now`] answers that time, so that one seed gives the same records. Process-wide;
/// nothing of the product turns it on.
///
/// **A stream per kind.** The kinds a generator wrote first share the run's own stream (the
/// seed itself); a kind added later runs inside [`seeded::kind`], on a stream of its own,
/// derived from the seed and the kind's name, with its own count of ids and its own time. So
/// adding a kind moves no id and no time of another kind.
#[cfg(feature = "seeded")]
pub mod seeded {
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    struct Stream {
        seed: u64,
        at: SystemTime,
        /// The millisecond of the last id and how many ids it has had: ids sort in the order
        /// made, also within one millisecond and when the time set goes back.
        ms: u64,
        n: u16,
        made: u64,
    }

    impl Stream {
        fn new(seed: u64, at: SystemTime) -> Stream {
            Stream { seed, at, ms: 0, n: 0, made: 0 }
        }
    }

    struct Source {
        seed: u64,
        /// Where every stream's time begins: the time `start` set.
        begin: SystemTime,
        /// The run's own stream, then the kinds' streams by name; the one in use.
        streams: Vec<(Option<&'static str>, Stream)>,
        current: usize,
    }

    impl Source {
        fn stream(&mut self) -> &mut Stream {
            &mut self.streams[self.current].1
        }
    }

    static SOURCE: Mutex<Option<Source>> = Mutex::new(None);

    fn with<T>(f: impl FnOnce(&mut Option<Source>) -> T) -> T {
        f(&mut SOURCE.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// From here on ids and the time come from `seed`, the time being `at` until set again.
    pub fn start(seed: u64, at: SystemTime) {
        with(|s| *s = Some(Source { seed, begin: at, streams: vec![(None, Stream::new(seed, at))], current: 0 }));
    }

    /// The time is `at` from here on, on the stream in use.
    pub fn set(at: SystemTime) {
        with(|s| {
            if let Some(s) = s {
                s.stream().at = at;
            }
        });
    }

    /// Back to the system's time and random ids.
    pub fn stop() {
        with(|s| *s = None);
    }

    /// The time set on the stream in use, while started.
    pub fn now() -> Option<SystemTime> {
        with(|s| s.as_mut().map(|s| s.stream().at))
    }

    /// The seed of kind `name` of a run seeded with `seed`: the seed of its ids, and what a
    /// generator seeds the kind's content with.
    pub fn of(seed: u64, name: &str) -> u64 {
        // FNV-1a, a hash that stays the same across builds and versions.
        let h = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        mix(seed ^ mix(h))
    }

    /// Runs `f` on kind `name`'s stream: its ids from [`of`] the seed and the name, counted
    /// apart; its time its own, beginning where the run began and moved by [`set`] inside
    /// `f`, and kept for the kind's next turn. The stream used before is back after it.
    pub fn kind<T>(name: &'static str, f: impl FnOnce() -> T) -> T {
        struct Back(Option<usize>);
        impl Drop for Back {
            fn drop(&mut self) {
                if let Some(b) = self.0 {
                    with(|s| {
                        if let Some(s) = s {
                            s.current = b;
                        }
                    });
                }
            }
        }
        let _back = Back(with(|s| {
            let s = s.as_mut()?;
            let before = s.current;
            s.current = match s.streams.iter().position(|(n, _)| *n == Some(name)) {
                Some(i) => i,
                None => {
                    let stream = Stream::new(of(s.seed, name), s.begin);
                    s.streams.push((Some(name), stream));
                    s.streams.len() - 1
                }
            };
            Some(before)
        }));
        f()
    }

    /// SplitMix64: the ids' random part, from the seed and the count of ids made.
    fn mix(mut z: u64) -> u64 {
        z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(crate) fn id() -> Option<uuid::Uuid> {
        with(|s| {
            let s = s.as_mut()?.stream();
            let at = s.at.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_millis() as u64;
            if at > s.ms {
                (s.ms, s.n) = (at, 0);
            } else if s.n == 0x0fff {
                (s.ms, s.n) = (s.ms + 1, 0);
            } else {
                s.n += 1;
            }
            s.made += 1;
            let r = mix(s.seed ^ mix(s.made)).to_be_bytes();
            // rand_a holds the count within the millisecond (12 bits), rand_b the random part.
            let mut b = [0u8; 10];
            b[0] = (s.n >> 8) as u8;
            b[1] = s.n as u8;
            b[2..].copy_from_slice(&r);
            Some(uuid::Builder::from_unix_timestamp_millis(s.ms, &b).into_uuid())
        })
    }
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

    /// Runs `f` in one unit and commits it when `f` succeeds; on an error nothing of it is
    /// written.
    ///
    /// `f` may be run more than once, each time on a fresh unit after the one before was
    /// rolled back whole: a backend reruns a run it lost (a serialization failure, a
    /// deadlock), whatever `f` returned, and returns the result of a run it did not lose
    /// without retrying. So `f` has no effect outside its unit: it sends nothing, starts
    /// nothing, changes nothing it captured, and opens no other unit or view. A backend that
    /// gave up running it again answers [`FaultKind::Unavailable`].
    fn write<T, E: From<Fault>>(&self, f: impl Fn(&mut Self::Unit<'_>) -> Result<T, E>) -> Result<T, E>;

    /// Runs `f` on one consistent view; the same rule as [`Backend::write`] holds for `f`.
    fn read<T, E: From<Fault>>(&self, f: impl Fn(&Self::View<'_>) -> Result<T, E>) -> Result<T, E>;

    /// A unit reads its own writes: the state check runs in the unit that writes.
    fn view<'u>(unit: &'u Self::Unit<'_>) -> &'u Self::View<'u>;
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
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(try_from = "String"))]
        pub struct $name(String);

        #[cfg(feature = "serde")]
        impl TryFrom<String> for $name {
            type Error = BadId;

            fn try_from(id: String) -> Result<Self, BadId> {
                Self::parse(&id)
            }
        }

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

/// Why a refusal: a stable code the page's dictionaries key their text by, its parameters,
/// and the service's own English sentence (page.md 21.2, "A refusal"). A refusal given no
/// code of its own has its kind's (`code` empty here; the caller supplies the kind's).
/// It reads as its sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    code: &'static str,
    params: Vec<(&'static str, String)>,
    text: String,
}

impl Why {
    /// A refusal with its own stable code.
    pub fn new(code: &'static str, text: impl Into<String>) -> Why {
        Why { code, params: Vec::new(), text: text.into() }
    }

    /// The same, with one more parameter.
    pub fn with<T: ToString + ?Sized>(mut self, name: &'static str, value: &T) -> Why {
        self.params.push((name, value.to_string()));
        self
    }

    /// Its own code; empty when it has none.
    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn params(&self) -> &[(&'static str, String)] {
        &self.params
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

impl From<String> for Why {
    fn from(text: String) -> Why {
        Why { code: "", params: Vec::new(), text }
    }
}

impl From<&str> for Why {
    fn from(text: &str) -> Why {
        Why::from(text.to_string())
    }
}

impl std::ops::Deref for Why {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// A failure of storage, as a port reports it. No backend's type is in it, and none of its
/// kinds is ever replaced by a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub kind: FaultKind,
    /// What happened, for a log or an answer; not for a rule to read.
    pub detail: String,
    reason: Option<Box<Why>>,
}

impl Fault {
    pub fn new(kind: FaultKind, detail: impl Into<String>) -> Fault {
        Fault { kind, detail: detail.into(), reason: None }
    }

    /// The writer refused work for a reason the caller may see.
    pub fn unavailable(why: Why) -> Fault {
        Fault { kind: FaultKind::Unavailable, detail: format!("{}: {}", why.code(), why), reason: Some(Box::new(why)) }
    }

    /// Only an explicit refusal is public. Storage diagnostics stay in the log.
    pub fn reason(&self) -> Option<&Why> {
        self.reason.as_deref()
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

/// The source is process-wide: a test that starts it and one that reads the system's ids
/// do not run at once.
#[cfg(test)]
static SOURCE_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(all(test, feature = "seeded"))]
mod seeded_tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn one_seed_and_one_time_give_the_same_ids_in_order() {
        let _one = SOURCE_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = UNIX_EPOCH + Duration::from_secs(1_767_225_600);
        let run = |seed| {
            seeded::start(seed, at);
            let mut ids: Vec<String> = (0..5000).map(|_| new_id()).collect();
            seeded::set(at - Duration::from_secs(5));
            ids.push(new_id());
            seeded::stop();
            ids
        };
        let (a, b, c) = (run(7), run(7), run(8));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.windows(2).all(|w| w[0] < w[1]), "ids sort in the order made");
        assert!(a.iter().all(|i| MessageId::parse(i).is_ok() && &i[14..15] == "7"));
        assert!(new_id() != a[0]);
    }

    /// Ids and times of a run: three of the run's stream, and two of kind `k` between them
    /// when `with_kind`.
    fn kinds_run(seed: u64, with_kind: bool) -> (Vec<String>, Vec<String>) {
        let at = UNIX_EPOCH + Duration::from_secs(1_767_225_600);
        seeded::start(seed, at);
        let mut first = vec![new_id()];
        let mut kinds = Vec::new();
        if with_kind {
            seeded::kind("k", || {
                seeded::set(at + Duration::from_secs(3600));
                kinds.push(new_id());
            });
        }
        seeded::set(at + Duration::from_secs(60));
        assert_eq!(seeded::now(), Some(at + Duration::from_secs(60)));
        first.push(new_id());
        if with_kind {
            seeded::kind("k", || {
                // The kind's time is where it left it.
                assert_eq!(seeded::now(), Some(at + Duration::from_secs(3600)));
                kinds.push(new_id());
            });
        }
        first.push(new_id());
        seeded::stop();
        (first, kinds)
    }

    #[test]
    fn a_kind_moves_no_id_or_time_of_the_run() {
        let _one = SOURCE_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (without, _) = kinds_run(17, false);
        let (with, kinds) = kinds_run(17, true);
        assert_eq!(without, with);
        assert_eq!(kinds.len(), 2);
        assert!(kinds.iter().all(|k| !with.contains(k)) && kinds[0] != kinds[1]);
        assert_eq!(kinds_run(17, true).1, kinds, "the same seed, the same ids of a kind");
        assert_ne!(kinds_run(18, true).1, kinds);
        assert_ne!(seeded::of(17, "k"), seeded::of(17, "l"));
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
        let _one = SOURCE_TESTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut previous = new_id();
        for _ in 0..1024 {
            let id = new_id();
            assert!(previous < id);
            previous = id;
        }
    }
}
