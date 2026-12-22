//! `access` (code.md 4.3): who the caller is, and what each principal may do.
//!
//! It owns `token` (runtime.md 4.1): a token is 32 random bytes, local to this machine,
//! never printed or logged. The entry does one thing with it, once: token → principal.
//! [`authenticate`] finds what the token is bound to; [`principal`] binds that to the
//! records as they are now (an agent's row: its role, its project and intent, its present
//! generation, not closed). Nothing later asks who the caller is.
//!
//! Every operation then resolves its target and calls [`authorize`] over the inventory of
//! permissions.md, inside its own transaction; [`chat`] builds chat's scope and routing;
//! [`sight`] says what a blind worker may see of what it reads.
//!
//! A principal is bound inside the operation's own unit or view (permissions.md section 1
//! rule 3): the entry hands an operation a [`Caller`], the credential and what it knows of
//! the connection, and the operation calls [`Caller::principal`] with its view. The facts
//! of records `access` does not own (an agent's row, the blind review it holds, whether a
//! machine is registered) are read there through [`Facts`], which their owners implement.

pub mod chat;
mod inventory;
pub(crate) mod password;
pub(crate) mod store;

use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use serde_json::Value;
use subtle::ConstantTimeEq;
use workriver_unit::{Backend, Fault, FaultKind};

pub use inventory::{Action, AgentRef, Each, Reaction, Row, Scope, Section, TaskRef, Target, authorize, reactions, rows};
/// An agent's role, as its row says: chat's, one type for both.
pub use workriver_chat::Role;
pub use store::{AccessChanged, Bound, Standing, Token};

use store::{Own, Port};

use crate::ids::{self, AgentId, IntentId, MessageId, ProjectId, TaskId};

/// `access`' storage port, as a bound: every backend that implements the port has it. Its
/// methods are not reachable through it (code.md 4.5 item 2): each takes a witness whose
/// constructor is visible only inside `access`, so neither a sibling module nor another crate
/// can make one.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::access::AccessStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|_| {}));
/// }
/// ```
///
/// ```compile_fail
/// // Nor can code outside implement the port: the trait with its methods has no name there.
/// struct Elsewhere;
/// impl workriver::access::store::Port for Elsewhere {}
/// ```
pub trait AccessStore: Port {}

impl<B: Port> AccessStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// Only account changes, sessions, bindings, the bound sidecar's reports and W7a may
/// write through the stop of machines.md 7.3.
pub(crate) fn reaching<B: AccessStore, T, E: From<Fault>>(b: &B, f: impl Fn(&mut B::Unit<'_>) -> Result<T, E>) -> Result<T, E> {
    b.reaching(O, f)
}

pub fn older<B: AccessStore>(b: &B) -> Option<Why> {
    b.older(O, None)
}

pub(crate) fn ahead<B: AccessStore>(b: &B, unit: &mut B::Unit<'_>, machine: &crate::projects::Machine, code: &'static str, proof: String) -> Why {
    let why = Why::new(code, format!("This data is older than what machines have applied: {proof}")).with("machine", &machine.name);
    b.change_access(O, unit, store::Change::Ahead(machine.id.clone(), why.clone()));
    why
}

pub(crate) use store::Restart;

/// Changed is coalesced. Even if a pause begins and ends between two
/// passes, the next pass must look again for orders held back on the link.
pub(crate) fn lifts<B: AccessStore>(b: &B) -> u64 {
    b.lifts(O)
}

pub(crate) fn pending_restarts<B: AccessStore>(b: &B) -> Vec<(ids::MachineId, Restart)> {
    b.pending_restarts(O)
}

pub(crate) fn restart<B: AccessStore>(b: &B, unit: &mut B::Unit<'_>, machine: &ids::MachineId, deferred: Option<Restart>) {
    b.change_access(O, unit, store::Change::Restart(machine.clone(), deferred))
}

pub(crate) fn removing<B: AccessStore>(b: &B, unit: &mut B::Unit<'_>, id: &ids::MachineId) -> Result<(), Error> {
    if let Some(why) = b.older(O, Some(id)) { return Err(Error::Invalid(why)) }
    b.change_access(O, unit, store::Change::Removed(id.clone()));
    Ok(())
}

/// Why an operation did not happen. A refusal says which kind it was (permissions.md
/// section 1 rule 6) and why ([`Why`]); a storage fault is never replaced by a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No principal: the credential is unknown, ended, or bound to what no longer holds.
    NotAuthenticated(Why),
    /// Authorization: no row allows this principal this action on this target.
    NotAllowed(Why),
    /// Validation: the state or the input does not allow it.
    Invalid(Why),
    /// The target is not here.
    Missing(Why),
    Fault(Fault),
}

