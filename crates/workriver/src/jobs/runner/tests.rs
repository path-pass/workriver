//! The jobs' threads: what begins, what is given up, and what a stop leaves. A step is held by
//! [`Runner::at`], so no test waits for one by chance.

use std::sync::mpsc::{self, Receiver, Sender};

use super::*;
use crate::commands::node::store;
use crate::jobs::store::Port;
use crate::jobs::tests::{Bench, tree};
use crate::jobs::{By, JobState, O};
use crate::store::Sqlite;
use workriver_unit::Backend;

fn runner(b: &Bench) -> &'static Runner<Sqlite> {
    let place = Place { data: Box::leak(b.n.data.clone().into_boxed_path()), me: Box::leak(Box::new(b.n.me.clone())) };
    Box::leak(Box::new(Runner::new(b.n.b, place)))
}

/// Looks until `f` holds.
fn until(r: &'static Runner<Sqlite>, looks: &mut Looks, what: &str, f: impl Fn(&Looks) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        r.look(looks).unwrap();
        if f(looks) {
            return;
        }
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The steps a run was asked for, and the means to hold it at the one that `at` names: told when
/// it is there, and let go by a word, or by the end of the test.
struct Hold {
    steps: Arc<Mutex<Vec<String>>>,
    there: Receiver<()>,
    go: Sender<()>,
}

fn hold(r: &'static Runner<Sqlite>, at: &'static str) -> Hold {
    let steps = Arc::new(Mutex::new(Vec::new()));
    let ((reached, there), (go, goes)) = (mpsc::channel(), mpsc::channel());
    let (seen, goes, held) = (steps.clone(), Mutex::new(goes), AtomicBool::new(false));
    let hook = move |step: Step<'_>| {
        let step = format!("{step:?}");
        let here = step.starts_with(at);
        seen.lock().unwrap().push(step);
        // The first time alone: the runs after it pass.
        if here && !held.swap(true, Ordering::SeqCst) {
            reached.send(()).unwrap();
            let _ = goes.lock().unwrap().recv();
        }
    };
    assert!(r.at.set(Box::new(hook)).is_ok());
    Hold { steps, there, go }
}

fn is_done(s: &RunState) -> bool {
    matches!(s, RunState::Done(_))
}

/// The bell wakes the thread of the times once, and the next look may be a minute away: what the
/// work came to has to be there before it rings.
#[test]
fn an_end_is_there_when_the_bell_rings_for_it() {
    let b = Bench::new();
    b.set_up(14);
    b.run_now().unwrap();
    let r = runner(&b);
    // While this is held the bell cannot ring, and the work's thread stands at it.
    let bell = r.wake.lock().unwrap();
    until(r, &mut Looks::default(), "the end is written before the bell", |_| is_done(&b.states()[0]));
    drop(bell);
}

