//! Every paged read of `work` and `merges` against a reference that models the promise
//! (`work::Page`): random records, read a page at a time with random page sizes while
//! random writes land between the pages. Deterministic: a small generator of its own, fixed
//! seeds.
//!
//! The reference does not ask the implementation anything. Before each page it reads the
//! tables whole, keeps the rows the reader may see now, builds each row's key in the read's
//! order and sorts them itself; from the position of the page before (the last row's key)
//! and the reading's own record of which intents were made or ranked anew since it began
//! (the epoch's exclusions, followed by comparing every intent's rank after each write) it
//! computes the exact page: its rows, in order, at most the limit; the continuation, the
//! key of its last row with the epoch the reading began with; and that there is more
//! exactly when a visible row remains after it. Each page read is compared with that, rows,
//! order and continuation alike. The reader may be a blind worker, which sees its blind task
//! alone for its whole life, its own delivery between pages included. On top, for
//! every reading: no row came twice, and a row there at the same key for the whole reading
//! came exactly once.
//!
//! What it catches, each fault seeded alone into the head and the paging tests run (the
//! sources restored after):
//!
//! | Fault seeded | Red in (first failing reading of each test) |
//! |---|---|
//! | Off by one at the continuation: a task page goes on with `(no, id) >= (?, ?)` | R7 tasks seed 2: page 2 is not the page the promise gives |
//! | The continuation from the wrong row: `Page::cut` keeps the first row's key | R4 seed 0, R6 seed 1, R7 tasks seed 2, R7 evidence seed 0, R9 queue seed 2, R9 implementations seed 2: the continuation |
//! | The epoch ignored: the intents' page drops `ranked_no <= ?` | R4 seed 2, R9 queue seed 7: a page with an intent the epoch leaves out |
//! | A new intent made with `ranked` 0, so the epoch never leaves it out | R4 seed 2: a page with an intent made during the reading |
//! | More on an empty remainder: `Page::cut` sets the continuation when exactly `limit` rows were read | all seven randomized tests, e.g. R4 seed 3, R6 seed 5: a continuation where none was due |
//! | The visibility filter after the limit: a blind reader's evidence read for anyone, then filtered | R7 evidence seed 9, blind reader: a page short of rows it sees |
//! | The implementations' continuation one above the task's number | R9 implementations seed 2: the continuation |
//! | An intent's requests newest first | R9 of an intent seed 1: page 1 is not the page the promise gives |
//!
//! A blind reviewer may deliver its review during the readings of its children: it stays blind
//! (permissions.md 2: the same answers before its delivery and after).

mod node;

use std::collections::{HashMap, HashSet};
use std::fmt::Debug;

use node::world::*;
use workriver::ids::{Fresh, IntentId, LineId, MergeRequestId, TaskId};
use workriver::merges::{self, QueueAt};
use workriver::work::{self, Delivery, Kind, Level, NewFinding, NewTask, Page, EACH_IN_A_LIST};
use workriver_store::rusqlite::{self, params, types::ValueRef};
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

/// One part of a key: a number or a text (an id), compared as SQLite compares them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Atom {
    N(i64),
    T(String),
}

use Atom::{N, T};

type Key = Vec<Atom>;

/// A row the reader may see now: its id, its key in the read's order, and the intent whose
/// rank places it, when one does (the epoch may leave it out).
#[derive(Clone, Debug)]
struct Row {
    id: String,
    key: Key,
    ranked_by: Option<String>,
}

/// A continuation as the reference understands it: the key it goes on after, and the
/// epoch the reading carries (rank-ordered reads only).
#[derive(Clone, Debug, PartialEq, Eq)]
struct At {
    key: Key,
    epoch: Option<i64>,
}

/// The rows the reader may see now, in any order.
type Reference<'a> = dyn Fn() -> Vec<Row> + 'a;

/// A paged read: from a position (none: the start), at most a limit.
type Read<'a, T, K> = dyn Fn(Option<&K>, u32) -> Page<T, K> + 'a;

/// What a reading needs to know of the intents' ranks, for a read in rank order: the world
/// whose project it reads.
struct Ranked<'a>(&'a World);

