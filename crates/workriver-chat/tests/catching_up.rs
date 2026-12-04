//! Catching up (page.md 21.2 rule 4; chat.md 4): a reader that goes on from the `upto` it holds
//! is given every message it was not given, whatever order a message's body and its place
//! came to the reader's copy in, and a position whose message is gone is refused.
//!
//! The machines: X orders the intent channel and its worker posts there; H is the page machine
//! and the user's inputs to the worker are written there, in P; S posts system notices there
//! from its own stream; G reads, and gets each stream when it gets it.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::Stream;
use workriver_unit::Side;

/// A third machine, whose notices come to the others in its own stream.
const S: &str = "0193a000-0000-7000-8000-0000000000dd";

fn worker_post(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&on(X), &worker(), place, text, Routing::default(), AuthorTurn(None)).unwrap()
}

fn input(n: &Node, text: &str) -> MessageId {
    n.post(&Side::Project, &user(), intent_main(), text, to(WORKER, on(X)), AuthorTurn(None)).unwrap()
}

fn notice(n: &Node, text: &str) -> MessageId {
    n.post_as_is(&on(n.me), &system(), intent_main(), text, Routing::default(), AuthorTurn(None)).unwrap()
}

fn back(n: &Node, before: Option<Cursor>, limit: u32) -> Page {
    n.read(|v| n.chat.read(v, &user(), intent_main(), before.clone(), limit, hub())).unwrap()
}

fn forward(n: &Node, after: &Cursor, limit: u32) -> Page {
    n.read(|v| n.chat.read_after(v, &user(), intent_main(), after.clone(), limit, hub())).unwrap()
}

fn ids(p: &Page) -> Vec<MessageId> {
    p.messages.iter().map(|m| m.id.clone()).collect()
}

/// A reader holding pages read back with one-row pages, while the tail is placed under it,
/// then catching up with one-row pages: each message once, then each placed one again at its
/// place, and the end; a page machine changed since is refused.
#[test]
fn one_row_pages_back_while_the_tail_is_placed_then_forward() {
    let n = node(X);
    let a = worker_post(&n, intent_main(), "a");
    let b = input(&n, "b");
    let c = input(&n, "c");
    let first = back(&n, None, 1);
    assert_eq!(ids(&first), std::slice::from_ref(&c));
    assert!(first.newer.is_none());
    let d = worker_post(&n, intent_main(), "d");
    worker_post(&n, in_thread(&a), "a reply");
    assert_eq!(n.order_arrived(&on(X), 2), 2);
    let second = back(&n, first.older, 1);
    assert_eq!(ids(&second), std::slice::from_ref(&b));
    let third = back(&n, second.older, 1);
    assert_eq!(ids(&third), std::slice::from_ref(&a));
    assert!(third.older.is_none());
    let mut cursor = first.upto;
    for (expected, more) in [(d, true), (b, true), (c, false)] {
        let p = forward(&n, &cursor, 1);
        assert_eq!(ids(&p), [expected]);
        assert_eq!(p.newer.is_some(), more);
        cursor = p.upto;
    }
    assert!(ids(&forward(&n, &cursor, 1)).is_empty());
    let mut changed = user();
    changed.hub = Hub { n: 2, machine: mid(G) };
    assert_eq!(refused(n.read(|v| n.chat.read_after(v, &changed, intent_main(), cursor.clone(), 1, hub()))), Refusal::OtherPageMachine);
}

/// Around an unplaced message, then an input after it, then both placed: catching up gives
/// the input, then both at their places, and the thread keeps its reply.
#[test]
fn around_an_unplaced_message_and_on_as_it_is_placed() {
    let n = node(X);
    let root = worker_post(&n, intent_main(), "root");
    let pivot = input(&n, "pivot");
    let p = n.read(|v| n.chat.read_around(v, &user(), intent_main(), pivot.clone(), 1, hub())).unwrap();
    assert_eq!(ids(&p), std::slice::from_ref(&pivot));
    assert!(p.newer.is_none() && p.older.is_some());
    let reply = worker_post(&n, in_thread(&root), "reply");
    let later = input(&n, "later");
    let q = forward(&n, &p.upto, 1);
    assert_eq!(ids(&q), std::slice::from_ref(&later));
    assert!(q.newer.is_none());
    assert_eq!(n.order_arrived(&on(X), 100), 2);
    let r = forward(&n, &q.upto, 1);
    assert_eq!(ids(&r), [pivot]);
    let s = forward(&n, &r.newer.unwrap(), 1);
    assert_eq!(ids(&s), [later]);
    assert!(s.newer.is_none());
    let thread = n.page(&blind(&root), in_thread(&root));
    assert_eq!(ids(&thread), [root, reply]);
    assert_eq!(thread.messages[0].replies, Some(1));
}

