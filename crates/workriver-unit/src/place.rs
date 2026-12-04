//! Where a change is (docs/design/next/code.md 4.5, "Notices that say where"): what every
//! owner's change notice carries beside its kinds, so that a page reads again only the views
//! a change concerns.
//!
//! A place is a container of records, never the changed row: a project, or a project and an
//! intent of it, or those and one conversation (a thread, by its root) or agent in it. A
//! notice may say more than changed, never fewer: "everywhere" is always right.

use std::collections::BTreeSet;

use crate::{AgentId, IntentId, MessageId, ProjectId};

/// Past this many places, a notice says "everywhere" **[two-way]**.
pub const MOST_PLACES: usize = 32;

/// A container of records.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place {
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub within: Option<Within>,
}

/// The one thing inside a project or an intent a place may name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Within {
    /// A thread, by its root message.
    Conversation(MessageId),
    Agent(AgentId),
}

impl Place {
    pub fn project(project: ProjectId) -> Place {
        Place { project, intent: None, within: None }
    }

    /// The project, and the intent when there is one.
    pub fn intent(project: ProjectId, intent: Option<IntentId>) -> Place {
        Place { project, intent, within: None }
    }

    /// This place with `within` in it.
    pub fn with(self, within: Within) -> Place {
        Place { within: Some(within), ..self }
    }
}

/// Where a notice says its records changed: some places, or everywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    Everywhere,
    /// At most [`MOST_PLACES`] places; none is a notice that has said nowhere yet.
    At(BTreeSet<Place>),
}

impl Default for Where {
    fn default() -> Where {
        Where::At(BTreeSet::new())
    }
}

impl Where {
    /// One more place, to "everywhere" past the bound.
    pub fn add(&mut self, place: Place) {
        if let Where::At(places) = self {
            places.insert(place);
            if places.len() > MOST_PLACES {
                *self = Where::Everywhere;
            }
        }
    }

    /// The union of the two, to "everywhere" past the bound: a joined notice never loses a
    /// place of either.
    pub fn join(&mut self, other: Where) {
        match other {
            Where::Everywhere => *self = Where::Everywhere,
            Where::At(places) => places.into_iter().for_each(|p| self.add(p)),
        }
    }

    /// No place yet, and not everywhere.
    pub fn is_nowhere(&self) -> bool {
        matches!(self, Where::At(p) if p.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(n: u32) -> ProjectId {
        ProjectId::parse(&format!("0193a000-0000-7000-8000-{n:012}")).unwrap()
    }

    #[test]
    fn a_place_past_the_bound_makes_everywhere() {
        let mut w = Where::default();
        for n in 0..MOST_PLACES as u32 {
            w.add(Place::project(project(n)));
        }
        assert!(matches!(&w, Where::At(p) if p.len() == MOST_PLACES));
        w.add(Place::project(project(0)));
        assert!(matches!(&w, Where::At(p) if p.len() == MOST_PLACES), "a place already there adds nothing");
        w.add(Place::project(project(MOST_PLACES as u32)));
        assert_eq!(w, Where::Everywhere);
        w.add(Place::project(project(1)));
        assert_eq!(w, Where::Everywhere, "everywhere stays everywhere");
    }

    #[test]
    fn a_join_is_the_union_of_both() {
        let (a, b, c) = (Place::project(project(1)), Place::intent(project(1), None), Place::project(project(2)));
        let mut w = Where::At([a.clone(), b.clone()].into());
        w.join(Where::At([b.clone(), c.clone()].into()));
        assert_eq!(w, Where::At([a.clone(), b, c].into()));
        w.join(Where::Everywhere);
        assert_eq!(w, Where::Everywhere);
        let mut nowhere = Where::default();
        assert!(nowhere.is_nowhere());
        nowhere.join(Where::At([a.clone()].into()));
        assert_eq!(nowhere, Where::At([a].into()));
    }
}
