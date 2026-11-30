//! Every paged read of `work` and `merges` against a naive reference (the promise is
//! `work::Page`'s): random records, read a page at a time with random page sizes while
//! random writes land between the pages, each page checked against what a plain query of
//! the tables says at that moment. Deterministic: a small generator of its own, fixed seeds.
//!
//! What is checked, for every reading: a row is returned at most once; a row present (and
//! visible to the reader, at the same place) for the whole reading is returned exactly once;
//! every row returned is visible at the moment its page is read, and a page is in the
//! reference's order; a page holds at most its limit; a continuation is given exactly when
//! a further page, read at once, returns a row.

mod node;

use std::collections::HashMap;
use std::fmt::Debug;

use node::world::*;
use workriver::ids::{IntentId, LineId, MergeRequestId, TaskId};
use workriver::merges::{self, QueueAt};
use workriver::work::{self, Delivery, Kind, Level, NewFinding, NewTask, Page, EACH_IN_A_LIST};
use workriver_store::rusqlite::{self, params};
use workriver_unit::Backend;

/// SplitMix64: enough randomness for the shapes, and the same shapes for the same seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// 0..n
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Clone>(&mut self, v: &[T]) -> Option<T> {
        (!v.is_empty()).then(|| v[self.below(v.len())].clone())
    }
}

/// The rows the reader may see now, in the order the read promises: (id, key). A row whose
/// key changes during a reading has moved.
type Reference<'a> = dyn Fn() -> Vec<(String, String)> + 'a;

/// A paged read: from a position (none: the start), at most a limit.
type Read<'a, T, K> = dyn Fn(Option<&K>, u32) -> Page<T, K> + 'a;

/// One reading from the start to the end, writes landing between its pages.
fn reading<T, K: Clone + Debug>(
    rng: &mut Rng,
    what: &str,
    first_limit: Option<u32>,
    reference: &Reference<'_>,
    read: &Read<'_, T, K>,
    id_of: &dyn Fn(&T) -> String,
    write: &mut dyn FnMut(&mut Rng),
) {
    let mut seen: Vec<HashMap<String, String>> = Vec::new();
    let mut returned: HashMap<String, usize> = HashMap::new();
    let mut at: Option<K> = None;
    let mut pages = 0;
    loop {
        pages += 1;
        assert!(pages < 5_000, "{what}: the reading does not end");
        let now = reference();
        seen.push(now.iter().cloned().collect());
        let place: HashMap<&str, usize> = now.iter().enumerate().map(|(i, (id, _))| (id.as_str(), i)).collect();
        let limit = match (pages, first_limit) {
            (1, Some(l)) => l,
            _ => 1 + rng.below(7) as u32,
        };
        let page = read(at.as_ref(), limit);
        assert!(page.items.len() <= limit as usize, "{what}: {} rows for a limit of {limit}", page.items.len());
        let mut last = None;
        for item in &page.items {
            let id = id_of(item);
            let Some(&p) = place.get(id.as_str()) else { panic!("{what}: page {pages} returned {id}, which the reader does not see now") };
            assert!(last.is_none_or(|l| l < p), "{what}: page {pages} is out of the reference's order at {id}");
            last = Some(p);
            *returned.entry(id).or_default() += 1;
        }
        let Some(next) = page.next else { break };
        let probe = read(Some(&next), 1);
        assert!(!probe.items.is_empty(), "{what}: page {pages} gave a continuation {next:?}, but the page after it is empty");
        at = Some(next);
        for _ in 0..rng.below(4) {
            write(rng);
            // After each write: a row that moves and moves back between two pages has moved.
            seen.push(reference().into_iter().collect());
        }
    }
    seen.push(reference().into_iter().collect());
    for (id, n) in &returned {
        assert_eq!(*n, 1, "{what}: {id} returned {n} times");
    }
    let first = &seen[0];
    for (id, key) in first {
        if seen.iter().all(|s| s.get(id) == Some(key)) {
            assert!(returned.contains_key(id), "{what}: {id} was there, unmoved, for the whole reading and was not returned");
        }
    }
}

