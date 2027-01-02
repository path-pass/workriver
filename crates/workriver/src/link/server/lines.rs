//! Each machine's list of lines to copy, and what it answers (machines.md 5.2). In memory: what
//! a machine said is dropped with the link it said it on.
use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use tokio::sync::{Notify, Semaphore};
use workriver_scan::mirror::{Format, Held, Holds, Reason};
use workriver_unit::Fault;

use super::*;
use crate::code::{self, AGAIN_AFTER, Answer as Told, End, KEPT_FOR, LIST_MOST, List, Mirrors, Outcome as Said, PACE, Row, Rows};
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
    /// opened again and closed has another.
    done: Mutex<HashMap<LineId, Done>>,
}

struct Done {
    repository: RepositoryId,
    end: End,
    /// Whether there was a mirror by the list it was looked for by: one that never was, for a
    /// line whose branch was never made, is not lost.
    copied: bool,
}

/// Why a line's code is not copied, and on which of the two machines that is so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotCopied {
    pub reason: Reason,
    /// On this service's machine, which has the copies. Else on the line's.
    pub here: bool,
}

/// A line of a list that was given.
#[derive(Clone)]
struct Sent {
    repository: RepositoryId,
    row: Row,
    /// Whether the list said that there is a mirror.
    mirrored: bool,
    /// Its repository was left out of the list.
    left_out: bool,
}

impl Lines {
    /// The mirror of `repository` is gone or was made anew: also its ended lines are not in it.
    fn forget(&self, repository: &RepositoryId) {
        self.done.lock().unwrap().retain(|_, done| done.repository != *repository);
    }
}

/// One link's list and the answers to it. **What was given is written only when a list is queued**:
/// until then the one before is what the machine answers.
pub(super) struct Given {
    number: u64,
    /// None: nothing yet.
    rows: Option<Vec<Rows>>,
    /// The lines of `rows`, by the id an answer names.
    index: HashMap<String, Sent>,
    /// The repositories in the list, by the id an answer names.
    repositories: HashMap<String, RepositoryId>,
    /// Those of `rows` left out, because their mirror could not be read or they did not fit.
    left_out: BTreeSet<RepositoryId>,
    /// When those are tried again.
    retry: Option<SystemTime>,
    /// To be given again though no row changed. It stays until a list is queued.
    again: bool,
    /// Counts the stale answers: one that comes while a list is made makes that list obsolete.
    refreshes: u64,
    /// The lines of those answers. What the present list says of them is not so.
    stale: HashSet<LineId>,
    /// The mirrors it found missing, each with the number of the list it answered.
    missing: HashMap<RepositoryId, (u64, Format)>,
    /// The open lines whose change it found in their base, each with that change's head, until a
    /// pass has looked at it or another list is given.
    merged: HashMap<RepositoryId, HashMap<LineId, String>>,
    /// When the mirrors of the lines that are done were last looked for.
    looked: Option<SystemTime>,
    said: HashMap<LineId, Result<(), NotCopied>>,
    /// Held by the list that waits to be written. One at most does, so the next is the newest.
    waiting: Arc<Semaphore>,
}

impl Default for Given {
    fn default() -> Self {
        Given {
            number: 0, rows: None, index: HashMap::new(), repositories: HashMap::new(), left_out: BTreeSet::new(), retry: None,
            again: false, refreshes: 0, stale: HashSet::new(), missing: HashMap::new(), merged: HashMap::new(), looked: None, said: HashMap::new(),
            waiting: Arc::new(Semaphore::new(1)),
        }
    }
}

/// A line of a repository that is not copied.
type Failure = (LineId, RepositoryId, NotCopied);

impl Given {
    /// Keeps `failures`: those that are news, for their line had none or another reason.
    fn fail(&mut self, mut failures: Vec<Failure>) -> Vec<Failure> {
        failures.retain(|(line, _, why)| self.said.insert(line.clone(), Err(why.clone())) != Some(Err(why.clone())));
        failures
    }

    /// A line of the list as it was sent.
    fn of(&self, line: &str) -> Option<&Sent> {
        self.index.get(line).filter(|sent| !sent.left_out)
    }
}