pub use workriver_unit::Why;

impl Error {
    /// The refusal's stable code: its own, or its kind's (`not_authenticated`, `not_allowed`,
    /// `invalid`, `missing`); a fault's own code or kind (`unavailable`, `broken`, `refused`).
    pub fn code(&self) -> &str {
        let (why, kind) = match self {
            Error::NotAuthenticated(w) => (w, "not_authenticated"),
            Error::NotAllowed(w) => (w, "not_allowed"),
            Error::Invalid(w) => (w, "invalid"),
            Error::Missing(w) => (w, "missing"),
            Error::Fault(f) => {
                if let Some(w) = f.reason() { return w.code() }
                return match f.kind {
                    FaultKind::Unavailable => "unavailable",
                    FaultKind::Broken => "broken",
                    FaultKind::Refused => "refused",
                };
            }
        };
        if why.code().is_empty() { kind } else { why.code() }
    }
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Error {
        Error::Fault(f)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotAuthenticated(s) => write!(f, "not authenticated: {s}"),
            Error::NotAllowed(s) => write!(f, "not allowed: {s}"),
            Error::Invalid(s) => write!(f, "refused: {s}"),
            Error::Missing(s) => write!(f, "not here: {s}"),
            Error::Fault(e) => write!(f, "storage: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// The kind of principal a row names (permissions.md section 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    User,
    Manager,
    Teamlead,
    Worker,
    /// A worker that holds an undelivered blind review; replaces `Worker` for every row.
    BlindWorker,
    Sidecar,
    /// Reactions, on this machine.
    Workriver,
}

impl fmt::Display for Who {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Who::User => "user",
            Who::Manager => "manager",
            Who::Teamlead => "teamlead",
            Who::Worker => "worker",
            Who::BlindWorker => "blind worker",
            Who::Sidecar => "sidecar",
            Who::Workriver => "workriver",
        })
    }
}

/// A token's secret: 64 lower-case hex digits. Its `Debug` shows nothing of it.
#[derive(Clone, Eq)]
pub struct Secret(String);

impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        bool::from(self.0.as_bytes().ct_eq(other.0.as_bytes()))
    }
}

impl Secret {
    fn new() -> Secret {
        let mut b = [0u8; 32];
        ids::random(&mut b);
        Secret(ids::hex(&b))
    }

    pub(crate) fn read(text: String) -> Option<Self> {
        Self::valid(&text).then_some(Self(text))
    }

    fn valid(text: &str) -> bool {
        text.len() == 64 && text.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    }

    #[cfg(feature = "stand-in")]
    pub fn sample() -> Self {
        Self::new()
    }

    /// The secret itself, to hand to the one who carries it: an agent's environment, the
    /// data directory. Never to a log.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// What a good token is bound to: the first half of token → principal. Only
/// [`authenticate`] makes one. It keeps the token, so that the user's standing (the standing
/// token's, or a session's) is read again in the unit or view that acts
/// ([`Caller::principal`]): a session that ended before it is nobody there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential(Bound, Secret);

impl Credential {
    pub fn bound(&self) -> &Bound {
        &self.0
    }
}

/// An agent's row as the records say now, read by the caller through `agents`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRow {
    pub agent: AgentRef,
    pub closed: bool,
    /// The blind review the row was made for, for its whole life; none for an ordinary agent.
    pub blind: Option<TaskId>,
}

