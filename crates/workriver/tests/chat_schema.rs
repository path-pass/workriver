//! Chat over the schema `node` assembles (tests/node, chat's share from `sqlite::part()`):
//! the derived tables are registered, so a replacement of P by a copy without the receipts
//! that settled messages makes those messages wait again. The review's history (chat's
//! `what_was_settled_by_receipts_of_p_waits_again_when_p_loses_them`) offered only the third
//! of three on the schema that left the registration out.

mod node;

use std::sync::Arc;

use tempfile::TempDir;
use workriver::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId};
use workriver_chat::{Accept, AuthorTurn, Channel, Chat, Hub, Inputs, Place, Places, Reason, Recipient, Role, Routing, Scope, Target, Who};
use workriver_store::{Replace, Sqlite, Stream, View};
use workriver_unit::{Backend, Fault, Side};

const H: &str = "0193a000-0000-7000-8000-0000000000aa";
const X: &str = "0193a000-0000-7000-8000-0000000000bb";
const G: &str = "0193a000-0000-7000-8000-0000000000cc";
const PROJECT: &str = "0193a000-0000-7000-8000-0000000000d1";
const INTENT: &str = "0193a000-0000-7000-8000-0000000000e1";
const MANAGER: &str = "0193a000-0000-7000-8000-0000000000f0";
const LEAD: &str = "0193a000-0000-7000-8000-0000000000f2";

fn project() -> ProjectId {
    ProjectId::parse(PROJECT).unwrap()
}

/// `work`'s answer, stood in: the intent is the project's, its team on X.
fn team_of(_: &Sqlite, _: &View<'_>, _: &IntentId) -> Result<Option<(ProjectId, MachineId)>, Fault> {
    Ok(Some((project(), node::mid(X))))
}

struct Machine {
    _dir: TempDir,
    b: Arc<Sqlite>,
    chat: Chat<Sqlite>,
}

fn machine(id: &str) -> Machine {
    let dir = TempDir::new().unwrap();
    let b = Arc::new(Sqlite::open(&dir.path().join("workriver.sqlite"), &node::mid(id), &node::schema()).unwrap());
    Machine { chat: Chat::new(Arc::clone(&b), |b: &Sqlite, v: &View<'_>, i: &IntentId| team_of(b, v, i)), b, _dir: dir }
}

fn scope(who: Who, places: Places) -> Scope {
    Scope { who, read: places.clone(), post: places, hub: Hub { n: 1, machine: node::mid(H) } }
}

fn manager() -> Scope {
    scope(Who::Agent { id: AgentId::parse(MANAGER).unwrap(), role: Role::Manager }, Places::Project(project()))
}

fn carry(from: &Machine, to: &Machine, stream: &Stream) {
    let have = to.b.read_handle().progress(stream).unwrap().map_or(0, |p| p.mark.seq);
    for p in from.b.read_handle().packets_after(stream, have).unwrap().unwrap() {
        to.b.apply(&p).unwrap();
    }
}

impl Machine {
    fn next(&self) -> Option<MessageId> {
        self.b.read(|v| self.chat.next_for(v, &manager(), Inputs::Open)).unwrap().map(|p| p.key.message)
    }

    /// The manager's side accepts the next one as not taken (its agent closed).
    fn refuse_next(&self) -> Option<MessageId> {
        let p = self.b.read(|v| self.chat.next_for(v, &manager(), Inputs::Open)).unwrap()?;
        let s = manager();
        self.b.write(&Side::Project, |u| self.chat.accept(u, p.key.clone(), Some(Target { scope: &s, generation: 1 }), Accept::NotAccepted(Reason::AgentClosed), Inputs::Open)).unwrap();
        Some(p.key.message)
    }
}

#[test]
fn what_was_settled_by_receipts_of_p_waits_again_when_p_loses_them_on_node_s_schema() {
    let (h, x, g) = (machine(H), machine(X), machine(G));
    let to_manager = |ord| Routing { recipient: Some(Recipient::Manager), side: Some(Side::Project), ord };
    let user = scope(Who::Human, Places::All);
    let project_main = Place::main(Channel::Project(project()));
    g.b.write(&Side::Project, |u| g.chat.post(u, &user, project_main.clone(), "replacement", to_manager(Some(1)), AuthorTurn(None), None)).unwrap();
    let lead = scope(Who::Agent { id: AgentId::parse(LEAD).unwrap(), role: Role::Teamlead }, Places::Intent(IntentId::parse(INTENT).unwrap()));
    let intent_main = Place::main(Channel::Intent(IntentId::parse(INTENT).unwrap()));
    let on_x = Side::Machine(node::mid(X));
    let asks: Vec<MessageId> = (0..3).map(|k| x.b.write(&on_x, |u| x.chat.post(u, &lead, intent_main.clone(), &format!("q{k}"), to_manager(None), AuthorTurn(None), None)).unwrap()).collect();
    carry(&x, &h, &Stream::machine(&node::mid(X)));
    for a in &asks[..2] {
        assert_eq!(h.refuse_next().as_ref(), Some(a));
    }
    assert_eq!(h.next().as_ref(), Some(&asks[2]));
    // P replaced by G's copy, which has none of those receipts.
    let whole = g.b.read_handle().build_whole(&Stream::PROJECT).unwrap();
    h.b.apply_whole(&whole, Replace::Regardless).unwrap();
    // G's own message to the manager, written in P, comes first; then all three again.
    assert!(h.refuse_next().is_some());
    let again: Vec<MessageId> = std::iter::from_fn(|| h.refuse_next()).collect();
    assert_eq!(again, asks);
}