impl Server {
    pub(super) fn wake_lists(&self) { self.lines.wake.notify_one() }

    /// A read found no mirror of `repository`. Only one that was there is lost, and the list that
    /// says so again brings its code; one that never was is not, or a page that reads at each
    /// notice would have the machines answer for ever.
    pub(crate) fn mirror_lost(&self, repository: &RepositoryId) {
        let mut lost = self.lines.done.lock().unwrap().values().any(|done| done.copied && done.repository == *repository);
        for b in self.bound.lock().unwrap().values_mut() {
            let had = b.given.index.values().any(|sent| sent.mirrored && sent.repository == *repository);
            (b.given.again, lost) = (b.given.again || had, lost || had);
        }
        if lost { self.lines.forget(repository); self.wake_lists() }
    }

    /// What is known of a line's code is not what it was.
    fn code_changed(&self) {
        if let Some((_, queue)) = self.data.get() { queue.notice("code") }
    }

    /// Logs and tells what [`Given::fail`] found to be news, after the lock. A repository's lines
    /// that fail alike are one line of the log.
    fn failed(&self, machine: &MachineId, news: &[Failure]) {
        for alike in news.chunk_by(|a, b| (&a.1, &a.2) == (&b.1, &b.2)) {
            let (line, repository, NotCopied { reason, here }) = &alike[0];
            tracing::warn!(%machine, %repository, %line, lines = alike.len(), ?reason, here, "the code of lines could not be copied");
        }
        if !news.is_empty() { self.code_changed() }
    }

    /// Whether a pass was asked for since the last time this was.
    #[cfg(test)]
    pub(crate) fn woken(&self) -> bool {
        futures_util::FutureExt::now_or_never(self.lines.wake.notified()).is_some()
    }

    /// Whether a list waits to be written to a link. It does for a moment after its machine has it:
    /// the writer has still to say that it is written.
    #[cfg(test)]
    pub(crate) fn waits(&self) -> bool {
        self.bound.lock().unwrap().values().any(|b| b.given.waiting.available_permits() == 0)
    }

    /// The machine's queue with no room in it, for as long as this is held.
    #[cfg(test)]
    pub(crate) fn crowded(&self, machine: &MachineId) -> impl Sized + use<> {
        let down = self.bound.lock().unwrap()[machine].down.clone();
        std::iter::from_fn(|| down.clone().try_reserve_owned().ok()).collect::<Vec<_>>()
    }

