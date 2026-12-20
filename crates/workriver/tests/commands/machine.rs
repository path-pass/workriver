use super::*;
use crate::{agents::{Event, Launch, Local, Report}, access::Secret, machine::Machine};
use workriver_sidecar::protocol::ToDaemon;

// A real child, held until the machine ends it. No harness or live account.
fn open(r: &Rig) -> Arc<Machine> {
    Machine::open_with(&r.w.n.data, 0, vec!["/bin/sh".into(), "-c".into(), "kill -STOP $$".into(), "sh".into()]).unwrap()
}

struct Child(Arc<Machine>, Launch);

impl Drop for Child {
    fn drop(&mut self) {
        let l = &self.1;
        self.0.sidecars.kill(&l.agent, l.generation);
        loop {
            if let Event::ChildExited { agent, generation, .. } = self.0.queue.next_report() {
                assert_eq!((agent, generation), (l.agent.clone(), l.generation));
                break
            }
        }
    }
}

fn start(r: &Rig, m: &Arc<Machine>, generation: u32) -> Child {
    let l = Launch {
        agent: r.w.manager.id.clone(), generation, role: access::Role::Manager,
        project: r.w.project.clone(), intent: None, name: "manager".into(), harness: "codex".into(),
        harness_path: Some("/bin/sh".into()), model: None, dir: "/".into(), resume: None,
        agent_token: Secret::read(r.w.n.agent_token(&r.w.manager)).unwrap(), sidecar_token: Secret::sample(),
    };
    m.sidecars.start(l.clone(), &mut Vec::new());
    loop {
        match m.queue.next_report() {
            Event::Report { report: Report::Spawned(result, _), .. } => { result.unwrap(); break }
            Event::Swept(s) => panic!("launch failed: {:?}", s.failed),
            _ => {}
        }
    }
    Child(m.clone(), l)
}

#[test]
fn the_child_owns_its_commands_across_a_cut_only_until_it_ends() {
    let r = Rig::new();
    let m = open(&r);
    let who = |token: &Secret| m.sidecars.sender(token, |a,g| (a.clone(),g));
    let first = start(&r,&m,1);
    let old = first.1.agent_token.clone();
    let _up = m.connected();
    assert_eq!(who(&old), Some((r.w.manager.id.clone(),1)));
    assert_eq!(who(&first.1.sidecar_token), None);
    assert_eq!(who(&access::standing(r.w.n.b, access::Standing::User).unwrap()), None);
    m.disconnected();
    assert!(who(&old).is_some());
    drop(first);
    assert!(who(&old).is_none());
    let next = start(&r,&m,2);
    assert!(who(&old).is_none());
    let closed = ToDaemon::Closed { seq: 1, outcome: Default::default() };
    m.sidecars.ending(&old,&closed);
    assert_eq!(who(&next.1.agent_token), Some((r.w.manager.id.clone(),2)));
    m.sidecars.ending(&next.1.sidecar_token,&closed);
    assert!(who(&next.1.agent_token).is_none());
    drop(next);
    m.sidecars.release_record();
    drop(m);
    let reopened = open(&r);
    assert!(reopened.sidecars.sender(&old, |_,_| ()).is_none());
}
