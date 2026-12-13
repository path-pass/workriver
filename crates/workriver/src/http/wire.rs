//! The records as the API answers them, and paging on the wire (page.md 21.2 rule 4, code.md
//! 4.6): a list is `{ items }`, whole; a paged read (a conversation, a line's diff) is
//! `{ items, next }`, `next` a position the next request gives back as it is and absent at
//! the end; a limit is clamped to the read's bound.
//!
//! **A position names its list and its place** (rule 4): the list
//! (`diff`, `unread`, …), the place the list is of (a line, a conversation), and the key of
//! the last row, whole (never an id the service looks up again, which a removed row would turn
//! into a restart). **It is only one this service gave**: it carries a tag ([`tag`]) the
//! service made with a key of this process, so a position a client wrote, however well formed
//! and whatever row it names, is refused without any state kept per position. Given to another
//! list or place, not one this service gave, or past its list's end, it is the
//! invalid-position refusal (`position.invalid`, 422): never a restart and never a panic.

use std::sync::OnceLock;

use hmac::{KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use super::answer::Refusal;
use crate::ids;

pub mod agents;
pub mod chat;
pub mod code;
pub mod inputs;
pub mod merges;
pub mod projects;
pub mod work;

/// A unit-like state's name as the wire spells it: serde's, the spelling the page's generated
/// types have (wire.md 2), where a name is needed as text (a map's key, a refusal's list).
pub fn word<T: serde::Serialize>(t: &T) -> String {
    serde_json::to_value(t).ok().and_then(|v| v.as_str().map(str::to_string)).expect("a unit-like state is written as its name")
}

/// A limit as asked, clamped to `1..=most`; `most` when none was asked.
pub fn limit(asked: Option<u32>, most: u32) -> u32 {
    asked.unwrap_or(most).clamp(1, most)
}

/// The refusal of a position this service did not give for this list and place.
pub fn bad_position() -> Refusal {
    Refusal::invalid("position.invalid", "not a position this service gave for this list")
}

/// How many bytes of a position's tag it carries: 128 bits of HMAC-SHA-256.
const TAG: usize = 16;

/// The key positions are tagged with: 32 random bytes this process makes at its first
/// position and never writes anywhere. A position of an earlier process is then not one this
/// service gave; its sessions ended with it too (rule 2), and the page reads its lists again.
fn position_key() -> &'static [u8; 32] {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    KEY.get_or_init(|| {
        let mut k = [0u8; 32];
        ids::random(&mut k);
        k
    })
}

/// The tag of a position's `text`.
fn tag(text: &[u8]) -> Hmac {
    let mut mac = Hmac::new_from_slice(position_key()).expect("HMAC takes a key of any length");
    mac.update(text);
    mac
}

type Hmac = hmac::Hmac<Sha256>;

/// A position written as text: its list, its place and the key of its last row as a JSON
/// array, then its tag, hex-encoded, so that the reader passes it back as it is and works
/// nothing out of it.
pub fn position(list: &str, place: &str, key: Value) -> String {
    let text = json!([list, place, key]).to_string();
    let t = tag(text.as_bytes()).finalize().into_bytes();
    format!("{}{}", ids::hex(text.as_bytes()), ids::hex(&t[..TAG]))
}

/// The longest position read: no list's key comes near it.
const MOST_POSITION: usize = 4096;

/// The key of a position given back for `list` and `place`, or the invalid-position refusal:
/// for one of another list or place, and for one this service did not give (its tag does not
/// hold, compared in constant time, before its text is read).
pub fn key(text: &str, list: &str, place: &str) -> Result<Value, Refusal> {
    if text.len() > MOST_POSITION || text.len() <= 2 * TAG {
        return Err(bad_position());
    }
    let raw = ids::unhex(text).ok_or_else(bad_position)?;
    let (body, t) = raw.split_at(raw.len() - TAG);
    tag(body).verify_truncated_left(t).map_err(|_| bad_position())?;
    match serde_json::from_slice::<Value>(body).map_err(|_| bad_position())? {
        Value::Array(mut a) if a.len() == 3 && a[0] == list && a[1] == place => Ok(a.remove(2)),
        _ => Err(bad_position()),
    }
}