/// A place that came before its body, so the body comes behind the reader's placed position:
/// G holds X's order rows, the notice's place at 1 among them, before S's stream brings the
/// notice; it reads 2, then the notice comes, and catching up gives it at 1, once.
#[test]
fn a_body_that_comes_after_its_place_and_a_later_message_is_read() {
    let (h, x, g, s) = (node(H), node(X), node(G), node(S));
    let early = notice(&s, "delivery notice");
    let body = Stream::machine(&mid(S));
    let order = Stream::machine(&mid(X));
    s.carry(&h, &body);
    h.carry(&x, &body);
    assert_eq!(x.order_arrived(&on(X), 10), 1);
    let later = worker_post(&x, intent_main(), "body in the ordering stream");
    x.carry(&g, &order);
    let first = back(&g, None, 5);
    assert_eq!(ids(&first), std::slice::from_ref(&later));
    s.carry(&g, &body);
    assert_eq!(ids(&back(&g, None, 5)), [early.clone(), later]);
    let caught = forward(&g, &first.upto, 1);
    assert_eq!(ids(&caught), [early]);
    assert_eq!(caught.messages[0].pos, Some(1));
    assert!(caught.newer.is_none());
    assert_eq!(ids(&forward(&g, &caught.upto, 1)), vec![]);
}

/// A message with no `ord` that comes from another stream after the reader reached the end
/// is read at once, unplaced, and again at its place once placed.
#[test]
fn a_message_with_no_ord_that_comes_after_the_end_is_read_before_it_is_placed() {
    let n = node(X);
    let first = input(&n, "an input, with an ord");
    assert_eq!(n.order_arrived(&on(X), 10), 1);
    let p = back(&n, None, 1);
    assert_eq!(ids(&p), [first]);
    let g = node(G);
    let late = notice(&g, "no ord");
    g.carry(&n, &Stream::machine(&mid(G)));
    assert_eq!(back(&n, None, 1).messages[0].id, late);
    let seen = forward(&n, &p.upto, 1);
    assert_eq!(ids(&seen), std::slice::from_ref(&late));
    assert_eq!(seen.messages[0].pos, None);
    assert_eq!(n.order_arrived(&on(X), 10), 1);
    let placed = forward(&n, &seen.upto, 1);
    assert_eq!(ids(&placed), [late]);
    assert_eq!(placed.messages[0].pos, Some(2));
}

/// A catching-up position whose message is gone (a whole content replaced its stream) is
/// refused, and reading from the newest goes on.
#[test]
fn a_position_whose_arrival_is_gone_is_refused() {
    let n = node(X);
    worker_post(&n, intent_main(), "a");
    let b = worker_post(&n, intent_main(), "b");
    let p = back(&n, None, 5);
    assert_eq!(n.raw().execute("DELETE FROM message WHERE id = ?1", [b.as_str()]).unwrap(), 1);
    assert_eq!(refused(n.read(|v| n.chat.read_after(v, &user(), intent_main(), p.upto.clone(), 5, hub()))), Refusal::Gone);
    assert_eq!(back(&n, None, 5).messages.len(), 1);
}

/// An unread position whose message is gone is refused; a change of the read position alone
/// is not that.
#[test]
fn an_unread_position_whose_message_is_gone_is_refused() {
    let n = node(X);
    let one = n.post(&on(X), &worker(), intent_main(), "one", to_user(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &worker(), intent_main(), "two", to_user(), AuthorTurn(None)).unwrap();
    let unread = |after: Option<UnreadAt>| n.read(|v| n.chat.unread_messages(v, &user(), Within::All, after.clone(), 1, hub()));
    let first = unread(None).unwrap();
    assert_eq!(first.messages[0].id, one);
    let next = first.next.unwrap();
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 1, hub())).unwrap();
    assert_eq!(unread(Some(next.clone())).unwrap().messages.len(), 1, "read since: the position goes on");
    assert_eq!(n.raw().execute("DELETE FROM message WHERE id = ?1", [one.as_str()]).unwrap(), 1);
    assert_eq!(refused(unread(Some(next))), Refusal::Gone);
}