/// The undelivered blind review a worker holds (at most one), read through `work`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlindTask {
    pub task: TaskId,
    pub intent: IntentId,
    /// The task's thread: the replies under this message, and the message.
    pub thread_root: MessageId,
}

/// What the records say of a credential's binding, for [`principal`].
#[derive(Clone, Debug)]
enum Binding<'a> {
    /// A user's credential needs nothing more.
    User,
    /// An agent's: its row, if it is here, and the blind review it holds, if one.
    Agent { row: Option<&'a AgentRow>, blind: Option<BlindTask> },
    /// A sidecar's: its agent's row, and whether this is the connection that sent `hello`
    /// for that agent and generation.
    Sidecar { row: Option<&'a AgentRow>, on_hello_connection: bool },
}

/// Who acts. Made only by [`Caller::principal`], in a view (and [`Principal::workriver`]
/// for reactions).
///
/// A principal is bound in an operation's view and decides only there: it cannot be taken
/// out of the unit or view it was bound in and used later (review round 2, P2-1).
///
/// ```compile_fail
/// use workriver::access::{Action, Caller, Target, authorize};
/// use workriver::store::Sqlite;
/// use workriver_unit::Backend;
///
/// fn decide_later(b: &Sqlite, caller: &Caller<'_, Sqlite>) {
///     let p = b.read(|view| caller.principal(view)).unwrap();
///     let _ = authorize(&p, Action::ReadChanges, &Target::none());
/// }
/// ```
///
/// Bound and used in the same view:
///
/// ```no_run
/// use workriver::access::{Action, Caller, Error, Target, authorize};
/// use workriver::store::Sqlite;
/// use workriver_unit::Backend;
///
/// fn decide_in_view(b: &Sqlite, caller: &Caller<'_, Sqlite>) -> bool {
///     b.read(|view| Ok::<_, Error>(authorize(&caller.principal(view)?, Action::ReadChanges, &Target::none()).is_ok())).unwrap()
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Principal<'v>(Inner, PhantomData<&'v ()>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Inner {
    User,
    Agent { agent: AgentRef, blind: Option<BlindTask> },
    Sidecar { agent: AgentId, generation: u32 },
    Workriver,
}

impl<'v> Principal<'v> {
    fn new(inner: Inner) -> Principal<'v> {
        Principal(inner, PhantomData)
    }

    /// The principal of reactions (code.md section 2 rule 5). Never through the entry.
    pub fn workriver() -> Principal<'static> {
        Principal::new(Inner::Workriver)
    }

    pub fn who(&self) -> Who {
        match &self.0 {
            Inner::User => Who::User,
            Inner::Agent { agent, blind } => match (agent.role, blind) {
                (Role::Manager, _) => Who::Manager,
                (Role::Teamlead, _) => Who::Teamlead,
                (Role::Worker, None) => Who::Worker,
                (Role::Worker, Some(_)) => Who::BlindWorker,
            },
            Inner::Sidecar { .. } => Who::Sidecar,
            Inner::Workriver => Who::Workriver,
        }
    }

    /// An agent principal's row.
    pub fn agent(&self) -> Option<&AgentRef> {
        match &self.0 {
            Inner::Agent { agent, .. } => Some(agent),
            _ => None,
        }
    }

    pub fn agent_id(&self) -> Option<&AgentId> {
        self.agent().map(|a| &a.id)
    }

    /// An agent's project: "its project".
    pub fn project(&self) -> Option<&ProjectId> {
        self.agent().map(|a| &a.project)
    }

    /// A teamlead's or worker's intent: "its intent".
    pub fn intent(&self) -> Option<&IntentId> {
        self.agent().and_then(|a| a.intent.as_ref())
    }

    /// The blind review a blind worker holds.
    pub fn blind(&self) -> Option<&BlindTask> {
        match &self.0 {
            Inner::Agent { blind, .. } => blind.as_ref(),
            _ => None,
        }
    }

    /// A sidecar's agent and generation.
    pub fn sidecar(&self) -> Option<(&AgentId, u32)> {
        match &self.0 {
            Inner::Sidecar { agent, generation } => Some((agent, *generation)),
            _ => None,
        }
    }
}

