//! What an intent's designs and research led to, read from what its tasks follow, as the
//! present version reads it (task-panel.md 2.15): which of them a gate asks the user about,
//! which design stands in another's place, and what was designed and found before a task. What
//! revises what is said, never read from an edge: by the finding of a design's review that a
//! design answers, or by `--revises`. What a gate asks about is written on it when it begins
//! to wait ([`Task::asks`]), so an answer stays with what the user was shown.

use std::collections::{BTreeSet, HashMap};

use super::kinds::DECIDE;
use super::*;

/// An intent's tasks by number, each with those it follows: named by `--after`, the one it
/// reviews or revises, and the one whose finding it answers. All were made before it, so a walk
/// ends.
pub(super) struct Graph {
    tasks: Vec<Task>,
    at: HashMap<TaskId, usize>,
    /// Those a task was put after.
    after: Vec<Vec<usize>>,
    /// The task whose finding it answers.
    cause: Vec<Option<usize>>,
    /// The design a design revises.
    revises: Vec<Option<usize>>,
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
    /// The design at work on a newer version of it; the one it revises itself.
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
        let mut graph = Graph { revises: vec![None; tasks.len()], tasks, at, after, cause };
        graph.revises = (0..graph.tasks.len()).map(|t| graph.revised(t)).collect();
        Ok(graph)
    }

    fn index(&self, id: &Option<TaskId>) -> Option<usize> {
        id.as_ref().and_then(|t| self.at.get(t)).copied()
    }

    /// The design `t` revises: the one said with it, else the one whose review found what it
    /// answers. A finding about the code built from a design is of no design's review.
    fn revised(&self, t: usize) -> Option<usize> {
        if self.tasks[t].kind != Kind::Design {
            return None;
        }
        if self.tasks[t].revises.is_some() {
            return self.index(&self.tasks[t].revises);
        }
        let mut k = self.cause[t]?;
        while self.tasks[k].kind == Kind::Review {
            k = self.index(&self.tasks[k].reviews).filter(|r| *r < k)?;
        }
        (self.tasks[k].kind == Kind::Design).then_some(k)
    }

    fn follows(&self, t: usize) -> impl Iterator<Item = usize> + '_ {
        let named = [&self.tasks[t].reviews, &self.tasks[t].revises].into_iter().filter_map(|k| self.index(k));
        self.after[t].iter().copied().chain(named).chain(self.cause[t]).filter(move |b| *b < t)
    }

    /// Every task before `t`: through all of them, or only those `through` lets by.
    fn before(&self, t: usize, through: impl Fn(Kind) -> bool) -> BTreeSet<usize> {
        let mut seen = BTreeSet::new();
        let mut next: Vec<usize> = self.follows(t).collect();
        while let Some(k) = next.pop() {
            if seen.insert(k) && through(self.tasks[k].kind) {
                next.extend(self.follows(k));
            }
        }
        seen
    }

    fn delivered(&self, t: usize) -> bool {
        self.tasks[t].state == TaskState::Delivered
    }

    /// For each task the design that stands in its place: its newest delivered revision, and
    /// that one's in turn; itself while it has none. `but`: a task taken as not delivered.
    fn standing(&self, but: Option<usize>) -> Vec<usize> {
        let mut stands: Vec<usize> = (0..self.tasks.len()).collect();
        for r in (0..self.tasks.len()).rev().filter(|r| Some(*r) != but && self.delivered(*r)) {
            if let Some(d) = self.revises[r].filter(|d| stands[*d] == *d) {
                stands[d] = stands[r];
            }
        }
        stands
    }

    fn decides(&self, t: usize) -> bool {
        self.tasks[t].kind == Kind::Gate && self.tasks[t].subkind.as_deref() == Some(DECIDE)
    }

    /// What the gate `g` would ask about now: the designs and research it follows, directly or
    /// through reviews only, each design in its newest form and only what is delivered. Not
    /// through implementing or another gate: a question to merge, asked after the work, is
    /// about no design.
    fn asked(&self, g: usize, stands: &[usize]) -> BTreeSet<usize> {
        let about = self.before(g, |k| k == Kind::Review).into_iter().filter(|k| matches!(self.tasks[*k].kind, Kind::Design | Kind::Research));
        about.map(|k| stands[k]).filter(|k| self.delivered(*k)).collect()
    }

    /// What the gate `gate` asks the user about as it begins to wait: nothing for a gate of
    /// another kind.
    pub(super) fn asks(&self, gate: &TaskId) -> Vec<TaskId> {
        let Some(g) = self.at.get(gate).copied().filter(|g| self.decides(*g)) else { return Vec::new() };
        self.asked(g, &self.standing(None)).into_iter().map(|d| self.tasks[d].id.clone()).collect()
    }

    /// The gate that asks the user about each design and research, the latest not dropped;
    /// absent: nobody was asked.
    fn gates(&self) -> HashMap<usize, usize> {
        let stands = self.standing(None);
        let mut gates = HashMap::new();
        for g in (0..self.tasks.len()).filter(|g| self.decides(*g)) {
            let about: Vec<usize> = match self.tasks[g].state {
                TaskState::Dropped => continue,
                TaskState::Todo => self.asked(g, &stands).into_iter().collect(),
                _ => self.tasks[g].asks.iter().filter_map(|d| self.at.get(d)).copied().collect(),
            };
            gates.extend(about.into_iter().map(|d| (d, g)));
        }
        gates
    }

    /// Whether the gate that asks about one of the delivered designs and research `results` is
    /// not answered: the user may still discuss it with its agent.
    pub(super) fn awaited(&self, results: &[TaskId]) -> bool {
        let gates = self.gates();
        results.iter().filter_map(|t| self.at.get(t)).filter_map(|t| gates.get(t)).any(|g| self.tasks[*g].state != TaskState::Answered)
    }

    /// What was designed and found before `task`, delivered, by number: each design in its
    /// newest form, once. The task that revises a design sees that one, not itself.
    pub(super) fn earlier(&self, task: &TaskId) -> Vec<Earlier> {
        let Some(n) = self.at.get(task).copied() else { return Vec::new() };
        let (stands, gates) = (self.standing(Some(n)), self.gates());
        let found = self.before(n, |_| true).into_iter().filter(|k| matches!(self.tasks[*k].kind, Kind::Design | Kind::Research));
        let shown: BTreeSet<usize> = found.map(|k| stands[k]).filter(|k| self.delivered(*k)).collect();
        let id = |t: usize| self.tasks[t].id.clone();
        shown
            .into_iter()
            .map(|d| {
                let t = &self.tasks[d];
                let design = t.kind == Kind::Design;
                let revises = self.revises[n] == Some(d);
                let gate = gates.get(&d).copied().filter(|_| design);
                Earlier {
                    task: t.id.clone(),
                    kind: t.kind,
                    title: t.title.clone(),
                    by: t.agent.clone(),
                    delivery: t.delivery.clone(),
                    note: None,
                    gate: gate.map(id),
                    confirmed: gate.and_then(|g| self.tasks[g].result).map(|r| r == GateResult::Done),
                    under_review: design && self.tasks[n].kind == Kind::Review && self.follows(n).any(|b| b == d),
                    revises,
                    revised_in: (d + 1..self.tasks.len()).find(|r| !revises && *r != n && self.revises[*r] == Some(d) && self.tasks[*r].state != TaskState::Dropped).map(id),
                    in_place_of: self.revises[d].map(id),
                }
            })
            .collect()
    }
}
