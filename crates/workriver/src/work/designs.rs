//! What an intent's designs and research led to, read from what its tasks follow, as the
//! present version reads it (task-panel.md 2.15): which of them a gate asks the user about,
//! which design stands in another's place, and what was designed and found before a task. What
//! revises what is said, never read from an edge: by the finding of a design's review that a
//! design answers, or by `--revises`. What a gate asks about is written on it when it begins
//! to wait ([`Task::asks`]), with the delivery that stood then, so an answer stays with what the
//! user was shown.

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
    cause: Vec<Vec<usize>>,
    /// The design a design revises.
    revises: Vec<Option<usize>>,
}

/// A design that revises another, by its title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub task: TaskId,
    pub title: String,
}

/// A design or research before a task, as `task show` tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    pub task: TaskId,
    pub kind: Kind,
    pub title: String,
    pub by: Option<AgentId>,
    /// Its delivery's message, of what a gate asks about the one it asks about; its note, as the page gives a message, and whether that is a beginning.
    pub delivery: Option<MessageId>,
    pub note: Option<(String, bool)>,
    /// A design: the gate that asks about it, and what the user answered.
    pub gate: Option<TaskId>,
    pub confirmed: Option<bool>,
    /// It was amended after that gate began to wait, which asks about the delivery before.
    pub amended_since: bool,
    /// The task that reads this follows it as its review, or revises it.
    pub under_review: bool,
    pub revises: bool,
    /// The delivered design that stands in its place; the one at work on a newer version of the one
    /// that stands; the one it revises itself. Neither of the first two for the task that revises it.
    pub replaced_by: Option<Revision>,
    pub at_work: Option<Revision>,
    pub in_place_of: Option<TaskId>,
}

/// The designs and research a task's own read tells of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    /// A `decide` gate that waits or is answered: what it asks the user about, as written on it
    /// when it began to wait, each with this gate's answer. Empty: about no delivered design.
    pub asks: Option<Vec<Earlier>>,
    /// The others before the task; of such a gate, not what it asks about.
    pub earlier: Vec<Earlier>,
    /// A review started on a delivery that was amended since.
    pub read_earlier: bool,
    /// A delivered design: itself, as a task after it is told of it.
    pub own: Option<Earlier>,
}