impl Ranked<'_> {
    /// Every intent of the project and its rank now.
    fn ranks(&self) -> HashMap<String, i64> {
        rows(self.0, "SELECT id, rank FROM intent WHERE project_id = ?1", &[&self.0.project.as_str()])
            .into_iter()
            .map(|r| match (&r[0], &r[1]) {
                (T(id), N(rank)) => (id.clone(), *rank),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// The highest rank number there is: what a reading begins with.
    fn epoch(&self) -> i64 {
        match rows(self.0, "SELECT coalesce(max(ranked_no), 0) FROM intent", &[]).remove(0).remove(0) {
            N(n) => n,
            other => panic!("{other:?}"),
        }
    }
}

/// One reading from the start to the end, writes landing between its pages, each page
/// compared with the one the reference computes.
#[allow(clippy::too_many_arguments)]
fn reading<T, K: Clone + Debug>(
    rng: &mut Rng,
    what: &str,
    first_limit: Option<u32>,
    ranked: Option<Ranked<'_>>,
    reference: &Reference<'_>,
    read: &Read<'_, T, K>,
    id_of: &dyn Fn(&T) -> String,
    cursor: &dyn Fn(&K) -> At,
    write: &mut dyn FnMut(&mut Rng),
) {
    let epoch = ranked.as_ref().map(|r| r.epoch());
    let initial = ranked.as_ref().map(|r| r.ranks());
    // The intents made or ranked anew since the reading began: left out of the rest of it.
    let mut fenced: HashSet<String> = HashSet::new();
    let mut seen: Vec<HashMap<String, Key>> = Vec::new();
    let mut returned: HashMap<String, usize> = HashMap::new();
    let mut at: Option<K> = None;
    let mut after: Option<Key> = None;
    let mut pages = 0;
    loop {
        pages += 1;
        assert!(pages < 5_000, "{what}: the reading does not end");
        let mut now = reference();
        now.sort_by(|a, b| a.key.cmp(&b.key));
        seen.push(now.iter().map(|r| (r.id.clone(), r.key.clone())).collect());
        let limit = match (pages, first_limit) {
            (1, Some(l)) => l,
            _ => 1 + rng.below(7) as u32,
        };
        let remaining: Vec<&Row> = now
            .iter()
            .filter(|r| after.as_ref().is_none_or(|a| &r.key > a))
            .filter(|r| r.ranked_by.as_ref().is_none_or(|i| !fenced.contains(i)))
            .collect();
        let want: Vec<String> = remaining.iter().take(limit as usize).map(|r| r.id.clone()).collect();
        let want_next = (remaining.len() > limit as usize).then(|| At { key: remaining[limit as usize - 1].key.clone(), epoch });
        let page = read(at.as_ref(), limit);
        let got: Vec<String> = page.items.iter().map(id_of).collect();
        assert_eq!(got, want, "{what}: page {pages} (limit {limit}) is not the page the promise gives");
        assert_eq!(page.next.as_ref().map(cursor), want_next, "{what}: page {pages} (limit {limit}): its continuation");
        for id in got {
            *returned.entry(id).or_default() += 1;
        }
        let Some(next) = page.next else { break };
        after = Some(cursor(&next).key);
        at = Some(next);
        for _ in 0..rng.below(4) {
            write(rng);
            // After each write: a row that moves and moves back between two pages has moved.
            seen.push(reference().into_iter().map(|r| (r.id, r.key)).collect());
            if let (Some(r), Some(initial)) = (&ranked, &initial) {
                for (id, rank) in r.ranks() {
                    if initial.get(&id) != Some(&rank) {
                        fenced.insert(id);
                    }
                }
            }
        }
    }
    seen.push(reference().into_iter().map(|r| (r.id, r.key)).collect());
    for (id, n) in &returned {
        assert_eq!(*n, 1, "{what}: {id} returned {n} times");
    }
    for (id, key) in &seen[0] {
        if seen.iter().all(|s| s.get(id) == Some(key)) {
            assert!(returned.contains_key(id), "{what}: {id} was there, unmoved, for the whole reading and was not returned");
        }
    }
}

/// The tables as they are, in one view: each row's columns as atoms.
fn rows(w: &World, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Vec<Vec<Atom>> {
    w.n.b
        .read(|v| {
            let mut st = v.conn().prepare(sql).map_err(workriver_store::fault)?;
            let n = st.column_count();
            let rows = st
                .query_map(args, |r| {
                    (0..n)
                        .map(|i| {
                            Ok(match r.get_ref(i)? {
                                ValueRef::Integer(x) => N(x),
                                ValueRef::Text(t) => T(String::from_utf8_lossy(t).into_owned()),
                                other => panic!("{other:?}"),
                            })
                        })
                        .collect::<rusqlite::Result<Vec<Atom>>>()
                })
                .map_err(workriver_store::fault)?;
            rows.collect::<rusqlite::Result<Vec<_>>>().map_err(workriver_store::fault)
        })
        .unwrap()
}

/// Rows whose first column is the id and whose other columns are the key.
fn keyed(w: &World, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Vec<Row> {
    rows(w, sql, args)
        .into_iter()
        .map(|mut r| {
            let T(id) = r.remove(0) else { panic!("an id") };
            Row { id, key: r, ranked_by: None }
        })
        .collect()
}

/// The key of a row placed by number, then id.
fn by_no(no: i64, id: &impl ToString) -> At {
    At { key: vec![N(no), T(id.to_string())], epoch: None }
}

fn by_id(id: &impl ToString) -> At {
    At { key: vec![T(id.to_string())], epoch: None }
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
        let reference = || {
            let mut rows = keyed(&w, "SELECT id, rank, no, id FROM intent WHERE project_id = ?1", &[&p.as_str()]);
            for r in &mut rows {
                r.ranked_by = Some(r.id.clone());
            }
            rows
        };
        let read = |at: Option<&work::IntentAt>, limit| w.n.b.read(|v| work::intents(w.n.b, v, &w.mc, &w.project, at, limit)).unwrap();
        let cursor = |a: &work::IntentAt| At { key: vec![N(a.rank), N(a.no), T(a.id.to_string())], epoch: Some(a.epoch) };
        reading(&mut rng, &format!("R4 seed {seed}"), None, Some(Ranked(&w)), &reference, &read, &|i: &work::Intent| i.id.to_string(), &cursor, &mut write);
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
        let reference = || keyed(&w, "SELECT id, no, id FROM line WHERE intent_id = ?1", &[&i.as_str()]);
        let read = |at: Option<&work::LineAt>, limit| w.n.b.read(|v| work::lines(w.n.b, v, &t.tl, &t.intent, at, limit)).unwrap();
        let cursor = |(no, id): &work::LineAt| by_no(*no, id);
        reading(&mut rng, &format!("R6 seed {seed}"), None, None, &reference, &read, &|l: &work::Line| l.id.to_string(), &cursor, &mut write);
    }
}

/// The blind review `agent`'s row was made for, if one: it names it for the row's whole life.
fn blind_of(w: &World, agent: &workriver::ids::AgentId) -> Option<String> {
    w.n.facts_of(agent).blind.map(|t| t.to_string())
}

#[test]
fn r7_an_intents_tasks_as_each_reader_sees_them() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let t = w.team("t");
        // The worker: an ordinary one, or one made for a blind review (it sees that task alone,
        // before it delivers it and after).
        let made = std::cell::RefCell::new(Vec::<TaskId>::new());
        let (reviewer, rc) = if rng.chance(50) {
            let b = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "blind") }).unwrap();
            made.borrow_mut().push(b.clone());
            w.blind_worker(&t, &b, &model("codex", None))
        } else {
            w.worker(&t, &model("codex", None))
        };
        let mut write = |rng: &mut Rng| match rng.below(10) {
            0 => {
                made.borrow_mut().push(w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "blind") }).unwrap());
            }
            1 => {
                if let Some(b) = blind_of(&w, &reviewer.id) {
                    let b = TaskId::parse(&b).unwrap();
                    let _ = w.work().start_task(&rc, &b);
                    let _ = w.work().deliver(&rc, &b, &Delivery { reviewed_sha: Some("c".into()), ..note("done") });
                }
            }
            2..=6 => {
                let kind = [Kind::Implement, Kind::Research, Kind::Gate][rng.below(3)];
                made.borrow_mut().push(w.task(&t, kind, None));
            }
            _ => {
                if let Some(task) = rng.pick(&made.borrow())
                    && w.work().start_task(&t.tl, &task).is_ok()
                {
                    let sha = (w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &t.tl, &task)).unwrap().task.kind == Kind::Review).then(|| "c".to_string());
                    w.work().deliver(&t.tl, &task, &Delivery { reviewed_sha: sha, ..note("done") }).unwrap();
                }
            }
        };
        for _ in 0..rng.below(25) {
            write(&mut rng);
        }
        // The reader: the user, or the worker.
        let who = rng.below(2);
        let reader = if who == 0 { w.user.clone() } else { rc.clone() };
        let i = t.intent.clone();
        let reference = || match (who, blind_of(&w, &reviewer.id)) {
            (1, Some(b)) => keyed(&w, "SELECT id, no, id FROM task WHERE id = ?1", &[&b]),
            _ => keyed(&w, "SELECT id, no, id FROM task WHERE intent_id = ?1", &[&i.as_str()]),
        };
        let read = |at: Option<&work::TaskAt>, limit| w.n.b.read(|v| work::tasks(w.n.b, v, w.n.stand, &reader, &t.intent, at, limit)).unwrap();
        let cursor = |(no, id): &work::TaskAt| by_no(*no, id);
        reading(&mut rng, &format!("R7 tasks seed {seed} reader {who}"), None, None, &reference, &read, &|d: &work::TaskDetail| d.task.id.to_string(), &cursor, &mut write);
    }
}

