//! A 60,000-message intent channel (perf.md 1's long channel), as a team's machine finds it
//! after a long time offline: every message an input from P, none placed. The bounds are on
//! what each call does, not on time; the adapter's unit tests bound the queries the same way
//! in SQLite's VM steps.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::rusqlite::params;

const N: i64 = 60_000;

/// X's copy of P holds `N` inputs to the worker in the intent channel, `ord` 1 to `N`, and X
/// starts with them: chat has looked at what came (its record of what is not placed), as
/// the reaction does after an arrival.
fn backlog() -> Node {
    let x = node(X);
    x.raw()
        .execute(
            "WITH RECURSIVE s(k) AS (SELECT 1 UNION ALL SELECT k + 1 FROM s WHERE k < ?1)
             INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side, ord, order_no)
             SELECT printf('0193a000-0000-7000-8000-%012x', k + 4096), 'hub', '2026-12-01T00:00:00.000Z', ?2, ?3, 'human', 'text',
                    'input ' || k, 'agent:' || ?4, ?5, k, 1000 FROM s",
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
        let page = x.read(|v| x.chat.read(v, &user(), intent_main(), before.clone(), MOST_PER_PAGE, hub())).unwrap();
        assert!(page.messages.len() <= MOST_PER_PAGE as usize);
        let ords: Vec<i64> = page.messages.iter().map(|m| m.ord.unwrap()).collect();
        assert!(ords.windows(2).all(|w| w[0] < w[1]) && *ords.last().unwrap() < last, "each page older than the one before, in order");
        last = ords[0];
        seen += ords.len();
        pages += 1;
        match page.older {
            Some(c) => before = Some(c),
            None => break,
        }
    }
    assert_eq!((seen, pages, last), (N as usize, N as usize / MOST_PER_PAGE as usize, 1));
}

#[test]
fn the_backlog_is_placed_a_bounded_number_per_unit_in_ord_order() {
    let x = backlog();
    let limit = 5_000;
    let mut units = Vec::new();
    loop {
        let placed = x.order_arrived(&on(X), limit);
        assert!(placed <= limit);
        units.push(placed);
        if placed < limit {
            break;
        }
    }
    assert_eq!(units.iter().sum::<u32>() as i64, N);
    assert_eq!(units.len(), (N / limit as i64) as usize + 1);
    let newest = x.page(&user(), intent_main());
    assert_eq!(newest.messages.iter().map(|m| (m.pos.unwrap(), m.ord.unwrap())).next_back(), Some((N, N)));
}

#[test]
fn the_backlog_arrives_on_its_side_in_ord_order_from_a_mark() {
    let x = backlog();
    let first = x.read(|v| x.chat.addressed(v, &on(X), Source::Project, None, 1)).unwrap();
    assert_eq!(first.iter().map(|a| a.mark).collect::<Vec<_>>(), [Seen(1)]);
    let w = x.read(|v| x.chat.addressed(v, &on(X), Source::Project, Some(Seen(100)), 3)).unwrap();
    assert_eq!(w.iter().map(|a| a.mark).collect::<Vec<_>>(), [Seen(101), Seen(102), Seen(103)]);
}
