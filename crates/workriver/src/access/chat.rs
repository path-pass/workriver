//! What `access` builds for chat (chat.md sections 2, 4 and 5): a scope, who acts, what it
//! may read and where it may post, as a rule and with the page machine now; and the routing
//! of a post, its one recipient and the side that answers for it. The types are the chat
//! crate's; `access` keeps the rules: section 5's table, who may reach whom, the owner of a
//! channel. Chat filters with the scope and looks up nothing but `team_of`.

use workriver_chat::{self as wc, Chat, ChatStore, Refusal};
pub use workriver_chat::{AuthorTurn, Channel, Place, Places, Recipient, Routing, Scope, Turn};
use workriver_unit::Side;

use super::inventory::AgentRef;
use super::{BlindTask, Error, Principal, Role, Who, Why, consistent};
use crate::ids::{MachineId, MessageId, ProjectId};
use crate::projects::{self, ProjectsStore};

/// A refusal of chat, with its stable code.
fn why(r: &Refusal) -> Why {
    let code = match r {
        Refusal::OutOfScope => "chat.out_of_scope",
        Refusal::NoSuchMessage => "chat.no_such_message",
        Refusal::NotHere => "chat.not_here",
        Refusal::RootElsewhere => "chat.root_elsewhere",
        Refusal::RootIsReply => "chat.root_is_reply",
        Refusal::EmptyText => "chat.empty_text",
        Refusal::Routing(_) => "chat.routing",
        Refusal::TurnOfAnother => "chat.turn_of_another",
        Refusal::NotTheUser => "chat.not_the_user",
        Refusal::NotVoidable => "chat.not_voidable",
        Refusal::NotResendable(_) => "chat.not_resendable",
        Refusal::TooMany => "chat.too_many",
        // A cursor read the other way is a position this read was not given (page.md 21.2
        // rule 4).
        Refusal::WrongWay => "position.invalid",
    };
    Why::new(code, format!("chat: {r}"))
}

impl From<wc::Error> for Error {
    fn from(e: wc::Error) -> Error {
        match e {
            wc::Error::Fault(f) => Error::Fault(f),
            // What chat's scope does not hold is R14's refusal: the refusal names its row.
            wc::Error::Refused(r @ Refusal::OutOfScope) => Error::NotAllowed(why(&r).with("row", "R14")),
            wc::Error::Refused(r @ (Refusal::NoSuchMessage | Refusal::NotHere)) => Error::Missing(why(&r)),
            wc::Error::Refused(r) => Error::Invalid(why(&r)),
        }
    }
}

/// Who `p` is to chat and the places it reads and posts in (section 5's table). The same
/// set for both: a blind worker's thread is its root and replies to read, and chat lets it
/// post in the thread only.
pub(super) fn places(p: &Principal<'_>) -> Result<(wc::Who, Places), Error> {
    match p.who() {
        Who::User => Ok((wc::Who::Human, Places::All)),
        Who::Workriver => Ok((wc::Who::System, Places::All)),
        Who::Manager | Who::Teamlead | Who::Worker | Who::BlindWorker => {
            // An agent principal is made only from a binding that holds its row.
            let agent = p.agent().ok_or_else(|| Error::NotAllowed(Why::new("access.no_agent", format!("a {} principal without its agent", p.who()))))?;
            rule(agent, p.blind())
        }
        Who::Sidecar | Who::Peer => Err(Error::NotAllowed(Why::new("chat.not_for_this_principal", format!("a {} does not use chat", p.who())))),
    }
}

/// The rule of an agent's row and the undelivered blind review it holds, if one.
fn rule(agent: &AgentRef, blind: Option<&BlindTask>) -> Result<(wc::Who, Places), Error> {
    consistent(agent, blind)?;
    let who = wc::Who::Agent { id: agent.id.clone(), role: agent.role };
    let places = match (agent.role, &agent.intent, blind) {
        (Role::Manager, _, _) => Places::Project(agent.project.clone()),
        (Role::Worker, _, Some(b)) => Places::Thread { intent: b.intent.clone(), root: b.thread_root.clone() },
        // `consistent` refused a teamlead or a worker with no intent.
        (Role::Teamlead | Role::Worker, Some(i), _) => Places::Intent(i.clone()),
        (Role::Teamlead | Role::Worker, None, _) => return Err(Error::Invalid(Why::new("access.agent_without_intent", format!("agent {} has no intent", agent.id)).with("agent", &agent.id))),
    };
    Ok((who, places))
}