/// A task's evidence, notes and findings: the first page as the task's detail carries it,
/// or from the start of their own pager; read by the teamlead, the user, or the task's
/// reviewer, who when the review is blind sees only the evidence it wrote and no notes,
/// before it delivers and after.
#[test]
fn r7_a_tasks_evidence_notes_and_findings() {
    for seed in 0..SEEDS {
        let mut rng = Rng(seed);
        let w = World::new();
        let t = w.team("t");
        let blind = rng.chance(50);
        let task = w.work().add_task(&t.tl, &t.intent, &NewTask { blind, ..new_task(Kind::Review, "under review") }).unwrap();
        let (reviewer, rc) = if blind {
            w.blind_worker(&t, &task, &model("codex", None))
        } else {
            let (reviewer, rc) = w.worker(&t, &model("codex", None));
            w.work().assign(&t.tl, &task, &reviewer.id).unwrap();
            (reviewer, rc)
        };
        w.work().start_task(&rc, &task).unwrap();
        // Findings come with a review's delivery: another review, delivered with many.
        let (other, oc) = w.worker(&t, &model("codex", None));
        let found = w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Review, "found")).unwrap();
        w.work().assign(&t.tl, &found, &other.id).unwrap();
        w.work().start_task(&oc, &found).unwrap();
        let findings = (0..rng.below(120)).map(|n| NewFinding { level: Level::P3, text: format!("f{n}") }).collect();
        w.work().deliver(&oc, &found, &Delivery { note: "n".into(), findings, reviewed_sha: Some("c".into()) }).unwrap();
        // The reviewer delivers only once the readings run: a blind reviewer stays blind.
        let reading_runs = std::cell::Cell::new(false);
        let mut write = |rng: &mut Rng| {
            let by = if rng.chance(50) { &t.tl } else { &rc };
            match rng.below(40) {
                0 if reading_runs.get() => {
                    let _ = w.work().deliver(&rc, &task, &Delivery { reviewed_sha: Some("c".into()), ..note("done") });
                }
                1..=20 => {
                    w.work().add_evidence(by, &task, "check", "ok").unwrap();
                }
                _ => {
                    w.work().add_note(by, &task, "a note").unwrap();
                }
            }
        };
        for _ in 0..rng.below(120) {
            write(&mut rng);
        }
        reading_runs.set(true);
        let who = rng.below(3);
        let reader = match who {
            0 => t.tl.clone(),
            1 => w.user.clone(),
            _ => rc.clone(),
        };
        let r = reviewer.id.clone();
        let reader_is_blind = || who == 2 && blind_of(&w, &r).is_some();
        let first = rng.chance(50).then_some(EACH_IN_A_LIST);
        let detail = |at_none: bool| at_none && first.is_some();
        let tid = task.clone();
        let fid = found.clone();
        let what = |k: &str| format!("R7 {k} seed {seed} reader {who} blind {blind} from detail {}", first.is_some());
        let cursor = |id: &workriver::ids::EvidenceId| by_id(id);

        let reference = || match reader_is_blind() {
            true => keyed(&w, "SELECT id, id FROM evidence WHERE task_id = ?1 AND agent_id = ?2", &[&tid.as_str(), &r.as_str()]),
            false => keyed(&w, "SELECT id, id FROM evidence WHERE task_id = ?1", &[&tid.as_str()]),
        };
        let read = |at: Option<&workriver::ids::EvidenceId>, limit| match detail(at.is_none()) {
            true => w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &reader, &task)).unwrap().evidence,
            false => w.n.b.read(|v| work::evidence(w.n.b, v, &reader, &task, at, limit)).unwrap(),
        };
        reading(&mut rng, &what("evidence"), first, None, &reference, &read, &|e: &work::Evidence| e.id.to_string(), &cursor, &mut write);

        let reference = || match reader_is_blind() {
            true => Vec::new(),
            false => keyed(&w, "SELECT id, id FROM note WHERE task_id = ?1", &[&tid.as_str()]),
        };
        let read = |at: Option<&workriver::ids::NoteId>, limit| match detail(at.is_none()) {
            true => w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &reader, &task)).unwrap().notes,
            false => w.n.b.read(|v| work::notes(w.n.b, v, &reader, &task, at, limit)).unwrap(),
        };
        let cursor = |id: &workriver::ids::NoteId| by_id(id);
        reading(&mut rng, &what("notes"), first, None, &reference, &read, &|n: &work::Note| n.id.to_string(), &cursor, &mut write);

        // The delivered review's findings, read by someone who may read that task.
        if reader_is_blind() {
            continue;
        }
        let reference = || keyed(&w, "SELECT id, no, id FROM finding WHERE task_id = ?1", &[&fid.as_str()]);
        let read = |at: Option<&work::FindingAt>, limit| match detail(at.is_none()) {
            true => w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &reader, &found)).unwrap().findings,
            false => w.n.b.read(|v| work::findings(w.n.b, v, &reader, &found, at, limit)).unwrap(),
        };
        let cursor = |(no, id): &work::FindingAt| by_no(*no, id);
        reading(&mut rng, &what("findings"), first, None, &reference, &read, &|f: &work::Finding| f.id.to_string(), &cursor, &mut write);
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
        // The queue by number, then request; then the tail by its intent's rank, number and
        // id, then request. Being queued moves a request out of the tail.
        let reference = || {
            let mut all = keyed(&w, "SELECT r.id, 0, m.queue_no, r.id FROM merge m JOIN merge_request r ON r.id = m.request_id WHERE m.project_id = ?1", &[&p.as_str()]);
            for r in rows(
                &w,
                "SELECT r.id, i.rank, i.no, i.id FROM merge_request r JOIN intent i ON i.id = r.intent_id
                 WHERE i.project_id = ?1 AND NOT EXISTS (SELECT 1 FROM merge m WHERE m.request_id = r.id)",
                &[&p.as_str()],
            ) {
                let (T(id), rank, no, T(intent)) = (r[0].clone(), r[1].clone(), r[2].clone(), r[3].clone()) else { panic!("{r:?}") };
                all.push(Row { key: vec![N(1), rank, no, T(intent.clone()), T(id.clone())], id, ranked_by: Some(intent) });
            }
            all
        };
        let read = |at: Option<&QueueAt>, limit| w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at, limit)).unwrap();
        let cursor = |a: &QueueAt| match a {
            QueueAt::Queued { queue_no, request, epoch } => At { key: vec![N(0), N(*queue_no), T(request.to_string())], epoch: Some(*epoch) },
            QueueAt::Tail { rank, intent_no, intent, request, epoch } => At { key: vec![N(1), N(*rank), N(*intent_no), T(intent.to_string()), T(request.to_string())], epoch: Some(*epoch) },
        };
        let mut write = |rng: &mut Rng| m.borrow_mut().write(&w, rng);
        reading(&mut rng, &format!("R9 queue seed {seed}"), None, Some(Ranked(&w)), &reference, &read, &|v: &merges::MergeView| v.request.id.to_string(), &cursor, &mut write);
    }
}

