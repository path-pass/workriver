//! Catching up (page.md 21.2 rule 4; chat.md 4): a reader that goes on from the `upto` it holds
//! is given every message written since, once, in order. A message has its `pos` from the
//! unit that wrote it (chat.md 3.1), so a position is a `pos` and nothing else.
//!
//! One machine writes everything (one writer): the worker's posts, the user's inputs and the
//! system's notices, each in a unit of the side its caller opens.

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

fn worker_post(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&on(X), &worker(), place, text, Routing::default(), AuthorTurn(None)).unwrap()
}

fn input(n: &Node, text: &str) -> MessageId {
    n.post(&Side::Project, &user(), intent_main(), text, to(WORKER, on(X)), AuthorTurn(None)).unwrap()
}

fn notice(n: &Node, text: &str) -> MessageId {
    n.post_as_is(&on(X), &system(), intent_main(), text, Routing::default(), AuthorTurn(None)).unwrap()
}

fn back(n: &Node, before: Option<Cursor>, limit: u32) -> Page {
    n.read(|v| n.chat.read(v, &user(), intent_main(), before.clone(), limit)).unwrap()
}

fn forward(n: &Node, after: &Cursor, limit: u32) -> Page {
    n.read(|v| n.chat.read_after(v, &user(), intent_main(), after.clone(), limit)).unwrap()
}

fn ids(p: &Page) -> Vec<MessageId> {
    p.messages.iter().map(|m| m.id.clone()).collect()
}

/// A reader reads back one row at a time while messages are written; catching up from the
/// `upto` of its first page gives what was written since, each once, in order, and then the
/// end. A reply in a thread is not in the main line.
#[test]
fn one_row_pages_back_while_messages_are_written_then_forward() {
    let n = node(X);
    let a = worker_post(&n, intent_main(), "a");
    let b = input(&n, "b");
    let c = input(&n, "c");
    let first = back(&n, None, 1);
    assert_eq!(ids(&first), std::slice::from_ref(&c));
    assert!(first.newer.is_none());
    let d = worker_post(&n, intent_main(), "d");
    worker_post(&n, in_thread(&a), "a reply");
    let e = notice(&n, "e");
    let second = back(&n, first.older, 1);
    assert_eq!(ids(&second), std::slice::from_ref(&b), "going back gives what was before, whatever came since");
    let third = back(&n, second.older, 1);
    assert_eq!(ids(&third), std::slice::from_ref(&a));
    assert!(third.older.is_none());
    let mut cursor = first.upto;
    for (expected, more) in [(d, true), (e, false)] {
        let p = forward(&n, &cursor, 1);
        assert_eq!(ids(&p), [expected]);
        assert_eq!(p.newer.is_some(), more);
        cursor = p.upto;
    }
    assert!(ids(&forward(&n, &cursor, 1)).is_empty());
}

/// Around a message, then posts after it: catching up gives them in order, and the thread
/// keeps its reply.
#[test]
fn around_a_message_and_on() {
    let n = node(X);
    let root = worker_post(&n, intent_main(), "root");
    let pivot = input(&n, "pivot");
    let p = n.read(|v| n.chat.read_around(v, &user(), intent_main(), pivot.clone(), 1)).unwrap();
    assert_eq!(ids(&p), std::slice::from_ref(&pivot));
    assert!(p.newer.is_none() && p.older.is_some());
    let reply = worker_post(&n, in_thread(&root), "reply");
    let later = input(&n, "later");
    let last = notice(&n, "last");
    let q = forward(&n, &p.upto, 1);
    assert_eq!(ids(&q), std::slice::from_ref(&later));
    let r = forward(&n, &q.newer.expect("one more"), 1);
    assert_eq!(ids(&r), [last]);
    assert!(r.newer.is_none());
    let thread = n.page(&blind(&root), in_thread(&root));
    assert_eq!(ids(&thread), [root, reply]);
    assert_eq!(thread.messages[0].replies, Some(1));
}