/// The reference: a plain query of the tables in one view, its rows as (id, key) texts.
fn query(w: &World, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Vec<(String, String)> {
    w.n.b
        .read(|v| {
            let mut st = v.conn().prepare(sql).map_err(workriver_store::fault)?;
            let rows = st.query_map(args, |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(workriver_store::fault)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(workriver_store::fault)
        })
        .unwrap()
}

const SEEDS: u64 = 40;

#[test]
fn r4_a_projects_intents_in_rank_order() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let made = std::cell::RefCell::new(Vec::<IntentId>::new());
        let mut write = |rng: &mut Rng| {
            if rng.chance(40) || made.borrow().is_empty() {
                made.borrow_mut().push(w.intent("i"));
            } else {
                let id = rng.pick(&made.borrow()).unwrap();
                w.work().rank_intent(&w.mc, &id, rng.below(5) as i64).unwrap();
            }
        };
        for _ in 0..rng.below(25) {
            write(&mut rng);
        }
        let p = w.project.clone();
        let reference = || query(&w, "SELECT id, rank || '/' || no FROM intent WHERE project_id = ?1 ORDER BY rank, no, id", &[&p.as_str()]);
        let read = |at: Option<&work::IntentAt>, limit| w.n.b.read(|v| work::intents(w.n.b, v, &w.mc, &w.project, at, limit)).unwrap();
        reading(&mut rng, &format!("R4 seed {seed}"), None, &reference, &read, &|i: &work::Intent| i.id.to_string(), &mut write);
    }
}

#[test]
fn r6_an_intents_lines() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let t = w.team("t");
        let made = std::cell::RefCell::new(Vec::<LineId>::new());
        let mut write = |rng: &mut Rng| {
            if rng.chance(60) || made.borrow().is_empty() {
                made.borrow_mut().push(w.line(&t, None));
            } else {
                let l = rng.pick(&made.borrow()).unwrap();
                let _ = w.work().close_line(&t.tl, &l, "h");
            }
        };
        for _ in 0..rng.below(25) {
            write(&mut rng);
        }
        let i = t.intent.clone();
        let reference = || query(&w, "SELECT id, no || '' FROM line WHERE intent_id = ?1 ORDER BY no, id", &[&i.as_str()]);
        let read = |at: Option<&work::LineAt>, limit| w.n.b.read(|v| work::lines(w.n.b, v, &t.tl, &t.intent, at, limit)).unwrap();
        reading(&mut rng, &format!("R6 seed {seed}"), None, &reference, &read, &|l: &work::LineView| l.line.id.to_string(), &mut write);
    }
}

#[test]
fn r7_an_intents_tasks_as_each_reader_sees_them() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let t = w.team("t");
        let (reviewer, rc) = w.worker(&t, &model("codex", None));
        let made = std::cell::RefCell::new(Vec::<TaskId>::new());
        let mut write = |rng: &mut Rng| {
            if rng.chance(60) || made.borrow().is_empty() {
                let kind = [Kind::Implement, Kind::Research, Kind::Gate][rng.below(3)];
                made.borrow_mut().push(w.task(&t, kind, None));
            } else {
                let task = rng.pick(&made.borrow()).unwrap();
                if w.work().start_task(&t.tl, &task).is_ok() {
                    w.work().deliver(&t.tl, &task, &note("done")).unwrap();
                }
            }
        };
        for _ in 0..rng.below(25) {
            write(&mut rng);
        }
        // The reader: the user, a worker, or a blind reviewer (who sees its blind task alone).
        let who = rng.below(3);
        let blind = (who == 2).then(|| {
            let b = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "blind") }).unwrap();
            w.work().assign(&t.tl, &b, &reviewer.id).unwrap();
            b
        });
        let reader = match who {
            0 => w.user.clone(),
            _ => rc.clone(),
        };
        let i = t.intent.clone();
        let reference = || match &blind {
            Some(b) => query(&w, "SELECT id, no || '' FROM task WHERE id = ?1", &[&b.as_str()]),
            None => query(&w, "SELECT id, no || '' FROM task WHERE intent_id = ?1 ORDER BY no, id", &[&i.as_str()]),
        };
        let read = |at: Option<&work::TaskAt>, limit| w.n.b.read(|v| work::tasks(w.n.b, v, w.n.stand, &reader, &t.intent, at, limit)).unwrap();
        reading(&mut rng, &format!("R7 tasks seed {seed} reader {who}"), None, &reference, &read, &|d: &work::TaskDetail| d.task.id.to_string(), &mut write);
    }
}