#[test]
fn r9_the_queue_finds_the_only_request_after_200_empty_intents() {
    let w = World::new();
    for _ in 0..200 {
        w.intent("empty");
    }
    let t = w.team("last");
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "h").unwrap();
    let request = w.merges().request(&t.tl, &line, "b", "c").unwrap();

    let page = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, None, 1)).unwrap();
    assert_eq!(page.map(|v| v.request.id), Page { items: vec![request], next: None });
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
        let reference = || keyed(&w, "SELECT id, id FROM merge_request WHERE intent_id = ?1", &[&i.as_str()]);
        let read = |at: Option<&MergeRequestId>, limit| w.n.b.read(|v| merges::of_intent(w.n.b, v, &tl, &i, at, limit)).unwrap();
        let cursor = |id: &MergeRequestId| by_id(id);
        let mut write = |rng: &mut Rng| m.borrow_mut().write(&w, rng);
        reading(&mut rng, &format!("R9 of an intent seed {seed}"), None, None, &reference, &read, &|v: &merges::MergeView| v.request.id.to_string(), &cursor, &mut write);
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
        let reference = || keyed(&w, "SELECT id, no, id FROM task WHERE line_id = ?1 AND kind = 'implement'", &[&l.as_str()]);
        let read = |at: Option<&work::TaskAt>, limit| w.n.b.read(|v| merges::implementations(w.n.b, v, &w.mc, &request, at, limit)).unwrap();
        let cursor = |(no, id): &work::TaskAt| by_no(*no, id);
        reading(&mut rng, &format!("R9 implementations seed {seed}"), None, None, &reference, &read, &|r: &merges::Ran| r.task.to_string(), &cursor, &mut write);
    }
}

