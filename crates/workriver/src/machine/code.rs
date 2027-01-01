//! The machine's side of the copies of the code (machines.md 5.2): it looks at its repositories
//! and pushes what a line's copy does not have. In memory: every link begins with a list.
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use workriver_scan::mirror::{self, Definition, Far, Format, Held, Holds, Look, Pair, Pushed, Reason, Seen};
use workriver_sidecar::backoff::Backoff;
use workriver_sidecar::dir::{Policy, private};

use crate::code::{AGAIN_AFTER, Answer, LIST_MOST, List, Listed, Outcome};
use crate::ids::{LineId, ProjectId, RepositoryId};
use crate::link::{ssh, wire::Up};
use crate::projects;

/// How many repositories are looked at and pushed from at once.
pub(super) const AT_ONCE: usize = 2;
/// A line whose push failed is not pushed again before a pause: this, doubled at each failure
/// in a row, up to the time between two looks. **Whatever its commits are then**: a push that
/// fails brings a list, a list a look, and a look a push.
const PAUSE: Duration = Duration::from_secs(5);
/// What a list's frame has around the list.
const AROUND: usize = r#"{"Lines":}"#.len();
/// How many of the repositories left out are named in the log.
const NAMED: usize = 3;

type Push = dyn Fn(&Path, &Path, &Path, &str, &Pair, Option<&str>, Duration) -> Pushed + Send + Sync;

pub(crate) struct Code {
    data: PathBuf,
    /// Never held across a git or a send.
    state: Mutex<State>,
    ready: Condvar,
    push: Box<Push>,
    /// The mirrors are on another computer.
    far: Option<Far>,
}

#[derive(Default)]
struct State {
    /// The link's queue, which must end with the link and not with a look.
    up: Option<mpsc::WeakSender<Up>>,
    /// Counts the links: each numbers its lists from 1.
    link: u64,
    /// The newest list's number. 0: there is no link, or it has given none.
    list: u64,
    /// Where the mirrors are, by this machine's own settings. None: they could not be read as the
    /// link opened, and nothing is copied on it.
    root: Option<PathBuf>,
    repositories: HashMap<String, Repository>,
    /// To be looked at now, each once, the longest asked for first, whatever lists come.
    asked: VecDeque<String>,
    /// Being looked at, also when the list has them no more.
    busy: HashSet<String>,
    /// Counts the pushes.
    pushes: u64,
    /// What was wrong with the last list, as it was logged.
    warned: String,
}

struct Repository {
    place: PathBuf,
    /// The place is a clone in this service's own directory, not a path a user registered.
    clone: bool,
    mirror: PathBuf,
    format: Option<Format>,
    lines: HashMap<String, Line>,
    /// The mirror holds a pair of one of them.
    holds: bool,
    asked: bool,
    /// When it is looked at with nobody asking. None: it is being, or is asked for.
    next: Option<Instant>,
    /// After a failure that is not one line's: no line is pushed before it is over.
    pause: Option<Pause>,
    /// The line whose push failed so last. **What only one line meets may be its own**: it does
    /// not make the others wait longer and longer.
    met: Option<String>,
}

struct Line {
    /// Its place in the list.
    at: usize,
    of: Definition,
    /// Which end it has, as the list names it.
    ended: Option<String>,
    /// What the look found by which its code arrived after this end, on this link. **Its branch
    /// is looked at no more**, for the name may go on to other work: a later list is answered by
    /// this.
    last: Option<Seen>,
    /// What the mirror holds for it: from the list, then from each push.
    held: Holds,
    /// `held` is not to be relied on: nothing is pushed until a list says it anew.
    lost: bool,
    pause: Option<Pause>,
    /// Which push was its last: the one that waits longest is pushed first.
    pushed: u64,
    /// Since the list came.
    said: Option<Outcome>,
}

struct Pause {
    waits: Backoff,
    until: Instant,
    why: Reason,
}

/// One look at a repository. **It is good for as long as the newest list of its link says the
/// same of the repository and of the line**: it found what that list asks for too.
struct Job {
    link: u64,
    repository: String,
    place: PathBuf,
    clone: bool,
    /// The place is a clone, and none of its lines was copied yet: it may still have to be made.
    new: bool,
    mirror: PathBuf,
    format: Option<Format>,
    root: Option<PathBuf>,
    lines: Vec<Asked>,
}

#[derive(Clone)]
struct Asked {
    line: String,
    of: Definition,
    ended: Option<String>,
    last: Option<Seen>,
}

