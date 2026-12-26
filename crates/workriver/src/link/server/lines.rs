//! Each machine's list of lines to copy, and what it answers (machines.md 5.2). In memory: what
//! a machine said is dropped with the link it said it on.
use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use tokio::sync::{Notify, Semaphore};
use workriver_scan::mirror::{Format, Reason};
use workriver_unit::Fault;

use super::*;
use crate::code::{self, AGAIN_AFTER, Answer as Told, KEPT_FOR, LIST_MOST, List, Mirrors, Outcome as Said, PACE, Row, Rows};
use crate::ids::{LineId, RepositoryId};
use crate::work;

/// After a read of the database that failed.
const RETRY: Duration = Duration::from_secs(5);

/// What outlives a link.
#[derive(Default)]
pub(super) struct Lines {
    wake: Arc<Notify>,
    /// When the last pass was.
    passed: Mutex<Option<SystemTime>>,
    /// The ended lines a look succeeded for after their end, each with that end: a line
    /// reopened and closed again is not among them.
    done: Mutex<HashMap<LineId, Done>>,
}

struct Done {
    repository: RepositoryId,
    ended_at: SystemTime,
    /// Whether there was a mirror by the list it was looked for by: one that never was, for a
    /// line whose branch was never made, is not lost.
    copied: bool,
}

/// A line as it was given.
#[derive(Clone)]
struct Sent {
    repository: RepositoryId,
    row: Row,
    mirrored: bool,
}

impl Lines {
    /// The mirror of `repository` is gone or was made anew: also its ended lines are not in it.
    fn forget(&self, repository: &RepositoryId) {
        self.done.lock().unwrap().retain(|_, done| done.repository != *repository);
    }
}

/// One link's list and the answers to it.
pub(super) struct Given {
    number: u64,
    /// As last given. None: nothing yet.
    rows: Option<Vec<Rows>>,
    /// The lines of `rows`, by the id an answer names.
    index: HashMap<String, Sent>,
    /// Those of `rows` left out, because their mirror could not be read or they did not fit,
    /// until the time.
    left_out: BTreeSet<RepositoryId>,
    retry: Option<SystemTime>,
    /// To be given again though no row changed.
    again: bool,
    /// The mirrors it found missing, each with the number of the list it answered.
    missing: Vec<(u64, RepositoryId, Format)>,
    /// When the mirrors of the lines that are done were last looked for.
    looked: Option<SystemTime>,
    said: HashMap<LineId, Result<(), Reason>>,
    /// Held by the list that waits to be written. One at most does, so the next is the newest.
    waiting: Arc<Semaphore>,
}

impl Default for Given {
    fn default() -> Self {
        Given {
            number: 0, rows: None, index: HashMap::new(), left_out: BTreeSet::new(), retry: None, again: false,
            missing: Vec::new(), looked: None, said: HashMap::new(), waiting: Arc::new(Semaphore::new(1)),
        }
    }
}

impl Given {
    fn holds(&self, repository: &RepositoryId) -> bool {
        self.rows.iter().flatten().any(|r| r.repository == *repository)
    }

    /// A line of the list as it was sent.
    fn of(&self, line: &str) -> Option<&Sent> {
        self.index.get(line).filter(|sent| !self.left_out.contains(&sent.repository))
    }

    fn failed(&mut self, repository: &RepositoryId, reason: &Reason) {
        for line in self.rows.iter().flatten().filter(|r| r.repository == *repository).flat_map(|r| &r.lines) {
            self.said.insert(line.line.clone(), Err(reason.clone()));
        }
    }
}

impl Server {
    pub(super) fn wake_lists(&self) { self.lines.wake.notify_one() }

    /// Whether a pass was asked for since the last time this was.
    #[cfg(test)]
    pub(crate) fn woken(&self) -> bool {
        futures_util::FutureExt::now_or_never(self.lines.wake.notified()).is_some()
    }

    /// What the machine last said of `line` on the link it has now: copied, or why not.
    pub fn copied(&self, machine: &MachineId, line: &LineId) -> Option<Result<(), Reason>> {
        self.bound.lock().unwrap().get(machine).filter(|b| b.end.is_some())?.given.said.get(line).cloned()
    }

