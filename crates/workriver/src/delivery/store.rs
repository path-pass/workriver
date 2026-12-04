//! The port of `delivery` (code.md 4.5): the `delivery` rows, the attempts recorded, the
//! arrival counter and the bound of arrival, in delivery's own terms. A row is written by the side that keeps it and
//! read only as that side's (`owner`, data.md 6.2). The module is private: outside
//! `delivery` the port is the bound [`super::DeliveryStore`] and nothing more, and every
//! method takes [`Own`], which only `delivery` can make (code.md 4.5 item 2).

use workriver_chat::{Recipient, Reply, Source};
use workriver_unit::{Backend, Fault, Side, Where};

use super::table::{Kind, Reason, Sender, State};
use crate::ids::{AgentId, IntentId, MessageId, ProjectId, ThingId};

/// The witness of a call from inside `delivery`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::delivery) ());

/// Whether a thing has a row of its own (`row`) or is this delivery row alone (`local`: a
/// teamlead's stop or close, workriver's own close).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Row,
    Local,
}

/// One thing sent to one agent, with its whole state (data.md 6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub kind: Kind,
    pub thing: ThingId,
    /// The side that keeps it: the row's `owner`.
    pub side: Side,
    pub origin: Origin,
    /// Who sent it (B7).
    pub by: Sender,
    /// A message's recipient as written.
    pub recipient: Option<Recipient>,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    /// Empty while unclaimed, and in a `moot` for which the side found no agent.
    pub agent: Option<AgentId>,
    /// The object as named: an answer's generation and request, a stop's generation and
    /// turn, a close's generation.
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    /// An answer's request, as the sidecar numbers it.
    pub request: Option<u64>,
    /// Where the sender did it (decision 127): the message the act was made at (a message:
    /// itself; an answer: the card of the request it answers). None: the act has no message
    /// (a stop, a close), and it was made where its agent is.
    pub at: Option<MessageId>,
    pub order_no: u32,
    pub arrival_no: i64,
    pub state: State,
    pub reason: Option<Reason>,
    /// The generation the last attempt was recorded for (rows 7, 18): the one in progress
    /// while `handed` or `taken`. Every attempt is recorded too, of its (agent, generation)
    /// ([`Port::attempted`]), and stays when the holder changes.
    pub handed_to: Option<u32>,
    /// How many attempts were recorded and shown not made.
    pub not_made: u32,
    /// A message's, after its turn ended.
    pub reply: Option<Reply>,
    /// A message's: the turn its echo or its `used` named, of the generation in `handed_to`;
    /// known from the first report that names it, whatever the state.
    pub taken_in: Option<u32>,
    /// A close's: the start counter of its agent's intent (a manager's: its project's) as it
    /// stood when the close arrived (runtime.md 12.4), written by the arrival and never after.
    pub closed_try: Option<i64>,
}

/// The object of B5's exclusion and of a seek by what evidence is about: a message's agent;
/// an answer's request, a stop's turn and a close's generation, each of its agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Obj {
    pub kind: Kind,
    pub agent: AgentId,
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    pub request: Option<u64>,
}

/// What changed of `delivery`'s records, and where (code.md 4.5, "Notices that say where").
/// A notice may say more than changed, never less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeliveryChanged {
    pub deliveries: bool,
    pub places: Where,
}