// --- each page seeks: the work of a deep page does not grow with what came before it ---

/// How many SQLite virtual machine steps `f` takes on the view's connection, counted by a
/// counter of this measurement alone, which the connection holds only while `f` runs.
fn steps<T>(w: &World, f: impl Fn(&workriver_store::View<'_>) -> T) -> (T, u64) {
    use std::ffi::{c_int, c_void};
    use std::sync::atomic::{AtomicU64, Ordering};
    unsafe extern "C" fn tick(count: *mut c_void) -> c_int {
        // SAFETY: the pointer is the `AtomicU64` below, registered only while it lives.
        unsafe { &*(count as *const AtomicU64) }.fetch_add(1, Ordering::Relaxed);
        0
    }
    /// Takes the handler off the connection when the measurement ends, a panic included.
    struct Registered(*mut rusqlite::ffi::sqlite3);
    impl Drop for Registered {
        fn drop(&mut self) {
            // SAFETY: the connection outlives this guard, which lives inside the read.
            unsafe { rusqlite::ffi::sqlite3_progress_handler(self.0, 0, None, std::ptr::null_mut()) };
        }
    }
    w.n.b
        .read(|v| {
            let count = AtomicU64::new(0);
            // SAFETY: the handle is the view's own connection, used on this thread only.
            let db = unsafe { v.conn().handle() };
            unsafe { rusqlite::ffi::sqlite3_progress_handler(db, 1, Some(tick), &count as *const AtomicU64 as *mut c_void) };
            let registered = Registered(db);
            let out = f(v);
            drop(registered);
            Ok::<_, workriver_unit::Fault>((out, count.load(Ordering::Relaxed)))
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
fn a_tail_page_filled_from_one_intent_costs_the_same_as_later_intents_grow() {
    let w = World::new();
    let a = w.team("A");
    let b = w.team("B");
    let a_line = w.line(&a, Some(&w.remote));
    let b_line = w.line(&b, Some(&w.remote));
    w.work().close_line(&a.tl, &a_line, "ready").unwrap();
    w.work().close_line(&b.tl, &b_line, "ready").unwrap();
    let first = w.merges().request(&a.tl, &a_line, "a", "a1").unwrap();
    let more = w.merges().request(&a.tl, &a_line, "a", "a2").unwrap();
    let first = first.min(more);

    let mut queued = 0;
    let mut at = None;
    let costs = [20, 200, 2_000].map(|n| {
        for k in queued..n {
            let request = w.merges().request(&b.tl, &b_line, "b", &format!("b{k}")).unwrap();
            w.merges().queue(&w.mc, &request).unwrap();
        }
        // Read B's newly queued rows up to the boundary with A's two tail rows.
        while queued < n {
            let limit = (n - queued).min(merges::MOST_PER_PAGE);
            let page = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), limit)).unwrap();
            assert_eq!(page.items.len(), limit as usize);
            at = Some(page.next.expect("A follows the numbered queue"));
            queued += limit;
        }
        let (page, cost) = steps(&w, |v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), 1).unwrap());
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].request.id, first);
        assert_eq!(page.next, Some(QueueAt::Tail { rank: 1, intent_no: 1, intent: a.intent.clone(), request: first.clone(), epoch: 2 }));
        cost
    });
    eprintln!("tail page with 20, 200 and 2,000 later queued requests: {costs:?}");
    assert_eq!(costs, [costs[0]; 3]);
}

