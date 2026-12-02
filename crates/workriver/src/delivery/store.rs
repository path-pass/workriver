//! The port of `delivery` (code.md 4.5): the `delivery` rows, the arrival counter and the
//! bound of arrival, in delivery's own terms. A row is written by the side that keeps it and
//! read only as that side's (`owner`, data.md 6.2). The module is private: outside
//! `delivery` the port is the bound [`super::DeliveryStore`] and nothing more, and every
//! method takes [`Own`], which only `delivery` can make (code.md 4.5 item 2).

use workriver_chat::{Recipient, Reply, Source};
use workriver_unit::{Backend, Fault, Side};

use super::table::{Kind, Reason, Sender, State};
use crate::ids::{AgentId, IntentId, ProjectId, ThingId};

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
    /// turn, a close's generation. A message's turn is the one its echo is in (row 11).
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    pub request: Option<String>,
    pub order_no: u32,
    pub arrival_no: i64,
    pub state: State,
    pub reason: Option<Reason>,
    /// The last generation an attempt was recorded for.
    pub handed_to: Option<u32>,
    /// How many attempts were recorded and shown not made.
    pub not_made: u32,
    /// A message's, after its turn ended.
    pub reply: Option<Reply>,
}

/// What changed of `delivery`'s records. A notice may say more than changed, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeliveryChanged {
    pub deliveries: bool,
}

/// `delivery`'s port. Only `delivery` names it.
pub trait Port: Backend {
    /// Writes a new delivery row as the unit's side's. Refused when `d.side` is not the
    /// unit's side, or the side already has a row for the thing.
    fn put(&self, own: Own, unit: &mut Self::Unit<'_>, d: &Delivery) -> Result<(), Fault>;
    /// Writes what may change of a row: its state, reason, agent, turn, `handed_to`,
    /// `not_made` and reply. Its kind, thing, sender, object and two numbers stay.
    fn update(&self, own: Own, unit: &mut Self::Unit<'_>, d: &Delivery) -> Result<(), Fault>;
    /// The side's row for a thing.
    fn get(&self, own: Own, view: &Self::View<'_>, side: &Side, thing: &ThingId) -> Result<Option<Delivery>, Fault>;
    /// The next arrival number of the unit's side, from its counter.
    /// Needs: serial with every other arrival of the side.
    fn next_arrival(&self, own: Own, unit: &mut Self::Unit<'_>) -> Result<i64, Fault>;
    /// At most `limit` of the agent's `waiting` rows on the side, by (order number, arrival
    /// number), after `after`.
    fn waiting(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, after: Option<(u32, i64)>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// The agent's rows on the side that are `handed` or `taken`.
    fn in_progress(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId) -> Result<Vec<Delivery>, Fault>;
    /// The agent's rows on the side that are `unknown`, handed to `generation`.
    fn unknown(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Vec<Delivery>, Fault>;
    /// At most `limit` `unclaimed` messages of a role in a channel, by arrival number after
    /// `after`.
    #[allow(clippy::too_many_arguments)]
    fn unclaimed(&self, own: Own, view: &Self::View<'_>, side: &Side, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault>;
    /// The message the agent took in that turn of that generation (row 11), if one.
    fn turn_message(&self, own: Own, view: &Self::View<'_>, side: &Side, agent: &AgentId, generation: u32, turn: u32) -> Result<Option<Delivery>, Fault>;
    /// How far arrival has looked in a source of messages on this machine (`delivery_seen`).
    fn seen(&self, own: Own, view: &Self::View<'_>, source: Source) -> Result<Option<i64>, Fault>;
    /// Moves the bound of arrival in a source; it never moves back.
    fn put_seen(&self, own: Own, unit: &mut Self::Unit<'_>, source: Source, mark: i64) -> Result<(), Fault>;
    /// The side the unit writes for: the one that keeps what it writes.
    fn unit_side(&self, own: Own, unit: &Self::Unit<'_>) -> Side;
    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn(DeliveryChanged) + Send + Sync>);
}
