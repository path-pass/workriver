//! The port of `access` (code.md 4.5): its reads and writes of tokens, in its own terms, and
//! its change notice. Tokens are local records. Outside `access` the port is the bound
//! [`super::AccessStore`] and nothing more, and every method takes [`Own`], which only
//! `access` can make (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault};

use crate::ids::AgentId;

/// The witness of a call from inside `access`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::access) ());

/// What a token is bound to (runtime.md 4.1). The token itself is only its secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bound {
    /// The user's command line: made at the daemon's first start, kept in the data directory.
    User,
    /// The user's page: a session, made at a sign-in, ended by signing out (page.md 21.2
    /// rule 2 point 4). Its principal is the user.
    Session,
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
    pub(crate) used_at: Option<String>,
}

/// A standing token: one per machine, made once, good until it is ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    User,
}

/// What changed of `access`'s records. A notice may say more than changed, never less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessChanged {
    pub tokens: bool,
    pub account: bool,
}

/// In-memory changes that take effect with the unit, before the next writer.
pub enum Change {
    Restart(crate::ids::MachineId, Option<Restart>),
    Ahead(crate::ids::MachineId, super::Why),
    Removed(crate::ids::MachineId),
}

#[derive(Clone)]
pub struct Restart {
    pub table: String,
    pub start: String,
    pub remaining: Vec<(String, Option<u32>)>,
}

pub trait Port: Backend {
    fn lifts(&self, own: Own) -> u64;
    fn pending_restarts(&self, own: Own) -> Vec<(crate::ids::MachineId, Restart)>;
    fn reaching<T, E: From<Fault>>(&self, own: Own, f: impl Fn(&mut Self::Unit<'_>) -> Result<T, E>) -> Result<T, E>;
    fn older(&self, own: Own, except: Option<&crate::ids::MachineId>) -> Option<super::Why>;
    fn change_access(&self, own: Own, unit: &mut Self::Unit<'_>, change: Change);

    fn account(&self, own: Own, view: &Self::View<'_>) -> Result<Option<(String, String)>, Fault>;
    fn save_password(&self, own: Own, unit: &mut Self::Unit<'_>, name: &str, hash: &str) -> Result<(), Fault>;

    /// Stores a new token. The secret is new: made from 32 random bytes.
    fn put_token(&self, own: Own, unit: &mut Self::Unit<'_>, secret: &str, bound: &Bound) -> Result<(), Fault>;

    /// Tokens and sessions share the bearer header. Exclude idle sessions.
    fn token(own: Own, view: &Self::View<'_>, secret: &str, cutoff: &str) -> Result<Option<Token>, Fault>;
    fn new_session(&self, own: Own, unit: &mut Self::Unit<'_>, id: &str, now: &str) -> Result<(), Fault>;
    fn used(&self, own: Own, unit: &mut Self::Unit<'_>, id: &str, now: &str) -> Result<(), Fault>;

    /// X25's original pair. A partial or revoked pair cannot authorize a start.
    fn launch_tokens(&self, own: Own, view: &Self::View<'_>, agent: &AgentId, generation: u32) -> Result<Option<(super::Secret, super::Secret)>, Fault>;

    /// The secret of the oldest live standing token of `kind`, if there is one.
    /// Needs: when read in a unit, no other unit adds one of that kind before it commits.
    fn standing(&self, own: Own, view: &Self::View<'_>, kind: Standing) -> Result<Option<String>, Fault>;

    /// Ends the live tokens selected by the reason and returns how many ended.
    fn end_tokens(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId, why: super::End) -> Result<usize, Fault>;

    /// Ends the live session token with this secret, with `reason`: whether there was one.
    fn end_session(&self, own: Own, unit: &mut Self::Unit<'_>, secret: &str, reason: &str) -> Result<bool, Fault>;

    /// Ends all sessions on a password change in the account's unit.
    fn end_sessions(&self, own: Own, unit: &mut Self::Unit<'_>, reason: &str) -> Result<usize, Fault>;

    /// Calls `f` after every committed change to tokens or the account, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn(AccessChanged) + Send + Sync>);
}
