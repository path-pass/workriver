//! Schedule child processes. Only the runner shares a queue.
use std::io::{self, Seek, Write};
use std::process::{Command, Stdio};
use std::sync::{Barrier, Mutex};

pub fn jobs() -> usize {
    let Some(value) = std::env::var_os("PROCESS_JOBS") else { return 1 };
    let n = value.to_str().and_then(|s| s.parse::<std::num::NonZeroUsize>().ok())
        .expect("PROCESS_JOBS must be a positive integer");
    if super::timing() { 1 } else { n.get() }
}

/// Keep both streams in order. A descendant holding a pipe open after a
/// failed case must not keep the runner waiting for EOF.
pub fn run(name: &str, cmd: &mut Command, jobs: usize, started: Option<std::time::Instant>) -> bool {
    cmd.stdin(Stdio::null());
    let log = (jobs > 1).then(|| tempfile::tempfile().unwrap());
    if let Some(log) = &log {
        cmd.stdout(log.try_clone().unwrap()).stderr(log.try_clone().unwrap());
    }
    let ok = cmd.status().unwrap().success();
    let mut out = io::stdout().lock();
    if let Some(mut log) = log {
        if !ok {
            writeln!(out, "--- {name} ---").unwrap();
        }
        log.rewind().unwrap();
        io::copy(&mut log, &mut out).unwrap();
    }
    if let Some(t) = started {
        writeln!(out, "test {name} ... {} ({:.1} s)", if ok { "ok" } else { "FAILED" }, t.elapsed().as_secs_f64()).unwrap();
    }
    ok
}

pub fn failures<T: Sync>(items: &[T], jobs: usize, run: impl Fn(&T) -> bool + Sync) -> Vec<&T> {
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
    assert_eq!(failures(&items, 1, |&i| i % 2 == 0), [&1, &3, &5]);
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

    for jobs in [1, 2] {
        assert!(run("true", &mut Command::new("true"), jobs, None));
        assert!(!run("expected failure", &mut Command::new("false"), jobs, None));
        assert!(!run("expected signal", Command::new("sh").args(["-c", "kill -9 $$"]), jobs, None));
    }
}