/// The second half of token → principal: binds a credential to the records as `view` holds
/// them (permissions.md section 2). An agent's token is good only while its agent is not
/// closed and at the token's generation; a sidecar's also only on the connection that sent
/// `hello`. Only [`Caller::principal`] calls it, with what it read in that view.
fn principal<'v>(c: &Credential, binding: Binding<'_>) -> Result<Principal<'v>, Error> {
    let refuse = |why: String| Err(Error::NotAuthenticated(why.into()));
    match (&c.0, binding) {
        (Bound::User | Bound::Session, Binding::User) => Ok(Principal::new(Inner::User)),
        (Bound::Agent { agent, generation }, Binding::Agent { row, blind }) => {
            let a = live(agent, *generation, row)?;
            consistent(a, blind.as_ref())?;
            Ok(Principal::new(Inner::Agent { agent: a.clone(), blind }))
        }
        (Bound::Sidecar { agent, generation }, Binding::Sidecar { row, on_hello_connection }) => {
            live(agent, *generation, row)?;
            if !on_hello_connection {
                return refuse(format!("this is not the connection that sent hello for agent {agent}, generation {generation}"));
            }
            Ok(Principal::new(Inner::Sidecar { agent: agent.clone(), generation: *generation }))
        }
        (bound, _) => refuse(format!("a {} credential bound as another kind", kind(bound))),
    }
}

/// A binding that is not a record the owners write is damage, refused here and never a
/// panic later: a manager has no intent, a teamlead and a worker have one, and a blind
/// review is a worker's, in its intent.
pub(crate) fn consistent(a: &AgentRef, blind: Option<&BlindTask>) -> Result<(), Error> {
    let broken = |why: String| Err(Error::Fault(Fault::new(FaultKind::Broken, why)));
    match (a.role, &a.intent) {
        (Role::Manager, Some(_)) => return broken(format!("manager {} has an intent", a.id)),
        (Role::Teamlead | Role::Worker, None) => return broken(format!("agent {} of role {:?} has no intent", a.id, a.role)),
        _ => {}
    }
    match blind {
        Some(_) if a.role != Role::Worker => broken(format!("a blind review is a worker's, and agent {} is not a worker", a.id)),
        Some(b) if a.intent.as_ref() != Some(&b.intent) => broken(format!("agent {}'s blind review is of another intent", a.id)),
        _ => Ok(()),
    }
}

/// The agent's row, when the token's agent and generation still hold.
fn live<'a>(agent: &AgentId, generation: u32, row: Option<&'a AgentRow>) -> Result<&'a AgentRef, Error> {
    let refuse = |why: String| Err(Error::NotAuthenticated(why.into()));
    let Some(row) = row.filter(|r| &r.agent.id == agent) else { return refuse(format!("agent {agent} is not here")) };
    if row.closed {
        return refuse(format!("agent {agent} is closed"));
    }
    if row.agent.generation != generation {
        return refuse(format!("generation {generation} of agent {agent} has ended; it is at generation {}", row.agent.generation));
    }
    Ok(&row.agent)
}