impl Asked {
    fn arrived(&self, merged: Option<String>) -> Outcome { Outcome::Arrived { line: self.line.clone(), ended: self.ended.clone(), merged } }
}

/// An answer with the number of the list it is by. **It is made where what it says was checked,
/// under one hold of the lock**, and sent after it: a list that came between would else get the
/// answer to the one before.
type Told = Option<(mpsc::Sender<Up>, Answer)>;

impl State {
    fn sender(&self) -> Option<mpsc::Sender<Up>> { self.up.as_ref()?.upgrade() }

    /// The job's repository, while the job is good for it: not once the link was cut.
    fn repository(&mut self, job: &Job) -> Option<&mut Repository> {
        if self.link != job.link || self.list == 0 || self.sender().is_none() { return None }
        self.repositories.get_mut(&job.repository).filter(|r| (&r.place, &r.mirror, r.format) == (&job.place, &job.mirror, job.format))
    }

    fn ask(&mut self, id: String) {
        let Some(r) = self.repositories.get_mut(&id) else { return };
        if !std::mem::replace(&mut r.asked, true) { self.asked.push_back(id) }
    }

    /// Once for as long as the lists that come are wrong in the same way.
    fn warn(&mut self, text: String) {
        if self.warned != text { tracing::warn!("{text}") }
        self.warned = text;
    }

    fn line(&mut self, job: &Job, asked: &Asked) -> Option<&mut Line> {
        self.repository(job)?.lines.get_mut(&asked.line).filter(|l| (&l.of, &l.ended) == (&asked.of, &asked.ended))
    }

    /// Of a line, by the newest list, once for each, then when it changes and after each push that
    /// arrived. `seen` is what was found of it, for one that ended and whose code arrived.
    fn tell(&mut self, job: &Job, asked: &Asked, seen: Option<Seen>, outcome: Outcome) -> Told {
        let l = self.line(job, asked)?;
        if l.ended.is_some() && matches!(outcome, Outcome::Arrived { .. }) { l.last = seen.or(l.last.take()) }
        if l.said.as_ref() == Some(&outcome) { return None }
        l.said = Some(outcome.clone());
        self.answer(outcome)
    }

    fn answer(&self, result: Outcome) -> Told { Some((self.sender()?, Answer { list: self.list, result })) }
}

/// Makes the pause longer, by the rule or, of what may be one line's own, not.
fn again(pause: &mut Option<Pause>, why: &Reason, now: Instant, longer: bool) -> Instant {
    let pause = pause.get_or_insert_with(|| Pause { waits: Backoff::new(PAUSE, AGAIN_AFTER), until: now, why: why.clone() });
    pause.until = now + if longer { pause.waits.after(Duration::ZERO) } else { PAUSE };
    pause.why = why.clone();
    pause.until
}

fn sooner(wake: &mut Option<Instant>, at: Instant) { *wake = Some(wake.map_or(at, |wake| wake.min(at))) }

/// Why a list is not one the data service writes.
fn wrong(list: &List, size: usize) -> Option<&'static str> {
    if size > LIST_MOST + AROUND { return Some("it is too long") }
    if list.number == 0 { return Some("it has no number") }
    let (mut repositories, mut lines) = (HashSet::new(), HashSet::new());
    for r in &list.repositories {
        if RepositoryId::parse(&r.id).is_err() { return Some("a repository's id is not one") }
        if ProjectId::parse(&r.project).is_err() { return Some("a project's id is not one") }
        if !repositories.insert(&r.id) { return Some("it has a repository twice") }
        for l in &r.lines {
            if LineId::parse(&l.line).is_err() { return Some("a line's id is not one") }
            if !lines.insert(&l.line) { return Some("it has a line twice") }
        }
    }
    None
}

/// What is to be done for a line whose branch and base were found.
enum Next {
    Nothing,
    Say(Told),
    /// `by` is the list there is as the push begins.
    Push { expected: Option<String>, limit: Duration, by: u64 },
}

impl Code {
    pub fn new(data: PathBuf, far: Option<Far>) -> Self {
        Self { data, state: Mutex::default(), ready: Condvar::new(), push: Box::new(mirror::push), far }
    }