    /// Gives each machine its list at the opening of its link and after each change, for as
    /// long as the service runs. The only caller of [`Server::lists`]: one mirror is made at a
    /// time.
    pub(crate) async fn keep_lists(self: Arc<Self>, mirrors: Arc<dyn Mirrors>) {
        let wake = || { let wake = self.lines.wake.clone(); Box::new(move || wake.notify_one()) };
        work::watch(self.db.as_ref(), wake());
        projects::watch(self.db.as_ref(), wake());
        loop {
            let (server, at) = (self.clone(), mirrors.clone());
            let wait = tokio::task::spawn_blocking(move || server.lists(at.as_ref(), crate::ids::now())).await.unwrap_or_else(|e| {
                tracing::error!(error = %e, "the lists of lines to copy could not be made");
                Some(AGAIN_AFTER)
            });
            let timer = async {
                match wait {
                    Some(wait) => tokio::time::sleep(wait).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = self.lines.wake.notified() => {}
                _ = timer => {}
            }
        }
    }

    /// One pass at `now`: the mirrors asked for, then each list that is not what its machine
    /// has. In how long the next is due with no change.
    pub(crate) fn lists(&self, mirrors: &dyn Mirrors, now: SystemTime) -> Option<Duration> {
        {
            let mut passed = self.lines.passed.lock().unwrap();
            // A clock set back puts nothing off.
            let since = passed.and_then(|at| now.duration_since(at).ok());
            if let Some(rest) = since.and_then(|since| PACE.checked_sub(since)).filter(|rest| !rest.is_zero()) { return Some(rest) }
            *passed = Some(now);
        }
        self.lines.done.lock().unwrap().retain(|_, done| done.ended_at + KEPT_FOR > now);
        let takers: Vec<_> = self.bound.lock().unwrap().iter()
            .filter(|(_, b)| b.end.is_some() && b.opening.lines).map(|(id, b)| (id.clone(), b.opening.clone())).collect();
        for (id, opening) in &takers { self.make_missing(id, opening, mirrors, now) }
        takers.iter().filter_map(|(id, opening)| self.list(id, opening, mirrors, now).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "cannot read the lines of a machine");
            Some(RETRY)
        })).min()
    }

    fn rows(&self, id: &MachineId, now: SystemTime) -> Result<Vec<Rows>, Fault> {
        self.db.read(|v| code::rows(self.db.as_ref(), v, id, now))
    }

    /// Takes the lines that are done out of `rows`: the repositories whose mirror had them.
    fn without_done(&self, rows: &mut Vec<Rows>) -> Vec<RepositoryId> {
        let done = self.lines.done.lock().unwrap();
        let mut had = Vec::new();
        for r in rows.iter_mut() {
            let mut copied = false;
            r.lines.retain(|l| {
                let Some(done) = done.get(&l.line).filter(|done| Some(done.ended_at) == l.ended_at) else { return true };
                copied |= done.copied;
                false
            });
            if copied { had.push(r.repository.clone()) }
        }
        rows.retain(|r| !r.lines.is_empty());
        had
    }

    /// `f` on the binding that `opening` made, while it is the one that is bound.
    fn given<T>(&self, id: &MachineId, opening: &Arc<Opening>, f: impl FnOnce(&mut Bound) -> T) -> Option<T> {
        self.bound.lock().unwrap().get_mut(id).filter(|b| b.end.is_some() && Arc::ptr_eq(&b.opening, opening)).map(f)
    }

    fn list(&self, id: &MachineId, opening: &Arc<Opening>, mirrors: &dyn Mirrors, now: SystemTime) -> Result<Option<Duration>, Fault> {
        let Some((waiting, looked)) = self.given(id, opening, |b| (b.given.waiting.clone(), b.given.looked)) else { return Ok(None) };
        let Ok(place) = waiting.try_acquire_owned() else { return Ok(Some(PACE)) };
        let mut rows = self.rows(id, now)?;
        let left = |at: SystemTime| at.duration_since(now).unwrap_or_default();
        // No machine is given the lines that are done, so none would say that their mirror is
        // gone: it is looked for here, at the first pass of a link and then once in a while.
        let done = self.without_done(&mut rows);
        let mut gone = false;
        let look = (!done.is_empty()).then(|| looked.filter(|at| *at <= now && now < *at + AGAIN_AFTER).unwrap_or_else(|| {
            for repository in done.iter().filter(|r| mirrors.format(r) == Err(Reason::NoMirror)) {
                self.lines.forget(repository);
                gone = true;
            }
            now
        }));
        if gone {
            rows = self.rows(id, now)?;
            self.without_done(&mut rows);
        }
        let look_again = look.map(|at| left(at + AGAIN_AFTER));
        let over = rows.iter().flat_map(|r| &r.lines).filter_map(|l| l.ended_at).map(|at| left(at + KEPT_FOR)).min();
        // Taken before the mirrors are read: what a machine says meanwhile asks for another.
        let Some((changed, retry)) = self.given(id, opening, |b| {
            let g = &mut b.given;
            g.looked = look.or(g.looked);
            // Also when it still has the lines in its list: it is to push them again.
            (std::mem::take(&mut g.again) || gone || g.rows.as_ref() != Some(&rows), g.retry)
        }) else { return Ok(None) };
        if !changed && retry.is_none_or(|at| at > now) {
            return Ok(over.into_iter().chain(look_again).chain(retry.map(left)).min());
        }
        let (mut repositories, mut unread, mut room) = (Vec::new(), Vec::new(), LIST_MOST);
        for r in &rows {
            let listed = r.listed(mirrors).and_then(|listed| {
                let size = serde_json::to_vec(&listed).map_err(|e| Reason::Other { detail: e.to_string() })?.len();
                room = room.checked_sub(size).ok_or(Reason::Other { detail: "the list of the lines to copy is too long".into() })?;
                Ok(listed)
            });
            match listed {
                Ok(listed) => repositories.push(listed),
                Err(reason) => {
                    tracing::warn!(repository = %r.repository, ?reason, "the lines of a repository cannot be listed");
                    unread.push((r.repository.clone(), reason));
                }
            }
        }
        let retry = (!unread.is_empty()).then(|| now + AGAIN_AFTER);
        let mirrored: HashSet<_> = repositories.iter().filter(|r| r.format.is_some()).map(|r| r.id.as_str()).collect();
        let index: HashMap<_, _> = rows.iter().flat_map(|r| {
            let mirrored = mirrored.contains(r.repository.as_str());
            r.lines.iter().map(move |l| (l.line.to_string(), Sent { repository: r.repository.clone(), row: l.clone(), mirrored }))
        }).collect();
        let full = self.given(id, opening, |b| {
            let g = &mut b.given;
            let left_out: BTreeSet<_> = unread.iter().map(|(id, _)| id.clone()).collect();
            let same = !changed && left_out == g.left_out;
            let read_again: Vec<_> = g.left_out.difference(&left_out).cloned().collect();
            for line in rows.iter().filter(|r| read_again.contains(&r.repository)).flat_map(|r| &r.lines) {
                g.said.remove(&line.line);
            }
            g.said.retain(|line, _| index.contains_key(line.as_str()));
            (g.rows, g.index, g.left_out, g.retry) = (Some(rows), index, left_out, retry);
            for (repository, reason) in &unread { g.failed(repository, reason) }
            if same { return false }
            g.number += 1;
            let list = List { number: g.number, repositories };
            // The link is not ended for it, as it is for an order.
            g.again = b.down.try_send((Down::Lines(list), Some(place))).is_err();
            g.again
        });
        let full = (full == Some(true)).then_some(PACE);
        Ok(over.into_iter().chain(look_again).chain(retry.map(left)).chain(full).min())
    }

    /// Makes the mirrors a machine asked for. One that is there is never replaced.
    fn make_missing(&self, id: &MachineId, opening: &Arc<Opening>, mirrors: &dyn Mirrors, now: SystemTime) {
        for (number, repository, format) in self.given(id, opening, |b| std::mem::take(&mut b.given.missing)).unwrap_or_default() {
            let there = mirrors.format(&repository);
            // That took a while: whether the machine may still ask for it is decided now.
            match self.asks(id, opening, number, &repository, now) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => {
                    tracing::warn!(error = %e, "cannot read the lines of a machine");
                    // Asked again by the look after the next list.
                    self.given(id, opening, |b| b.given.again = true);
                    continue;
                }
            }
            let (reason, again) = match there {
                Ok(there) if there == format => (None, true),
                Ok(_) => (Some(Reason::OtherFormat), true),
                Err(Reason::NoMirror) => match mirrors.make(&repository, format) {
                    Ok(()) => {
                        // It is empty: also the lines that ended, and every machine's.
                        self.lines.forget(&repository);
                        for b in self.bound.lock().unwrap().values_mut() {
                            b.given.again |= b.given.holds(&repository);
                        }
                        (None, true)
                    }
                    // No list: the look it asks for would answer the same at once. The next
                    // look that has a cause of its own asks again.
                    Err(reason) => (Some(reason), false),
                },
                Err(reason) => (Some(reason), false),
            };
            self.given(id, opening, |b| {
                b.given.again |= again;
                if let Some(reason) = reason { b.given.failed(&repository, &reason) }
            });
        }
    }

    /// Whether `repository` still has a line to copy among those that list `number` gave the
    /// machine on this link. **The rows are read first**: a link that is bound after the read was
    /// bound at it, so all of this held at the read, and a removal is wholly before it or after.
    fn asks(&self, id: &MachineId, opening: &Arc<Opening>, number: u64, repository: &RepositoryId, now: SystemTime) -> Result<bool, Fault> {
        let mut rows = self.rows(id, now)?;
        self.without_done(&mut rows);
        let mut lines = rows.iter().filter(|r| r.repository == *repository).flat_map(|r| &r.lines);
        Ok(self.given(id, opening, |b| b.given.number == number && lines.any(|l| b.given.of(l.line.as_str()).is_some())).unwrap_or(false))
    }
}