/// The facts a binding needs of records `access` does not own, read in the operation's
/// view. `agents` and `work` provide them where the backend is put together (`node`).
pub trait Facts<B: Backend>: Send + Sync {
    /// The agent's row; none when the id names no agent.
    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentRow>, Fault>;
    /// The blind review an agent's row names ([`AgentRow::blind`]); a task that is not there,
    /// or is not a blind review, is a fault.
    fn blind(&self, view: &B::View<'_>, task: &TaskId) -> Result<BlindTask, Fault>;
    /// The token with this secret is here and has not ended: the user's standing, read in
    /// the operation's own view (page.md 21.2 rule 2: standing is read in the unit that acts).
    fn live_token(&self, view: &B::View<'_>, secret: &str) -> Result<bool, Fault>;
}

/// What the entry knows of the connection a call came on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connection {
    /// A sidecar's: this is the connection that sent `hello` for its agent and generation.
    pub on_hello: bool,
}

/// A kept write checks its position under the writer and saves the answer
/// in that unit. Only the committed run can publish a result to its caller.
pub(crate) trait Command<B: Backend>: Send + Sync {
    fn agent(&self) -> &AgentId;
    fn begin(&self, view: &B::View<'_>) -> Result<(), Error>;
    fn record(&self, unit: &mut B::Unit<'_>, result: &Value) -> Result<(), Fault>;
    fn committed(&self, result: Value);
}

/// Who calls, not yet bound: the entry makes one from the token, an operation binds it in
/// its own unit or view with [`Caller::principal`], so a close, a new generation or a blind
/// assignment committed before that unit is seen.
pub struct Caller<'a, B: Backend> {
    who: Calling<B>,
    facts: Option<&'a dyn Facts<B>>,
}

enum Calling<B: Backend> {
    Credential(Credential, Connection),
    Kept(Arc<dyn Command<B>>),
    Workriver,
}

impl<B: Backend> Clone for Caller<'_, B> {
    fn clone(&self) -> Self {
        let who = match &self.who {
            Calling::Credential(c, connection) => Calling::Credential(c.clone(), connection.clone()),
            Calling::Kept(command) => Calling::Kept(command.clone()),
            Calling::Workriver => Calling::Workriver,
        };
        Caller { who, facts: self.facts }
    }
}

impl<'a, B: Backend> Caller<'a, B> {
    pub fn new(credential: Credential, connection: Connection, facts: &'a dyn Facts<B>) -> Caller<'a, B> {
        Caller { who: Calling::Credential(credential, connection), facts: Some(facts) }
    }

    /// What the caller's token is bound to; none for workriver's own reactions. Only the
    /// standing token ([`Bound::User`]) issues a page's code.
    pub fn bound(&self) -> Option<&Bound> {
        match &self.who {
            Calling::Credential(c, _) => Some(c.bound()),
            Calling::Workriver | Calling::Kept(_) => None,
        }
    }

    /// The caller of reactions (code.md section 2 rule 5). Never through the entry.
    pub fn workriver() -> Caller<'a, B> {
        Caller { who: Calling::Workriver, facts: None }
    }

    /// The machine has already identified the agent. Its old token need not
    /// survive, but the current row and its blind assignment still govern.
    pub(crate) fn kept(command: Arc<dyn Command<B>>, facts: &'a dyn Facts<B>) -> Self {
        Self { who: Calling::Kept(command), facts: Some(facts) }
    }

