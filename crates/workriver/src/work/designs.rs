//! What an intent's designs and research led to, read from what its tasks follow, as the
//! present version reads it (task-panel.md 2.15): which of them a gate asks the user about,
//! which design stands in another's place, and what was designed and found before a task.
//! Nothing of it is stored.

use std::collections::{BTreeSet, HashMap};

use super::kinds::DECIDE;
use super::*;

/// An intent's tasks by number, each with those it follows: named by `--after`, the one it
/// reviews, and the one whose finding it answers. All were made before it, so a walk ends.
pub(super) struct Graph {
    tasks: Vec<Task>,
    at: HashMap<TaskId, usize>,
    /// Those a task was put after.
    after: Vec<Vec<usize>>,
    /// The task whose finding it answers.
    cause: Vec<Option<usize>>,
}

/// A design or research before a task, as `task show` tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    pub task: TaskId,
    pub kind: Kind,
    pub title: String,
    pub by: Option<AgentId>,
    /// Its delivery's message; its note, as the page gives a message, and whether that is a beginning.
    pub delivery: Option<MessageId>,
    pub note: Option<(String, bool)>,
    /// A design: the gate that asks about it, and what the user answered.
    pub gate: Option<TaskId>,
    pub confirmed: Option<bool>,
    /// The task that reads this follows it as its review, or revises it.
    pub under_review: bool,
    pub revises: bool,
    /// The design at work on a newer version of it; the one whose place it took.
    pub revised_in: Option<TaskId>,
    pub in_place_of: Option<TaskId>,
}

impl Graph {
    pub(super) fn read<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Graph, Fault> {
        let tasks = b.tasks(O, view, intent)?;
        let at: HashMap<TaskId, usize> = tasks.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect();
        let mut after = vec![Vec::new(); tasks.len()];
        for (task, before, _) in b.deps_of(O, view, &tasks.iter().map(|t| t.id.clone()).collect::<Vec<_>>())? {
            if let (Some(t), Some(b)) = (at.get(&task), at.get(&before)) {
                after[*t].push(*b);
            }
        }
        let mut cause = vec![None; tasks.len()];
        for (task, found_in) in b.causes_in(O, view, intent)? {
            if let Some(t) = at.get(&task) {
                cause[*t] = at.get(&found_in).copied();
            }
        }
        Ok(Graph { tasks, at, after, cause })
    }