/// The key of a position as `N` parts, for `list` and `place`.
pub fn parts<const N: usize>(text: &str, list: &str, place: &str) -> Result<[Value; N], Refusal> {
    match key(text, list, place)? {
        Value::Array(a) => a.try_into().map_err(|_| bad_position()),
        _ => Err(bad_position()),
    }
}

/// A part of a key: a number, or the refusal.
pub fn int(v: &Value) -> Result<i64, Refusal> {
    v.as_i64().ok_or_else(bad_position)
}

/// A part of a key: text, or the refusal.
pub fn text(v: &Value) -> Result<&str, Refusal> {
    v.as_str().ok_or_else(bad_position)
}

/// An id parsed from a path or a query.
pub fn id<T, E>(s: &str, parse: impl Fn(&str) -> Result<T, E>, what: &str) -> Result<T, Refusal> {
    parse(s).map_err(|_| Refusal::invalid("http.bad_id", format!("{s:?} is not a {what}")))
}

/// A list, whole (rule 4).
#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct Items<T> {
    pub items: Vec<T>,
}

impl<T> Items<T> {
    pub fn of<'a, R: 'a>(rows: impl IntoIterator<Item = &'a R>) -> Items<T>
    where
        T: From<&'a R>,
    {
        Items { items: rows.into_iter().map(T::from).collect() }
    }
}

/// A page of a paged read: `next`, a position, absent at the end (rule 4).
#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct Page<T> {
    pub items: Vec<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next: Option<String>,
}

/// A time as milliseconds since 1970, as every `_ms` on the wire is.
pub fn ms(t: &std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The page's copy of the wire's types, generated and held by a test (wire.md 2).
#[cfg(test)]
mod typescript;

#[cfg(test)]
mod tests {
    use super::*;

    /// A position reads back as it was given, for its list and place only; one changed in any
    /// byte, cut short, or made by hand without the tag is not a position.
    #[test]
    fn only_a_position_given_here_reads_back() {
        let p = position("tasks", "i1", json!([3, "t"]));
        assert_eq!(key(&p, "tasks", "i1").unwrap(), json!([3, "t"]));
        assert!(key(&p, "tasks", "i2").is_err() && key(&p, "notes", "i1").is_err());
        let flip = |at: usize| {
            let mut b = p.clone().into_bytes();
            b[at] = if b[at] == b'0' { b'1' } else { b'0' };
            String::from_utf8(b).unwrap()
        };
        for changed in [flip(0), flip(p.len() / 2), flip(p.len() - 1), p[..p.len() - 2].to_string(), p[2..].to_string()] {
            assert_eq!(key(&changed, "tasks", "i1").unwrap_err().status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
        }
        let by_hand = ids::hex(json!(["tasks", "i1", [3, "t"]]).to_string().as_bytes());
        assert!(key(&by_hand, "tasks", "i1").is_err());
        assert!(key(&format!("{by_hand}{}", "00".repeat(TAG)), "tasks", "i1").is_err());
        // Bytes that are not hex text, of any kind: refused, never a panic.
        for junk in ["", "zz", "ä", "€€", &"ab".repeat(3000)] {
            assert!(key(junk, "tasks", "i1").is_err(), "{junk}");
        }
    }

    /// A time beside a delivery's words that is a number is named `_ms`, as everywhere on the
    /// wire; the row's own `since` is its text.
    #[test]
    fn a_harness_that_cannot_be_used_says_since_when_in_milliseconds() {
        use crate::views::said::Word;
        let since = std::time::UNIX_EPOCH + std::time::Duration::from_secs(7);
        use crate::views::said::{Beside, Said};
        let s = Said { kind: crate::delivery::Kind::Message, agent: ids::AgentId::parse("0193a000-0000-7000-8000-00000000000a").unwrap(), word: Word::NotDelivered, reason: None, beside: Some(Beside::Unusable { reason: "quota".into(), since }), since: Some("t".into()), take_back: None };
        let got = serde_json::to_value(chat::Said::from(&s)).unwrap();
        assert_eq!((got["beside"].clone(), got["since"].clone()), (json!({"kind": "unusable", "reason": "quota", "since_ms": 7000}), json!("t")));
    }
}