/// `delivery`'s port. Only `delivery` names it. Every read seeks by what it is about and
/// reads one page at most (code.md 4.6).
pub trait Port: Backend {
    /// Writes a new delivery row as the unit's side's. Refused when `d.side` is not the
    /// unit's side, or the side already has a row for the thing.
    fn put(&self, own: Own, unit: &mut Self::Unit<'_>, d: &Delivery) -> Result<(), Fault>;
    /// Writes what may change of a row: its state, reason, agent, `handed_to`, `not_made`,
    /// reply and `taken_in`. Its kind, thing, sender, object, two numbers and `closed_try`
    /// stay.
    fn update(&self, own: Own, unit: &mut Self::Unit<'_>, d: &Delivery) -> Result<(), Fault>;
    /// The side's row for a thing.
    fn get(&self, own: Own, view: &Self::View<'_>, side: &Side, thing: &ThingId) -> Result<Option<Delivery>, Fault>;
    /// Records an attempt at the thing for (agent, generation) on the unit's side (B4); it
    /// stays.
    fn attempt(&self, own: Own, unit: &mut Self::Unit<'_>, thing: &ThingId, agent: &AgentId, generation: u32) -> Result<(), Fault>;
    /// Whether an attempt at the thing was recorded on the side for `agent` at `generation`
    /// or a later one.
    fn attempted(&self, own: Own, view: &Self::View<'_>, side: &Side, thing: &ThingId, agent: &AgentId, generation: u32) -> Result<bool, Fault>;
    /// The next arrival number of the unit's side, from its counter.
    /// Needs: serial with every other arrival of the side.
    fn next_arrival(&self, own: Own, unit: &mut Self::Unit<'_>) -> Result<i64, Fault>;
    /// At most `limit` of the agent's `waiting` rows on the side, by (order number, arrival
    /// number), after `after`.
    fn waiting(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, after: Option<(u32, i64)>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// At most `limit` rows of one object in one of `states`, by arrival number after
    /// `after`.
    #[allow(clippy::too_many_arguments)]
    fn of_object(&self, own: Own, view: &Self::View<'_>, side: &Side, o: &Obj, states: &[State], after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// At most `limit` of the agent's rows handed to `generation` and in one of `states`, by
    /// arrival number after `after`.
    #[allow(clippy::too_many_arguments)]
    fn handed_to(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, generation: u32, states: &[State], after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// At most `limit` `unclaimed` messages of a role in a channel, by arrival number after
    /// `after`.
    #[allow(clippy::too_many_arguments)]
    fn unclaimed(&self, own: Own, view: &Self::View<'_>, side: &Side, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// At most `limit` of the messages the agent took in that turn of that generation (row
    /// 11), by arrival number after `after`.
    #[allow(clippy::too_many_arguments)]
    fn turn_messages(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, generation: u32, turn: u32, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// What the rows on the side owe and only the daemon's pass acts on for want of a bound
    /// sidecar (runtime.md 12.1 item 4): every agent and generation with a delivery that has
    /// not ended whose object the rows may show gone: something other than a close in progress
    /// handed to it, a close of it that waits or is handed, an answer or a stop of it that
    /// waits; and every agent with a message that waits for it (no generation: a message waits
    /// for the agent). At most `limit`, in (agent, generation, none first) order after `after`.
    fn owing(&self, own: Own, view: &Self::View<'_>, side: &Side, after: Option<(&AgentId, Option<u32>)>, limit: u32) -> Result<Vec<(AgentId, Option<u32>)>, Fault>;
    /// Whether something of `agent` waits on the side: an answer or a stop of `generation`
    /// when one is given; anything when none is.
    fn waits(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, generation: Option<u32>) -> Result<bool, Fault>;
    /// The close of `agent`'s `generation` that governs (runtime.md 12.4): among those that
    /// arrived and were not withdrawn (waiting, handed or carried out), the user's first, then
    /// the first to arrive. One read over all of them.
    fn governing_close(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Option<Delivery>, Fault>;
    /// Whether the user closed a manager of `project` on the side (P) by a close that stands
    /// (waiting, handed or carried out) and recorded a start counter at or above `start_try`.
    fn user_closed(&self, own: Own, view: &Self::View<'_>, side: &Side, project: &ProjectId, start_try: i64) -> Result<bool, Fault>;
    /// The channels (role, project, intent) with an `unclaimed` message on the side: at most
    /// `limit`, in that order after `after`.
    fn roles_unclaimed(&self, own: Own, view: &Self::View<'_>, side: &Side, after: Option<&(Recipient, ProjectId, Option<IntentId>)>, limit: u32) -> Result<Vec<(Recipient, ProjectId, Option<IntentId>)>, Fault>;
    /// At most `limit` message deliveries on the side that can still move (`waiting`,
    /// `unclaimed`) and whose take-back was asked: what the reaction to take-backs has left to
    /// do, so a bounded pass always makes progress.
    fn withdrawn(&self, own: Own, view: &Self::View<'_>, side: &Side, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// How far arrival on `side` has looked in a source of messages (`delivery_seen`): a
    /// fact about (side, source).
    fn seen(&self, own: Own, view: &Self::View<'_>, side: &Side, source: Source) -> Result<Option<i64>, Fault>;
    /// Moves the bound of arrival on the unit's side in a source; it never moves back.
    fn put_seen(&self, own: Own, unit: &mut Self::Unit<'_>, source: Source, mark: i64) -> Result<(), Fault>;
    /// The side the unit writes for: the one that keeps what it writes.
    fn unit_side(&self, own: Own, unit: &Self::Unit<'_>) -> Side;
    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn(DeliveryChanged) + Send + Sync>);
}
