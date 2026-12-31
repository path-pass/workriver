//! The port of `delivery` (code.md 4.5): the `delivery` rows and the written-number counter,
//! in delivery's own terms (data.md 6.1). The module is private: outside `delivery` the port
//! is the bound [`super::DeliveryStore`] and nothing more, and every method takes [`Own`],
//! which only `delivery` can make (code.md 4.5 item 2).

use std::collections::BTreeSet;

use workriver_unit::{Backend, Fault};

use super::row::{Kind, Sender, State};
use crate::ids::{AgentId, ThingId};

/// The witness of a call from inside `delivery`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::delivery) ());

/// Whether a thing has a row of its own (`row`: a message) or is this delivery row alone
/// (`local`: a stop, a close, an answer written with its delivery).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Row,
    Local,
}

/// One thing sent to one agent, with its whole state (data.md 6.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub kind: Kind,
    pub thing: ThingId,
    pub origin: Origin,
    /// Who asked, for a `local` row; a message's sender is its author.
    pub by: Option<Sender>,
    pub agent: AgentId,
    /// The object as named: an answer's start and request, a stop's start and turn, a close's
    /// start. A message names none; its two are those its entry states.
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    pub request: Option<u64>,
    pub order_no: u32,
    /// The written number, from the counter; it never changes.
    pub no: i64,
    pub state: State,
    /// Why, for `not_done`, as stated.
    pub reason: Option<String>,
}

/// A row as it is read: the row, and the table's two times, for display only (data.md 6.1:
/// "how long it has waited" from `created_at`, "in progress for how long" from `begun_at`;
/// they order nothing). An agent's wait counts from a `begun_at` too (runtime.md 6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timed {
    pub row: Delivery,
    pub created_at: String,
    /// When `begun` was recorded; none unless the row is `begun` or ended after it.
    pub begun_at: Option<String>,
}

/// What a statement writes on a row that is not ended (delivery.md R6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change<'a> {
    pub state: State,
    pub reason: Option<&'a str>,
    /// A message's start and turn, as its entry states them; the object of the other kinds
    /// stays as written.
    pub generation: Option<u32>,
    pub turn: Option<u32>,
}

/// What is called after a commit with the things it raised, each with the agent it is
/// delivered to.
pub type OnGiven = Box<dyn Fn(Vec<(ThingId, AgentId)>) + Send + Sync>;

/// `delivery`'s port. Only `delivery` names it.
pub trait Port: Backend {
    /// Writes a new row with the next written number. A message's order number is copied
    /// from its row in chat in the same statement; a `local` row's is `d.order_no`. Refused
    /// when the thing already has a row. Returns the row as written.
    fn put(&self, own: Own, unit: &mut Self::Unit<'_>, d: &Delivery) -> Result<Delivery, Fault>;
    /// The row for a thing.
    fn get(&self, own: Own, view: &Self::View<'_>, thing: &ThingId) -> Result<Option<Delivery>, Fault>;
    /// Writes `change` on the row of `thing` for `agent` if it is not ended: the rule is the
    /// statement, and no read precedes it. Whether a row changed.
    fn change(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId, thing: &ThingId, change: &Change<'_>) -> Result<bool, Fault>;
    /// The rows of these things, those that have one, in no order.
    fn of_things(&self, own: Own, view: &Self::View<'_>, things: &[ThingId]) -> Result<Vec<Timed>, Fault>;
    /// The agent's rows that are not ended, by (order number, written number).
    fn not_ended(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Timed>, Fault>;
    /// Which of these agents have a message that is not ended, waiting or begun.
    fn message_waits(&self, own: Own, view: &Self::View<'_>, agents: &[AgentId]) -> Result<BTreeSet<AgentId>, Fault>;
    /// The last written message among those that went into a turn of `agent` up to this one.
    fn last_up_to_turn(&self, own: Own, view: &Self::View<'_>, agent: &AgentId, generation: u32, turn: u32) -> Result<Option<Timed>, Fault>;
    /// The closes of a start, ended or not, the user's first, then by written number.
    fn closes_of(&self, own: Own, view: &Self::View<'_>, agent: &AgentId, generation: u32) -> Result<Vec<Delivery>, Fault>;
    /// The closes of these starts, in the same order per start as closes_of.
    fn closes_in(&self, own: Own, view: &Self::View<'_>, starts: &[(AgentId, u32)]) -> Result<Vec<Delivery>, Fault>;
    /// The user's stops and closes of the agent not ended, then the last that ended, by
    /// written number.
    fn user_orders(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Delivery>, Fault>;
    /// Raises `thing`, delivered to `agent`, on the unit: it is given after the unit commits,
    /// and not at all if the unit rolls back.
    fn raise(&self, own: Own, unit: &mut Self::Unit<'_>, thing: &ThingId, agent: &AgentId) -> Result<(), Fault>;
    /// Calls `f` after every committed change to `delivery`'s tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
    /// Calls `f` after every commit whose unit raised things ([`Port::raise`]), with each once,
    /// outside the unit.
    fn raised(&self, own: Own, f: OnGiven);
}
