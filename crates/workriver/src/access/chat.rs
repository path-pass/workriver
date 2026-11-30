//! What `access` builds for chat (chat.md sections 2, 4 and 5): the caller's scope, what it
//! may read and where it may post, and the routing of a post, its one recipient and the
//! side that answers for it. Chat filters with the scope and does not look anything up.
//!
//! OPEN: the chat crate (`workriver-chat`) is written on another branch. These are its
//! `Scope` and `Routing` as chat.md's text gives them; converting them into the crate's own
//! types is the chat crate's wiring.

use workriver_unit::{Fault, FaultKind, Side};

use super::inventory::{AgentRef, Place};
use super::{Error, Principal, Role, Who};
use crate::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId};

/// Who writes: chat's `author`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Author {
    Human,
    Agent(AgentId),
    System,
}

/// A set of places (chat.md section 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Places {
    /// Every channel and thread: the user, and workriver's own system messages.
    All,
    /// The project channel of this project and every intent channel of it: a manager.
    Project(ProjectId),
    /// One intent's channel and its threads: a teamlead, a worker.
    Intent(IntentId),
    /// One thread, its root included: a blind worker's.
    Thread { intent: IntentId, root: MessageId },
}

impl Places {
    /// Whether `place` (or, for a thread, the message `message` read whole) is in this set.
    pub fn holds(&self, place: &Place, message: Option<&MessageId>) -> bool {
        match self {
            Places::All => true,
            Places::Project(p) => &place.project == p,
            Places::Intent(i) => place.intent.as_ref() == Some(i),
            Places::Thread { intent, root } => place.intent.as_ref() == Some(intent) && (place.root.as_ref() == Some(root) || message == Some(root)),
        }
    }
}

/// chat.md section 4's `Scope`: what the caller may read and where it may post, as the
/// database says now. Built anew at every call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub who: Author,
    pub read: Places,
    pub post: Places,
}

/// The scope of `p`. A sidecar and a peer have none: their credential is not for chat.
pub fn scope(p: &Principal) -> Result<Scope, Error> {
    let both = |who: Author, places: Places| Ok(Scope { who, read: places.clone(), post: places });
    // An agent principal is made only from a binding that holds these (`principal`); a
    // missing one is a program error, refused, never a panic.
    let missing = |what: &str| Error::Fault(Fault::new(FaultKind::Broken, format!("a {} principal without {what}", p.who())));
    let agent = || p.agent_id().cloned().map(Author::Agent).ok_or_else(|| missing("its agent"));
    match p.who() {
        Who::User => both(Author::Human, Places::All),
        Who::Workriver => both(Author::System, Places::All),
        Who::Manager => both(agent()?, Places::Project(p.project().cloned().ok_or_else(|| missing("its project"))?)),
        Who::Teamlead | Who::Worker => both(agent()?, Places::Intent(p.intent().cloned().ok_or_else(|| missing("its intent"))?)),
        Who::BlindWorker => {
            let b = p.blind().ok_or_else(|| missing("its blind task"))?;
            both(agent()?, Places::Thread { intent: b.intent.clone(), root: b.thread_root.clone() })
        }
        Who::Sidecar | Who::Peer => Err(Error::NotAllowed(format!("a {} does not use chat", p.who()))),
    }
}

/// The one recipient a post names (chat.md section 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recipient {
    Human,
    Agent(AgentId),
    /// The role, resolved to an agent when the delivery is accepted.
    Manager,
    Teamlead,
}

/// chat.md section 4's `Routing`: the recipient and the side that answers for it, fixed
/// when the message is written. No side for `human` and for none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routing {
    pub recipient: Option<Recipient>,
    pub side: Option<Side>,
}

/// What the caller resolved, in the same transaction, for routing a post to `place`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceFacts {
    /// For an intent's channel: the machine the intent is delegated to; none while a draft.
    pub intent_machine: Option<MachineId>,
}

/// The routing of a post by `p` to `place`, naming `asked` (or none). `agent` is the row of
/// the agent `asked` names, when it names one. A recipient the author may not reach refuses
/// the post, with the reason. Authorizing the post itself is `authorize`'s (W22, W23, T18,
/// T19); this assumes it passed.
pub fn routing(p: &Principal<'_>, place: &Place, asked: Option<&Recipient>, facts: &PlaceFacts, agent: Option<&AgentRef>) -> Result<Routing, Error> {
    if place.intent.is_some() && facts.intent_machine.is_none() {
        return Err(Error::Invalid("an intent's channel is usable once the intent is delegated".into()));
    }
    let asked = match (asked, p.who()) {
        // The user without an @: the channel's owner.
        (None, Who::User) => Some(if place.intent.is_some() { Recipient::Teamlead } else { Recipient::Manager }),
        (None, _) => None,
        (Some(r), _) => Some(r.clone()),
    };
    let Some(recipient) = asked else { return Ok(Routing { recipient: None, side: None }) };
    let named = match &recipient {
        Recipient::Agent(id) => match agent {
            Some(a) if &a.id == id => Some(a),
            _ => return Err(Error::Missing(format!("agent {id} is not here"))),
        },
        _ => None,
    };
    reachable(p, place, &recipient, named)?;
    let side = match &recipient {
        Recipient::Human => None,
        Recipient::Manager => Some(Side::Project),
        Recipient::Teamlead => Some(Side::Machine(facts.intent_machine.clone().ok_or_else(|| Error::Invalid("the project's channel has no teamlead".into()))?)),
        Recipient::Agent(_) => named.map(|a| if a.role == Role::Manager { Side::Project } else { Side::Machine(a.machine.clone()) }),
    };
    Ok(Routing { recipient: Some(recipient), side })
}

/// Whether the author may reach the recipient in this place (chat.md sections 2 and 5;
/// permissions.md W22, W23, T18, T19).
fn reachable(p: &Principal<'_>, place: &Place, recipient: &Recipient, named: Option<&AgentRef>) -> Result<(), Error> {
    let refuse = |why: &str| Err(Error::Invalid(format!("{} may not be the recipient here: {why}", show(recipient))));
    // An agent named is in this place when it is the project's manager, or an agent of the
    // intent whose channel this is.
    let in_place = |a: &AgentRef| a.project == place.project && (a.role == Role::Manager || (place.intent.is_some() && a.intent == place.intent));
    match p.who() {
        Who::BlindWorker => match recipient {
            Recipient::Teamlead => Ok(()),
            Recipient::Agent(_) if named.is_some_and(|a| a.role == Role::Teamlead && in_place(a)) => Ok(()),
            _ => refuse("a blind worker may name its teamlead only"),
        },
        _ => match recipient {
            Recipient::Human | Recipient::Manager => Ok(()),
            Recipient::Teamlead if place.intent.is_some() => Ok(()),
            Recipient::Teamlead => refuse("the project's channel has no teamlead"),
            Recipient::Agent(_) if named.is_some_and(in_place) => Ok(()),
            Recipient::Agent(_) => refuse("that agent is not in this channel"),
        },
    }
}

fn show(r: &Recipient) -> String {
    match r {
        Recipient::Human => "the user".into(),
        Recipient::Agent(id) => format!("agent {id}"),
        Recipient::Manager => "the manager".into(),
        Recipient::Teamlead => "the teamlead".into(),
    }
}