#[test]
fn a_deep_page_of_the_queues_tail_costs_what_a_shallow_one_does() {
    let (twenty, two_thousand) = (deep_tail_page(20), deep_tail_page(2_000));
    eprintln!("the last page of a tail of 20: {twenty} steps; of 2,000: {two_thousand} steps");
    assert!(two_thousand <= twenty + twenty / 2, "20: {twenty} steps, 2,000: {two_thousand} steps");
}

/// The steps of the page of one that ends the queue's sparse tail: `n` requests on one
/// closed line, all queued but the latest and, when `late`, the earliest too (the review's
/// fixture). Late: the page after the earliest, deep in the reading, passes over the `n - 2`
/// queued requests between them. Not late: the first page of the tail, after the queue,
/// passes over the `n - 1` queued requests before the latest.
fn sparse_tail_page(n: usize, late: bool) -> u64 {
    let w = World::new();
    let t = w.team("t");
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "h").unwrap();
    bulk_requests(&w, &t, &line, n);
    let ids: Vec<MergeRequestId> = keyed(&w, "SELECT id FROM merge_request", &[]).into_iter().map(|r| MergeRequestId::parse(&r.id).unwrap()).collect();
    let mut ids = ids;
    ids.sort();
    let queued = if late { &ids[1..n - 1] } else { &ids[..n - 1] };
    for id in queued {
        w.merges().queue(&w.mc, id).unwrap();
    }
    // The position just after the row the measured page follows: the earliest request in
    // the tail, or the last request of the queue.
    let before = if late { ids[0].clone() } else { ids[n - 2].clone() };
    let mut at: Option<QueueAt> = None;
    for page_no in 1.. {
        assert!(page_no <= n.div_ceil(200), "the pager did not reach the predecessor {before} in {n} requests");
        let page = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), 200)).unwrap();
        if let Some(k) = page.items.iter().position(|v| v.request.id == before) {
            let prefix = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), k as u32 + 1)).unwrap();
            at = Some(prefix.next.expect("the last request follows the predecessor"));
            break;
        }
        at = Some(page.next.expect("the queue ended before the predecessor"));
    }
    let (page, steps) = steps(&w, |v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), 1).unwrap());
    assert_eq!((page.items.len(), page.next.is_none(), &page.items[0].request.id), (1, true, &ids[n - 1]));
    steps
}

