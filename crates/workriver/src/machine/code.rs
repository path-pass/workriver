//! The machine's side of the copies of the code (machines.md 5.2): it looks at its repositories
//! and pushes what a line's copy does not have. In memory: every link begins with a list.
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use workriver_scan::mirror::{self, Definition, Format, Held, Holds, Pair, Pushed, Reason, Seen};
use workriver_sidecar::backoff::Backoff;

use crate::code::{AGAIN_AFTER, Answer, List, Listed, Outcome};
use crate::ids::{ProjectId, RepositoryId};
use crate::link::wire::Up;
use crate::projects;

/// How many repositories are looked at and pushed from at once.
pub(super) const AT_ONCE: usize = 2;
/// A line whose push failed is not pushed again before a pause: this, doubled at each failure
/// in a row, up to the time between two looks. **Whatever its commits are then**: a push that
/// fails brings a list, a list a look, and a look a push.
const PAUSE: Duration = Duration::from_secs(5);

type Push = dyn Fn(&Path, &Path, &Path, &str, &Pair, Option<&str>) -> Pushed + Send + Sync;

pub(crate) struct Code {
    data: PathBuf,
    /// Never held across a git or a send.
    state: Mutex<State>,
    ready: Condvar,
    push: Box<Push>,
}

#[derive(Default)]
struct State {
    /// The link's queue, which must end with the link and not with a look.
    up: Option<mpsc::WeakSender<Up>>,
    /// Counts the links: each numbers its lists from 1.
    link: u64,
    /// The newest list's number. 0: this link has given none.
    list: u64,
    repositories: HashMap<String, Repository>,
    /// To be looked at now, each once, the longest asked for first.
    asked: VecDeque<String>,
    /// Being looked at, also when the list has them no more.
    busy: HashSet<String>,
}

struct Repository {
    place: PathBuf,
    mirror: PathBuf,
    format: Option<Format>,
    lines: Vec<Line>,
    /// When it is looked at with nobody asking. None: it is being, or is asked for.
    next: Option<Instant>,
}

struct Line {
    id: String,
    of: Definition,
    /// What the mirror holds for it: from the list, then from each push.
    held: Holds,
    /// `held` is not to be relied on: nothing is pushed until a list says it anew.
    lost: bool,
    pause: Option<Pause>,
    /// Since the list came.
    said: Option<Outcome>,
}

struct Pause {
    waits: Backoff,
    until: Instant,
    why: Reason,
}

/// One look at a repository, by the list there was at its start.
struct Job {
    link: u64,
    list: u64,
    repository: String,
    place: PathBuf,
    mirror: PathBuf,
    format: Option<Format>,
    lines: Vec<(String, Definition)>,
}

impl State {
    fn line(&mut self, repository: &str, line: &str) -> Option<&mut Line> {
        self.repositories.get_mut(repository)?.lines.iter_mut().find(|l| l.id == line)
    }

    fn current(&self, job: &Job) -> bool { (self.link, self.list) == (job.link, job.list) }

    fn sender(&self) -> Option<mpsc::Sender<Up>> { self.up.as_ref()?.upgrade() }
}

impl Line {
    fn failed(&mut self, why: Reason, now: Instant) -> Instant {
        let pause = self.pause.get_or_insert_with(|| Pause { waits: Backoff::new(PAUSE, AGAIN_AFTER), until: now, why: why.clone() });
        pause.until = now + pause.waits.after(Duration::ZERO);
        pause.why = why;
        pause.until
    }
}

/// What is to be done for a line whose branch and base were found.
enum Next {
    /// What the look was made by is over; the next one is asked for.
    Over,
    Nothing,
    Say(Outcome),
    NoMirror,
    Push { expected: Option<String> },
}

impl Code {
    pub fn new(data: PathBuf) -> Self {
        Self { data, state: Mutex::default(), ready: Condvar::new(), push: Box::new(mirror::push) }
    }