/// What the reader holds: each message's `pos` as it was given, by its id; what its forward
/// pages gave; its positions.
struct Reader {
    held: std::collections::BTreeMap<String, Pos>,
    forward_given: std::collections::BTreeSet<String>,
    upto: Option<Cursor>,
    older: Option<Cursor>,
    reached_oldest: bool,
}

impl Reader {
    fn new() -> Reader {
        Reader { held: Default::default(), forward_given: Default::default(), upto: None, older: None, reached_oldest: false }
    }

    fn take(&mut self, p: &Page, forward: bool) {
        assert!(p.messages.windows(2).all(|w| w[0].pos < w[1].pos), "a page is in pos order");
        for m in &p.messages {
            self.held.insert(m.id.to_string(), m.pos);
            if forward {
                assert!(self.forward_given.insert(m.id.to_string()), "{} given forward twice", m.text);
            }
        }
    }

    /// One page back, while older ones remain.
    fn back(&mut self, g: &Node, limit: u32) {
        if self.reached_oldest {
            return;
        }
        let p = back(g, self.older.clone(), limit);
        self.take(&p, false);
        if self.upto.is_none() {
            self.upto = Some(p.upto.clone());
        }
        self.reached_oldest = p.older.is_none();
        self.older = p.older;
    }

    /// One page forward from what it holds, holding its `upto`; whether more remains.
    fn forward(&mut self, g: &Node, limit: u32) -> bool {
        let Some(at) = self.upto.clone() else { return false };
        let p = forward(g, &at, limit);
        self.take(&p, true);
        self.upto = Some(p.upto);
        p.newer.is_some()
    }
}

/// Every message of the main line, as a fresh reading from the newest gives it.
fn fresh(g: &Node) -> std::collections::BTreeMap<String, Pos> {
    let mut all = std::collections::BTreeMap::new();
    let mut before = None;
    loop {
        let p = back(g, before, 200);
        for m in &p.messages {
            assert!(all.insert(m.id.to_string(), m.pos).is_none(), "a fresh reading gives each message once");
        }
        match p.older {
            Some(c) => before = Some(c),
            None => return all,
        }
    }
}

/// Random interleavings of posting (the worker's, the user's inputs, the system's notices,
/// replies in a thread) with the reader's one-to-three-row pages back and forward. Forward
/// pages never give a message twice and every page is in `pos` order. Once the reader has
/// caught up to the end both ways, it holds every message of the main line, each at the
/// `pos` a fresh reading gives it. `CATCHING_UP_SEEDS` sets how many seeds (default 60).
#[test]
fn catching_up_misses_nothing() {
    let seeds: u64 = std::env::var("CATCHING_UP_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    for seed in 0..seeds {
        let mut rng = fastrand::Rng::with_seed(seed);
        let g = node(X);
        let root = worker_post(&g, intent_main(), "root");
        let mut reader = Reader::new();
        reader.back(&g, 1 + rng.u32(0..3));
        for k in 0..rng.usize(20..60) {
            match rng.u8(0..6) {
                0 => drop(input(&g, &format!("input {k}"))),
                1 => drop(worker_post(&g, intent_main(), &format!("worker {k}"))),
                2 => drop(notice(&g, &format!("notice {k}"))),
                3 => drop(worker_post(&g, in_thread(&root), &format!("reply {k}"))),
                4 => reader.back(&g, 1 + rng.u32(0..3)),
                _ => drop(reader.forward(&g, 1 + rng.u32(0..3))),
            }
        }
        while reader.forward(&g, 1 + rng.u32(0..3)) {}
        while !reader.reached_oldest {
            reader.back(&g, 1 + rng.u32(0..3));
        }
        assert_eq!(reader.held, fresh(&g), "seed {seed}: what the reader holds is what a fresh reading gives");
    }
}