impl Graph {
    pub(super) fn read<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Graph, Fault> {
        let tasks = b.tasks(O, view, intent)?;
        let at: HashMap<TaskId, usize> = tasks.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect();
        let mut after = vec![Vec::new(); tasks.len()];
        for Dep { task, after: before, .. } in b.deps_of(O, view, &tasks.iter().map(|t| t.id.clone()).collect::<Vec<_>>())? {
            if let (Some(t), Some(b)) = (at.get(&task), at.get(&before)) {
                after[*t].push(*b);
            }
        }
        let mut cause = vec![Vec::new(); tasks.len()];
        for (task, found_in) in b.causes_in(O, view, intent)? {
            if let (Some(t), Some(r)) = (at.get(&task), at.get(&found_in)) {
                cause[*t].push(*r);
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
        self.cause[t].iter().find_map(|r| {
            let mut k = *r;
            while self.tasks[k].kind == Kind::Review {
                k = self.index(&self.tasks[k].reviews).filter(|r| *r < k)?;
            }
            (self.tasks[k].kind == Kind::Design).then_some(k)
        })
    }

    fn follows(&self, t: usize) -> impl Iterator<Item = usize> + '_ {
        let named = [&self.tasks[t].reviews, &self.tasks[t].revises].into_iter().filter_map(|k| self.index(k));
        self.after[t].iter().copied().chain(named).chain(self.cause[t].iter().copied()).filter(move |b| *b < t)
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
    /// that one's in turn; itself while it has none. `kept`: a design nothing stands in place of.
    fn standing(&self, kept: Option<usize>) -> Vec<usize> {
        let mut stands: Vec<usize> = (0..self.tasks.len()).collect();
        for r in (0..self.tasks.len()).rev().filter(|r| self.delivered(*r)) {
            if let Some(d) = self.revises[r].filter(|d| stands[*d] == *d && Some(*d) != kept) {
                stands[d] = stands[r];
            }
        }
        stands
    }

    /// The newest design not delivered yet that revises `d`, or one on the way from it to the one
    /// that stands in its place.
    fn at_work(&self, d: usize, stands: &[usize]) -> Option<usize> {
        let open = |r: &usize| matches!(self.tasks[*r].state, TaskState::Todo | TaskState::Doing);
        (d + 1..self.tasks.len()).rev().filter(open).find(|r| self.revises[*r].is_some_and(|of| of >= d && stands[of] == stands[d]))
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
    pub(super) fn asks(&self, gate: &TaskId) -> Vec<Asked> {
        let Some(g) = self.at.get(gate).copied().filter(|g| self.decides(*g)) else { return Vec::new() };
        self.asked(g, &self.standing(None)).into_iter().filter_map(|d| Some(Asked { task: self.tasks[d].id.clone(), delivery: self.tasks[d].delivery.clone()? })).collect()
    }

    /// What was written on the gate `g` when it began to wait; none of one that does not ask.
    fn written(&self, g: usize) -> Option<BTreeSet<usize>> {
        let asks = self.decides(g) && matches!(self.tasks[g].state, TaskState::Waiting | TaskState::Answered);
        asks.then(|| self.tasks[g].asks.iter().filter_map(|d| self.at.get(&d.task)).copied().collect())
    }

    /// The delivery of `d` that the gate `g` puts to the user; none before it waits. This alone
    /// decides what a waiting gate shows once that delivery is amended: still the one it began to
    /// wait with. To show the newest instead, give that here while `g` waits, and write it on the
    /// gate with the answer.
    fn put(&self, g: usize, d: usize) -> Option<&MessageId> {
        self.tasks[g].asks.iter().find(|a| a.task == self.tasks[d].id).map(|a| &a.delivery)
    }

    /// Those of what the gate `gate` asks about that were amended since it began to wait.
    pub(super) fn amended_since(&self, gate: &TaskId) -> Vec<TaskId> {
        let Some(g) = self.at.get(gate).copied() else { return Vec::new() };
        let asked = self.tasks[g].asks.iter().filter_map(|a| self.at.get(&a.task)).copied();
        asked.filter(|d| self.put(g, *d) != self.tasks[*d].delivery.as_ref()).map(|d| self.tasks[d].id.clone()).collect()
    }

    /// What the teamlead is told with a correction of `task`, whose delivery `before` it replaces, of
    /// what had begun: a review started, a gate that asks or asked the user about it, each named with
    /// the delivery it is bound to, `before` or one still earlier. One not begun yet reads the new
    /// one, and nothing is said of it.
    pub(super) fn begun_on(&self, task: &TaskId, before: Option<&MessageId>) -> Option<String> {
        const BEFORE: &str = "the delivery before";
        const EARLIER: &str = "a still earlier delivery";
        let which = |bound: &MessageId| if Some(bound) == before { BEFORE } else { EARLIER };
        let reviews: Vec<(&str, &str)> = self.tasks.iter().filter(|r| r.reviews.as_ref() == Some(task) && r.state != TaskState::Dropped).filter_map(|r| Some((r.id.as_str(), which(r.read.as_ref()?)))).collect();
        let gates = |state| self.tasks.iter().filter(move |g| g.state == state).filter_map(|g| Some((&g.id, which(&g.asks.iter().find(|a| a.task == *task)?.delivery))));
        let mut said = Vec::new();
        for on in [BEFORE, EARLIER] {
            let on_it: Vec<&str> = reviews.iter().filter(|(_, o)| *o == on).map(|(r, _)| *r).collect();
            if !on_it.is_empty() {
                said.push(format!("Review {} started on {on}.", on_it.join(", ")));
            }
        }
        for (g, on) in gates(TaskState::Answered) {
            said.push(format!("The user answered gate {g} about {on}, and the answer stays with that one."));
        }
        let again = if reviews.is_empty() { "add a new decide gate" } else { "add the review again and a new decide gate after it" };
        let waiting: Vec<_> = gates(TaskState::Waiting).collect();
        for (g, on) in &waiting {
            said.push(format!("Gate {g} waits and still asks the user about {on}. If the change matters to the answer: drop it (`workriver task drop {g} --reason \"...\"`), then {again}."));
        }
        if waiting.is_empty() && !said.is_empty() {
            said.push(format!("If the change matters to {}, ask for it again.", if reviews.is_empty() { "the answer" } else { "the review" }));
        }
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// Why the gate `gate` may not offer options, if it may not: a design before it, as
    /// [`Graph::asked`] reaches one, whatever its state; or something that follows it already.
    pub(super) fn no_question(&self, gate: &TaskId) -> Option<String> {
        let g = self.at.get(gate).copied()?;
        if self.before(g, |k| k == Kind::Review).into_iter().any(|k| self.tasks[k].kind == Kind::Design) {
            return Some("a design is confirmed with a decide gate without --option; put the choices in --text".into());
        }
        let next = (g + 1..self.tasks.len()).find(|t| self.tasks[*t].state != TaskState::Dropped && self.follows(*t).any(|b| b == g))?;
        Some(format!("task {} follows it already; what follows a question is added once it is answered", self.tasks[next].no))
    }

    /// The number of a question the task `task` follows, in the sense of [`Graph::no_question`], that
    /// is not answered yet.
    pub(super) fn open_question(&self, task: &TaskId) -> Option<i64> {
        let open = |t: &Task| !t.options.is_empty() && matches!(t.state, TaskState::Todo | TaskState::Waiting);
        self.follows(self.at.get(task).copied()?).map(|b| &self.tasks[b]).find(|t| open(t)).map(|t| t.no)
    }

    /// Each gate not dropped with each design and research it asks the user about, by number: as
    /// written on it, or, before it waits, what it would ask about now.
    fn gates(&self) -> Vec<(usize, usize)> {
        let stands = self.standing(None);
        let open = (0..self.tasks.len()).filter(|g| self.decides(*g) && self.tasks[*g].state != TaskState::Dropped);
        open.flat_map(|g| self.written(g).unwrap_or_else(|| self.asked(g, &stands)).into_iter().map(move |d| (d, g))).collect()
    }

    /// Whether any gate not answered asks about one of the delivered designs and research
    /// `results`: the user may still discuss it with its agent.
    pub(super) fn awaited(&self, results: &[TaskId]) -> bool {
        self.gates().into_iter().any(|(d, g)| self.tasks[g].state != TaskState::Answered && results.contains(&self.tasks[d].id))
    }

    /// What was designed and found before `task`, delivered, by number: each design in its
    /// newest form, once. The task that revises a design sees that one, whatever stands in its
    /// place by now. A gate that asks says apart what it asks about.
    pub(super) fn history(&self, task: &TaskId) -> History {
        let Some(n) = self.at.get(task).copied() else { return History::default() };
        // Of several gates that ask about one, the latest.
        let (stands, gates): (_, HashMap<usize, usize>) = (self.standing(self.revises[n]), self.gates().into_iter().collect());
        let found = self.before(n, |_| true).into_iter().filter(|k| matches!(self.tasks[*k].kind, Kind::Design | Kind::Research));
        let asks = self.written(n);
        let asked = |d: &usize| asks.as_ref().is_some_and(|a| a.contains(d));
        let shown: BTreeSet<usize> = found.map(|k| stands[k]).filter(|k| self.delivered(*k) && !asked(k)).collect();
        let gate = |d: usize| gates.get(&d).copied().filter(|_| self.tasks[d].kind == Kind::Design);
        let earlier = shown.into_iter().map(|d| self.told(n, d, gate(d), &stands)).collect();
        let own = (self.tasks[n].kind == Kind::Design && self.delivered(n)).then(|| self.told(n, n, gate(n), &stands));
        History { asks: asks.map(|a| a.into_iter().map(|d| self.told(n, d, Some(n), &stands)).collect()), earlier, read_earlier: self.read_earlier(n), own }
    }

    /// Whether the review `r` started on a delivery that no longer stands.
    fn read_earlier(&self, r: usize) -> bool {
        let of = self.index(&self.tasks[r].reviews);
        self.tasks[r].read.is_some() && of.is_some_and(|t| self.tasks[t].delivery != self.tasks[r].read)
    }

    /// The design or research `d` as the task `n` is told of it, with the gate that asks about it.
    fn told(&self, n: usize, d: usize, gate: Option<usize>, stands: &[usize]) -> Earlier {
        let id = |t: usize| self.tasks[t].id.clone();
        let revision = |t: usize| Revision { task: id(t), title: self.tasks[t].title.clone() };
        let t = &self.tasks[d];
        let own = gate == Some(n);
        let put = gate.and_then(|g| self.put(g, d));
        // A pick confirms nothing: such a gate says itself what was picked.
        let gate = gate.filter(|g| self.tasks[*g].options.is_empty());
        let revises = self.revises[n] == Some(d);
        Earlier {
            task: t.id.clone(),
            kind: t.kind,
            title: t.title.clone(),
            by: t.agent.clone(),
            delivery: put.filter(|_| own).or(t.delivery.as_ref()).cloned(),
            note: None,
            gate: gate.map(id),
            confirmed: gate.and_then(|g| self.tasks[g].result).map(|r| r == GateResult::Done),
            amended_since: (own || gate.is_some()) && put.is_some() && put != t.delivery.as_ref(),
            under_review: t.kind == Kind::Design && self.tasks[n].kind == Kind::Review && self.follows(n).any(|b| b == d),
            revises,
            replaced_by: (stands[d] != d).then(|| revision(stands[d])),
            at_work: if revises { None } else { self.at_work(d, stands).filter(|r| *r != n).map(revision) },
            in_place_of: self.revises[d].map(id),
        }
    }
}