/// The page machine: its number and its machine (chat.md 3.3). A number alone is not enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    pub n: i64,
    pub machine: MachineId,
}

/// The page machine now, as the project stream here says (chat.md 3.3).
pub fn hub<B: ProjectsStore>(b: &B, view: &B::View<'_>) -> Result<Hub, Error> {
    let h = projects::newest_hub(b, view)?.ok_or_else(|| Error::Invalid(Why::new("chat.no_page_machine", "no page machine is on record here: chat is not usable yet")))?;
    Ok(Hub { n: h.n, machine: h.machine })
}

/// Refuses a read or a mark-read that carries another page machine than the present one: the
/// page reloads.
pub fn under<B: ProjectsStore>(b: &B, view: &B::View<'_>, asked: &Hub) -> Result<(), Error> {
    if &hub(b, view)? != asked {
        return Err(Error::Invalid(Why::new("chat.other_page_machine", "chat: read under another page machine: reload")));
    }
    Ok(())
}

/// The caller's scope. A sidecar and a peer have none: their credential is not for chat. An
/// agent's is [`scope_of`] its row, the same function.
pub fn scope(p: &Principal<'_>) -> Result<Scope, Error> {
    match p.agent() {
        Some(agent) => scope_of(agent, p.blind()),
        None => {
            let (who, places) = places(p)?;
            Ok(Scope { who, read: places.clone(), post: places })
        }
    }
}

/// The scope of an agent that is not the caller (chat.md 5): from its row and the
/// undelivered blind review it holds, read by the caller from `agents` and `work` in the
/// same view or unit. No principal is made for it: a principal comes only from a
/// credential.
pub fn scope_of(agent: &AgentRef, blind: Option<&BlindTask>) -> Result<Scope, Error> {
    let (who, places) = rule(agent, blind)?;
    Ok(Scope { who, read: places.clone(), post: places })
}

/// Whether `places` holds `place` (or, with `message`, that stored message of it), for
/// `authorize`, which has the place's project in the target: the intent channel's project
/// as `work`'s `team_of` says. Section 5's rule is chat's own, [`Places::holds`], the one
/// function both apply; this only reads the channel's project from the target, and a
/// project channel named with another project than its own is of no known project.
pub fn holds(places: &Places, project: Option<&ProjectId>, place: &Place, message: Option<&MessageId>) -> bool {
    let of = match &place.channel {
        Channel::Project(q) if project.is_none_or(|p| p == q) => Some(q),
        Channel::Project(_) => None,
        Channel::Intent(_) => project,
    };
    places.holds(of, place, message)
}

/// Who posts a record's message, as the command that writes the record knows it in its
/// unit: the author's scope; its turn, when the entry knows it for certain (chat.md 4), and
/// none for workriver's own posts; and the side the unit was opened for, said where it was
/// opened. A post in a unit of the page machine's side takes an `ord`, one of a machine's
/// none (chat.md 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Poster {
    pub scope: Scope,
    pub turn: AuthorTurn,
    pub side: Side,
}

/// What the caller resolved of a place, in the same transaction, for routing a post there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceFacts {
    /// For an intent's channel, `work`'s `team_of`: its project and its team's machine;
    /// none while the intent is a draft.
    pub team: Option<(ProjectId, MachineId)>,
}