/// A task's evidence, notes and findings: the first page as the task's detail carries it,
/// or from the start of their own pager; read by the teamlead, the user, or the task's
/// blind reviewer, who sees only the evidence it wrote and no notes.
#[test]
fn r7_a_tasks_evidence_notes_and_findings() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let t = w.team("t");
        let (reviewer, rc) = w.worker(&t, &model("codex", None));
        let blind = rng.chance(50);
        let task = w.work().add_task(&t.tl, &t.intent, &NewTask { blind, ..new_task(Kind::Review, "under review") }).unwrap();
        w.work().assign(&t.tl, &task, &reviewer.id).unwrap();
        w.work().start_task(&rc, &task).unwrap();
        // Findings come with a review's delivery: another review, delivered with many.
        let (other, oc) = w.worker(&t, &model("codex", None));
        let found = w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Review, "found")).unwrap();
        w.work().assign(&t.tl, &found, &other.id).unwrap();
        w.work().start_task(&oc, &found).unwrap();
        let findings = (0..rng.below(120)).map(|n| NewFinding { level: Level::P3, text: format!("f{n}") }).collect();
        w.work().deliver(&oc, &found, &Delivery { note: "n".into(), findings, reviewed_sha: Some("c".into()) }).unwrap();
        let mut write = |rng: &mut Rng| {
            let by = if rng.chance(50) { &t.tl } else { &rc };
            if rng.chance(50) {
                w.work().add_evidence(by, &task, "check", "ok").unwrap();
            } else {
                w.work().add_note(by, &task, "a note").unwrap();
            }
        };
        for _ in 0..rng.below(120) {
            write(&mut rng);
        }
        let who = rng.below(3);
        let (reader, reader_is_blind) = match who {
            0 => (t.tl.clone(), false),
            1 => (w.user.clone(), false),
            _ => (rc.clone(), blind),
        };
        let r = reviewer.id.clone();
        let first = rng.chance(50).then_some(EACH_IN_A_LIST);
        let detail = |at_none: bool| at_none && first.is_some();
        let tid = task.clone();
        let fid = found.clone();
        let what = |k: &str| format!("R7 {k} seed {seed} reader {who} blind {blind} from detail {}", first.is_some());

        let reference = || match reader_is_blind {
            true => query(&w, "SELECT id, '' FROM evidence WHERE task_id = ?1 AND agent_id = ?2 ORDER BY id", &[&tid.as_str(), &r.as_str()]),
            false => query(&w, "SELECT id, '' FROM evidence WHERE task_id = ?1 ORDER BY id", &[&tid.as_str()]),
        };
        let read = |at: Option<&workriver::ids::EvidenceId>, limit| match detail(at.is_none()) {
            true => w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &reader, &task)).unwrap().evidence,
            false => w.n.b.read(|v| work::evidence(w.n.b, v, &reader, &task, at, limit)).unwrap(),
        };
        reading(&mut rng, &what("evidence"), first, &reference, &read, &|e: &work::Evidence| e.id.to_string(), &mut write);

        let reference = || match reader_is_blind {
            true => Vec::new(),
            false => query(&w, "SELECT id, '' FROM note WHERE task_id = ?1 ORDER BY id", &[&tid.as_str()]),
        };
        let read = |at: Option<&workriver::ids::NoteId>, limit| match detail(at.is_none()) {
            true => w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &reader, &task)).unwrap().notes,
            false => w.n.b.read(|v| work::notes(w.n.b, v, &reader, &task, at, limit)).unwrap(),
        };
        reading(&mut rng, &what("notes"), first, &reference, &read, &|n: &work::Note| n.id.to_string(), &mut write);

        // The delivered review's findings, read by someone who may read that task.
        if reader_is_blind {
            continue;
        }
        let reference = || query(&w, "SELECT id, no || '' FROM finding WHERE task_id = ?1 ORDER BY no, id", &[&fid.as_str()]);
        let read = |at: Option<&work::FindingAt>, limit| match detail(at.is_none()) {
            true => w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &reader, &found)).unwrap().findings,
            false => w.n.b.read(|v| work::findings(w.n.b, v, &reader, &found, at, limit)).unwrap(),
        };
        reading(&mut rng, &what("findings"), first, &reference, &read, &|f: &work::Finding| f.id.to_string(), &mut write);
    }
}

/// The intents of the merge tests: each a working team with a closed line in the remote
/// repository, ready for requests.
struct Merging {
    teams: Vec<(Team, LineId)>,
    requests: Vec<(usize, MergeRequestId)>,
    /// Those the manager has queued.
    queued: Vec<MergeRequestId>,
}