    /// A link opened. Nothing is looked at before its list.
    pub fn linked(&self, up: mpsc::WeakSender<Up>) {
        let mut state = self.state.lock().unwrap();
        (state.up, state.list) = (Some(up), 0);
        state.link += 1;
    }

    /// The whole list of the link there is now, in the place of the one before.
    pub fn list(&self, list: List) {
        let mut state = self.state.lock().unwrap();
        let mut before = std::mem::take(&mut state.repositories);
        state.asked.clear();
        for r in list.repositories {
            let Some(place) = self.place(&r) else {
                tracing::warn!(repository = ?r.id, "a repository of the list cannot be used");
                continue;
            };
            let mut pauses: HashMap<_, _> = before.remove(&r.id).into_iter().flat_map(|r| r.lines).map(|l| (l.id, l.pause)).collect();
            let lines = r.lines.into_iter().map(|l| Line {
                pause: pauses.remove(&l.line).flatten(), id: l.line, of: l.of, held: l.held, lost: false, said: None,
            }).collect();
            state.asked.push_back(r.id.clone());
            state.repositories.insert(r.id, Repository { place, mirror: r.mirror, format: r.format, lines, next: None });
        }
        state.list = list.number;
        self.ready.notify_all();
    }

    /// Where the repository is on this machine. None when what the list says of it is not what
    /// the data service writes: it is about to be a path here.
    fn place(&self, r: &Listed) -> Option<PathBuf> {
        let id = RepositoryId::parse(&r.id).ok()?;
        if !r.mirror.is_absolute() || r.mirror.file_name()? != format!("{id}.git").as_str() { return None }
        match &r.path {
            Some(path) => Some(PathBuf::from(path)).filter(|p| p.is_absolute()),
            None if projects::bad_name(&r.name).is_some() => None,
            None => Some(projects::project_dir(&self.data, &ProjectId::parse(&r.project).ok()?).join(&r.name)),
        }
    }