    /// A link opened. Nothing is looked at before its list. **The settings are read again**: the
    /// data service of the link has read them at its start.
    pub fn linked(&self, up: mpsc::WeakSender<Up>) {
        // A machine that joined over ssh has no copy on its own disk.
        let set = crate::settings::file(&self.data).map(|file| match file {
            crate::settings::File::Own(s) => s.mirrors,
            crate::settings::File::Joined(_) => None,
        }.unwrap_or_else(|| self.data.join("mirror")));
        if let Err(why) = &set { tracing::error!(%why, "this machine's settings cannot be read: no code is copied before the next link") }
        let mut state = self.state.lock().unwrap();
        (state.up, state.list) = (Some(up), 0);
        state.root = set.ok();
        // While there was no link a line can have been opened and ended again.
        for l in state.repositories.values_mut().flat_map(|r| r.lines.values_mut()) { l.last = None }
        state.link += 1;
    }

    /// A push to another computer does not go on, as it does after a cut.
    pub fn removed(&self) {
        self.cut();
        if let Some(far) = &self.far { far.end() }
    }

    /// The link was cut: a push that runs may end, and none begins
    /// before the list of another link. What waits goes on waiting.
    pub fn cut(&self) {
        let mut state = self.state.lock().unwrap();
        (state.up, state.list) = (None, 0);
    }

    /// The whole list of the link there is now, in the place of the one before; `size` is its
    /// frame's. One that is not as the data service writes them changes nothing.
    pub fn list(&self, list: List, size: usize) {
        let wrong = wrong(&list, size);
        let mut state = self.state.lock().unwrap();
        let state = &mut *state;
        if let Some(why) = wrong.or((list.number <= state.list).then_some("its number is not a later one")) {
            return state.warn(format!("a list of the lines to copy is not used: {why}"));
        }
        let mut before = std::mem::take(&mut state.repositories);
        let (mut left, mut named, mut all) = (0, vec![], vec![]);
        for r in list.repositories {
            let Some(place) = self.place(&r) else {
                left += 1;
                if named.len() < NAMED { named.push(r.id) }
                continue;
            };
            // What failed and what waits is of the mirror it was pushed to.
            let mut old = before.remove(&r.id).filter(|old| old.mirror == r.mirror);
            let holds = r.lines.iter().any(|l| matches!(l.held, Holds::Pair(_)));
            let lines = r.lines.into_iter().enumerate().map(|(at, l)| {
                let old = old.as_mut().and_then(|old| old.lines.remove(&l.line));
                let last = old.as_ref().filter(|old| l.ended.is_some() && (&old.of, &old.ended) == (&l.of, &l.ended)).and_then(|old| old.last.clone());
                let (pause, pushed) = old.map_or((None, 0), |old| (old.pause, old.pushed));
                (l.line, Line { at, of: l.of, ended: l.ended, last, held: l.held, lost: false, pause, pushed, said: None })
            }).collect();
            let (pause, met) = old.map_or((None, None), |old| (old.pause, old.met));
            all.push(r.id.clone());
            let clone = r.path.is_none();
            state.repositories.insert(r.id, Repository {
                place, clone, mirror: r.mirror, format: r.format, lines, holds, asked: false, next: None, pause, met,
            });
        }
        // Those that waited keep their turn; the rest come after them.
        let waited = std::mem::take(&mut state.asked);
        for id in waited.into_iter().chain(all) { state.ask(id) }
        state.list = list.number;
        match left {
            0 => state.warned.clear(),
            _ => state.warn(format!("{left} repositories of the list of the lines to copy cannot be used, among them {}", named.join(", "))),
        }
        self.ready.notify_all();
    }

    /// Where the repository is on this machine. None when what the list says of it is not what
    /// the data service writes: it is about to be a path here. **That a path is one the user
    /// registered is the data service's to check** (machines.md 3.1): this machine keeps no list.
    fn place(&self, r: &Listed) -> Option<PathBuf> {
        if !r.mirror.is_absolute() || r.mirror.file_name()? != format!("{}.git", r.id).as_str() { return None }
        match &r.path {
            Some(path) => Some(PathBuf::from(path)).filter(|p| p.is_absolute()),
            None if projects::bad_name(&r.name).is_some() => None,
            None => Some(projects::project_dir(&self.data, &ProjectId::parse(&r.project).ok()?).join(&r.name)),
        }
    }