impl Merging {
    fn new(w: &World, rng: &mut Rng) -> Merging {
        let teams = (0..1 + rng.below(4))
            .map(|n| {
                let t = w.team(&format!("t{n}"));
                w.work().rank_intent(&w.mc, &t.intent, rng.below(3) as i64).unwrap();
                let line = w.line(&t, Some(&w.remote));
                w.work().close_line(&t.tl, &line, "h").unwrap();
                (t, line)
            })
            .collect();
        Merging { teams, requests: Vec::new(), queued: Vec::new() }
    }

    /// One write of the team or of the manager: a new request, queuing one not queued yet,
    /// sending one back, a turn, a withdrawal, a new rank for an intent.
    fn write(&mut self, w: &World, rng: &mut Rng) {
        let pick = rng.pick(&self.requests);
        let unqueued: Vec<MergeRequestId> = self.requests.iter().map(|(_, r)| r.clone()).filter(|r| !self.queued.contains(r)).collect();
        match (rng.below(7), pick) {
            (0..=1, _) | (_, None) => {
                let k = rng.below(self.teams.len());
                let (t, line) = &self.teams[k];
                self.requests.push((k, w.merges().request(&t.tl, line, "b", "c").unwrap()));
            }
            (2..=3, Some(_)) => {
                if let Some(r) = rng.pick(&unqueued)
                    && w.merges().queue(&w.mc, &r).is_ok()
                {
                    self.queued.push(r);
                }
            }
            (4, Some((_, r))) => {
                let _ = w.merges().send_back(&w.mc, &r, "take the trunk in");
            }
            (5, Some((k, r))) => {
                if rng.chance(50) {
                    let _ = w.merges().turn(&w.mc, &r);
                } else {
                    let _ = w.merges().withdraw(&self.teams[k].0.tl, &r);
                }
            }
            (_, Some(_)) => {
                let (t, _) = &self.teams[rng.below(self.teams.len())];
                w.work().rank_intent(&w.mc, &t.intent, rng.below(3) as i64).unwrap();
            }
        }
    }
}

#[test]
fn r9_the_projects_queue_and_its_tail() {
    for seed in 0..SEEDS * 2 {
        let mut rng = Rng(seed);
        let w = World::new();
        let m = std::cell::RefCell::new(Merging::new(&w, &mut rng));
        for _ in 0..rng.below(30) {
            m.borrow_mut().write(&w, &mut rng);
        }
        let p = w.project.clone();
        // The queue by number, then the tail by its intent's place and as made; a request
        // queued, or one whose intent's rank changed, has moved.
        let reference = || {
            let mut queued = query(
                &w,
                "SELECT r.id, 'q/' || m.queue_no FROM merge m JOIN merge_request r ON r.id = m.request_id WHERE m.project_id = ?1 ORDER BY m.queue_no, m.request_id",
                &[&p.as_str()],
            );
            queued.extend(query(
                &w,
                "SELECT r.id, 't/' || i.rank FROM merge_request r JOIN intent i ON i.id = r.intent_id
                 WHERE i.project_id = ?1 AND NOT EXISTS (SELECT 1 FROM merge m WHERE m.request_id = r.id) ORDER BY i.rank, i.no, i.id, r.id",
                &[&p.as_str()],
            ));
            queued
        };
        let read = |at: Option<&QueueAt>, limit| w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at, limit)).unwrap();
        let mut write = |rng: &mut Rng| m.borrow_mut().write(&w, rng);
        reading(&mut rng, &format!("R9 queue seed {seed}"), None, &reference, &read, &|v: &merges::MergeView| v.request.id.to_string(), &mut write);
    }
}

#[test]
fn r9_an_intents_requests() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let m = std::cell::RefCell::new(Merging::new(&w, &mut rng));
        for _ in 0..rng.below(14) {
            m.borrow_mut().write(&w, &mut rng);
        }
        let (i, tl) = {
            let m = m.borrow();
            (m.teams[0].0.intent.clone(), m.teams[0].0.tl.clone())
        };
        let reference = || query(&w, "SELECT id, '' FROM merge_request WHERE intent_id = ?1 ORDER BY id", &[&i.as_str()]);
        let read = |at: Option<&MergeRequestId>, limit| w.n.b.read(|v| merges::of_intent(w.n.b, v, &tl, &i, at, limit)).unwrap();
        let mut write = |rng: &mut Rng| m.borrow_mut().write(&w, rng);
        reading(&mut rng, &format!("R9 of an intent seed {seed}"), None, &reference, &read, &|v: &merges::MergeView| v.request.id.to_string(), &mut write);
    }
}