    pub(crate) fn write<T: serde::Serialize>(&self, b: &B,
        f: impl Fn(&mut B::Unit<'_>) -> Result<T, Error>) -> Result<T, Error> {
        let Calling::Kept(command) = &self.who else { return b.write(f) };
        let (value, answer) = b.write(|unit| {
            command.begin(B::view(unit))?;
            let value = f(unit)?;
            let answer = serde_json::to_value(&value).expect("a command returns ids, numbers or a status");
            command.record(unit, &answer)?;
            Ok::<_, Error>((value, answer))
        })?;
        command.committed(answer);
        Ok(value)
    }

    /// The principal, bound to the records as `view` holds them, its facts read through
    /// [`Facts`] in that view. It lives no longer than the view: it decides only there.
    pub fn principal<'v>(&self, view: &'v B::View<'_>) -> Result<Principal<'v>, Error> {
        let (c, connection) = match &self.who {
            Calling::Workriver => return Ok(Principal::workriver()),
            Calling::Kept(command) => {
                let id = command.agent();
                let facts = self.facts.expect("kept agent facts");
                let row = facts.agent(view, id)?.ok_or_else(|| no_such_agent(id))?;
                let agent = live(id, row.agent.generation, Some(&row))?;
                let blind = row.blind.as_ref().map(|t| facts.blind(view, t)).transpose()?;
                consistent(agent, blind.as_ref())?;
                return Ok(Principal::new(Inner::Agent { agent: agent.clone(), blind }));
            }
            Calling::Credential(c, connection) => (c, connection),
        };
        let facts = self.facts.ok_or_else(|| Error::NotAuthenticated(Why::new("access.no_facts", "no facts to bind with")))?;
        match &c.0 {
            Bound::User | Bound::Session => {
                if !facts.live_token(view, c.1.expose())? {
                    return Err(Error::NotAuthenticated(Why::new("access.token_ended", "the token has ended")));
                }
                principal(c, Binding::User)
            }
            Bound::Agent { agent, .. } => {
                let row = facts.agent(view, agent)?.ok_or_else(|| no_such_agent(agent))?;
                let blind = row.blind.as_ref().map(|t| facts.blind(view, t)).transpose()?;
                principal(c, Binding::Agent { row: Some(&row), blind })
            }
            Bound::Sidecar { agent, .. } => {
                let row = facts.agent(view, agent)?.ok_or_else(|| no_such_agent(agent))?;
                principal(c, Binding::Sidecar { row: Some(&row), on_hello_connection: connection.on_hello })
            }
        }
    }
}

/// A credential that names an agent with no row: no principal.
fn no_such_agent(agent: &AgentId) -> Error {
    Error::NotAuthenticated(Why::new("access.no_such_agent", format!("agent {agent} does not exist")))
}

fn kind(bound: &Bound) -> &'static str {
    match bound {
        Bound::User => "user",
        Bound::Session => "session",
        Bound::Agent { .. } => "agent",
        Bound::Sidecar { .. } => "sidecar",
    }
}

/// The first half of token → principal: what the token `given` is bound to. An unknown
/// token, or one that ended (with its reason), is refused and taken for nobody.
pub fn authenticate<B: AccessStore>(b: &B, given: &str) -> Result<Credential, Error> {
    if !Secret::valid(given) {
        return Err(Error::NotAuthenticated(Why::new("access.not_a_token", "not a token")));
    }
    let token = b.read(|view| b.token(O, view, given).map_err(Error::from))?;
    match token {
        None => Err(Error::NotAuthenticated(Why::new("access.unknown_token", "an unknown token"))),
        Some(Token { ended: Some(reason), .. }) => Err(Error::NotAuthenticated(Why::new("access.token_ended", format!("the token has ended: {reason}")))),
        Some(Token { bound, ended: None }) => Ok(Credential(bound, Secret(given.to_string()))),
    }
}

/// Whether the token with this secret is here and has not ended, read in `view`: the fact
/// [`Facts::live_token`] answers.
pub fn live_token<B: AccessStore>(b: &B, view: &B::View<'_>, secret: &str) -> Result<bool, Fault> {
    Ok(b.token(O, view, secret)?.is_some_and(|t| t.ended.is_none()))
}

/// Calls `f` after every committed change to `access`' records, outside the unit.
pub fn watch<B: AccessStore>(b: &B, f: Box<dyn Fn(AccessChanged) + Send + Sync>) {
    b.watch(O, f)
}

/// Issues a token for an agent's or a sidecar's generation, in the caller's unit. The agent's
/// start writes it with the row.
pub fn issue<B: AccessStore>(b: &B, unit: &mut B::Unit<'_>, bound: &Bound) -> Result<Secret, Error> {
    if matches!(bound, Bound::User | Bound::Session) {
        return Err(Error::Invalid(Why::new("access.standing_token", "the user's tokens are standing tokens")));
    }
    let secret = Secret::new();
    b.put_token(O, unit, secret.expose(), bound)?;
    Ok(secret)
}

/// A repeated O1 carries exactly the pair the start's X25 committed.
pub(crate) fn launch_tokens<B: AccessStore>(b: &B, view: &B::View<'_>, agent: &AgentId, generation: u32) -> Result<Option<(Secret, Secret)>, Error> {
    Ok(b.launch_tokens(O, view, agent, generation)?)
}

/// The standing token of `kind`, made at the daemon's first start and the same after: the
/// user's command line reads it from the data directory. Writing it there is
/// the daemon's.
pub fn standing<B: AccessStore>(b: &B, kind: Standing) -> Result<Secret, Error> {
    reaching(b, |unit| {
        if let Some(secret) = b.standing(O, B::view(unit), kind)? {
            return Ok(Secret(secret));
        }
        let secret = Secret::new();
        let bound = match kind {
            Standing::User => Bound::User,
        };
        b.put_token(O, unit, secret.expose(), &bound)?;
        Ok(secret)
    })
}

/// A new session of the page (page.md 21.2 rule 2 point 4): a token bound to the user, made
/// at a sign-in (the one-time code is the entry's), local to this machine.
pub fn sign_in<B: AccessStore>(b: &B) -> Result<Secret, Error> {
    reaching(b, |unit| {
        let secret = Secret::new();
        b.put_token(O, unit, secret.expose(), &Bound::Session)?;
        Ok(secret)
    })
}

/// Signs the session `secret` out: its token ends, and is nobody after. Whether a live session
/// ended; a token that is not a session (the standing token) is refused.
pub fn sign_out<B: AccessStore>(b: &B, secret: &str) -> Result<bool, Error> {
    reaching(b, |unit| {
        if let Some(t) = b.token(O, B::view(unit), secret)?
            && t.bound != Bound::Session
        {
            return Err(Error::Invalid(Why::new("access.not_a_session", "only a session of the page is signed out")));
        }
        Ok(b.end_session(O, unit, secret, "signed out")?)
    })
}

/// A new instance of the daemon starts (page.md 21.2 rule 2 point 4): every session of the
/// page ends, whoever held it. A session lives no longer than the instance that issued it, so
/// a token a later listener at the same address read is worthless once the user's daemon is
/// back. Returns how many ended.
pub fn end_sessions<B: AccessStore>(b: &B) -> Result<usize, Error> {
    reaching(b, |unit| {
        Ok(b.end_sessions(O, unit, "the daemon started again")?)
    })
}

/// Why an agent's tokens end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The agent started generation `.0`: every token of an earlier one ends.
    NewGeneration(u32),
    /// X11 failed this launch. Only this generation's pair ends.
    LaunchFailed(u32),
    /// A sidecar of before a machine restart cannot bind again.
    MachineRestarted(u32),
    /// The agent was closed: every token of it ends.
    Closed,
}