    /// An agent's turn on this machine ended. Which repositories it wrote to is not known.
    pub fn turn_ended(&self) {
        let mut state = self.state.lock().unwrap();
        let State { repositories, asked, .. } = &mut *state;
        for id in repositories.keys() {
            if !asked.contains(id) { asked.push_back(id.clone()) }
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
        let State { repositories, asked, busy, link, list, .. } = state;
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
        r.next = None;
        busy.insert(id.clone());
        Ok(Job {
            link: *link, list: *list, repository: id, place: r.place.clone(), mirror: r.mirror.clone(), format: r.format,
            lines: r.lines.iter().map(|l| (l.id.clone(), l.of.clone())).collect(),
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
        let (lines, of): (Vec<&str>, Vec<Definition>) = job.lines.iter().map(|(id, of)| (id.as_str(), of.clone())).unzip();
        let failed = |line: &str, reason| Outcome::Failed { line: line.into(), reason };
        let look = match mirror::look(&job.place, &of) {
            Ok(look) => look,
            Err(why) => {
                for line in lines { self.say(job, line, failed(line, why.clone())) }
                return None;
            }
        };
        let (mut wake, mut asked): (Option<Instant>, _) = (None, false);
        for (line, seen) in lines.into_iter().zip(look.lines) {
            let pair = match seen {
                Seen::Pair(pair) => pair,
                Seen::NoBranch => { self.say(job, line, Outcome::Arrived { line: line.into() }); continue }
                Seen::Failed(why) => { self.say(job, line, failed(line, why)); continue }
            };
            match self.step(job, line, &pair, now(), &mut wake) {
                Next::Over => break,
                Next::Nothing => {}
                Next::Say(outcome) => self.say(job, line, outcome),
                Next::NoMirror if asked => {}
                Next::NoMirror => {
                    asked = true;
                    self.send(job, Outcome::NoMirror { repository: job.repository.clone(), format: look.format });
                }
                Next::Push { expected } => {
                    let own = self.data.join("pushes").join(format!("{}.git", job.repository));
                    let end = (self.push)(&own, &job.place, &job.mirror, line, &pair, expected.as_deref());
                    self.pushed(job, line, pair, end, now(), &mut wake);
                }
            }
        }
        wake
    }

    fn step(&self, job: &Job, line: &str, pair: &Pair, now: Instant, wake: &mut Option<Instant>) -> Next {
        let mut state = self.state.lock().unwrap();
        if !state.current(job) { return Next::Over }
        let Some(l) = state.line(&job.repository, line) else { return Next::Over };
        let (held, expected) = match &l.held {
            Holds::Nothing => (None, None),
            Holds::Pair(held) => (Some(&held.pair), Some(held.id.clone())),
            Holds::Unreadable { id } => (None, Some(id.clone())),
        };
        if l.lost { return Next::Nothing }
        if !pair.replaces(held) {
            l.pause = None;
            return Next::Say(Outcome::Arrived { line: line.into() });
        }
        if job.format.is_none() { return Next::NoMirror }
        if let Some(pause) = l.pause.as_ref().filter(|p| p.until > now) {
            *wake = Some(wake.map_or(pause.until, |at| at.min(pause.until)));
            return Next::Say(Outcome::Failed { line: line.into(), reason: pause.why.clone() });
        }
        Next::Push { expected }
    }

    /// The end of a push. **It is later than any list that has come**, so what it says of the
    /// line goes over that; and a line that is lost is told of by the newest list, for an answer
    /// by an older one is not listened to and no list would follow.
    fn pushed(&self, job: &Job, line: &str, pair: Pair, end: Pushed, now: Instant, wake: &mut Option<Instant>) {
        let mut state = self.state.lock().unwrap();
        let list = state.list;
        let Some(l) = state.line(&job.repository, line) else { return };
        let (outcome, lost) = match end {
            Pushed::Done { id } => {
                (l.held, l.pause) = (Holds::Pair(Held { id, pair }), None);
                (Some(Outcome::Arrived { line: line.into() }), false)
            }
            Pushed::Stale => {
                l.failed(Reason::Other { detail: "the copy is not as it was last known here".into() }, now);
                (None, true)
            }
            Pushed::Failed(Reason::NoMirror) => { l.failed(Reason::NoMirror, now); (None, true) }
            Pushed::Failed(why) => {
                let until = l.failed(why.clone(), now);
                *wake = Some(wake.map_or(until, |at| at.min(until)));
                (Some(Outcome::Failed { line: line.into(), reason: why }), false)
            }
            Pushed::Unknown(why) => { l.failed(why.clone(), now); (Some(Outcome::Failed { line: line.into(), reason: why }), true) }
        };
        if lost { (l.lost, l.said) = (true, None) }
        let up = state.sender().filter(|_| lost && list != 0);
        drop(state);
        if let Some(outcome) = outcome { self.say(job, line, outcome) }
        // A link that has ended needs none: the next begins with a list.
        if let Some(up) = up { drop(up.blocking_send(Up::Code(Answer { list, result: Outcome::Stale { line: line.into() } }))) }
    }

    /// Of a line, once for each list and then when it changes.
    fn say(&self, job: &Job, line: &str, outcome: Outcome) {
        {
            let mut state = self.state.lock().unwrap();
            if !state.current(job) { return }
            let Some(l) = state.line(&job.repository, line) else { return };
            if l.said.as_ref() == Some(&outcome) { return }
            l.said = Some(outcome.clone());
        }
        self.send(job, outcome);
    }

    /// Only while the list it was found by is the newest: by an older one it would not be
    /// listened to, and the newer has asked for a look of its own.
    fn send(&self, job: &Job, result: Outcome) {
        let up = { let state = self.state.lock().unwrap(); state.sender().filter(|_| state.current(job)) };
        if let Some(up) = up { drop(up.blocking_send(Up::Code(Answer { list: job.list, result }))) }
    }
}

#[cfg(test)]
pub(crate) mod tests;