#[test]
fn a_run_begins_when_it_is_due_or_ordered_and_says_what_it_did() {
    let b = Bench::new();
    b.set_up(14);
    b.post(&["one"], b"one");
    store::backup_due(&b.n.raw(), "2026-01-01T03:30:00.000000Z", "UTC");
    let r = runner(&b);
    r.start().unwrap();
    let ended = |n: usize| {
        let end = Instant::now() + Duration::from_secs(30);
        while b.runs().len() < n || b.runs().iter().any(|r| !r.state.ended()) {
            assert!(Instant::now() < end, "{:?}", b.runs());
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    ended(1);
    // Of all the days that passed there is one run, and its next is to come.
    let run = b.runs().remove(0);
    let RunState::Done(counts) = &run.state else { panic!("{run:?}") };
    assert_eq!((counts.copies, counts.attachments, counts.written, run.by), (1, 1, 1, By::Time));
    assert!(tree(&b.root()).contains_key(&format!("database/{}", counts.copy)));
    assert!(b.job().next_at.unwrap() > ids::now());
    // The press wakes the thread: it would sleep for a minute.
    b.run_now().unwrap();
    ended(2);
    assert!(is_done(&b.states()[0]), "{:?}", b.runs());
    // So does the end of the service.
    let begun = Instant::now();
    r.stop();
    assert!(begun.elapsed() < Duration::from_secs(30));
    b.run_now().unwrap();
    assert_eq!(b.states()[0], RunState::Waiting, "nothing begins any more");
}

#[test]
fn one_that_hangs_is_given_up_and_holds_the_next_until_it_is_back() {
    let b = Bench::new();
    b.set_up(14);
    b.post(&["one"], b"one");
    let r = runner(&b);
    let (told, tells) = mpsc::channel();
    let told = Mutex::new(told);
    assert!(r.changed.set(Box::new(move || told.lock().unwrap().send(()).unwrap())).is_ok());
    let held = hold(r, "Name(");
    let mut looks = Looks::default();
    b.run_now().unwrap();
    r.look(&mut looks).unwrap();
    held.there.recv().unwrap();
    r.look(&mut looks).unwrap();
    assert_eq!((r.hung(), b.states()), (false, vec![RunState::Running]));
    // Ten minutes later it has still read and written nothing.
    looks.work.as_mut().unwrap().since = Instant::now().checked_sub(HANGS).unwrap();
    r.look(&mut looks).unwrap();
    assert!(r.hung());
    assert_eq!(b.states(), [RunState::Failed(Failed::NoProgress)]);
    assert_eq!(tells.try_iter().count(), 1, "the page is told");

    // The next one waits for it, however often it is looked at.
    b.run_now().unwrap();
    for _ in 0..3 {
        r.look(&mut looks).unwrap();
    }
    assert_eq!(b.states(), [RunState::Waiting, RunState::Failed(Failed::NoProgress)]);
    let (folder, steps) = (tree(&b.folder), held.steps.lock().unwrap().len());

    // It is back, finds that the run is not its own any more, and changes nothing.
    held.go.send(()).unwrap();
    let (bell, late) = r.bell.wait_timeout_while(r.wake.lock().unwrap(), Duration::from_secs(30), |w| !w.woken).unwrap();
    assert!(!late.timed_out());
    drop(bell);
    assert_eq!(tree(&b.folder), folder);
    assert!(held.steps.lock().unwrap()[steps..].iter().all(|s| s.starts_with("Leftover(")), "it asked for its own leftover alone");
    until(r, &mut looks, "the next is done", |_| is_done(&b.states()[0]));
    assert!(!r.hung());
    assert_eq!(b.states()[1], RunState::Failed(Failed::NoProgress), "what comes later changes nothing");
    assert!(tells.try_iter().count() >= 1);
    assert!(!tree(&b.root()).keys().any(|name| name.ends_with(".part")));
}

#[test]
fn a_kill_leaves_the_run_to_the_next_start_and_a_second_one_to_its_time() {
    let b = Bench::new();
    b.set_up(14);
    b.run_now().unwrap();
    // Each is held in the middle of its run while the next start finds what it left.
    let held: Vec<Hold> = (1..=2)
        .map(|n| {
            let r = runner(&b);
            let held = hold(r, "Name(");
            r.look(&mut Looks::default()).unwrap();
            held.there.recv().unwrap();
            assert_eq!((b.runs().len(), &b.states()[0]), (n, &RunState::Running));
            held
        })
        .collect();
    // A copy in the data directory, as a kill before it was whole leaves it.
    std::fs::write(b.n.data.join("backup.part"), "x").unwrap();
    let r = runner(&b);
    let mut looks = Looks::default();
    r.look(&mut looks).unwrap();
    let stopped = RunState::Failed(Failed::Stopped);
    assert_eq!(b.states(), [stopped.clone(), stopped]);
    assert!(looks.work.is_none() && !b.n.data.join("backup.part").exists());
    b.run_now().unwrap();
    until(r, &mut looks, "the one by hand is done", |_| is_done(&b.states()[0]));
    drop(held);
}

#[test]
fn a_panic_ends_the_run_and_not_the_thread() {
    let b = Bench::new();
    b.set_up(14);
    b.run_now().unwrap();
    let r = runner(&b);
    assert!(r.at.set(Box::new(|step| assert_ne!(step, Step::Copied, "made by the test"))).is_ok());
    let mut looks = Looks::default();
    until(r, &mut looks, "it has ended", |_| b.states()[0].ended());
    assert_eq!(b.states(), [RunState::Failed(Failed::Copy { error: "Panic".into() })]);
    assert!(!b.n.data.join("backup.part").exists());
}

#[test]
fn a_run_ended_in_the_records_stops_before_its_next_step() {
    let b = Bench::new();
    b.set_up(14);
    b.post(&["one"], b"one");
    b.run_now().unwrap();
    let r = runner(&b);
    let held = hold(r, "Begin(");
    let mut looks = Looks::default();
    r.look(&mut looks).unwrap();
    held.there.recv().unwrap();
    let run = b.runs().remove(0);
    b.n.b.write(|u| b.n.b.update_run(O, u, &Run { state: RunState::Failed(Failed::Stopped), ended_at: Some(ids::now()), ..run.clone() })).unwrap();
    let folder = tree(&b.folder);
    held.go.send(()).unwrap();
    until(r, &mut looks, "it is back", |l| l.work.is_none());
    assert_eq!((tree(&b.folder), b.states()), (folder, vec![RunState::Failed(Failed::Stopped)]));
    assert_eq!(b.job().state, JobState::Active);
}

/// Work is stopped by the proof of an older database (machines.md 7.3): the page says so, the
/// user's press is refused for that reason, and no run begins until it is over.
#[test]
fn no_run_begins_while_work_is_stopped() {
    let b = Bench::new();
    b.set_up(14);
    crate::projects::local_machine(b.n.b, &b.n.me, "here").unwrap();
    b.run_now().unwrap();
    let r = runner(&b);
    let mut looks = Looks { settled: true, ..Looks::default() };
    b.n.b.write(|u| {
        let m = crate::projects::machine(b.n.b, Sqlite::view(u), &b.n.me)?.unwrap();
        Ok::<_, Fault>(crate::access::ahead(b.n.b, u, &m, "older.start", "ahead".into()))
    }).unwrap();
    let fault = r.look(&mut looks).unwrap_err();
    assert_eq!(fault.reason().map(|why| why.code()), Some("older.start"));
    assert_eq!((b.states(), looks.work.is_none()), (vec![RunState::Waiting], true));
    assert_eq!(crate::jobs::tests::code(b.order(crate::jobs::Order::Pause)), "older.start");
}