/// What the reader holds: each message as it was last given, by its id.
#[derive(Default)]
struct Reader {
    held: std::collections::BTreeMap<String, Option<Pos>>,
    upto: Option<Cursor>,
    older: Option<Cursor>,
    reached_oldest: bool,
}

impl Reader {
    fn take(&mut self, p: &Page) {
        for m in &p.messages {
            self.held.insert(m.id.to_string(), m.pos);
        }
    }

    /// One page back, while older ones remain.
    fn back(&mut self, g: &Node, limit: u32) {
        if self.reached_oldest {
            return;
        }
        let p = back(g, self.older.clone(), limit);
        self.take(&p);
        if self.upto.is_none() {
            self.upto = Some(p.upto.clone());
        }
        self.reached_oldest = p.older.is_none();
        self.older = p.older;
    }

    /// One page forward from what it holds, holding its `upto`.
    fn forward(&mut self, g: &Node, limit: u32) -> bool {
        let Some(at) = self.upto.clone() else { return false };
        let p = forward(g, &at, limit);
        self.take(&p);
        self.upto = Some(p.upto);
        p.newer.is_some()
    }
}

/// Carries the next packet of `stream` from `from` to `to`, if there is one.
fn carry_one(from: &Node, to: &Node, stream: &Stream) {
    let have = to.b.read_handle().progress(stream).unwrap().map_or(0, |p| p.mark.seq);
    if let Some(p) = from.b.read_handle().packets_after(stream, have).unwrap().unwrap().into_iter().next() {
        to.b.apply(&p).unwrap();
    }
}

/// Every message of the main line on G, as a fresh reading from the newest gives it.
fn fresh(g: &Node) -> std::collections::BTreeMap<String, Option<Pos>> {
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

/// Random interleavings of posting on three machines, a stream's packets coming to the
/// reader's and the orderer's copies one at a time in any order, placing, and the reader's
/// one-to-three-row pages back and forward: once everything has come and is placed and the
/// reader has caught up to the end, it holds every message exactly once, each at the place a
/// fresh reading gives it. `CATCHING_UP_SEEDS` sets how many seeds (default 60).
#[test]
fn catching_up_misses_nothing_whatever_order_things_come_in() {
    let seeds: u64 = std::env::var("CATCHING_UP_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    for seed in 0..seeds {
        let mut rng = fastrand::Rng::with_seed(seed);
        let (h, x, s, g) = (node(H), node(X), node(S), node(G));
        let (p, xs, ss) = (Stream::PROJECT, Stream::machine(&mid(X)), Stream::machine(&mid(S)));
        let mut reader = Reader::default();
        reader.back(&g, 1 + rng.u32(0..3));
        let mut k = 0;
        for _ in 0..rng.usize(20..60) {
            k += 1;
            match rng.u8(0..9) {
                0 => drop(input(&h, &format!("input {k}"))),
                1 => drop(worker_post(&x, intent_main(), &format!("worker {k}"))),
                2 => drop(notice(&s, &format!("notice {k}"))),
                3 => carry_one(&h, &x, &p),
                4 => carry_one(&s, &x, &ss),
                5 => match rng.u8(0..3) {
                    0 => carry_one(&h, &g, &p),
                    1 => carry_one(&x, &g, &xs),
                    _ => carry_one(&s, &g, &ss),
                },
                6 => drop(x.order_arrived(&on(X), 1 + rng.u32(0..3))),
                7 => reader.back(&g, 1 + rng.u32(0..3)),
                _ => drop(reader.forward(&g, 1 + rng.u32(0..3))),
            }
        }
        // Everything comes and is placed; the reader goes on to the end both ways.
        h.carry(&x, &p);
        s.carry(&x, &ss);
        while x.order_arrived(&on(X), 100) == 100 {}
        h.carry(&g, &p);
        s.carry(&g, &ss);
        x.carry(&g, &xs);
        while reader.forward(&g, 1 + rng.u32(0..3)) {}
        while !reader.reached_oldest {
            reader.back(&g, 1 + rng.u32(0..3));
        }
        assert_eq!(reader.held, fresh(&g), "seed {seed}: what the reader holds is what a fresh reading gives");
    }
}
