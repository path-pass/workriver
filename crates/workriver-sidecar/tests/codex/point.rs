//! A point of a case: its expectation, stated up front in parts, and a verdict computed only
//! from what the binary did. No case gives a verdict of its own: it says, for each part, what
//! the frames named by id (request id, item id, turn id) showed, and [`Point::verdict`] decides:
//!
//! - every part seen as expected: Found (the frames and values were positively seen);
//! - a part seen otherwise (another value, or the binary's own answer saying it is not so, or
//!   the control's difference): NotFound;
//! - else a part not seen within the window: Unknown, never NotFound;
//! - a trigger seen otherwise (the request the point is about never came, by a positive sign
//!   such as the turn ending without it): NotTriggered.
//!
//! A run that could not collect (a reply missing, an error where an answer was owed, a refused
//! steer) is not a verdict: the case panics and fails ([`broken`]).
//!
//! Judges are pure: they read [`Frames`] and values a case collected, so the counter-frame
//! test can feed them frames in which the behaviour is otherwise.

use serde_json::Value;

use super::Verdict;

/// What one part of a point's expectation showed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Seen, as expected.
    Yes(String),
    /// Seen otherwise: a positive sign that it is not so.
    No(String),
    /// Not seen within the window.
    NotSeen(String),
}

impl Seen {
    /// A value seen (or not) against the one expected.
    pub fn eq<T: PartialEq + std::fmt::Debug>(got: Option<T>, want: T) -> Seen {
        match got {
            Some(g) if g == want => Seen::Yes(format!("{g:?}")),
            Some(g) => Seen::No(format!("{g:?}, expected {want:?}")),
            None => Seen::NotSeen(format!("nothing seen, expected {want:?}")),
        }
    }

    /// A condition seen to hold, seen not to hold, or not seen; `why` says what was read.
    pub fn is(got: Option<bool>, why: impl Into<String>) -> Seen {
        let why = why.into();
        match got {
            Some(true) => Seen::Yes(why),
            Some(false) => Seen::No(why),
            None => Seen::NotSeen(why),
        }
    }

    /// Frame `a` before frame `b`, by their sequence in the stream.
    pub fn before(a: Option<usize>, b: Option<usize>) -> Seen {
        match (a, b) {
            (Some(a), Some(b)) => Seen::is(Some(a < b), format!("at {a} and {b}")),
            _ => Seen::NotSeen(format!("at {a:?} and {b:?}")),
        }
    }
}

/// A point: its name (the key of `expected.rs`), the trigger it needs, its parts.
#[derive(Clone, Debug)]
pub struct Point {
    pub name: String,
    trigger: Option<(String, Seen)>,
    parts: Vec<(String, Seen)>,
    note: String,
}

impl Point {
    pub fn new(name: impl Into<String>) -> Point {
        Point { name: name.into(), trigger: None, parts: Vec::new(), note: String::new() }
    }

    /// What must happen before the point can be checked at all (the request it is about).
    pub fn trigger(mut self, what: &str, seen: Seen) -> Point {
        self.trigger = Some((what.into(), seen));
        self
    }

    /// One part of the expectation and what the binary showed of it.
    pub fn part(mut self, what: &str, seen: Seen) -> Point {
        self.parts.push((what.into(), seen));
        self
    }

    /// Words beside the verdict, no part of it.
    pub fn note(mut self, note: impl Into<String>) -> Point {
        self.note = note.into();
        self
    }

    pub fn verdict(&self) -> Verdict {
        match &self.trigger {
            Some((_, Seen::No(_))) => return Verdict::NotTriggered,
            Some((_, Seen::NotSeen(_))) => return Verdict::Unknown,
            _ => {}
        }
        assert!(!self.parts.is_empty(), "the point {:?} checks nothing", self.name);
        if self.parts.iter().any(|(_, s)| matches!(s, Seen::No(_))) {
            Verdict::NotFound
        } else if self.parts.iter().any(|(_, s)| matches!(s, Seen::NotSeen(_))) {
            Verdict::Unknown
        } else {
            Verdict::Found
        }
    }

    pub fn detail(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        if let Some((w, s)) = &self.trigger {
            out.push(format!("trigger {w}: {s:?}"));
        }
        out.extend(self.parts.iter().map(|(w, s)| format!("{w}: {s:?}")));
        if !self.note.is_empty() {
            out.push(self.note.clone());
        }
        out.join("; ")
    }
}

/// A run that could not collect what its points read: the case fails, it is no verdict.
pub fn broken(why: impl std::fmt::Display) -> ! {
    panic!("the run could not collect: {why}")
}

/// The frames a binary sent, in order: the one source a judge reads, by id.
pub struct Frames<'a>(pub &'a [Value]);

pub fn method(f: &Value) -> &str {
    f.get("method").and_then(Value::as_str).unwrap_or("")
}

/// The string at `p`; "" when the frame has none: "" is never an id, a method or a status a
/// judge compares with, so a frame without the field names nothing.
pub fn str_at<'a>(f: &'a Value, p: &str) -> &'a str {
    f.pointer(p).and_then(Value::as_str).unwrap_or("")
}