/// `work::Page` 6 for the queue's tail: a page's cost grows with the requests it passes
/// over, linearly, and not with how deep it is in the reading.
#[test]
fn a_sparse_tail_page_costs_what_it_passes_over_and_not_its_depth() {
    let late: Vec<(usize, u64)> = [20, 200, 2_000].into_iter().map(|n| (n, sparse_tail_page(n, true))).collect();
    let first: Vec<(usize, u64)> = [20, 2_000].into_iter().map(|n| (n, sparse_tail_page(n, false))).collect();
    eprintln!("late pages: {late:?}; first pages: {first:?}");
    // Linear in the requests passed over: the same steps per request from 20 to 200 and from
    // 200 to 2,000.
    let per = |(a, sa): (usize, u64), (b, sb): (usize, u64)| (sb - sa) as f64 / (b - a) as f64;
    let (low, high) = (per(late[0], late[1]), per(late[1], late[2]));
    assert!((low - high).abs() <= 0.05 * high, "steps per request passed over: {low} from 20 to 200, {high} from 200 to 2,000");
    // The first page of the tail and a late one, over the same intent's requests (one more
    // for the first), cost the same within the first page's fixed part (the batch of
    // intents it reads, the end of the queue) and a tenth: the late one pays nothing for
    // the rows before it.
    for ((n, f), (_, l)) in first.iter().zip([late[0], late[2]].iter()) {
        assert!(f.abs_diff(*l) <= 200 + l / 10, "{n}: the first page of the tail {f} steps, a late page {l}");
    }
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

