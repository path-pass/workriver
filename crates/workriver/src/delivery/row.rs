//! A delivery's row in `delivery`'s own terms (delivery.md section 4; data.md 6.1): its
//! kind, its six states, who sent a thing that is its row alone, and the id text the frames
//! carry (D5).

use crate::ids::{AgentId, ThingId};

/// What is sent: a message, an answer to a request, a stop of a turn, a close of a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Close,
    Stop,
    Answer,
    Message,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Message => "message",
            Kind::Answer => "answer",
            Kind::Stop => "stop",
            Kind::Close => "close",
        }
    }

    pub fn from_code(s: &str) -> Option<Kind> {
        [Kind::Message, Kind::Answer, Kind::Stop, Kind::Close].into_iter().find(|k| k.code() == s)
    }

    /// The order number of a kind (delivery.md R4); a message's is its writer's, which chat
    /// writes with the message.
    pub fn order_no(self) -> Option<u32> {
        match self {
            Kind::Close => Some(100),
            Kind::Stop => Some(200),
            Kind::Answer => Some(300),
            Kind::Message => None,
        }
    }

    /// The name of the kind in a `give` (sidecar.md 3.4).
    pub fn given_as(self) -> &'static str {
        match self {
            Kind::Message => "prompt",
            Kind::Answer => "answer",
            Kind::Stop => "stop",
            Kind::Close => "close",
        }
    }
}

/// The row's state (delivery.md section 4): not ended (`waiting`, `begun`), or ended with its
/// result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    Waiting,
    Begun,
    Effect,
    NotDone,
    Unknown,
    TakenBack,
}

const STATES: [(State, &str); 6] = [
    (State::Waiting, "waiting"),
    (State::Begun, "begun"),
    (State::Effect, "effect"),
    (State::NotDone, "not_done"),
    (State::Unknown, "unknown"),
    (State::TakenBack, "taken_back"),
];

impl State {
    pub fn code(self) -> &'static str {
        STATES.iter().find(|(s, _)| *s == self).map(|(_, c)| *c).unwrap_or("")
    }

    pub fn from_code(s: &str) -> Option<State> {
        STATES.iter().find(|(_, c)| *c == s).map(|(s, _)| *s)
    }

    /// One of the four ends.
    pub fn ended(self) -> bool {
        !matches!(self, State::Waiting | State::Begun)
    }
}

/// The reasons of `not_done` this build writes or knows (delivery.md section 4). A reason is
/// stored as the text the sidecar stated, so one this build does not know is kept as it came.
pub mod reason {
    pub const REFUSED: &str = "refused";
    pub const NO_OUTPUT: &str = "no_output";
    pub const TURN_ENDED: &str = "turn_ended";
    pub const REQUEST_ENDED: &str = "request_ended";
    pub const CANNOT_READ: &str = "cannot_read";
    /// The only reason the writer gives: the recipient may not read the message's place.
    pub const NOT_VISIBLE: &str = "not_visible";
}

/// Who asked for a thing that is its delivery row alone (`local`): the one told when it did
/// not get through. The system is nobody to tell.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Sender {
    User,
    Agent(AgentId),
    System,
}

impl Sender {
    pub fn code(&self) -> String {
        match self {
            Sender::User => "human".into(),
            Sender::System => "workriver".into(),
            Sender::Agent(a) => a.to_string(),
        }
    }

    pub fn from_code(s: &str) -> Option<Sender> {
        match s {
            "human" => Some(Sender::User),
            "workriver" => Some(Sender::System),
            other => AgentId::parse(other).ok().map(Sender::Agent),
        }
    }
}

/// The id text of the frames (data.md 6.1, D5), made from the row's key and nothing else: a
/// message's with its recipient's word, which keeps a role's word (decision recorded in the
/// plan of (h), 7.3 item 9).
pub fn id_text(kind: Kind, thing: &ThingId, recipient: Option<&str>) -> String {
    match kind {
        Kind::Message => format!("prompt:{thing}/{}", recipient.unwrap_or_default()),
        Kind::Answer | Kind::Stop => format!("order:{thing}"),
        Kind::Close => format!("close:{thing}"),
    }
}

/// The thing an id text names; none for a text this build did not make.
pub fn thing_of(id: &str) -> Option<ThingId> {
    let t = id.strip_prefix("prompt:").and_then(|r| r.split('/').next()).or_else(|| id.strip_prefix("order:")).or_else(|| id.strip_prefix("close:"))?;
    ThingId::parse(t).ok()
}