impl<'a> Frames<'a> {
    pub fn find(&self, from: usize, mut pred: impl FnMut(&Value) -> bool) -> Option<(usize, &'a Value)> {
        self.0.iter().enumerate().skip(from).find(|(_, f)| pred(f))
    }

    pub fn all(&self, from: usize, mut pred: impl FnMut(&Value) -> bool) -> Vec<(usize, &'a Value)> {
        self.0.iter().enumerate().skip(from).filter(|(_, f)| pred(f)).collect()
    }

    /// A request of the binary's (an id and a method) of `method`, from `from` on.
    pub fn request(&self, from: usize, m: &str) -> Option<(usize, &'a Value)> {
        self.find(from, |f| f.get("id").is_some() && method(f) == m)
    }

    /// The binary's reply to our call `id`: its result, or its error.
    pub fn reply(&self, id: u64) -> Option<(usize, Result<&'a Value, &'a Value>)> {
        let (i, f) = self.find(0, |f| f.get("method").is_none() && f.get("id") == Some(&Value::from(id)))?;
        Some((i, match f.get("error") {
            Some(e) => Err(e),
            None => Ok(f.get("result").unwrap_or_else(|| broken(format!("a reply to {id} with neither result nor error")))),
        }))
    }

    /// Where `serverRequest/resolved` named request `id`, every time.
    pub fn resolved(&self, id: &Value) -> Vec<usize> {
        self.all(0, |f| method(f) == "serverRequest/resolved" && f.pointer("/params/requestId") == Some(id)).into_iter().map(|(i, _)| i).collect()
    }

    /// The `item/<stage>` frame of item `id` (`started`, `completed`).
    pub fn item(&self, stage: &str, id: &str) -> Option<(usize, &'a Value)> {
        let m = format!("item/{stage}");
        self.find(0, |f| method(f) == m && str_at(f, "/params/item/id") == id)
    }

    /// `turn/completed` of turn `id`: where, and the turn's status.
    pub fn turn_end(&self, id: &str) -> Option<(usize, &'a str)> {
        self.find(0, |f| method(f) == "turn/completed" && str_at(f, "/params/turn/id") == id).map(|(i, f)| (i, str_at(f, "/params/turn/status")))
    }
}

/// One answered request, read by its ids: was it resolved (once, before the turn's end), how
/// its item ended, how its turn ended. `item` names the item (an MCP form has none, a
/// registered tool names it by its call id) and the statuses its `item/completed` may have;
/// `NONE` among them allows no `item/completed` at all, which is seen positively only once the
/// turn has ended without one.
pub struct Answered {
    pub resolved: Seen,
    pub resolved_once: Seen,
    pub item: Option<Seen>,
    pub turn: Seen,
}

/// The item status that stands for "no `item/completed` up to the turn's end".
pub const NONE: &str = "(none)";

pub fn answered(f: &Frames, req_id: &Value, item: Option<(&str, &[&str])>, turn_id: &str, turn_status: &str) -> Answered {
    let res = f.resolved(req_id);
    let end = f.turn_end(turn_id);
    let resolved = match (res.first(), end) {
        (Some(r), Some((e, _))) => Seen::is(Some(*r < e), format!("resolved at {r}, the turn's end at {e}")),
        (Some(r), None) => Seen::Yes(format!("resolved at {r}, no end seen")),
        (None, _) => Seen::NotSeen("no serverRequest/resolved of it".into()),
    };
    let resolved_once = if res.is_empty() { Seen::NotSeen("none".into()) } else { Seen::is(Some(res.len() == 1), format!("{} times", res.len())) };
    let item = item.map(|(id, allowed)| item_ended(f, id, allowed, end.is_some()));
    let turn = Seen::eq(end.map(|e| e.1), turn_status);
    Answered { resolved, resolved_once, item, turn }
}

/// How item `id` ended, against the statuses `allowed` (with [`NONE`]); `ended`: its turn's end
/// was seen, so that an absence is a positive sign.
pub fn item_ended(f: &Frames, id: &str, allowed: &[&str], ended: bool) -> Seen {
    match f.item("completed", id).map(|(_, x)| str_at(x, "/params/item/status")) {
        Some(g) => Seen::is(Some(allowed.contains(&g)), format!("item/completed {g}, allowed {allowed:?}")),
        None if ended => Seen::is(Some(allowed.contains(&NONE)), format!("no item/completed up to the turn's end, allowed {allowed:?}")),
        None => Seen::NotSeen("no item/completed, no end".into()),
    }
}

impl Answered {
    /// The point: resolved once, before the turn's end; the item and the turn as expected.
    pub fn point(self, name: &str) -> Point {
        let p = Point::new(name).part("resolved before the turn's end", self.resolved).part("resolved once", self.resolved_once);
        let p = match self.item {
            Some(i) => p.part("the item", i),
            None => p,
        };
        p.part("the turn", self.turn)
    }
}
