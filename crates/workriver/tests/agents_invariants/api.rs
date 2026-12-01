//! The adapter between the generator and the module's API: the only part of the test that
//! follows the module's signatures.

use super::*;

/// The module over the fixture and the stand-in.
pub(super) fn ag<'a>(f: &'a Fix, rt: &'a StandIn) -> Agents<'a, Sqlite> {
    Agents { b: f.n.b, here: &f.here, data: f.n.dir.path(), runtime: rt, chat: f.n.chat, others: f.n.stand }
}

/// A consumer begun as at the daemon's start, examining at most `page` waiting inputs in one
/// pass.
pub(super) fn begin(ag: &Agents<'_, Sqlite>, page: u32) -> Result<(Consumer, Handled), Error> {
    Consumer::begin_paged(ag, page)
}



/// The entry: a sidecar's frame, authenticated with its token on its connection.
pub(super) fn frame(ag: &Agents<'_, Sqlite>, f: &Fix, token: &str, conn: Conn, frame: Frame) -> Option<Event> {
    let credential = access::authenticate(f.n.b, token).ok()?;
    let c = Caller::new(credential, Connection { on_hello: true, peer: None }, f.n.stand);
    ag.frame(&c, conn, frame).ok().map(|(_, e)| e)
}






/// T15: its action id when it was accepted, none when it answered `already_ended`.
pub(super) fn stop_turn(ag: &Agents<'_, Sqlite>, tl: &Calling, id: &AgentId, generation: u32, turn: u32) -> Result<Option<ActionId>, Error> {
    Ok(match ag.stop_turn(tl, id, generation, turn)? {
        Stopping::Accepted(a) => Some(a),
        Stopping::AlreadyEnded => None,
    })
}

/// T16.
pub(super) fn close(ag: &Agents<'_, Sqlite>, tl: &Calling, id: &AgentId, generation: u32) -> Result<(), Error> {
    ag.close(tl, id, generation).map(drop)
}

/// T14.
pub(super) fn start_worker(ag: &Agents<'_, Sqlite>, tl: &Calling, intent: &IntentId, name: String) -> Result<AgentId, Error> {
    ag.start_worker(tl, intent, &NewWorker { name, harness: "claude".into(), model: Some("opus".into()), dir: None })
}

/// T17.
pub(super) fn resume(ag: &Agents<'_, Sqlite>, tl: &Calling, id: &AgentId) -> Result<u32, Error> {
    ag.resume(tl, id)
}

/// The user's close as `inputs` will accept it; X24 follows from the row.
pub(super) fn user_close(f: &Fix, id: &AgentId, generation: u32) -> Result<bool, Error> {
    let me = f.n.me.clone();
    let r = f.n.b.write(&Side::Machine(me.clone()), |u| agents::accept_close(f.n.b, u, &me, id, generation, By::Human))?;
    Ok(r == CloseAccepted::Fenced)
}

