//! Schedule child processes. Only the runner shares a queue.
use std::sync::{Barrier, Mutex};

pub fn jobs() -> usize {
    let Some(value) = std::env::var_os("PROCESS_JOBS") else { return 1 };
    let n = value.to_str().and_then(|s| s.parse::<std::num::NonZeroUsize>().ok())
        .expect("PROCESS_JOBS must be a positive integer");
    if super::timing() { 1 } else { n.get() }
}

pub fn failures<T: Sync>(items: &[T], jobs: usize, run: impl Fn(&T) -> bool + Sync) -> Vec<&T> {
    if jobs == 1 {
        return items.iter().filter(|item| !run(item)).collect();
    }
    let pending = Mutex::new(items.iter());
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.min(items.len()) {
            scope.spawn(|| loop {
                let Some(item) = pending.lock().unwrap().next() else { break };
                if !run(item) {
                    failed.lock().unwrap().push(item);
                }
            });
        }
    });
    failed.into_inner().unwrap()
}

pub fn two_lanes_take_each_item_once_and_keep_all_failures() {
    let rendezvous = Barrier::new(2);
    let calls = Mutex::new(Vec::new());
    let parent = std::thread::current().id();
    let items = [1, 2, 3, 4, 5, 6];
    let mut failed = failures(&items, 2, |&i| {
        let lane = std::thread::current().id();
        assert_ne!(parent, lane, "still on the serial runner");
        calls.lock().unwrap().push((i, lane));
        if i <= 2 {
            rendezvous.wait();
        }
        i % 2 == 0
    });
    let mut calls = calls.into_inner().unwrap();
    calls.sort_by_key(|v| v.0);
    assert_eq!(calls.iter().map(|x| x.0).collect::<Vec<_>>(), items);
    assert_eq!(calls.iter().map(|x| x.1).collect::<std::collections::HashSet<_>>().len(), 2);
    failed.sort();
    assert_eq!(failed, [&1, &3, &5]);
}
