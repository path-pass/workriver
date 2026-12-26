//! Each machine's list of lines to copy, and what it answers (machines.md 5.2). In memory: what
//! a machine said is dropped with the link it said it on.
use std::collections::BTreeSet;
use std::time::Duration;

use tokio::sync::Notify;
use workriver_scan::mirror::{Format, Reason};
use workriver_unit::Fault;

use super::*;
use crate::code::{self, AGAIN_AFTER, Answer as Told, KEPT_FOR, List, Mirrors, Outcome as Said, Rows};
use crate::ids::{LineId, RepositoryId};
use crate::work;

/// After a read of the database that failed.
const RETRY: Duration = Duration::from_secs(5);

/// What outlives a link.
#[derive(Default)]
pub(super) struct Lines {
    wake: Arc<Notify>,
    /// The ended lines a look succeeded for after their end, each with that end: a line
    /// reopened and closed again is not among them.
    done: Mutex<HashMap<LineId, (RepositoryId, SystemTime)>>,
}

/// One link's list and the answers to it.
#[derive(Default)]
pub(super) struct Given {
    number: u64,
    /// As last given. None: nothing yet.
    rows: Option<Vec<Rows>>,
    /// Those of `rows` left out, because their mirror could not be read, until the time.
    left_out: BTreeSet<RepositoryId>,
    retry: Option<SystemTime>,
    /// To be given again though no row changed.
    again: bool,
    /// The mirrors it found missing.
    missing: Vec<(RepositoryId, Format)>,
    said: HashMap<LineId, Result<(), Reason>>,
}

impl Given {
    fn holds(&self, repository: &RepositoryId) -> bool {
        self.rows.iter().flatten().any(|r| r.repository == *repository)
    }

    /// The repositories in the list as it was sent.
    fn sent(&self) -> impl Iterator<Item = &Rows> {
        self.rows.iter().flatten().filter(|r| !self.left_out.contains(&r.repository))
    }

    fn failed(&mut self, repository: &RepositoryId, reason: &Reason) {
        for line in self.rows.iter().flatten().filter(|r| r.repository == *repository).flat_map(|r| &r.lines) {
            self.said.insert(line.line.clone(), Err(reason.clone()));
        }
    }
}

impl Server {
    pub(super) fn wake_lists(&self) { self.lines.wake.notify_one() }

