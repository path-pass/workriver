//! The port of `access` (code.md 4.5): its reads and writes of tokens, in its own terms, and
//! its change notice. Tokens are local records: a unit that writes them is opened for this
//! machine's side.

use workriver_unit::{Backend, Fault};

use crate::ids::AgentId;

/// What a token is bound to (runtime.md 4.1). The token itself is only its secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bound {
    /// The user's command line: made at the daemon's first start, kept in the data directory.
    User,
    /// The user's page: a session, made at a sign-in, ended by signing out (page.md 21.2
    /// rule 2 point 4). Its principal is the user.
    Session,
    /// Another machine, come in over ssh: `/api/peer` only.
    Peer,
    /// An agent, for one generation: in its environment.
    Agent { agent: AgentId, generation: u32 },
    /// An agent's sidecar, for one generation: `/api/sidecar` only.
    Sidecar { agent: AgentId, generation: u32 },
}

/// One token as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub bound: Bound,
    /// Why it ended; none while it is good.
    pub ended: Option<String>,
}

/// A standing token: one per machine, made once, good until it is ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    User,
    Peer,
}

/// What changed of `access`'s records. A notice may say more than changed, never less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessChanged {
    pub tokens: bool,
}

pub trait AccessStore: Backend {
    /// Stores a new token. The secret is new: made from 32 random bytes.
    fn put_token(&self, unit: &mut Self::Unit<'_>, secret: &str, bound: &Bound) -> Result<(), Fault>;

    /// The token with this secret, ended or not; none when there is no such token here.
    fn token(&self, view: &Self::View<'_>, secret: &str) -> Result<Option<Token>, Fault>;

    /// The secret of the oldest live standing token of `kind`, if there is one.
    /// Needs: when read in a unit, no other unit adds one of that kind before it commits.
    fn standing(&self, view: &Self::View<'_>, kind: Standing) -> Result<Option<String>, Fault>;

    /// Ends the live tokens of `agent`, its own and its sidecar's, with `reason`: every one
    /// when `before` is none (a close), else those of a generation below `before` (a new
    /// generation). Returns how many it ended.
    fn end_tokens(&self, unit: &mut Self::Unit<'_>, agent: &AgentId, before: Option<u32>, reason: &str) -> Result<usize, Fault>;

    /// Ends the live session token with this secret, with `reason`: whether there was one.
    fn end_session(&self, unit: &mut Self::Unit<'_>, secret: &str, reason: &str) -> Result<bool, Fault>;

    /// Ends every live session token, with `reason` (a daemon's start: a session lives no
    /// longer than the instance that issued it). Returns how many ended.
    fn end_sessions(&self, unit: &mut Self::Unit<'_>, reason: &str) -> Result<usize, Fault>;

    /// Calls `f` after every committed change to tokens, outside the unit.
    fn watch(&self, f: Box<dyn Fn(AccessChanged) + Send + Sync>);
}