impl End {
    pub(crate) fn reason(self) -> String {
        match self {
            End::NewGeneration(g) => format!("the agent started generation {g}"),
            End::LaunchFailed(_) => "the launch failed".into(),
            End::MachineRestarted(_) => "the machine service started again".into(),
            End::Closed => "the agent was closed".into(),
        }
    }
}

/// Ends the tokens of an agent and its sidecar in the caller's unit (runtime.md 4.1).
pub fn end<B: AccessStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, why: End) -> Result<usize, Error> {
    Ok(b.end_tokens(O, unit, agent, why)?)
}

/// How much of a thing a principal sees once its read is authorized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    Whole,
    /// Its id and no more.
    IdOnly,
}

/// A thing a read returns, as [`sight`] judges it.
#[derive(Clone, Copy, Debug)]
pub enum Thing<'a> {
    Task(&'a TaskId),
    /// A finding or a piece of evidence: who wrote it, and for which task.
    Written { by: &'a AgentId, task: &'a TaskId },
    /// A message, by its place (and its id, for a thread's root).
    Message(&'a chat::Place, &'a MessageId),
    /// Anything else a card refers to.
    Other,
}

/// The one function that says what a blind worker may reach (permissions.md R8, chat.md
/// section 5): its blind task, the findings and evidence it wrote itself for that task, and its thread,
/// whole; anything else it meets, the id only. Every other principal sees whole what its
/// row allowed it to read.
pub fn sight(p: &Principal<'_>, thing: Thing<'_>) -> Sight {
    let Some(b) = p.blind() else { return Sight::Whole };
    let whole = match thing {
        Thing::Task(t) => t == &b.task,
        Thing::Written { by, task } => Some(by) == p.agent_id() && task == &b.task,
        Thing::Message(place, id) => chat::holds(&chat::Places::Thread { intent: b.intent.clone(), root: b.thread_root.clone() }, None, place, Some(id)),
        Thing::Other => false,
    };
    if whole { Sight::Whole } else { Sight::IdOnly }
}