    /// Before a repository is read or pushed: its clone and its mirror are where this service
    /// has them, whatever stands on the way there now. Where the pushes are made from, and the
    /// mirror, **by a path made here** of this machine's own directory and the repository's id. On
    /// another computer the mirror is where the list says: nothing here knows better.
    fn checked(&self, job: &Job) -> Result<(PathBuf, PathBuf), Reason> {
        let no = |detail: &str| Err(Reason::Other { detail: detail.into() });
        let above = job.mirror.parent().expect("it is absolute and has a name");
        let root = match (&self.far, &job.root) {
            (Some(_), _) if !ssh::takes(&job.mirror.to_string_lossy()) => return no("the path of the copies on the always-on machine cannot go over ssh"),
            (Some(_), _) => above,
            (None, None) => return no("this machine's settings could not be read"),
            (None, Some(root)) if above != root && !mirror::same(above, root) => return Err(Reason::NoRoot),
            (None, Some(root)) => root,
        };
        if job.clone {
            // Each a directory of its own: a link, or a file that names another git directory,
            // leads to a checkout that is not this repository's.
            let git = job.place.join(".git");
            let project = job.place.parent().expect("a project's directory");
            let own = |p: &Path| std::fs::symlink_metadata(p).map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |m| m.is_dir());
            if ![&self.data.join("repos"), project, &job.place, &git].into_iter().all(own) { return no("the clone is not a directory of its own") }
        }
        let pushes = self.data.join("pushes");
        if let Err(why) = private(&pushes, Policy::Repair) {
            tracing::error!(%why, "the directory the pushes are made from cannot be used");
            return no("the directory the pushes are made from cannot be used");
        }
        let name = format!("{}.git", job.repository);
        Ok((pushes.join(&name), root.join(name)))
    }

    /// An agent's turn on this machine ended. Which repositories it wrote to is not known.
    pub fn turn_ended(&self) {
        let mut state = self.state.lock().unwrap();
        let State { repositories, asked, .. } = &mut *state;
        // Turns that end one upon another must not keep the looks from the lock.
        if asked.len() == repositories.len() { return }
        for (id, r) in repositories.iter_mut().filter(|(_, r)| !r.asked) {
            r.asked = true;
            asked.push_back(id.clone());
        }
        self.ready.notify_all();
    }

    /// Looks for as long as the service runs; [`AT_ONCE`] threads do.
    pub fn run(&self) {
        loop {
            let mut state = self.state.lock().unwrap();
            let job = loop {
                state = match self.next(&mut state, Instant::now()) {
                    Ok(job) => break job,
                    Err(None) => self.ready.wait(state).unwrap(),
                    Err(Some(at)) => self.ready.wait_timeout(state, at.saturating_duration_since(Instant::now())).unwrap().0,
                };
            };
            drop(state);
            let wake = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.work(&job, &Instant::now))).unwrap_or_else(|_| {
                tracing::error!(repository = %job.repository, "a look at a repository panicked");
                None
            });
            self.finish(job, wake, Instant::now());
        }
    }

    /// The repository to look at now, or when the next is due.
    fn next(&self, state: &mut State, now: Instant) -> Result<Job, Option<Instant>> {
        // A machine that is cut off looks at nothing: it has no one to tell.
        if state.list == 0 || state.sender().is_none() { return Err(None) }
        let State { repositories, asked, busy, link, root, .. } = state;
        let id = match asked.iter().position(|id| !busy.contains(id)) {
            Some(at) => asked.remove(at).expect("just found"),
            None => {
                let due = repositories.iter().filter(|(id, _)| !busy.contains(*id)).filter_map(|(id, r)| Some((r.next?, id))).min();
                let (at, id) = due.ok_or(None)?;
                if at > now { return Err(Some(at)) }
                id.clone()
            }
        };
        let r = repositories.get_mut(&id).expect("only what is listed is asked for");
        (r.next, r.asked) = (None, false);
        busy.insert(id.clone());
        let mut lines: Vec<_> = r.lines.iter().filter(|(_, l)| l.last.is_none() || !matches!(l.said, Some(Outcome::Arrived { .. }))).collect();
        lines.sort_by_key(|(_, l)| (l.pushed, l.at));
        Ok(Job {
            link: *link, repository: id, place: r.place.clone(), clone: r.clone, new: r.clone && !r.holds, mirror: r.mirror.clone(), format: r.format, root: root.clone(),
            lines: lines.into_iter().map(|(id, l)| Asked { line: id.clone(), of: l.of.clone(), ended: l.ended.clone(), last: l.last.clone() }).collect(),
        })
    }

    fn finish(&self, job: Job, wake: Option<Instant>, now: Instant) {
        let mut state = self.state.lock().unwrap();
        state.busy.remove(&job.repository);
        if let Some(r) = state.repositories.get_mut(&job.repository) {
            r.next = Some(wake.into_iter().fold(now + AGAIN_AFTER, Instant::min));
        }
        self.ready.notify_all();
    }

    /// Looks, and pushes what is new. When a line that has to wait may be pushed again.
    fn work(&self, job: &Job, now: &dyn Fn() -> Instant) -> Option<Instant> {
        if job.lines.is_empty() { return None }
        let of: Vec<_> = job.lines.iter().map(|l| l.of.clone()).collect();
        // With no clone yet there is no branch yet, and nothing failed. (No format is asked for then.)
        let none = || Look { format: Format::Sha1, lines: vec![Seen::NoBranch; of.len()] };
        let look = || if job.new && !job.place.exists() { Ok(none()) } else { mirror::look(&job.place, &of) };
        match self.checked(job).and_then(|(own, mirror)| Ok((own, mirror, look()?))) {
            Ok((own, mirror, look)) => self.answer(job, &own, &mirror, look, now),
            Err(why) => {
                for l in &job.lines { self.say(job, l, None, Outcome::Failed { line: l.line.clone(), reason: why.clone() }) }
                None
            }
        }
    }

    /// Answers for each line what the look found of it, and pushes what is new.
    fn answer(&self, job: &Job, own: &Path, mirror: &Path, look: Look, now: &dyn Fn() -> Instant) -> Option<Instant> {
        let (mut wake, mut asked) = (None, false);
        for (l, seen) in job.lines.iter().zip(look.lines) {
            let pair = match l.last.clone().unwrap_or(seen) {
                Seen::Pair(pair) => pair,
                Seen::NoBranch => { self.say(job, l, Some(Seen::NoBranch), l.arrived(None)); continue }
                Seen::Failed(reason) => { self.say(job, l, None, Outcome::Failed { line: l.line.clone(), reason }); continue }
            };
            let past = match self.past(job, l, &pair) {
                Ok(past) => past,
                Err(reason) => { self.say(job, l, None, Outcome::Failed { line: l.line.clone(), reason }); continue }
            };
            match self.step(job, l, &pair, past.as_deref(), look.format, &mut asked, now(), &mut wake) {
                Next::Nothing => {}
                Next::Say(told) => send(told),
                Next::Push { expected, limit, by } => {
                    let (place, expected) = (&job.place, expected.as_deref());
                    let end = match &self.far {
                        None => (self.push)(own, place, mirror, &l.line, &pair, expected, limit),
                        Some(far) => far.push(own, place, mirror, &l.line, &pair, expected, limit),
                    };
                    self.pushed(job, l, pair, by, end, now(), &mut wake);
                }
            }
        }
        wake
    }

    /// The head the mirror holds for the line, where `pair` would empty it and has it in its own
    /// history: what [`Pair::replaces`] is to know. Git is asked for no other line.
    fn past(&self, job: &Job, asked: &Asked, pair: &Pair) -> Result<Option<String>, Reason> {
        let head = match self.state.lock().unwrap().line(job, asked).map(|l| &l.held) {
            Some(Holds::Pair(held)) if pair.empties(&held.pair) && held.pair.head != pair.head => held.pair.head.clone(),
            _ => return Ok(None),
        };
        Ok(mirror::within(&job.place, &head, &pair.head)?.then_some(head))
    }

    /// `past`: of [`Code::past`]. `named`: the look has asked for the mirror, of the repository's
    /// `format`, already.
    #[allow(clippy::too_many_arguments)]
    fn step(&self, job: &Job, asked: &Asked, pair: &Pair, past: Option<&str>, format: Format, named: &mut bool, now: Instant, wake: &mut Option<Instant>) -> Next {
        let mut state = self.state.lock().unwrap();
        let (by, push) = (state.list, state.pushes + 1);
        if state.line(job, asked).is_none() { return Next::Nothing }
        let r = state.repository(job).expect("its line was just found");
        let l = r.lines.get_mut(&asked.line).expect("just found");
        let (held, expected) = match &l.held {
            Holds::Nothing => (None, None),
            Holds::Pair(held) => (Some(&held.pair), Some(held.id.clone())),
            Holds::Unreadable { id } => (None, Some(id.clone())),
        };
        if l.lost { return Next::Nothing }
        if !pair.replaces(held, past) {
            l.pause = None;
            // What is held stays, though the pair empties it: it was merged.
            let merged = held.filter(|held| pair.empties(held)).map(|held| held.head.clone());
            return Next::Say(state.tell(job, asked, Some(Seen::Pair(pair.clone())), asked.arrived(merged)));
        }
        if job.format.is_none() {
            if std::mem::replace(named, true) { return Next::Nothing }
            return Next::Say(state.answer(Outcome::NoMirror { repository: job.repository.clone(), format }));
        }
        if self.far.is_some() && job.format != Some(format) {
            return Next::Say(state.tell(job, asked, None, Outcome::Failed { line: asked.line.clone(), reason: Reason::OtherFormat }));
        }
        if let Some(pause) = r.pause.iter().chain(&l.pause).filter(|p| p.until > now).max_by_key(|p| p.until) {
            sooner(wake, pause.until);
            let reason = pause.why.clone();
            return Next::Say(state.tell(job, asked, None, Outcome::Failed { line: asked.line.clone(), reason }));
        }
        l.pushed = push;
        let limit = if r.holds { mirror::PUSH_LIMIT } else { mirror::FIRST_PUSH_LIMIT };
        state.pushes = push;
        Next::Push { expected, limit, by }
    }

    /// The end of a push, which may be later than lists and links that came. **It is of the
    /// mirror that was pushed to and of no other.** What a list that came meanwhile says of that
    /// mirror was read before the push or after it, so the line is lost until the next. A line
    /// that is lost is told of by the newest list, for an answer by an older one is not listened
    /// to and no list would follow.
    #[allow(clippy::too_many_arguments)]
    fn pushed(&self, job: &Job, asked: &Asked, pair: Pair, by: u64, end: Pushed, now: Instant, wake: &mut Option<Instant>) {
        let mut state = self.state.lock().unwrap();
        let same_link = state.link == job.link;
        let overtaken = !same_link || state.list != by;
        let Some(r) = state.repositories.get_mut(&job.repository).filter(|r| r.mirror == job.mirror) else { return };
        let Some(l) = r.lines.get_mut(&asked.line) else { return };
        let line = asked.line.clone();
        // What stopped this push would stop the next line's too.
        let mut stopped = |l: &mut Line, why: &Reason| {
            let other = r.met.replace(line.clone()).is_some_and(|met| met != line) || r.pause.is_none();
            again(&mut l.pause, why, now, true).max(again(&mut r.pause, why, now, other))
        };
        let (outcome, lost) = match end {
            Pushed::Done { id } => {
                // The words are the same for each arrival, and each is news.
                (l.pause, l.said, r.pause, r.met) = (None, None, None, None);
                r.holds = true;
                // Not what was found for another end, or before a cut.
                if same_link && l.ended.is_some() && (&l.of, &l.ended) == (&asked.of, &asked.ended) { l.last = Some(Seen::Pair(pair.clone())) }
                let held = Holds::Pair(Held { id, pair });
                let lost = overtaken && l.held != held;
                l.held = held;
                ((!lost).then(|| asked.arrived(None)), lost)
            }
            Pushed::Stale => {
                again(&mut l.pause, &Reason::Other { detail: "the copy is not as it was last known here".into() }, now, true);
                (None, true)
            }
            Pushed::Failed(why @ Reason::NoMirror) => { stopped(l, &why); (None, true) }
            Pushed::Failed(why) => {
                let own = matches!(why, Reason::Refused { .. } | Reason::Locked | Reason::BrokenRef | Reason::Partial);
                sooner(wake, if own { again(&mut l.pause, &why, now, true) } else { stopped(l, &why) });
                (Some(Outcome::Failed { line, reason: why }), false)
            }
            Pushed::Unknown(why) => { stopped(l, &why); (Some(Outcome::Failed { line, reason: why }), true) }
        };
        if lost { (l.lost, l.said) = (true, None) }
        let told = outcome.and_then(|outcome| state.tell(job, asked, None, outcome));
        // A link that has ended needs none: the next begins with a list.
        let stale = (lost && state.list != 0).then(|| state.answer(Outcome::Stale { line: asked.line.clone() })).flatten();
        drop(state);
        send(told);
        send(stale);
    }

    /// Of what does not depend on what the mirror holds.
    fn say(&self, job: &Job, asked: &Asked, seen: Option<Seen>, outcome: Outcome) {
        let told = self.state.lock().unwrap().tell(job, asked, seen, outcome);
        send(told);
    }
}

fn send(told: Told) {
    if let Some((up, answer)) = told { drop(up.blocking_send(Up::Code(answer))) }
}

#[cfg(test)]
pub(crate) mod tests;