    fn follows(&self, t: usize) -> impl Iterator<Item = usize> + '_ {
        let reviewed = self.tasks[t].reviews.as_ref().and_then(|r| self.at.get(r)).copied();
        self.after[t].iter().copied().chain(reviewed).chain(self.cause[t]).filter(move |b| *b < t)
    }

    /// Every task before `t`, through all of them.
    fn before(&self, t: usize) -> BTreeSet<usize> {
        let mut seen = BTreeSet::new();
        let mut next: Vec<usize> = self.follows(t).collect();
        while let Some(k) = next.pop() {
            if seen.insert(k) {
                next.extend(self.follows(k));
            }
        }
        seen
    }

    /// The tasks of `kind` a gate or a review is about: those it follows directly or through
    /// reviews only (a design, its reviews, the gate). Not through implementing or another
    /// gate: a question to merge, asked after the work, is about no design.
    fn asked(&self, t: usize, kind: Kind) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        for k in self.follows(t) {
            match self.tasks[k].kind {
                x if x == kind => {
                    found.insert(k);
                }
                Kind::Review => found.extend(self.asked(k, kind)),
                _ => {}
            }
        }
        found
    }

    /// The designs the gate `gate` asks the user to confirm: none for a gate of another kind,
    /// and none for a question about something else.
    pub(super) fn designs_asked(&self, gate: &TaskId) -> Vec<TaskId> {
        let Some(g) = self.at.get(gate).copied().filter(|g| self.decides(*g)) else { return Vec::new() };
        self.asked(g, Kind::Design).into_iter().map(|d| self.tasks[d].id.clone()).collect()
    }

    fn decides(&self, t: usize) -> bool {
        self.tasks[t].kind == Kind::Gate && self.tasks[t].subkind.as_deref() == Some(DECIDE)
    }

    /// The gate that asks the user about design or research `t`, the latest not dropped; none
    /// for another kind, or while nobody was asked.
    fn gate_of(&self, t: usize) -> Option<usize> {
        let kind = self.tasks[t].kind;
        if !matches!(kind, Kind::Design | Kind::Research) {
            return None;
        }
        (t + 1..self.tasks.len()).rev().find(|g| self.decides(*g) && self.tasks[*g].state != TaskState::Dropped && self.asked(*g, kind).contains(&t))
    }

    /// Whether design or research `t` was delivered and the gate that asks about it is not
    /// answered: the user may still discuss it with its agent.
    pub(super) fn awaited(&self, t: &TaskId) -> bool {
        let Some(t) = self.at.get(t).copied().filter(|t| self.tasks[*t].state == TaskState::Delivered) else { return false };
        self.gate_of(t).is_some_and(|g| self.tasks[g].state != TaskState::Answered)
    }

    /// The designs that revise design `d`, those not dropped: made to answer a finding of a
    /// review about it, or put after the gate at which the user did not confirm it (a gate's
    /// answer is a note, with no finding to name). One answering a finding about the code
    /// built from it does not.
    fn revised_by(&self, d: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let about = move |k: usize| self.asked(k, Kind::Design).contains(&d);
        let refused = move |k: usize| self.decides(k) && self.tasks[k].result == Some(GateResult::Problem) && about(k);
        (d + 1..self.tasks.len()).filter(move |t| {
            self.tasks[*t].kind == Kind::Design && self.tasks[*t].state != TaskState::Dropped && (self.cause[*t].is_some_and(|c| c == d || about(c)) || self.after[*t].iter().any(|k| refused(*k)))
        })
    }

    /// The design that stands in place of design `d`: its newest delivered revision, and that
    /// one's in turn. None while no revision of it is delivered: it stands itself.
    fn in_place(&self, d: usize) -> Option<usize> {
        let mut found = None;
        while let Some(t) = self.revised_by(found.unwrap_or(d)).rev().find(|t| self.tasks[*t].state == TaskState::Delivered) {
            found = Some(t);
        }
        found
    }

    /// What was designed and found before `task`, delivered, by number: a delivered revision
    /// once, in the place of the design it revises, but for the task that revises it.
    pub(super) fn earlier(&self, task: &TaskId) -> Vec<Earlier> {
        let Some(n) = self.at.get(task).copied() else { return Vec::new() };
        let mut out: Vec<(usize, Earlier)> = Vec::new();
        for k in self.before(n) {
            let t = &self.tasks[k];
            if !matches!(t.kind, Kind::Design | Kind::Research) || t.state != TaskState::Delivered {
                continue;
            }
            let design = t.kind == Kind::Design;
            let revises = design && self.revised_by(k).any(|r| r == n);
            let stands = self.in_place(k).filter(|r| design && !revises && *r != n);
            let d = stands.unwrap_or(k);
            // What takes a place comes once, also when it is itself before the task.
            if out.iter().any(|(had, _)| *had == d) {
                if let Some((_, e)) = out.iter_mut().find(|(had, e)| *had == d && e.in_place_of.is_none()) {
                    e.in_place_of = stands.map(|_| t.id.clone());
                }
                continue;
            }
            let shown = &self.tasks[d];
            let gate = if design { self.gate_of(d) } else { None };
            out.push((d, Earlier {
                task: shown.id.clone(),
                kind: shown.kind,
                title: shown.title.clone(),
                by: shown.agent.clone(),
                delivery: shown.delivery.clone(),
                note: None,
                gate: gate.map(|g| self.tasks[g].id.clone()),
                confirmed: gate.and_then(|g| self.tasks[g].result).map(|r| r == GateResult::Done),
                under_review: design && self.tasks[n].kind == Kind::Review && self.follows(n).any(|b| b == d),
                revises,
                revised_in: if design && !revises { self.revised_by(d).find(|r| *r != n).map(|r| self.tasks[r].id.clone()) } else { None },
                in_place_of: stands.map(|_| t.id.clone()),
            }));
        }
        out.sort_by_key(|(d, _)| *d);
        out.into_iter().map(|(_, e)| e).collect()
    }
}