/// The routing of a post by `by` to `place`, naming `asked` (or none): the recipient and
/// its side. `agent` is the row of the agent `asked` names, when it names one. The user's
/// post without an @ goes to the channel's owner; a recipient the author may not reach
/// refuses the post, with the reason. Authorizing the post itself is `authorize`'s (W22,
/// W23, T18, T19); this assumes it passed. The `ord` is added by whoever opens the unit.
pub fn routing(by: &Scope, place: &Place, asked: Option<&Recipient>, facts: &PlaceFacts, agent: Option<&AgentRef>) -> Result<Routing, Error> {
    let (project, team) = match &place.channel {
        Channel::Project(p) => (p, None),
        Channel::Intent(_) => match &facts.team {
            Some((p, m)) => (p, Some(m)),
            None => return Err(Error::Invalid(Why::new("chat.intent_not_delegated", "an intent's channel is usable once the intent is delegated"))),
        },
    };
    let asked = match (asked, &by.who) {
        // The user without an @: the channel's owner.
        (None, wc::Who::Human) => Some(if team.is_some() { Recipient::Teamlead } else { Recipient::Manager }),
        (None, _) => None,
        (Some(r), _) => Some(r.clone()),
    };
    let Some(recipient) = asked else { return Ok(Routing::default()) };
    let named = match &recipient {
        Recipient::Agent(id) => match agent {
            Some(a) if &a.id == id => Some(a),
            _ => return Err(Error::Missing(Why::new("chat.no_such_agent", format!("agent {id} is not here")).with("agent", &id))),
        },
        _ => None,
    };
    reachable(by, place, project, &recipient, named)?;
    let side = match &recipient {
        Recipient::Human => None,
        Recipient::Manager => Some(Side::Project),
        Recipient::Teamlead => Some(Side::Machine(team.cloned().ok_or_else(|| Error::Invalid(Why::new("chat.no_teamlead_in_project_channel", "the project's channel has no teamlead")))?)),
        Recipient::Agent(_) => named.map(|a| if a.role == Role::Manager { Side::Project } else { Side::Machine(a.machine.clone()) }),
    };
    Ok(Routing { recipient: Some(recipient), side, ord: None })
}

/// Whether the author may reach the recipient in this place (chat.md sections 2 and 5;
/// permissions.md W22, W23, T18, T19). The one place that refuses the user naming the user.
fn reachable(by: &Scope, place: &Place, project: &ProjectId, recipient: &Recipient, named: Option<&AgentRef>) -> Result<(), Error> {
    let refuse = |why: &str| Err(Error::Invalid(Why::new("chat.not_a_recipient_here", format!("{} may not be the recipient here: {why}", show(recipient)))));
    let intent = match &place.channel {
        Channel::Intent(i) => Some(i),
        Channel::Project(_) => None,
    };
    // An agent named is in this place when it is the project's manager, or an agent of the
    // intent whose channel this is.
    let in_place = |a: &AgentRef| &a.project == project && (a.role == Role::Manager || (intent.is_some() && a.intent.as_ref() == intent));
    if matches!(by.post, Places::Thread { .. }) {
        // A blind worker.
        return match recipient {
            Recipient::Teamlead => Ok(()),
            Recipient::Agent(_) if named.is_some_and(|a| a.role == Role::Teamlead && in_place(a)) => Ok(()),
            _ => refuse("a blind worker may name its teamlead only"),
        };
    }
    match recipient {
        Recipient::Human if by.who == wc::Who::Human => refuse("the user does not name the user"),
        Recipient::Human | Recipient::Manager => Ok(()),
        Recipient::Teamlead if intent.is_some() => Ok(()),
        Recipient::Teamlead => refuse("the project's channel has no teamlead"),
        Recipient::Agent(_) if named.is_some_and(in_place) => Ok(()),
        Recipient::Agent(_) => refuse("that agent is not in this channel"),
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

/// The place of a post: the one it names, else the place of the message its author's turn
/// was taken in (`bound`: what `delivery` knows for certain of that turn, delivery.md row
/// 11), as `by` may read it, asked before the post is authorized and routed. Neither refuses
/// the post: the agent names the place its prompt gave it.
pub fn post_place<B: ChatStore>(chat: &Chat<B>, view: &B::View<'_>, by: &Scope, named: Option<Place>, bound: Option<&MessageId>) -> Result<Place, Error> {
    if let Some(place) = named {
        return Ok(place);
    }
    let Some(message) = bound else { return Err(Error::Invalid(Why::new("chat.no_place", "the post names no place and the message of its turn is not known for certain: name the place"))) };
    chat.place_of(view, by, message)?.here_or(|what| Error::Missing(Why::new("chat.no_place", format!("the post names no place and {what}, the message of its turn, is not here yet"))))?.ok_or_else(|| Error::Invalid(Why::new("chat.no_place", "the post names no place and the message of its turn is not one it may read: name the place")))
}