    /// What was last found of `line` on the link its machine has now: copied, or why not.
    pub fn copied(&self, machine: &MachineId, line: &LineId) -> Option<Result<(), NotCopied>> {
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
        self.lines.done.lock().unwrap().retain(|_, done| done.end.at + KEPT_FOR > now);
        let takers: Vec<_> = self.bound.lock().unwrap().iter()
            .filter(|(_, b)| b.end.is_some() && b.opening.lines).map(|(id, b)| (id.clone(), b.opening.clone())).collect();
        let untold: Vec<_> = takers.iter().filter_map(|(id, opening)| {
            self.make_missing(id, opening, mirrors, now);
            self.tell_merged(id, opening, mirrors)
        }).collect();
        takers.iter().filter_map(|(id, opening)| self.list(id, opening, mirrors, now).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "cannot read the lines of a machine");
            Some(RETRY)
        })).chain(untold).min()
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
                let Some(done) = done.get(&l.line).filter(|done| l.end() == Some(&done.end.id)) else { return true };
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
        // Before anything is read, also which lines are done: a stale answer from here on makes
        // what is read obsolete.
        let Some((waiting, looked, refreshes, number, left_out_before)) = self.given(id, opening, |b| {
            let g = &b.given;
            (g.waiting.clone(), g.looked, g.refreshes, g.number + 1, g.left_out.clone())
        }) else { return Ok(None) };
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
        let over = rows.iter().flat_map(|r| &r.lines).filter_map(|l| l.ended.as_ref()).map(|end| left(end.at + KEPT_FOR)).min();
        let Some((changed, retry)) = self.given(id, opening, |b| {
            let g = &mut b.given;
            g.looked = look.or(g.looked);
            // Also when it still has the lines in its list: it is to push them again.
            g.again |= gone;
            (g.again || g.rows.as_ref() != Some(&rows), g.retry)
        }) else { return Ok(None) };
        if !changed && retry.is_none_or(|at| at > now) {
            return Ok(over.into_iter().chain(look_again).chain(retry.map(left)).min());
        }
        let encoded = |v: serde_json::Result<Vec<u8>>| v.map(|v| v.len()).map_err(|e| Reason::Other { detail: e.to_string() });
        let mut list = List { number, repositories: Vec::new() };
        // Its number and brackets; then each repository, with a comma from the second on.
        let mut room = LIST_MOST - encoded(serde_json::to_vec(&list)).expect("a number is encoded");
        let mut unread = HashMap::new();
        for r in &rows {
            let listed = r.listed(mirrors).and_then(|listed| {
                let size = encoded(serde_json::to_vec(&listed))? + usize::from(!list.repositories.is_empty());
                room = room.checked_sub(size).ok_or(Reason::Other { detail: "the list of the lines to copy is too long".into() })?;
                Ok(listed)
            });
            match listed {
                Ok(listed) => list.repositories.push(listed),
                Err(reason) => { unread.insert(r.repository.clone(), reason); }
            }
        }
        // All that takes a walk over the lines is made here, not under the lock all links share.
        let retry = (!unread.is_empty()).then(|| now + AGAIN_AFTER);
        let left_out: BTreeSet<_> = unread.keys().cloned().collect();
        let same = !changed && left_out == left_out_before;
        let mirrored: HashSet<_> = list.repositories.iter().filter(|r| r.format.is_some()).map(|r| r.id.as_str()).collect();
        let (mut index, mut repositories, mut failures, mut recovered) = (HashMap::new(), HashMap::new(), Vec::new(), Vec::new());
        for r in &rows {
            let (reason, mirrored) = (unread.get(&r.repository), mirrored.contains(r.repository.as_str()));
            let back = reason.is_none() && left_out_before.contains(&r.repository);
            if reason.is_none() { repositories.insert(r.repository.to_string(), r.repository.clone()); }
            for l in &r.lines {
                index.insert(l.line.to_string(), Sent { repository: r.repository.clone(), row: l.clone(), mirrored, left_out: reason.is_some() });
                if let Some(reason) = reason { failures.push((l.line.clone(), r.repository.clone(), NotCopied { reason: reason.clone(), here: true })) }
                if back { recovered.push(l.line.clone()) }
            }
        }
        // `before`: the list it replaced, dropped after the lock.
        let (put_off, news, _before) = self.given(id, opening, |b| {
            let g = &mut b.given;
            // What was read may be from before the push that answer is about.
            if g.refreshes != refreshes { return (true, vec![], None) }
            if same {
                g.retry = retry;
                return (false, g.fail(failures), None);
            }
            // The link is not ended for a list, as it is for an order.
            let Ok(place_in_queue) = b.down.try_reserve() else {
                g.again = true;
                return (true, vec![], None);
            };
            for line in &recovered { g.said.remove(line); }
            // A success was said of the end it names, not of a later one.
            g.said.retain(|line, said| index.get(line.as_str()).is_some_and(|now| {
                said.is_err() || g.index.get(line.as_str()).is_some_and(|before| before.row.end() == now.row.end())
            }));
            let news = g.fail(failures);
            let before = (g.rows.replace(rows), std::mem::replace(&mut g.index, index), std::mem::replace(&mut g.repositories, repositories));
            (g.number, g.left_out, g.retry, g.again) = (number, left_out, retry, false);
            g.stale.clear();
            // Found by the list before, which can have given the line another base.
            g.merged.clear();
            place_in_queue.send((Down::Lines(list), Some(place)));
            (false, news, Some(before))
        }).unwrap_or_default();
        self.failed(id, &news);
        let put_off = put_off.then_some(PACE);
        Ok(over.into_iter().chain(look_again).chain(retry.map(left)).chain(put_off).min())
    }

    /// Makes the mirrors a machine asked for. One that is there is never replaced.
    fn make_missing(&self, id: &MachineId, opening: &Arc<Opening>, mirrors: &dyn Mirrors, now: SystemTime) {
        for (repository, (number, format)) in self.given(id, opening, |b| std::mem::take(&mut b.given.missing)).unwrap_or_default() {
            let there = mirrors.format(&repository);
            // That took a while: whether the machine may still ask for it is decided now.
            let lines = match self.asks(id, opening, number, &repository, now) {
                Ok(lines) if lines.is_empty() => continue,
                Ok(lines) => lines,
                Err(e) => {
                    tracing::warn!(error = %e, "cannot read the lines of a machine");
                    // Asked again by the look after the next list.
                    self.given(id, opening, |b| b.given.again = true);
                    continue;
                }
            };
            let (reason, again) = match there {
                Ok(there) if there == format => (None, true),
                Ok(_) => (Some(Reason::OtherFormat), true),
                Err(Reason::NoMirror) => match mirrors.make(&repository, format) {
                    Ok(()) => {
                        // It is empty: also the lines that ended, and every machine's.
                        self.lines.forget(&repository);
                        for b in self.bound.lock().unwrap().values_mut() {
                            b.given.again |= b.given.repositories.contains_key(repository.as_str());
                        }
                        (None, true)
                    }
                    // No list: the look it asks for would answer the same at once. The next
                    // look that has a cause of its own asks again.
                    Err(reason) => (Some(reason), false),
                },
                Err(reason) => (Some(reason), false),
            };
            // The repository of another format is the machine's; all else that fails here fails here.
            let why = reason.map(|reason| NotCopied { here: reason != Reason::OtherFormat, reason });
            let failures = why.map(|why| lines.into_iter().map(|line| (line, repository.clone(), why.clone())).collect()).unwrap_or_default();
            let news = self.given(id, opening, |b| {
                b.given.again |= again;
                b.given.fail(failures)
            });
            self.failed(id, &news.unwrap_or_default());
        }
    }

    /// Hands on what the machine found merged, where the copy here holds a change with that head:
    /// whether the user is told is `merges`' to say (X26). What could not be read or written stays
    /// for a later pass, at the latest the one due after what this returns, as for a list. What was
    /// looked at is done: a report that comes again, as one does after the next list, is looked at again.
    fn tell_merged(&self, id: &MachineId, opening: &Arc<Opening>, mirrors: &dyn Mirrors) -> Option<Duration> {
        let (parts, _) = self.data.get()?;
        let mut found = self.given(id, opening, |b| {
            let mut found = std::mem::take(&mut b.given.merged);
            // What the machine said of a line before a stale answer is in doubt.
            found.retain(|_, lines| {
                lines.retain(|line, _| !b.given.stale.contains(line));
                !lines.is_empty()
            });
            found
        })?;
        let mut wait = None;
        found.retain(|repository, lines| {
            let Ok(pairs) = mirrors.pairs(repository) else {
                wait = wait.or(Some(AGAIN_AFTER));
                return true;
            };
            let pairs: HashMap<_, _> = pairs.into_iter().collect();
            lines.retain(|line, commit| {
                let Some(Holds::Pair(Held { pair, .. })) = pairs.get(line.as_str()) else { return false };
                if pair.head != *commit || pair.base.as_ref().is_none_or(|base| base == commit) { return false }
                let Err(e) = parts.merges.found_merged(id, line, (&pair.of.branch, &pair.of.base), commit) else { return false };
                tracing::warn!(error = ?e, machine = %id, %line, "a merge that was found could not be looked at");
                // A refusal would be the same again.
                let failed = matches!(e, crate::access::Error::Fault(_));
                if failed { wait = Some(RETRY) }
                failed
            });
            !lines.is_empty()
        });
        self.given(id, opening, |b| for (repository, lines) in found {
            let queue = b.given.merged.entry(repository).or_default();
            // What came meanwhile is newer.
            for (line, commit) in lines { queue.entry(line).or_insert(commit); }
        });
        wait
    }

    /// The lines of `repository` still to copy among those that list `number` gave the machine on
    /// this link; with none, it may not ask for the mirror. **The rows are read first**: a link
    /// that is bound after the read was bound at it, so all of this held at the read, and a
    /// removal is wholly before it or after.
    fn asks(&self, id: &MachineId, opening: &Arc<Opening>, number: u64, repository: &RepositoryId, now: SystemTime) -> Result<Vec<LineId>, Fault> {
        let mut rows = self.rows(id, now)?;
        self.without_done(&mut rows);
        let mut lines: Vec<_> = rows.into_iter().filter(|r| r.repository == *repository).flat_map(|r| r.lines).map(|l| l.line).collect();
        Ok(self.given(id, opening, |b| {
            if b.given.number != number { return Vec::new() }
            lines.retain(|line| b.given.of(line.as_str()).is_some());
            lines
        }).unwrap_or_default())
    }
}