#[test]
fn r9_a_requests_implementations() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let t = w.team("t");
        let line = w.line(&t, Some(&w.remote));
        w.work().close_line(&t.tl, &line, "h").unwrap();
        let request = w.merges().request(&t.tl, &line, "b", "c").unwrap();
        let mut write = |rng: &mut Rng| {
            let kind = [Kind::Implement, Kind::Research, Kind::Review][rng.below(3)];
            w.task(&t, kind, Some(&line));
        };
        for _ in 0..rng.below(25) {
            write(&mut rng);
        }
        let l = line.clone();
        let reference = || query(&w, "SELECT id, no || '' FROM task WHERE line_id = ?1 AND kind = 'implement' ORDER BY no, id", &[&l.as_str()]);
        let read = |at: Option<&work::TaskAt>, limit| w.n.b.read(|v| merges::implementations(w.n.b, v, &w.mc, &request, at, limit)).unwrap();
        reading(&mut rng, &format!("R9 implementations seed {seed}"), None, &reference, &read, &|r: &merges::Ran| r.task.to_string(), &mut write);
    }
}

// --- each page seeks: the work of a deep page does not grow with what came before it ---

/// How many SQLite virtual machine steps `f` takes on the view's connection.
fn steps<T>(w: &World, f: impl Fn(&workriver_store::View<'_>) -> T) -> (T, u64) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    unsafe extern "C" fn tick(_: *mut std::ffi::c_void) -> std::ffi::c_int {
        COUNT.fetch_add(1, Ordering::Relaxed);
        0
    }
    w.n.b
        .read(|v| {
            let db = unsafe { v.conn().handle() };
            COUNT.store(0, Ordering::Relaxed);
            unsafe { rusqlite::ffi::sqlite3_progress_handler(db, 1, Some(tick), std::ptr::null_mut()) };
            let out = f(v);
            unsafe { rusqlite::ffi::sqlite3_progress_handler(db, 0, None, std::ptr::null_mut()) };
            Ok::<_, workriver_unit::Fault>((out, COUNT.load(Ordering::Relaxed)))
        })
        .unwrap()
}

/// `n` merge requests for successive commits of one closed line, none queued, written
/// straight into the store; the commands would write the same rows a unit each.
fn bulk_requests(w: &World, t: &Team, line: &LineId, n: usize) {
    let conn = w.n.raw();
    conn.execute_batch("BEGIN").unwrap();
    for k in 0..n {
        conn.execute(
            "INSERT INTO merge_request(id, owner, created_at, updated_at, line_id, intent_id, repository_id, branch, head_sha, state)
             VALUES (?1, ?2, '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z', ?3, ?4, ?5, 'b', ?6, 'requested')",
            params![MergeRequestId::new().as_str(), w.n.me.as_str(), line.as_str(), t.intent.as_str(), w.remote.as_str(), format!("c{k}")],
        )
        .unwrap();
    }
    conn.execute_batch("COMMIT").unwrap();
}

/// The steps of the queue's page of one after the second to last request of a tail of `n`
/// in one intent (review P2-3: 319 steps at 20 and 28,039 at 2,000 before).
fn deep_tail_page(n: usize) -> u64 {
    let w = World::new();
    let t = w.team("t");
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "h").unwrap();
    bulk_requests(&w, &t, &line, n);
    last_of(&w, n, |v, at, l| merges::queue(w.n.b, v, &w.mc, &w.project, at, l).unwrap())
}

#[test]
fn a_deep_page_of_the_queues_tail_costs_what_a_shallow_one_does() {
    let (twenty, two_thousand) = (deep_tail_page(20), deep_tail_page(2_000));
    eprintln!("the last page of a tail of 20: {twenty} steps; of 2,000: {two_thousand} steps");
    assert!(two_thousand <= twenty + twenty / 2, "20: {twenty} steps, 2,000: {two_thousand} steps");
}