    /// What the machine last said of `line` on the link it has now: copied, or why not.
    pub fn copied(&self, machine: &MachineId, line: &LineId) -> Option<Result<(), Reason>> {
        self.bound.lock().unwrap().get(machine)?.given.said.get(line).cloned()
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
        self.make_missing(mirrors, now);
        self.lines.done.lock().unwrap().retain(|_, (_, at)| *at + KEPT_FOR > now);
        let takers: Vec<_> = self.bound.lock().unwrap().iter()
            .filter(|(_, b)| b.end.is_some() && b.opening.lines).map(|(id, b)| (id.clone(), b.opening.clone())).collect();
        takers.iter().filter_map(|(id, opening)| self.list(id, opening, mirrors, now).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "cannot read the lines of a machine");
            Some(RETRY)
        })).min()
    }

    fn rows(&self, id: &MachineId, now: SystemTime) -> Result<Vec<Rows>, Fault> {
        self.db.read(|v| code::rows(self.db.as_ref(), v, id, now))
    }

    /// `f` on the binding that `opening` made, while it is the one that is bound.
    fn given<T>(&self, id: &MachineId, opening: &Arc<Opening>, f: impl FnOnce(&mut Bound) -> T) -> Option<T> {
        self.bound.lock().unwrap().get_mut(id).filter(|b| b.end.is_some() && Arc::ptr_eq(&b.opening, opening)).map(f)
    }

    fn list(&self, id: &MachineId, opening: &Arc<Opening>, mirrors: &dyn Mirrors, now: SystemTime) -> Result<Option<Duration>, Fault> {
        let mut rows = self.rows(id, now)?;
        {
            let done = self.lines.done.lock().unwrap();
            for r in &mut rows {
                r.lines.retain(|l| l.ended_at.is_none_or(|at| done.get(&l.line).is_none_or(|(_, done)| *done != at)));
            }
        }
        rows.retain(|r| !r.lines.is_empty());
        let left = |at: SystemTime| at.duration_since(now).unwrap_or_default();
        let over = rows.iter().flat_map(|r| &r.lines).filter_map(|l| l.ended_at).map(|at| left(at + KEPT_FOR)).min();
        // Taken before the mirrors are read: what a machine says meanwhile asks for another.
        let Some((changed, retry)) = self.given(id, opening, |b| {
            let g = &mut b.given;
            (std::mem::take(&mut g.again) || g.rows.as_ref() != Some(&rows), g.retry)
        }) else { return Ok(None) };
        if !changed && retry.is_none_or(|at| at > now) {
            return Ok(over.into_iter().chain(retry.map(left)).min());
        }
        let mut repositories = Vec::new();
        let mut unread = Vec::new();
        for r in &rows {
            match r.listed(mirrors) {
                Ok(listed) => repositories.push(listed),
                Err(reason) => {
                    tracing::warn!(repository = %r.repository, ?reason, "a mirror cannot be read");
                    unread.push((r.repository.clone(), reason));
                }
            }
        }
        let retry = (!unread.is_empty()).then(|| now + AGAIN_AFTER);
        let full = self.given(id, opening, |b| {
            let g = &mut b.given;
            let left_out: BTreeSet<_> = unread.iter().map(|(id, _)| id.clone()).collect();
            let same = !changed && left_out == g.left_out;
            let read_again: Vec<_> = g.left_out.difference(&left_out).cloned().collect();
            for line in rows.iter().filter(|r| read_again.contains(&r.repository)).flat_map(|r| &r.lines) {
                g.said.remove(&line.line);
            }
            g.said.retain(|line, _| rows.iter().flat_map(|r| &r.lines).any(|l| l.line == *line));
            (g.rows, g.left_out, g.retry) = (Some(rows), left_out, retry);
            for (repository, reason) in &unread { g.failed(repository, reason) }
            if same { return None }
            g.number += 1;
            let list = List { number: g.number, repositories };
            b.down.try_send((Down::Lines(list), None)).is_err().then(|| b.down.clone())
        }).flatten();
        // As with an order: the next opening is given it.
        if let Some(down) = full { self.end_if_current(id, &down) }
        Ok(over.into_iter().chain(retry.map(left)).min())
    }

    /// A mirror is made for a repository that is in the machine's list now and has none. One
    /// that is there is never replaced.
    fn make_missing(&self, mirrors: &dyn Mirrors, now: SystemTime) {
        let asked: Vec<_> = self.bound.lock().unwrap().iter_mut().filter(|(_, b)| b.end.is_some())
            .flat_map(|(id, b)| std::mem::take(&mut b.given.missing).into_iter().map(|(r, f)| (id.clone(), b.opening.clone(), r, f)).collect::<Vec<_>>())
            .collect();
        for (id, opening, repository, format) in asked {
            match self.rows(&id, now) {
                Ok(rows) if rows.iter().any(|r| r.repository == repository) => {}
                Ok(_) => continue,
                Err(e) => {
                    tracing::warn!(error = %e, "cannot read the lines of a machine");
                    // Asked again by the look after the next list.
                    self.given(&id, &opening, |b| b.given.again = true);
                    continue;
                }
            }
            let (reason, again) = match mirrors.format(&repository) {
                Ok(there) if there == format => (None, true),
                Ok(_) => (Some(Reason::OtherFormat), true),
                Err(Reason::NoMirror) => match mirrors.make(&repository, format) {
                    Ok(()) => {
                        // It is empty: also the lines that ended, and every machine's.
                        self.lines.done.lock().unwrap().retain(|_, (of, _)| *of != repository);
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
            self.given(&id, &opening, |b| {
                b.given.again |= again;
                if let Some(reason) = reason { b.given.failed(&repository, &reason) }
            });
        }
    }
}

impl Binding<'_> {
    /// A machine's answer decides nothing but this: which of the lines it was given are copied,
    /// and whether it is to be given the list again.
    pub(super) async fn said(&self, Told { list, result }: Told) -> anyhow::Result<()> {
        let (db, id) = (self.server.db.clone(), self.id.clone());
        // Its removal is recorded before its link is ended.
        if !tokio::task::spawn_blocking(move || db.read(|v| projects::active(db.as_ref(), v, &id))).await?? { return Ok(()) }
        self.current(|b| {
            let g = &mut b.given;
            let of = |line: &str| g.sent().find_map(|r| r.lines.iter().find(|l| l.line.as_str() == line).map(|l| (r.repository.clone(), l.clone())));
            match result {
                Said::Arrived { line } => {
                    let Some((repository, row)) = of(&line) else { return };
                    // Only a look made after the end was listed has seen the last commits.
                    if let Some(at) = row.ended_at && list == g.number {
                        self.server.lines.done.lock().unwrap().insert(row.line.clone(), (repository, at));
                    }
                    g.said.insert(row.line, Ok(()));
                }
                Said::Failed { line, reason } => {
                    let Some((_, row)) = of(&line) else { return };
                    g.said.insert(row.line, Err(code::bounded(reason)));
                    return;
                }
                Said::Stale { line } => {
                    if of(&line).is_none() { return }
                    g.again = true;
                }
                Said::NoMirror { repository, format } => {
                    let Some(repository) = g.sent().map(|r| &r.repository).find(|r| r.as_str() == repository).cloned() else { return };
                    if g.missing.iter().any(|(r, _)| *r == repository) { return }
                    g.missing.push((repository, format));
                }
            }
            self.server.lines.wake.notify_one();
        });
        Ok(())
    }
}
