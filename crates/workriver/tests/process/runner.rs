//! Schedule child processes. Only the runner shares a queue.
use std::fs;
use std::io::{self, Seek, Write};
use std::os::unix::process::ExitStatusExt;
use std::panic;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Barrier, LazyLock, Mutex};

const FAULTS: &str = "WORKRIVER_CASE_FAULTS";

/// Every role of this binary that inherits the environment reports here, even
/// when its stderr goes to a log or its thread or Tokio task has no waiter.
/// We also check the fake harness's return and the services we reap ourselves.
/// Only the product sees the exit status or signal of a child it waits for.
/// Roles exec'd with a cleared environment are outside this check too.
pub fn watch() {
    // Keep the original hook across file changes, with no interval in
    // which a thread still running can panic without recording it.
    type Hook = Box<dyn Fn(&panic::PanicHookInfo<'_>) + Send + Sync>;
    static ORIGINAL: LazyLock<Hook> = LazyLock::new(panic::take_hook);
    let Some(dir) = std::env::var_os(FAULTS) else { return };
    let file = fs::OpenOptions::new().create(true).append(true).open(PathBuf::from(dir).join("current")).unwrap();
    let role = std::env::args().nth(1).unwrap();
    let ordinary = LazyLock::force(&ORIGINAL);
    panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let fault = format!("{role} pid {} {thread:?}: {info}\n", std::process::id());
        if let Err(e) = (&file).write_all(fault.as_bytes()) {
            eprintln!("could not record {fault}: {e}");
            std::process::abort();
        }
        ordinary(info);
    }));
}

/// A control and its cuts share a process. Keep the old file for the final
/// check, including any late write through a descendant's open descriptor.
/// A late panic of a thread of this process lands in the next cell's file:
/// the case still fails, the cell named may be the next one.
pub fn cell(name: &str, run: impl FnOnce() + panic::UnwindSafe) -> bool {
    let ok = panic::catch_unwind(run).is_ok();
    let Some(dir) = std::env::var_os(FAULTS) else { return ok };
    let dir = PathBuf::from(dir);
    let done = dir.join(name);
    fs::rename(dir.join("current"), &done).unwrap();
    watch();
    ok && fs::metadata(done).unwrap().len() == 0
}

/// Deliberately exercise an unwind handler without reporting a real panic.
pub fn inject(message: &'static str) -> ! {
    panic::resume_unwind(Box::new(message))
}

/// A successful wait alone says nothing about who ended the service. Check
/// both sides of the kill, even if it exited between them.
pub fn stop(child: &mut Child, role: &str) {
    let sent = super::signal_own(child, libc::SIGKILL);
    match child.wait() {
        Ok(status) if sent && status.signal() == Some(libc::SIGKILL) => {}
        Ok(status) => super::report(format!("{role} {} exited unexpectedly: {status}", child.id())),
        Err(e) => super::report(format!("could not reap {role} {}: {e}", child.id())),
    }
}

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
    let faults = tempfile::tempdir().unwrap();
    let status = cmd.env(FAULTS, faults.path()).status().unwrap();
    let mut out = io::stdout().lock();
    let mut ok = status.success();
    for entry in fs::read_dir(faults.path()).unwrap() {
        let path = entry.unwrap().path();
        let messages = fs::read_to_string(&path).unwrap();
        if !messages.is_empty() {
            ok = false;
            writeln!(out, "{name} ({}): {messages}", path.file_name().unwrap().to_string_lossy()).unwrap();
        }
    }
    if !status.success() {
        writeln!(out, "{name} exited with {status}").unwrap();
    }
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
    let mut results = vec![None; items.len()];
    let pending = Mutex::new(items.iter().zip(&mut results));
    std::thread::scope(|scope| {
        for _ in 0..jobs.min(items.len()) {
            scope.spawn(|| loop {
                let Some((item, result)) = pending.lock().unwrap().next() else { break };
                *result = Some(run(item));
            });
        }
    });
    items.iter().zip(results)
        .filter_map(|(item, ok)| (!ok.expect("every item ran")).then_some(item))
        .collect()
}

fn lost_thread_panic() {
    let _ = std::thread::spawn(|| panic!("planted")).join();
}

pub fn fault(kind: &str) -> i32 {
    match kind {
        "thread" => lost_thread_panic(),
        "inject" => assert!(panic::catch_unwind(|| inject("planted")).is_err()),
        "exit" => return 1,
        _ => panic!("unknown fault: {kind}"),
    }
    0
}

pub fn fault_cells(marker: &str) -> i32 {
    let a = cell("a", lost_thread_panic);
    let b = cell("b", || ());
    assert!(!a && b);
    fs::write(marker, "").unwrap();
    0
}

pub fn two_lanes_take_each_item_once_and_keep_all_failures() {
    let rendezvous = Barrier::new(2);
    let calls = Mutex::new(Vec::new());
    let parent = std::thread::current().id();
    let items = [1, 2, 3, 4, 5, 6];
    assert_eq!(failures(&items, 1, |&i| i % 2 == 0), [&1, &3, &5]);
    let failed = failures(&items, 2, |&i| {
        let lane = std::thread::current().id();
        assert_ne!(parent, lane, "ran on the parent thread");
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
    assert_eq!(failed, [&1, &3, &5]);

    let exe = std::env::current_exe().unwrap();
    for jobs in [1, 2] {
        assert!(!run("lost thread panic", Command::new(&exe).args(["--fault", "thread"]), jobs, None));
        assert!(run("injected", Command::new(&exe).args(["--fault", "inject"]), jobs, None));
        assert!(!run("expected exit", Command::new(&exe).args(["--fault", "exit"]), jobs, None));

        // The first cell's file must fail the run even after both cells returned
        // the expected results. An assertion failure alone would fail it too.
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("checked");
        assert!(!run("fault in cell a", Command::new(&exe).args(["--case", "--fault-cells"]).arg(&marker), jobs, None));
        assert!(marker.is_file(), "the nested case did not confirm the cell results");

        assert!(run("true", &mut Command::new("true"), jobs, None));
        assert!(!run("expected failure", &mut Command::new("false"), jobs, None));
        assert!(!run("expected signal", Command::new("sh").args(["-c", "kill -9 $$"]), jobs, None));
    }
}
