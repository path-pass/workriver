//! The data service can already check a sidecar on the replacement while
//! the machine has yet to install its sender (services.md 4.1).
use super::*;
use crate::agents::{Conn, Event, Runtime};
use crate::link::SILENCE;
use crate::machine::Machine;
use futures_util::SinkExt;
use workriver_sidecar::protocol::{FromDaemon, ToDaemon};

#[derive(Clone, Copy, PartialEq)]
enum Release {
    BeforeCut,
    AfterSender,
    TakenWithoutSender,
    StillQueued,
}

// Only stop the first visit. Deadlines fail a hung test, never advance it.
fn gate() -> (impl Fn() + Send + Sync, mpsc::Receiver<mpsc::Sender<()>>) {
    let (at, reached) = mpsc::channel();
    let once = std::sync::Once::new();
    (move || once.call_once(|| {
        let (go, wait) = mpsc::channel();
        at.send(go).unwrap();
        wait.recv_timeout(SILENCE).unwrap();
    }), reached)
}

fn replaced(release: Release) {
    // Machine::run and its report reader live for the process's lifetime.
    if crate::alone::in_parent() { return }
    let r = Rig::unbound();
    let agent = &r.w.manager;
    let bound = access::Bound::Sidecar { agent: agent.id.clone(), generation: agent.generation };
    let token = r.w.n.b.write(|u| access::issue(r.w.n.b, u, &bound)).unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    assert_ne!(addr.port(), crate::settings::PAGE_PORT);
    node::reserve(listener);
    let m = Machine::open_with(&r.data, addr.port(), vec![]).unwrap();
    let mut req = format!("ws://{addr}/api/sidecar").into_client_request().unwrap();
    req.headers_mut().insert("authorization", format!("Bearer {}", token.expose()).parse().unwrap());

    let (checked, ids) = mpsc::channel();
    assert!(r.server.gates.checked.set(Arc::new(move |conn| checked.send(conn).unwrap())).is_ok());
    let (hold_check, checking) = gate();
    let (status, answers) = mpsc::channel();
    assert!(m.checking.set(Arc::new(move |code| {
        if let Some(code) = code {
            status.send(code).unwrap();
            // The post-check tap runs on an async worker. Leave the
            // runtime free to process the cut while its answer is held.
            if release == Release::BeforeCut { tokio::task::block_in_place(&hold_check); }
        } else if release != Release::BeforeCut {
            hold_check();
        }
    })).is_ok());

    let online = || r.rt.block_on(async {
        let mut link = m.link.subscribe();
        tokio::time::timeout(SILENCE, link.wait_for(Option::is_some)).await.unwrap().unwrap();
    });
    let machine = m.clone();
    std::thread::spawn(move || machine.run().unwrap());
    online();
    let old = r.server.bound(&m.id).unwrap();
    let attempt = r.rt.spawn(tokio_tungstenite::connect_async(req.clone()));
    let finish = checking.recv_timeout(SILENCE).unwrap();

    let (hold_sender, opening) = gate();
    let (hold_reader, reading) = gate();
    m.sidecars.gate(crate::agents::sidecars::Gates {
        connected: Some(Arc::new(hold_sender)),
        output: Some(Arc::new(move |at| if at == "take 0" { hold_reader() })),
        ..Default::default()
    });
    r.server.hang_up_all();
    let install = opening.recv_timeout(SILENCE).unwrap();
    let new = r.server.bound(&m.id).unwrap();
    assert!(!Arc::ptr_eq(&old, &new));
    assert!(m.link.borrow().is_none());

    // One frame with no sender holds the real report reader ahead of the
    // reservation's end. It never goes on the wire.
    m.queue.put(Event::Frame { conn: Conn(0), frame: ToDaemon::Head { head: 0, background: None } });
    let read = reading.recv_timeout(SILENCE).unwrap();
    assert!(m.queue.machine_empty());
    let connect = || { install.send(()).unwrap(); online(); };
    if release == Release::AfterSender { connect(); }
    finish.send(()).unwrap();
    assert_eq!(answers.recv_timeout(SILENCE).unwrap(), 200);
    let first = ids.recv_timeout(SILENCE).unwrap();
    let result = r.rt.block_on(async { tokio::time::timeout(SILENCE, attempt).await.unwrap().unwrap() });
    let Err(tungstenite::Error::Http(answer)) = result else { panic!("expected 503") };
    assert_eq!(answer.status(), 503);
    assert_eq!(m.queue.ends_waiting(Conn(1)), 1);

    match release {
        Release::TakenWithoutSender => {
            read.send(()).unwrap();
            let until = Instant::now() + SILENCE;
            while !m.queue.machine_empty() {
                assert!(Instant::now() < until, "end not taken");
                std::thread::yield_now();
            }
            connect();
        }
        Release::BeforeCut | Release::StillQueued => {
            connect();
            read.send(()).unwrap();
        }
        Release::AfterSender => read.send(()).unwrap(),
    }

    // The retry's hello crosses the same ordered queue and WebSocket as
    // any End. Seeing it on the server rules out an End still in flight.
    let (mut retry, response) = r.rt.block_on(async {
        tokio::time::timeout(SILENCE, tokio_tungstenite::connect_async(req)).await.unwrap().unwrap()
    });
    assert_eq!(response.status(), 101);
    let second = ids.recv_timeout(SILENCE).unwrap();
    assert_ne!(first, second);
    let hello = json!({"jsonrpc":"2.0","method":"hello","params":{
        "protocol":workriver_sidecar::protocol::PROTOCOL,"agent":agent.id,"generation":agent.generation,
        "harness":"codex","turn":0,"head":1}});
    r.rt.block_on(retry.send(Message::text(hello.to_string()))).unwrap();
    let q = r._open.handle();
    let until = Instant::now() + SILENCE;
    loop {
        if let Some(Event::Connected { conn, agent: id, generation, .. }) = q.try_report() {
            assert_eq!((conn, &id, generation), (second, &agent.id, agent.generation));
            break;
        }
        assert!(Instant::now() < until, "retry hello not queued");
        std::thread::yield_now();
    }
    assert!(Arc::ptr_eq(&new, &r.server.bound(&m.id).unwrap()));
    // A check accepted before the replacement's sender is ready can
    // occupy a slot until this link ends. The retry has its own number.
    let registered = |conn| r.server.publish(conn, FromDaemon::Recorded { seq: 1 });
    assert!(registered(second));
    let first_live = registered(first);
    if matches!(release, Release::BeforeCut | Release::AfterSender) { assert!(!first_live); }

    // The loop above consumed any LinkLost from the previous cut.
    r.server.gates.cut.send_replace(true);
    r.disconnected(A);
    let lost: Vec<_> = std::iter::from_fn(|| q.try_report()).filter_map(|e| match e {
        Event::LinkLost { conn } => Some(conn),
        _ => None,
    }).collect();
    assert!(lost.contains(&second));
    if first_live { assert!(lost.contains(&first)); }
    assert!(!registered(first));
    assert!(!registered(second));
}

#[test]
fn checked_on_the_old_link() { replaced(Release::BeforeCut) }

#[test]
fn checked_after_sender_installed() { replaced(Release::AfterSender) }

#[test]
fn end_taken_without_sender() { replaced(Release::TakenWithoutSender) }

#[test]
fn end_still_queued_at_open() { replaced(Release::StillQueued) }