impl Binding<'_> {
    /// A machine's answer decides nothing but this: which of the lines it was given are copied,
    /// and whether it is to be given the list again. Only one to the list it has now does, but
    /// for a stale one.
    pub(super) async fn said(&self, Told { list, result }: Told) -> anyhow::Result<()> {
        let (db, id) = (self.server.db.clone(), self.id.clone());
        // Its removal is recorded before its link is ended.
        if !tokio::task::spawn_blocking(move || db.read(|v| projects::active(db.as_ref(), v, &id))).await?? { return Ok(()) }
        // Another machine's text can be long: it is cleaned before the lock.
        let result = match result {
            Said::Failed { line, reason } => Said::Failed { line, reason: reason.received() },
            result => result,
        };
        // For after the lock. Each arrival is news, for it does not say what was copied, and each new failure.
        let (mut arrived, mut failed) = (false, Vec::new());
        self.current(|b| {
            if b.end.is_none() || !b.opening.lines { return }
            let g = &mut b.given;
            // Number 0 is of no list. A stale answer to an earlier list counts too: the present
            // one was on its way and can have been read before the push landed. It has the list
            // made again, and nothing else.
            let counts = list == g.number || matches!(result, Said::Stale { .. }) && list < g.number;
            if list == 0 || !counts { return }
            // A pass is asked for only by what can change a list, and once until it is made.
            let news = match result {
                Said::Arrived { line, ended, merged } => {
                    let Some(Sent { repository, row, mirrored: copied, .. }) = g.of(&line).cloned() else { return };
                    // A look for another end has not seen the last commits of this one.
                    if ended.as_deref() != row.end() { return }
                    // It was compared with what the mirror no longer holds.
                    if g.stale.contains(&row.line) { return }
                    g.said.insert(row.line.clone(), Ok(()));
                    arrived = true;
                    match (row.ended, merged) {
                        // The list said that it ended, so the look has seen its last commits.
                        (Some(end), _) => {
                            let id = end.id.clone();
                            let was = self.server.lines.done.lock().unwrap().insert(row.line, Done { repository, end, copied });
                            was.is_none_or(|was| was.end.id != id)
                        }
                        // For the next pass, which reads the copies: not the link's to wait for.
                        (None, Some(commit)) => {
                            g.merged.entry(repository).or_default().insert(row.line, commit);
                            true
                        }
                        (None, None) => false,
                    }
                }
                Said::Failed { line, reason } => {
                    let Some((line, repository)) = g.of(&line).map(|sent| (sent.row.line.clone(), sent.repository.clone())) else { return };
                    failed = g.fail(vec![(line, repository, NotCopied { reason, here: false })]);
                    false
                }
                Said::Stale { line } => {
                    // Also one that the present list left out: the next may have it.
                    let Some(line) = g.index.get(&line).map(|sent| sent.row.line.clone()) else { return };
                    g.refreshes += 1;
                    if list == g.number {
                        // What it said of the line before is in doubt.
                        self.server.lines.done.lock().unwrap().remove(&line);
                        if g.said.get(&line) == Some(&Ok(())) { g.said.remove(&line); }
                    }
                    g.stale.insert(line);
                    !std::mem::replace(&mut g.again, true)
                }
                Said::NoMirror { repository, format } => {
                    let Some(repository) = g.repositories.get(&repository).cloned() else { return };
                    if g.missing.get(&repository).is_some_and(|(number, _)| *number == list) { return }
                    g.missing.insert(repository, (list, format));
                    true
                }
            };
            if news { self.server.lines.wake.notify_one() }
        });
        if arrived { self.server.code_changed() }
        self.server.failed(&self.id, &failed);
        Ok(())
    }
}