/// Reads to the second to last of `total` rows in pages, then counts the steps of the page
/// of one after it: the last row, and no continuation.
fn last_of<T, K>(w: &World, total: usize, read: impl Fn(&workriver_store::View<'_>, Option<&K>, u32) -> Page<T, K>) -> u64 {
    let mut at: Option<K> = None;
    let mut read_so_far = 0;
    while read_so_far < total - 1 {
        let limit = (total - 1 - read_so_far).min(200) as u32;
        let page = w.n.b.read(|v| Ok::<_, workriver_unit::Fault>(read(v, at.as_ref(), limit))).unwrap();
        read_so_far += page.items.len();
        at = Some(page.next.expect("a row after this page"));
    }
    let (page, steps) = steps(w, |v| read(v, at.as_ref(), 1));
    assert_eq!((page.items.len(), page.next.is_none()), (1, true));
    steps
}

/// The steps of the last page of each of `work`'s paged reads over `n` rows of its own,
/// written straight into the store.
fn deep_work_pages(n: usize) -> Vec<(&'static str, u64)> {
    let w = World::new();
    let t = w.team("t");
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let task = w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Review, "r")).unwrap();
    w.work().assign(&t.tl, &task, &reviewer.id).unwrap();
    w.work().start_task(&rc, &task).unwrap();
    let line = w.line(&t, Some(&w.remote));
    let thread = w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &t.tl, &task)).unwrap().task.thread_root;
    let conn = w.n.raw();
    conn.execute_batch("BEGIN").unwrap();
    let me = w.n.me.as_str();
    for k in 0..n as i64 {
        conn.execute(
            "INSERT INTO intent(id, owner, created_at, updated_at, project_id, no, title, goal, state, rank, lead_harness, start_try, human_try, ranked_no)
             VALUES (?1, ?2, '', '', ?3, ?4, 'i', 'g', 'draft', 0, 'codex', 0, 0, 0)",
            params![IntentId::new().as_str(), me, w.project.as_str(), 1000 + k],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO line(id, owner, created_at, updated_at, intent_id, no, title, state) VALUES (?1, ?2, '', '', ?3, ?4, 'l', 'open')",
            params![LineId::new().as_str(), me, t.intent.as_str(), 1000 + k],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task(id, owner, created_at, updated_at, intent_id, no, line_id, kind, title, text, state, blind, thread_root)
             VALUES (?1, ?2, '', '', ?3, ?4, ?5, 'implement', 't', 'x', 'todo', 0, ?6)",
            params![TaskId::new().as_str(), me, t.intent.as_str(), 1000 + k, line.as_str(), thread.as_str()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO evidence(id, owner, created_at, task_id, agent_id, command, result) VALUES (?1, ?2, '', ?3, ?4, 'c', 'r')",
            params![workriver::ids::EvidenceId::new().as_str(), me, task.as_str(), t.lead.id.as_str()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO note(id, owner, created_at, intent_id, task_id, agent_id, text) VALUES (?1, ?2, '', ?3, ?4, ?5, 'n')",
            params![workriver::ids::NoteId::new().as_str(), me, t.intent.as_str(), task.as_str(), t.lead.id.as_str()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO finding(id, owner, created_at, updated_at, task_id, no, level, text, state) VALUES (?1, ?2, '', '', ?3, ?4, 'P3', 'f', 'open')",
            params![workriver::ids::FindingId::new().as_str(), me, task.as_str(), k + 1],
        )
        .unwrap();
    }
    conn.execute_batch("COMMIT").unwrap();
    let b = w.n.b;
    // Every count is the n rows written here and those the setting made before them.
    vec![
        ("R4 intents", last_of(&w, n + 1, |v, at, l| work::intents(b, v, &w.mc, &w.project, at, l).unwrap())),
        ("R6 lines", last_of(&w, n + 1, |v, at, l| work::lines(b, v, &t.tl, &t.intent, at, l).unwrap())),
        ("R7 tasks", last_of(&w, n + 1, |v, at, l| work::tasks(b, v, w.n.stand, &t.tl, &t.intent, at, l).unwrap())),
        ("R7 findings", last_of(&w, n, |v, at, l| work::findings(b, v, &t.tl, &task, at, l).unwrap())),
        ("R7 evidence", last_of(&w, n, |v, at, l| work::evidence(b, v, &t.tl, &task, at, l).unwrap())),
        ("R7 notes", last_of(&w, n, |v, at, l| work::notes(b, v, &t.tl, &task, at, l).unwrap())),
        ("R9 implementations", last_of(&w, n, |v, at, l| work::implementations(b, v, &line, at, l).unwrap())),
    ]
}

#[test]
fn a_deep_page_of_every_work_pager_costs_what_a_shallow_one_does() {
    let (twenty, two_thousand) = (deep_work_pages(20), deep_work_pages(2_000));
    for ((name, a), (_, b)) in twenty.iter().zip(&two_thousand) {
        eprintln!("{name}: the last page of 20 rows takes {a} steps; of 2,000, {b}");
        assert!(*b <= a + a / 2, "{name}: 20 rows: {a} steps, 2,000 rows: {b} steps");
    }
}
