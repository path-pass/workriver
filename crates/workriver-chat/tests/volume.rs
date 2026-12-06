//! A 60,000-message intent channel (perf.md 1's long channel): every message an input of the
//! user's to a worker, `pos` 1 to 60,000. The bounds are on what each call does, not on time;
//! the adapter's unit tests bound the queries the same way in SQLite's VM steps.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::rusqlite::params;

const N: i64 = 60_000;

/// The store holds `N` inputs to the worker in the intent channel, `ord` and `pos` 1 to `N`.
fn backlog() -> Node {
    let x = node(X);
    x.raw()
        .execute(
            "WITH RECURSIVE s(k) AS (SELECT 1 UNION ALL SELECT k + 1 FROM s WHERE k < ?1)
             INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side, ord, order_no, pos)
             SELECT printf('0193a000-0000-7000-8000-%012x', k + 4096), 'hub', '2026-12-01T00:00:00.000Z', ?2, ?3, 'human', 'text',
                    'input ' || k, 'agent:' || ?4, ?5, k, 1000, k FROM s",
            params![N, PROJECT, INTENT, WORKER, X],
        )
        .unwrap();
    x.reopen()
}

#[test]
fn a_backlog_is_read_back_a_bounded_page_at_a_time_and_all_of_it_is_reachable() {
    let x = backlog();
    let mut before = None;
    let (mut pages, mut seen, mut last) = (0, 0, i64::MAX);
    loop {
        let page = x.read(|v| x.chat.read(v, &user(), intent_main(), before.clone(), MOST_PER_PAGE)).unwrap();
        assert!(page.messages.len() <= MOST_PER_PAGE as usize);
        let positions: Vec<Pos> = page.messages.iter().map(|m| m.pos).collect();
        assert!(positions.windows(2).all(|w| w[0] < w[1]) && *positions.last().unwrap() < last, "each page older than the one before, in order");
        last = positions[0];
        seen += positions.len();
        pages += 1;
        match page.older {
            Some(c) => before = Some(c),
            None => break,
        }
    }
    assert_eq!((seen, pages, last), (N as usize, N as usize / MOST_PER_PAGE as usize, 1));
}

/// Caught up page by page from the oldest: every message once, in `pos` order, each page
/// bounded, the last one saying it is the end; a post after it is the next page.
#[test]
fn a_backlog_is_caught_up_a_bounded_page_at_a_time() {
    let x = backlog();
    let oldest = MessageId::parse("0193a000-0000-7000-8000-000000001001").unwrap();
    let first = x.read(|v| x.chat.read_around(v, &user(), intent_main(), oldest.clone(), 1)).unwrap();
    assert_eq!(first.messages.iter().map(|m| (m.id.clone(), m.pos)).collect::<Vec<_>>(), [(oldest, 1)]);
    let mut from = first.upto;
    let (mut pages, mut last) = (0, 1);
    loop {
        let page = x.read(|v| x.chat.read_after(v, &user(), intent_main(), from.clone(), MOST_PER_PAGE)).unwrap();
        assert!(page.messages.len() <= MOST_PER_PAGE as usize);
        for m in &page.messages {
            assert_eq!(m.pos, last + 1, "every message once, in order");
            last = m.pos;
        }
        pages += 1;
        from = page.upto;
        if page.newer.is_none() {
            break;
        }
    }
    assert_eq!((last, pages), (N, (N as usize - 1).div_ceil(MOST_PER_PAGE as usize)));
    let next = x.post(&on(X), &lead(), intent_main(), "after the backlog", Routing::default(), AuthorTurn(None)).unwrap();
    let page = x.read(|v| x.chat.read_after(v, &user(), intent_main(), from.clone(), MOST_PER_PAGE)).unwrap();
    assert_eq!(page.messages.iter().map(|m| (m.id.clone(), m.pos)).collect::<Vec<_>>(), [(next, N + 1)]);
}

#[test]
fn the_backlog_arrives_on_its_side_in_ord_order_from_a_mark() {
    let x = backlog();
    let first = x.read(|v| x.chat.addressed(v, &on(X), Source::Project, None, 1)).unwrap();
    assert_eq!(first.iter().map(|a| a.mark).collect::<Vec<_>>(), [Seen(1)]);
    let w = x.read(|v| x.chat.addressed(v, &on(X), Source::Project, Some(Seen(100)), 3)).unwrap();
    assert_eq!(w.iter().map(|a| a.mark).collect::<Vec<_>>(), [Seen(101), Seen(102), Seen(103)]);
}