impl Binding<'_> {
    /// A machine's answer decides nothing but this: which of the lines it was given are copied,
    /// and whether it is to be given the list again. Only one to the list it has now does.
    pub(super) async fn said(&self, Told { list, result }: Told) -> anyhow::Result<()> {
        let (db, id) = (self.server.db.clone(), self.id.clone());
        // Its removal is recorded before its link is ended.
        if !tokio::task::spawn_blocking(move || db.read(|v| projects::active(db.as_ref(), v, &id))).await?? { return Ok(()) }
        self.current(|b| {
            // Number 0 is of no list: none was given yet.
            if b.end.is_none() || !b.opening.lines || list == 0 || list != b.given.number { return }
            let g = &mut b.given;
            // A pass is asked for only by what can change a list, and once until it is made.
            let news = match result {
                Said::Arrived { line } => {
                    let Some(Sent { repository, row, mirrored: copied }) = g.of(&line).cloned() else { return };
                    g.said.insert(row.line.clone(), Ok(()));
                    // The list said that it ended, so the look has seen its last commits.
                    row.ended_at.is_some_and(|ended_at| {
                        let was = self.server.lines.done.lock().unwrap().insert(row.line, Done { repository, ended_at, copied });
                        was.is_none_or(|was| was.ended_at != ended_at)
                    })
                }
                Said::Failed { line, reason } => {
                    let Some(line) = g.of(&line).map(|sent| sent.row.line.clone()) else { return };
                    g.said.insert(line, Err(reason.received()));
                    false
                }
                Said::Stale { line } => g.of(&line).is_some() && !std::mem::replace(&mut g.again, true),
                Said::NoMirror { repository, format } => {
                    let Some(repository) = g.rows.iter().flatten().map(|r| &r.repository)
                        .find(|r| r.as_str() == repository && !g.left_out.contains(r)).cloned() else { return };
                    if g.missing.iter().any(|(_, r, _)| *r == repository) { return }
                    g.missing.push((list, repository, format));
                    true
                }
            };
            if news { self.server.lines.wake.notify_one() }
        });
        Ok(())
    }
}
