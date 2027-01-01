use crate::access::{self, Caller, Connection};
use crate::agents::{AccessFacts, ActionId};
use crate::ids::{AgentId, MachineId};
use crate::projects;
use crate::store::{Sqlite, machine::Record};
use futures_util::{FutureExt, SinkExt, StreamExt};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use super::client::{self, Client};
use super::server::{Listener, Server};
use super::wire::{self, Frame, Link, Opening};
use tokio::net::UnixStream;
use tokio::time::Instant;
use tokio_tungstenite::{WebSocketStream, tungstenite::{Message, protocol::{Role, frame::coding::CloseCode}}};
use workriver_unit::new_id;

fn take_lock(given: &std::path::Path) -> anyhow::Result<fs::File> {
    crate::node::take_lock(&crate::node::data_dir(given)?)
}

#[test]
fn a_process_answer_adds_attributed_failures_to_the_old_frame() {
    use serde_json::json;
    let mut frame = json!({"request": new_id(), "result": {"Ok": {"Processes": {
        "boot": "b", "procs": [], "dirs": [], "incomplete": ["unknown"]
    }}}});
    let old: wire::Processes = serde_json::from_value(frame.clone()).unwrap();
    frame["result"]["Ok"]["Processes"]["owners"] = json!([]);
    assert_eq!(serde_json::to_value(old).unwrap(), frame);

    frame["result"]["Ok"]["Processes"]["incomplete"] = json!(["unknown", "lock held"]);
    frame["result"]["Ok"]["Processes"]["owners"] = json!([null, new_id()]);
    let new: wire::Processes = serde_json::from_value(frame.clone()).unwrap();
    assert_eq!(serde_json::to_value(new).unwrap(), frame);
}

/// The error of a frame that does not decode quotes none of it: a background command's text is
/// an agent's.
#[test]
fn the_error_of_a_sidecars_frame_that_does_not_decode_quotes_nothing_of_it() {
    let held = "a-command-no-error-holds";
    let frame = |count: serde_json::Value| wire::Frame::encode(&serde_json::json!({"Frame": {"conn": 1, "frame": {"jsonrpc": "2.0", "method": "head", "params": {"head": 2, "background": {"text": held, "count": count}}}}})).unwrap();
    assert!(frame(1.into()).up().is_ok(), "the frame, whole");
    let error = frame(held.into()).up().err().map(|e| format!("{e:?}")).unwrap();
    assert!(!error.contains(held), "{error}");
}

#[test]
fn data_dir_refuses_a_link_without_creating_anything() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("private");
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
    let link = root.path().join("link");
    symlink(&target, &link).unwrap();
    assert!(crate::node::data_dir(&link).is_err());
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
}

#[test]
fn data_dir_refuses_a_public_directory_without_creating_anything() {
    let public = tempfile::tempdir().unwrap();
    fs::set_permissions(public.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(crate::node::data_dir(public.path()).is_err());
    assert_eq!(fs::read_dir(public.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn the_two_services_lock_independently_in_private_directories() {
    if crate::alone::in_parent() { return }
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("shared");
    let server = Listener::bind(&d).await.unwrap();
    assert_eq!(fs::metadata(&d).unwrap().mode() & 0o777, 0o700);
    let _machine = take_lock(&d).unwrap();
    assert!(take_lock(&d).is_err());
    assert!(Listener::bind(&d).await.is_err());
    drop(server);
    let _again = Listener::bind(&d).await.unwrap();
    let other = root.path().join("other");
    let _separate = take_lock(&other).unwrap();
    assert!(other.join("lock").is_file());
    assert!(d.join("serve.lock").is_file());
    let public = root.path().join("public");
    fs::create_dir(&public).unwrap();
    fs::set_permissions(&public, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Listener::bind(&public).await.is_err());
    assert!(take_lock(&public).is_err());
    assert_eq!(fs::read_dir(&public).unwrap().count(), 0);
}

#[tokio::test]
async fn only_a_stale_socket_under_the_lock_is_replaced() {
    if crate::alone::in_parent() { return }
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = d.path().join("api.sock");
    fs::write(&path, "keep").unwrap();
    assert!(Listener::bind(d.path()).await.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "keep");
    fs::remove_file(&path).unwrap();
    symlink(d.path().join("absent"), &path).unwrap();
    assert!(Listener::bind(d.path()).await.is_err());
    assert!(path.is_symlink());
    fs::remove_file(&path).unwrap();
    let live = tokio::net::UnixListener::bind(&path).unwrap();
    let ino = fs::metadata(&path).unwrap().ino();
    assert!(Listener::bind(d.path()).await.is_err());
    assert_eq!(fs::metadata(&path).unwrap().ino(), ino);
    drop(live);
    let lock = crate::node::serve_lock(&crate::node::data_dir(d.path()).unwrap()).unwrap();
    assert!(Listener::bind(d.path()).await.is_err());
    assert_eq!(fs::metadata(&path).unwrap().ino(), ino);
    drop(lock);
    let _server = Listener::bind(d.path()).await.unwrap();
    UnixStream::connect(path).await.unwrap();
}

#[tokio::test]
async fn socket_path_counts_bytes_and_the_terminator() {
    let root = tempfile::tempdir().unwrap();
    let max = if cfg!(target_os = "macos") { 104 } else { 108 };
    let n = max - root.path().join("界/api.sock").as_os_str().len() - 1;
    let d = |n| root.path().join(format!("界{}", "a".repeat(n)));
    let _server = Listener::bind(&d(n)).await.unwrap();
    let path = d(n + 1).join("api.sock");
    let err = Listener::bind(&d(n + 1)).await.err().unwrap().to_string();
    assert!(err.contains(path.to_str().unwrap()) && err.contains(&max.to_string()), "{err}");
    fs::create_dir_all(d(n + 1).join("agents")).unwrap();
    let r = Record::open(&d(n + 1)).unwrap();
    assert!(Client::new(machine(), Arc::new(r)).run(&path, &[], None).await.is_err());
}

fn machine() -> MachineId {
    MachineId::parse(&new_id()).unwrap()
}

pub(super) fn user<'a>(facts: &'a AccessFacts<'_, Sqlite>) -> Caller<'a, Sqlite> {
    let secret = access::sign_in(facts.b).unwrap();
    Caller::new(access::authenticate(facts.b, secret.expose()).unwrap(), Connection::default(), facts)
}

#[test]
fn a_machine_keeps_its_command_table_even_after_removal_and_restart() {
    if crate::alone::in_parent() { return }
    let d = tempfile::tempdir().unwrap();
    let used = "refused: this data directory was another machine's: join with an empty one";
    use workriver_unit::Backend;
    let start = new_id();
    let open = |db: &Sqlite, id: &MachineId, table: &str| db.write(|u| projects::open_machine(db, u, id, table, &start, None, false));
    let (a, b, command_table) = (machine(), machine(), new_id());
    {
        let db = Sqlite::open_main(d.path()).unwrap();
        let facts = AccessFacts { b: &db };
        let who = user(&facts);
        assert!(open(&db, &a, &command_table).is_err());
        projects::add_machine(&db, &who, &a, "a").unwrap();
        projects::add_machine(&db, &who, &b, "b").unwrap();
        open(&db, &a, &command_table).unwrap();
        open(&db, &a, &command_table).unwrap();
        assert_eq!(open(&db, &b, &command_table).unwrap_err().to_string(), used);
    }
    let db = Sqlite::open_main(d.path()).unwrap();
    assert!(open(&db, &a, &new_id()).is_err());
    let facts = AccessFacts { b: &db };
    crate::agents::remove_machine(&db, &user(&facts), &b, &a).unwrap();
    assert!(open(&db, &a, &command_table).is_err());
    assert_eq!(open(&db, &b, &command_table).unwrap_err().to_string(), used);
    open(&db, &b, &new_id()).unwrap();
}

#[test]
fn only_the_highest_launch_acted_on_is_reported_for_each_agent() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir(d.path().join("agents")).unwrap();
    let r = Record::open(d.path()).unwrap();
    let (a, b) = (AgentId::parse(&new_id()).unwrap(), AgentId::parse(&new_id()).unwrap());
    let accept = |agent: &AgentId, n| {
        let id = ActionId::launch(agent, n).0;
        r.accept(&id, "launch", n, agent.as_str(), Some(agent), None).unwrap();
        id
    };
    let id = accept(&a, 1);
    assert!(r.acted().unwrap().is_empty());
    r.issued(&id, "interrupted").unwrap();
    assert_eq!(r.acted().unwrap(), [(a.to_string(), 1)]);
    r.done(&accept(&a, 2), "done").unwrap();
    accept(&a, 3);
    accept(&b, 1);
    r.mark(&b, 1).unwrap();
    r.accept("other", "marker", 9, b.as_str(), Some(&b), None).unwrap();
    r.done("other", "done").unwrap();
    let mut expected = [(a.to_string(), 2), (b.to_string(), 1)];
    expected.sort();
    assert_eq!(r.acted().unwrap(), expected);
}

type MemorySocket = WebSocketStream<wire::Measured<tokio::io::DuplexStream>>;

// A paused clock can advance to a link deadline while waiting for kernel I/O.
async fn pair() -> (MemorySocket, MemorySocket) {
    let (a, b) = tokio::io::duplex(64 * 1024);
    let socket = |s, role| WebSocketStream::from_raw_socket(wire::Measured::new(s), role, Some(wire::config()));
    (socket(a, Role::Server).await, socket(b, Role::Client).await)
}

async fn expect_confirmation_error(link: &mut Link, reason: &str) {
    use std::io::{Read, Seek};
    let mut log = tempfile::tempfile().unwrap();
    let subscriber = tracing_subscriber::fmt().without_time().with_target(false).with_ansi(false)
        .with_max_level(tracing::Level::WARN).with_writer(log.try_clone().unwrap()).finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    assert_eq!(client::opening_confirmation(link, None).await.unwrap_err().to_string(), reason);
    log.rewind().unwrap();
    let mut text = String::new();
    log.read_to_string(&mut text).unwrap();
    assert!(text.lines().any(|line| line.contains("WARN") && line.contains(reason)), "{text:?}");
}

#[tokio::test(start_paused = true)]
async fn opening_confirmation_deadline_with_peer_pings() {
    let (peer, ours) = pair().await;
    let _peer = Link::new(peer);
    let mut link = Link::new(ours);
    let began = Instant::now();
    let waiting = expect_confirmation_error(&mut link, "no opening confirmation within 30 seconds");
    tokio::time::timeout(wire::SILENCE + Duration::from_secs(1), waiting).await
        .expect("peer pings kept the opening confirmation pending past its deadline");
    assert_eq!(began.elapsed(), wire::SILENCE);
}

#[tokio::test(start_paused = true)]
async fn opening_confirmation_rejects_an_early_order() {
    let (mut peer, ours) = pair().await;
    let mut link = Link::new(ours);
    let order = wire::Down::Order(crate::agents::MachineOrder::Deadline {
        agent: AgentId::parse(&new_id()).unwrap(), generation: 1,
    });
    peer.send(Message::text(serde_json::to_string(&order).unwrap())).await.unwrap();
    let began = Instant::now();
    expect_confirmation_error(&mut link, "expected the opening confirmation").await;
    assert_eq!(began.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn each_end_pings_at_ten_and_loses_a_silent_peer_at_thirty() {
    for server in [true, false] {
        let (a, b) = pair().await;
        let (ours, mut peer) = if server { (a, b) } else { (b, a) };
        let began = Instant::now();
        let mut link = Link::new(ours);
        // Leave the peer unread: tungstenite would answer a ping on its next poll.
        assert!(link.read().await.unwrap_err().to_string().contains("silent"));
        assert_eq!(began.elapsed(), Duration::from_secs(30));
        assert!(matches!(peer.next().await.unwrap().unwrap(), Message::Ping(_)));
    }
}

#[tokio::test(start_paused = true)]
async fn a_pong_renews_the_thirty_seconds_at_either_end() {
    for server in [true, false] {
        let (a, b) = pair().await;
        let (ours, mut peer) = if server { (a, b) } else { (b, a) };
        let began = Instant::now();
        let mut link = Link::new(ours);
        let answer = async {
            assert!(matches!(peer.next().await.unwrap().unwrap(), Message::Ping(_)));
            assert_eq!(began.elapsed(), Duration::from_secs(10));
            peer.flush().await.unwrap();
        };
        let (result, ()) = tokio::join!(link.read(), answer);
        assert!(result.unwrap_err().to_string().contains("silent"));
        assert_eq!(began.elapsed(), Duration::from_secs(40));
    }
}

#[tokio::test(start_paused = true)]
async fn the_sender_refuses_one_byte_over_and_can_still_send_the_limit() {
    let (a, b) = pair().await;
    let (mut receiver, sender) = (Link::new(a), Link::new(b));
    let mut data = "x".repeat(64 * 1024 * 1024 - 1);
    assert!(Frame::encode(&data).unwrap_err().to_string().contains("64 MiB"));
    data.pop();
    let frame = Frame::encode(&data).unwrap();
    let (sent, got) = tokio::join!(sender.send(frame), receiver.read());
    sent.unwrap();
    assert!(got.unwrap().decode::<String>().unwrap() == data);
}

fn expect_close(message: Message, code: CloseCode) {
    match message {
        Message::Close(Some(close)) => assert_eq!(close.code, code),
        Message::Ping(_) => panic!("no close before the first ping"),
        _ => panic!("expected the close"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_peer_that_sends_one_byte_over_gets_1009() {
    let (mut peer, b) = pair().await;
    let mut receiver = Link::new(b);
    let send = async {
        peer.send(Message::text("x".repeat(64 * 1024 * 1024 + 1))).await.unwrap();
        expect_close(peer.next().await.unwrap().unwrap(), CloseCode::Size);
    };
    let read = async {
        let error = receiver.read().await.expect_err("the receiver accepted one byte over");
        assert!(error.to_string().contains("64 MiB"));
    };
    tokio::join!(send, read);
}

async fn reply(socket: &mut wire::Socket) -> Message {
    // While waiting for a reply, SILENCE only guards against a hang.
    // The product sets no deadline here. Expiry can only fail the test.
    tokio::time::timeout(wire::SILENCE, async {
        loop {
            match socket.next().await.unwrap().unwrap() {
                Message::Ping(_) => socket.flush().await.unwrap(),
                reply => break reply,
            }
        }
    }).await.unwrap()
}

// SILENCE only guards against a hang. The product sets no deadline for
// this state. Expiry can only fail the test.
async fn until(fact: impl Fn() -> bool) {
    tokio::time::timeout(wire::SILENCE, async {
        while !fact() { tokio::task::yield_now().await }
    }).await.unwrap()
}

async fn opened(socket: &mut wire::Socket) {
    assert_eq!(reply(socket).await, Message::text(r#""opened""#));
}

async fn answers(socket: &mut wire::Socket) {
    socket.send(Message::Ping(b"here"[..].to_vec().into())).await.unwrap();
    assert_eq!(reply(socket).await, Message::Pong(b"here"[..].to_vec().into()));
}

#[tokio::test]
async fn only_a_whole_checked_opening_replaces_the_bound_connection() {
    let d = tempfile::tempdir().unwrap();
    let data = d.path().join("data");
    let path = data.join("api.sock");
    let listener = Listener::bind(&data).await.unwrap();
    let db = Arc::new(Sqlite::open_main(&data).unwrap());
    let id = machine();
    let facts = AccessFacts { b: db.as_ref() };
    projects::add_machine(db.as_ref(), &user(&facts), &id, "here").unwrap();
    let who = user(&facts);
    let server = Arc::new(Server::new(db.clone()));
    let service = tokio::spawn(listener.serve(server.clone()));
    let other = d.path().join("machine");
    let _lock = take_lock(&other).unwrap();
    fs::create_dir(other.join("agents")).unwrap();
    let record = Arc::new(Record::open(&other).unwrap());
    let client = Client::new(id.clone(), record.clone());
    let a = AgentId::parse(&new_id()).unwrap();
    let old = [(a.clone(), Some(4))];
    let open = async |client: &Client, old: &[(AgentId, Option<u32>)]| {
        let opening = client.opening(old).await.unwrap();
        let mut peer = client::connect(&path, &id).await.unwrap();
        peer.send(Message::text(serde_json::to_string(&opening).unwrap())).await.unwrap();
        peer
    };
    let mut first = open(&client, &old).await;
    opened(&mut first).await;
    answers(&mut first).await;
    let bound = server.bound(&id).unwrap();
    assert_eq!(serde_json::to_value(bound.as_ref()).unwrap()["command_table"], record.identity().unwrap());
    assert_eq!(bound.remaining, [(a.to_string(), Some(4))]);
    assert!(bound.acted.is_empty());

    // A ping between fragments confirms that the server read the first
    // part and has not replaced the binding on the strength of the header.
    use tokio_tungstenite::tungstenite::protocol::frame::{Frame as Fragment, coding::{Data, OpCode}};
    let mut other = client::connect(&path, &id).await.unwrap();
    let mut wrong = (*bound).clone();
    wrong.command_table = new_id();
    let mut text = serde_json::to_string(&wrong).unwrap();
    let tail = text.split_off(text.len() - 1);
    other.send(Message::Frame(Fragment::message(text, OpCode::Data(Data::Text), false))).await.unwrap();
    answers(&mut other).await;
    answers(&mut first).await;
    let before = SystemTime::now();
    other.send(Message::Frame(Fragment::message(tail, OpCode::Data(Data::Continue), true))).await.unwrap();
    expect_close(reply(&mut other).await, CloseCode::Policy);
    let refused = server.refused(&id).unwrap();
    assert!(refused.at >= before && refused.at <= SystemTime::now());
    assert!(refused.reason.contains("another data directory"));
    answers(&mut first).await;

    for (field, bad) in [
        ("machine", serde_json::json!(new_id())),
        ("start", serde_json::json!("invalid")),
        ("command_table", serde_json::json!("invalid")),
        ("remaining", serde_json::json!([[a.as_str(), 0]])),
        ("acted", serde_json::json!([["invalid", 1]])),
        ("acted", serde_json::json!([[a.as_str(), 1], [a.as_str(), 2]])),
    ] {
        let mut invalid = serde_json::to_value(bound.as_ref()).unwrap();
        invalid[field] = bad;
        let mut attempt = client::connect(&path, &id).await.unwrap();
        attempt.send(Message::text(invalid.to_string())).await.unwrap();
        expect_close(reply(&mut attempt).await, CloseCode::Policy);
        answers(&mut first).await;
    }
    // One extra byte on an otherwise valid M1, including its envelope.
    let mut big = serde_json::to_string(bound.as_ref()).unwrap();
    big.push_str(&" ".repeat(64 * 1024 * 1024 + 1 - big.len()));
    let mut attempt = client::connect(&path, &id).await.unwrap();
    // Tungstenite moves the unsent bytes after each partial write. With 8 KiB
    // writes a single 64 MiB frame can exhaust the opening deadline. The
    // message limit still applies across these 1 MiB fragments.
    let mut parts = big.as_bytes().chunks(1 << 20).enumerate().peekable();
    while let Some((i, part)) = parts.next() {
        let op = OpCode::Data(if i == 0 { Data::Text } else { Data::Continue });
        attempt.send(Message::Frame(Fragment::message(part.to_vec(), op, parts.peek().is_none()))).await.unwrap();
    }
    expect_close(reply(&mut attempt).await, CloseCode::Size);
    assert!(Arc::ptr_eq(&server.bound(&id).unwrap(), &bound));
    answers(&mut first).await;
    let last = server.refused(&id).unwrap();
    assert!(last.reason.contains("64 MiB"));
    assert_eq!(last.reason.code(), "link.too_large");

    let write = || projects::add_machine(db.as_ref(), &who, &machine(), "elsewhere");
    write().unwrap();
    let launch = ActionId::launch(&a, 5).0;
    record.accept(&launch, "launch", 5, a.as_str(), Some(&a), None).unwrap();
    record.mark(&a, 5).unwrap();
    let mut next = open(&client, &old).await;
    opened(&mut next).await;
    answers(&mut next).await;
    expect_close(reply(&mut first).await, CloseCode::Normal);
    drop(first);
    let current = server.bound(&id).unwrap();
    assert_eq!(current.start, bound.start);
    assert_eq!(current.acted, [(a.to_string(), 5)]);
    let reason = write().unwrap_err().to_string();
    assert!(reason.contains("This data is older than what machines have applied: here started an agent this data does not have"), "{reason}");
    assert_eq!(server.refused(&id).unwrap().at, last.at);
    answers(&mut next).await;

    next.close(None).await.unwrap();
    until(|| server.bound(&id).is_none()).await;
    assert_eq!(write().unwrap_err().to_string(), reason);
    let session = access::sign_in(db.as_ref()).unwrap();
    assert!(access::sign_out(db.as_ref(), session.expose()).unwrap());
    let restarted = Client::new(id.clone(), record);
    let mut third = open(&restarted, &[]).await;
    opened(&mut third).await;
    assert_ne!(server.bound(&id).unwrap().start, current.start);
    answers(&mut third).await;
    service.abort();
    assert!(service.await.unwrap_err().is_cancelled());
}

#[tokio::test(start_paused = true)]
async fn reconnect_uses_the_lifetime_of_the_connection_to_reset_the_wait() {
    let opening = Opening { data: None, ssh: None, version: None,
        machine: machine().to_string(), start: new_id(), command_table: new_id(), remaining: vec![], acted: vec![], lines: false,
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let run = Client::run_with(|| async {
        let (peer, ours) = pair().await;
        tx.send(peer).await.unwrap();
        Ok((Link::new(ours), Frame::encode(&opening)?, opening.command_table.clone()))
    }, None);
    let check = async {
        for (delay, live) in [(0, 0), (1, 0), (2, 0), (4, 0), (8, 0), (16, 0), (30, 30), (30, 31), (1, 0)] {
            let then = Instant::now();
            let mut peer = rx.recv().await.unwrap();
            assert_eq!(then.elapsed(), Duration::from_secs(delay));
            let sent: Opening = serde_json::from_str(&peer.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
            assert_eq!(sent.start, opening.start);
            if live > 0 {
                let connected = Instant::now();
                while connected.elapsed() < wire::SILENCE {
                    assert!(matches!(peer.next().await.unwrap().unwrap(), Message::Ping(_)));
                    peer.flush().await.unwrap();
                }
                assert_eq!(connected.elapsed(), Duration::from_secs(30));
                if live > 30 { tokio::time::advance(Duration::from_secs(1)).await; }
            }
            peer.close(None).await.unwrap();
        }
    };
    tokio::select! {
        r = run => panic!("reconnect loop ended: {r:?}"),
        _ = check => {}
    }
}

#[tokio::test]
async fn the_machine_reopens_with_the_same_start_and_remaining_agents() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("api.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    fs::create_dir(d.path().join("agents")).unwrap();
    let record = Arc::new(Record::open(d.path()).unwrap());
    let client = Client::new(machine(), record.clone());
    let a = AgentId::parse(&new_id()).unwrap();
    let b = AgentId::parse(&new_id()).unwrap();
    let remaining = [(a.clone(), Some(7)), (b.clone(), None)];
    let running = tokio::spawn(async move { client.run(&path, &remaining, None).await });
    let accept = async || {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let opening: Opening = serde_json::from_str(&socket.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&opening.remaining).unwrap(), serde_json::json!([[a.as_str(), 7], [b.as_str(), null]]));
        (socket, opening.start, opening.acted)
    };
    let (mut first, start, acted) = tokio::time::timeout(wire::SILENCE + Duration::from_secs(1), accept()).await.unwrap();
    assert!(acted.is_empty());
    record.accept(&ActionId::launch(&a, 5).0, "launch", 5, a.as_str(), Some(&a), None).unwrap();
    record.mark(&a, 5).unwrap();
    let closed = Instant::now();
    first.close(None).await.unwrap();
    let (_second, again, acted) = tokio::time::timeout(super::RETRY_FIRST + wire::SILENCE + Duration::from_secs(1), accept()).await.unwrap();
    assert!(closed.elapsed() >= super::RETRY_FIRST);
    assert_eq!(again, start);
    assert_eq!(acted, [(a.to_string(), 5)]);
    running.abort();
    assert!(running.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn the_upgrade_requires_the_versioned_path_and_one_machine_id() {
    use tokio_tungstenite::tungstenite::{Error, client::IntoClientRequest};
    let d = tempfile::tempdir().unwrap();
    let data = d.path().join("data");
    let listener = Listener::bind(&data).await.unwrap();
    let server = Server::new(Arc::new(Sqlite::open_main(&data).unwrap()));
    let running = tokio::spawn(listener.serve(Arc::new(server)));
    let id = new_id();
    for (path, ids) in [
        ("/api/v1/machine", vec![]),
        ("/api/v1/machine", vec!["invalid"]),
        ("/api/v1/machine", vec![id.as_str(), id.as_str()]),
        ("/api/machine", vec![id.as_str()]),
    ] {
        let mut request = format!("ws://localhost{path}").into_client_request().unwrap();
        for id in ids {
            request.headers_mut().append("x-workriver-machine", id.parse().unwrap());
        }
        let stream = UnixStream::connect(data.join("api.sock")).await.unwrap();
        assert!(matches!(tokio_tungstenite::client_async(request, stream).await, Err(Error::Http(r)) if r.status() == if path == wire::ENDPOINT { 400 } else { 404 }));
    }
    running.abort();
    assert!(running.await.unwrap_err().is_cancelled());
}

struct Rig {
    _root: tempfile::TempDir,
    path: std::path::PathBuf,
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    db: Arc<Sqlite>,
    server: Arc<Server>,
    id: MachineId,
    other: MachineId,
    service: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl Drop for Rig {
    fn drop(&mut self) { self.service.abort() }
}

async fn rig() -> Rig {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let path = data.join("api.sock");
    let listener = Listener::bind(&data).await.unwrap();
    let db = Arc::new(Sqlite::open_main(&data).unwrap());
    let id = machine();
    let other = machine();
    let facts = AccessFacts { b: db.as_ref() };
    projects::add_machine(db.as_ref(), &user(&facts), &id, "here").unwrap();
    projects::add_machine(db.as_ref(), &user(&facts), &other, "second").unwrap();
    let server = Arc::new(Server::new(db.clone()));
    let service = tokio::spawn(listener.serve(server.clone()));
    Rig { _root: root, path, db, id, other, server, service }
}

async fn post(path: &std::path::Path) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = UnixStream::connect(path).await.unwrap();
    s.write_all(b"POST /api/v1/report HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await.unwrap();
    let mut answer = String::new();
    s.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 404 "), "{answer:?}");
}

#[tokio::test]
async fn password_needs_a_running_data_service() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("api.sock");
    for stale in [false, true] {
        if stale { drop(tokio::net::UnixListener::bind(&path).unwrap()); }
        let error = client::password(&path, "case", "synthetic fixture phrase").await.err().unwrap();
        assert_eq!(error.to_string(), format!("no data service is running at {}", d.path().display()));
    }
}

#[tokio::test]
async fn password_refuses_another_accounts_listener_before_writing() {
    use tokio::io::AsyncReadExt;
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("api.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    // SAFETY: geteuid takes no arguments and cannot fail.
    let other = unsafe { libc::geteuid() }.wrapping_add(1);
    let result = client::password_socket(&path, other).await;
    let (mut peer, _) = listener.accept().await.unwrap();
    let error = result.unwrap_err();
    assert_eq!(error.to_string(), format!("the socket at {} is not this account's service", path.display()));
    assert_eq!(peer.read(&mut [0; 1]).await.unwrap(), 0);
}

#[tokio::test]
async fn refusal_keeps_the_whole_account_name() {
    let r = rig().await;
    let name = "a".repeat(64 * 1024);
    let password = "synthetic fixture phrase";
    assert!(client::password(&r.path, &name, password).await.unwrap().created);
    let refusal = client::password(&r.path, "other", password).await.err().unwrap();
    assert!(refusal.to_string().contains(&format!("«{name}»")), "{refusal}");
}

#[tokio::test]
async fn socket_http_answers_outside_the_upgrade() {
    let r = rig().await;
    post(&r.path).await;
}

#[tokio::test]
async fn the_oldest_unopened_link_goes_regardless_of_machine() {
    let r = rig().await;
    let mut first = client::connect(&r.path, &r.other).await.unwrap();
    let mut held = Vec::new();
    for _ in 0..3 {
        held.push(client::connect(&r.path, &r.id).await.unwrap());
    }
    post(&r.path).await;
    let mut next = client::connect(&r.path, &r.id).await.unwrap();
    let opening = Opening { data: None, ssh: None, version: None,
        machine: r.id.to_string(), start: new_id(), command_table: new_id(),
        remaining: vec![], acted: vec![], lines: false,
    };
    next.send(Message::text(serde_json::to_string(&opening).unwrap())).await.unwrap();
    tokio::select! {
        end = first.next() => assert!(matches!(end, None | Some(Err(_)) | Some(Ok(Message::Close(_))))),
        _ = held[0].next() => panic!("a younger connection of the same machine was displaced"),
    }
    for peer in &mut held { answers(peer).await }
    opened(&mut next).await;
    assert_eq!(r.server.bound(&r.id).unwrap().start, opening.start);
    answers(&mut next).await;
}

async fn until_opening_ends(mut peer: MemorySocket, began: Instant, partial: bool) {
    use tokio_tungstenite::tungstenite::protocol::frame::{Frame as Fragment, coding::{Data, OpCode}};
    assert!(matches!(peer.next().await.unwrap().unwrap(), Message::Ping(_)));
    peer.flush().await.unwrap();
    // A fragment at time zero would hide a renewed opening deadline.
    if partial {
        assert!(began.elapsed() > Duration::ZERO);
        peer.send(Message::Frame(Fragment::message("{", OpCode::Data(Data::Text), false))).await.unwrap();
    }
    loop {
        match peer.next().await {
            Some(Ok(Message::Ping(_))) => {
                assert!(began.elapsed() <= wire::SILENCE, "pong renewed the opening");
                if began.elapsed() < wire::SILENCE { peer.flush().await.unwrap() }
            }
            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
            _ => panic!("unexpected data before opening"),
        }
    }
}

async fn opening_deadline(partial: bool) {
    let d = tempfile::tempdir().unwrap();
    let server = Server::new(Arc::new(Sqlite::open_main(d.path()).unwrap()));
    let id = machine();
    let (socket, peer) = pair().await;
    // All four places are taken. The opening that ends is neither oldest nor youngest.
    let oldest = server.place().await;
    let place = server.place().await;
    let younger = [server.place().await, server.place().await];
    let began = Instant::now();
    // The upgrade took one second of the opening's 30 seconds.
    let accepted = began - Duration::from_secs(1);
    let connection = server.connection(id.clone(), Link::new(socket), accepted, place, std::future::pending::<()>());
    let (result, ()) = tokio::join!(connection, until_opening_ends(peer, began, partial));
    assert_eq!(result.unwrap_err().to_string(), "no complete opening within 30 seconds");
    assert_eq!(accepted.elapsed(), Duration::from_secs(30));
    let _fifth = server.place().now_or_never().expect("the ended opening still holds its place");
    for other in [&oldest, &younger[0], &younger[1]] {
        assert_eq!(other.has_changed().ok(), Some(false));
    }
    assert!(server.refused(&id).is_none());
}

#[tokio::test(start_paused = true)]
async fn pongs_cannot_extend_the_opening() {
    opening_deadline(false).await;
}

#[tokio::test(start_paused = true)]
async fn a_partial_opening_releases_its_place_at_the_deadline() {
    opening_deadline(true).await;
}

#[cfg(feature = "dev")]
#[tokio::test]
async fn a_failed_read_at_upgrade_reports_503_only_to_the_dev_entry() {
    static REPORT: std::sync::OnceLock<(MachineId, String)> = std::sync::OnceLock::new();
    let r = rig().await;
    r.server.opening_result.set(|id, result| REPORT.set((id.clone(), result.unwrap_err().into())).unwrap()).unwrap();
    r.db.close_writer(); // closes the reads too
    let e = client::connect(&r.path, &r.id).await.err().expect("a failed read upgraded");
    assert!(matches!(e.downcast_ref::<tokio_tungstenite::tungstenite::Error>(),
        Some(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 503));
    assert!(r.server.refused(&r.id).is_none());
    assert_eq!(REPORT.get(), Some(&(r.id.clone(), "503".into())));
}

#[tokio::test]
async fn socket_records_only_a_known_machines_rejected_opening() {
    let r = rig().await;
    let unknown = machine();
    let e = client::connect(&r.path, &unknown).await.err().expect("an unknown id upgraded");
    assert!(matches!(e.downcast_ref::<tokio_tungstenite::tungstenite::Error>(),
        Some(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 401));
    assert!(r.server.refused(&unknown).is_none());
    let mut peer = client::connect(&r.path, &r.id).await.unwrap();
    peer.send(Message::text("{}")).await.unwrap();
    expect_close(peer.next().await.unwrap().unwrap(), CloseCode::Policy);
    let last = r.server.refused(&r.id).unwrap();
    let mut peer = client::connect(&r.path, &r.id).await.unwrap();
    peer.close(None).await.unwrap();
    while peer.next().await.is_some() {}
    assert_eq!(r.server.refused(&r.id).unwrap().at, last.at);
}

#[test]
fn socket_survives_a_failed_accept() {
    // The soft limit belongs to the process.
    if crate::alone::in_parent() { return }
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let listener = Listener::bind(&data).await.unwrap();
        let path = data.join("api.sock");
        let db = Arc::new(Sqlite::open_main(&data).unwrap());
        let id = machine();
        projects::add_machine(db.as_ref(), &user(&AccessFacts { b: db.as_ref() }), &id, "here").unwrap();
        let server = Arc::new(Server::new(db));
        let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: valid local storage. Only the isolated child's soft limit changes.
        assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) }, 0);
        limit.rlim_cur = limit.rlim_cur.min(96);
        // SAFETY: the hard limit is unchanged and the soft limit only lowered.
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);
        let mut service = Box::pin(listener.serve(server));
        use std::task::Poll;
        // Poll to register the listener, then make it readable. The next
        // poll of the service is the accept itself.
        let mut peer = None;
        std::future::poll_fn(|cx| {
            if peer.is_some() { return Poll::Ready(()) }
            assert!(service.as_mut().poll(cx).is_pending());
            peer = Some(std::os::unix::net::UnixStream::connect(&path).unwrap());
            Poll::Pending
        }).await;
        let mut held = Vec::new();
        loop {
            match fs::File::open("/dev/null") {
                Ok(f) => held.push(f),
                Err(e) => { assert_eq!(e.raw_os_error(), Some(libc::EMFILE)); break }
            }
        }
        // Drive the pending accept with the table full, before releasing it.
        std::future::poll_fn(|cx| {
            assert!(service.as_mut().poll(cx).is_pending(), "accept ended the listener");
            Poll::Ready(())
        }).await;
        drop(held);
        drop(peer);
        tokio::select! {
            _ = service => panic!("listener ended"),
            opened = client::connect(&path, &id) => { opened.unwrap(); }
        }
    });
}

/// Drive the same bounded queues and both loops as the two services.
#[tokio::test(start_paused = true)]
async fn queued_frames_cross_in_both_directions() {
    use tokio::sync::mpsc;
    for (n, size, rounds) in [(1, 64 << 20, 1), (4, 16 << 10, 10), (3, 1 << 20, 10)] {
        for _ in 0..rounds {
            let (a, b) = pair().await;
            let done = tokio::sync::Barrier::new(2);
            let cross = async |socket, tag: char| {
                let mut link = Link::new(socket);
                let (tx, rx) = mpsc::channel(n);
                for i in 0..n {
                    tx.try_send(format!("{tag}{i}{}", "x".repeat(size - 4))).unwrap();
                }
                let (received, mut answers) = mpsc::channel(n);
                let run = link.exchange(rx, Frame::encode, async |frame| {
                    received.try_send(frame.decode::<String>()?).unwrap();
                    Ok(())
                });
                let verify = async {
                    for i in 0..n {
                        let data = answers.recv().await.unwrap();
                        let other = if tag == 'a' { 'b' } else { 'a' };
                        assert_eq!(data.len(), size - 2);
                        assert!(data.starts_with(&format!("{other}{i}")));
                    }
                    done.wait().await;
                };
                tokio::select! {
                    r = run => panic!("exchange ended with {n} frames of {size} bytes: {r:?}"),
                    _ = verify => {}
                }
                link
            };
            let _links = tokio::join!(cross(a, 'a'), cross(b, 'b'));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn time_waiting_for_the_consumer_is_not_peer_silence() {
    let (a, b) = pair().await;
    let (mut a, b) = (Link::new(a), Link::new(b));
    for i in 0..3 { b.send(Frame::encode(&i).unwrap()).await.unwrap(); }
    tokio::time::sleep(Duration::from_secs(31)).await;
    for i in 0..3 { assert_eq!(a.read().await.unwrap().decode::<u32>().unwrap(), i); }
}

#[tokio::test(start_paused = true)]
async fn a_frame_keeps_arriving_past_thirty_seconds() {
    use tokio::io::AsyncWriteExt;
    let (a, mut raw) = tokio::io::duplex(1024);
    let mut link = Link::new(WebSocketStream::from_raw_socket(wire::Measured::new(a), Role::Client, Some(wire::config())).await);
    let slow = async {
        raw.write_all(&[0x81, 126, 160, 0]).await.unwrap();
        for _ in 0..40 {
            raw.write_all(&[b'x'; 1024]).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        std::future::pending::<()>().await
    };
    let began = Instant::now();
    tokio::select! {
        result = link.read() => { result.unwrap(); }
        _ = slow => unreachable!()
    }
    assert!(began.elapsed() > wire::SILENCE);
}

#[tokio::test(start_paused = true)]
async fn only_one_complete_sidecar_answer_within_the_deadline_admits() {
    use axum::http::StatusCode;
    let check = async |answer: &[u8], close: bool| {
        use tokio::io::AsyncWriteExt;
        let (mut a, mut b) = tokio::io::duplex(answer.len());
        b.write_all(answer).await.unwrap();
        if close { drop(b); }
        tokio::time::timeout(crate::http::HEAD_WITHIN, client::answer(&mut a)).await.ok()
            .and_then(Result::ok).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
    };
    assert_eq!(check(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", true).await, 200);
    assert_eq!(check(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n", true).await, 401);
    for bad in [
        &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok!"[..],
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nno",
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\no",
        b"HTTP/1.1 200 OK\r\nContent-Length: 65537\r\n\r\n",
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 2\r\n\r\n",
        b"HTTP/1.1 200 OK\nContent-Length: 2\n\nok",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\nok",
    ] {
        assert_eq!(check(bad, true).await, 503);
    }
    assert_eq!(check(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", false).await, 503);
}

#[test]
fn the_link_doubles_the_retry_delay_until_a_long_connection_resets_it() {
    assert_eq!(super::RETRY_FIRST, Duration::from_secs(1));
    let mut retry = client::backoff();
    assert_eq!(retry.after(Duration::ZERO), super::RETRY_FIRST);
    for seconds in [2, 4, 8, 16, 30] {
        assert_eq!(retry.after(Duration::ZERO), Duration::from_secs(seconds));
    }
    assert_eq!(retry.after(Duration::from_secs(30)), Duration::from_secs(30));
    assert_eq!(retry.after(Duration::from_secs(31)), super::RETRY_FIRST);
}

#[tokio::test(start_paused = true)]
async fn the_report_retries_after_one_two_and_four_seconds_until_confirmed() {
    use axum::http::StatusCode;
    let attempts = std::cell::RefCell::new(Vec::new());
    client::until_confirmed_with(|| {
        let mut times = attempts.borrow_mut();
        times.push(Instant::now());
        std::future::ready(match times.len() {
            1..=3 => StatusCode::SERVICE_UNAVAILABLE,
            4 => StatusCode::OK,
            _ => panic!("retried after confirmation"),
        })
    }).await;
    let times = attempts.into_inner();
    let gaps: Vec<_> = times.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(gaps, [1, 2, 4].map(Duration::from_secs));
    // A removed machine waits for no confirmation.
    client::until_confirmed_with(|| std::future::ready(StatusCode::GONE)).await;
}

#[tokio::test]
async fn a_lost_confirmation_repeats_the_same_outcome_after_the_pause() {
    use crate::agents::{CloseOutcome, Killed, Swept};
    let agent = AgentId::parse(&new_id()).unwrap();
    let [start, end, sweep] = [
        wire::Outcome::Start { agent: agent.clone(), generation: 3, result: Ok(crate::agents::ChildId(1)),
            before: CloseOutcome::default(), left: Ok(None) },
        wire::Outcome::End { agent, generation: 3, result: Killed::Signalled, not_started: false },
        wire::Outcome::Sweep(Swept { action: ActionId(format!("order:{}", new_id())), of: None,
            outcome: vec![], incomplete: vec![], superseded: false, failed: None }),
    ];
    tokio::join!(repeat_after_loss(start), repeat_after_loss(end), repeat_after_loss(sweep));
}

async fn repeat_after_loss(result: wire::Outcome) {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("api.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let m = machine();
    let table = new_id();
    let expected = serde_json::to_vec(&result).unwrap();
    let within = crate::http::HEAD_WITHIN + Duration::from_secs(1);
    let serve = async {
        let receive = async || {
            let (socket, _) = listener.accept().await.unwrap();
            let mut read = tokio::io::BufReader::new(socket);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") { assert_ne!(read.read_line(&mut head).await.unwrap(), 0); }
            assert!(head.starts_with("POST /api/v1/outcome HTTP/1.1\r\n"));
            assert!(head.contains(&format!("x-workriver-machine: {m}\r\n")));
            assert!(head.contains(&format!("x-workriver-command-table: {table}\r\n")));
            let mut body = vec![0; expected.len()];
            read.read_exact(&mut body).await.unwrap();
            assert_eq!(body, expected);
            read.into_inner()
        };
        let first = tokio::time::timeout(within, receive()).await.unwrap();
        let lost = Instant::now();
        drop(first);
        let mut again = tokio::time::timeout(super::RETRY_FIRST + within, receive()).await.unwrap();
        assert!(lost.elapsed() >= super::RETRY_FIRST);
        again.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await.unwrap();
    };
    let report = client::report(&path, &m, &table, result);
    tokio::pin!(report);
    tokio::select! {
        _ = &mut report => panic!("the request ended without confirmation"),
        _ = serve => {}
    }
    tokio::time::timeout(within, report).await.unwrap();
}

#[tokio::test]
async fn a_process_answer_requires_the_link_that_asked() {
    use tokio::io::AsyncWriteExt;
    let r = rig().await;
    let mut s = UnixStream::connect(&r.path).await.unwrap();
    let body = br#"{"request":"17","result":{"Err":"cannot read"}}"#;
    let head = format!("POST /api/v1/processes HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-workriver-machine: {}\r\nx-workriver-command-table: {}\r\n\r\n", body.len(), r.id, new_id());
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(body).await.unwrap();
    assert_eq!(client::answer(&mut s).await.unwrap(), 401);
}

#[tokio::test]
async fn a_copy_of_the_directory_cannot_replace_a_live_machine_start() {
    let r = rig().await;
    let source = r._root.path().join("source");
    let copy = r._root.path().join("copy");
    for dir in [&source, &copy] { fs::create_dir_all(dir.join("agents")).unwrap(); }
    let table = Record::open(&source).unwrap().identity().unwrap();
    fs::copy(source.join("agents/machine.sqlite"), copy.join("agents/machine.sqlite")).unwrap();
    let open = async |dir: &std::path::Path| {
        let c = Client::new(r.id.clone(), Arc::new(Record::open(dir).unwrap()));
        let opening = c.opening(&[]).await.unwrap();
        assert_eq!(opening.command_table, table);
        let mut peer = client::connect(&r.path, &r.id).await.unwrap();
        peer.send(Message::text(serde_json::to_string(&opening).unwrap())).await.unwrap();
        (peer, opening.start)
    };
    let (mut first, start) = open(&source).await;
    opened(&mut first).await;
    let (mut second, other) = open(&copy).await;
    assert_ne!(start, other);
    tokio::select! {
        r = first.next() => panic!("the original connection was disturbed: {r:?}"),
        frame = second.next() => expect_close(frame.unwrap().unwrap(), CloseCode::Policy),
    }
    assert_eq!(r.server.refused(&r.id).unwrap().reason.text(), "this machine is connected from another start");
    assert_eq!(r.server.bound(&r.id).unwrap().start, start);
    answers(&mut first).await;
}

#[test]
fn each_proof_lasts_until_its_machine_is_removed_and_only_a_commit_counts() {
    use workriver_unit::Backend;
    let d = tempfile::tempdir().unwrap();
    let db = Sqlite::open_main(d.path()).unwrap();
    let facts = AccessFacts { b: &db };
    let who = user(&facts);
    let (here, a, b) = (machine(), machine(), machine());
    for (id, name) in [(&here, "here"), (&a, "a"), (&b, "b")] {
        projects::add_machine(&db, &who, id, name).unwrap();
    }
    let proof = |id, commit| access::reaching(&db, |unit| {
        let m = projects::machine(&db, Sqlite::view(unit), id)?.unwrap();
        let why = access::ahead(&db, unit, &m, "older.start", m.name.clone());
        if commit { Ok(why) } else { Err(access::Error::Invalid(why)) }
    });
    proof(&a, false).unwrap_err();
    assert!(access::older(&db).is_none());
    let first = proof(&a, true).unwrap();
    let second = proof(&b, true).unwrap();
    assert_eq!(access::older(&db), Some(first));
    crate::agents::remove_machine(&db, &who, &here, &a).unwrap();
    assert_eq!(access::older(&db), Some(second));
    crate::agents::remove_machine(&db, &who, &here, &b).unwrap();
    assert!(access::older(&db).is_none());
    assert_eq!(access::lifts(&db), 1);
}

#[tokio::test]
async fn a_repeated_m5_needs_the_machine_and_table_and_gets_a_complete_confirmation() {
    use tokio::io::AsyncWriteExt;
    use axum::http::StatusCode;
    let r = rig().await;
    let mut peer = client::connect(&r.path, &r.id).await.unwrap();
    let opening = Opening { data: None, ssh: None, version: None, machine: r.id.to_string(), start: new_id(), command_table: new_id(), remaining: vec![], acted: vec![], lines: false };
    peer.send(Message::text(serde_json::to_string(&opening).unwrap())).await.unwrap();
    until(|| r.server.bound(&r.id).is_some()).await;
    let body = serde_json::json!({"machine":opening.machine,"request":new_id(),"programs":[]}).to_string();
    for (id, table, expected) in [
        (&r.other, &opening.command_table, StatusCode::UNAUTHORIZED),
        (&r.id, &new_id(), StatusCode::UNAUTHORIZED),
        (&r.id, &opening.command_table, StatusCode::OK),
    ] {
        let mut stream = UnixStream::connect(&r.path).await.unwrap();
        let request = format!("POST /api/v1/harnesses HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-workriver-machine: {id}\r\nx-workriver-command-table: {table}\r\n\r\n{body}", body.len());
        stream.write_all(request.as_bytes()).await.unwrap();
        assert_eq!(client::answer(&mut stream).await.unwrap(), expected);
    }
}

#[tokio::test]
async fn command_answers_require_the_number_mark_length_and_end() {
    use tokio::io::AsyncWriteExt;
    let mark = new_id();
    let read = async |body: &[u8], size: usize, seq: i64, key: &str| {
        let (mut a, mut b) = UnixStream::pair().unwrap();
        let write = async move {
            b.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n").as_bytes()).await.unwrap();
            let _ = b.write_all(body).await;
        };
        tokio::join!(async move { client::command_answer(&mut a, seq, key).await }, write).0
    };
    let ids: Vec<_> = (0..2000).map(|_| new_id()).collect();
    let answer = serde_json::json!({"seq":1,"mark":mark,"recorded":ids});
    let body = answer.to_string();
    let n = body.len();
    assert!(n > 65536);
    assert!(read(&body.as_bytes()[..n/2], n, 1, &mark).await.is_err());
    assert_eq!(read(body.as_bytes(), n, 1, &mark).await.unwrap(), answer);
    assert!(read(body.as_bytes(), n, 2, &mark).await.is_err());
    assert!(read(body.as_bytes(), n, 1, &new_id()).await.is_err());
    assert!(read(format!("{body}x").as_bytes(), n, 1, &mark).await.is_err());
    let too_long = read(&[], 4 * crate::http::answer::BODY_MOST + 1, 1, &mark).await.unwrap_err();
    assert!(too_long.to_string().contains("too long"), "{too_long}");
    let (mut a, mut b) = UnixStream::pair().unwrap();
    b.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\n\r\n").as_bytes()).await.unwrap();
    drop(b);
    assert!(client::answer(&mut a).await.unwrap_err().to_string().contains("too long"));
}

#[tokio::test(start_paused = true)]
async fn a_silent_command_answer_expires_after_sixty_seconds() {
    let (mut stream, _peer) = tokio::io::duplex(1);
    let start = tokio::time::Instant::now();
    let answer = client::command_answer(&mut stream,1,"m");
    let error = tokio::time::timeout(Duration::from_secs(61),answer).await.unwrap().unwrap_err();
    assert!(error.is::<tokio::time::error::Elapsed>());
    assert_eq!(start.elapsed(),Duration::from_secs(60));
}

#[tokio::test(start_paused = true)]
async fn command_wait_renews_on_bytes_and_requires_eof() {
    use tokio::io::AsyncWriteExt;
    let mut pair = tokio::io::duplex(256);
    let body = br#"{"seq":1,"mark":"m","recorded":null}"#;
    pair.1.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes()).await.unwrap();
    let mut answer = std::pin::pin!(client::command_answer(&mut pair.0, 1, "m"));
    tokio::select! { biased; r = &mut answer => panic!("premature result {r:?}"), _ = std::future::ready(()) => {} }
    for part in body.chunks(20) {
        tokio::time::advance(Duration::from_secs(45)).await;
        pair.1.write_all(part).await.unwrap();
        tokio::select! { biased; r = &mut answer => panic!("premature result {r:?}"), _ = std::future::ready(()) => {} }
    }
    pair.1.write_all(b"!").await.unwrap();
    assert!(answer.await.unwrap_err().to_string().contains("unexpected bytes"));
}

#[tokio::test(start_paused = true)]
async fn a_post_body_can_outlive_the_report_deadline() {
    use tokio::io::AsyncReadExt;
    let (mut a, mut b) = tokio::io::duplex(16);
    let body = [7; 32];
    let send = client::write_command(&mut a, "head", crate::http::answer::POST_ROUTE, &body);
    let receive = async {
        let mut bytes = [0; 36];
        b.read_exact(&mut bytes[..4]).await.unwrap();
        tokio::time::advance(crate::http::HEAD_WITHIN + Duration::from_secs(1)).await;
        b.read_exact(&mut bytes[4..]).await.unwrap();
        assert_eq!(bytes[4..], body);
    };
    tokio::try_join!(send, async { receive.await; Ok(()) }).unwrap();
}

#[test]
fn read_the_right_machine_limits_the_encoded_snapshot_even_with_escaping() {
    use crate::agents::{Seen,reads::Answer};
    use workriver_sidecar::host::FRAME;
    let mut snapshot = wire::Processes {
        request: new_id(),
        result: Ok(Answer::Processes(Seen { boot: "boot".into(), procs: vec![], dirs: vec![],
            incomplete: vec!["字\n".into()], owners: vec![None], git: None })),
    };
    let fill = FRAME - serde_json::to_vec(&snapshot).unwrap().len();
    let Ok(Answer::Processes(seen)) = &mut snapshot.result else { unreachable!() };
    seen.incomplete[0].push_str(&"a".repeat(fill));
    assert_eq!(snapshot.encode().len(), FRAME);
    let Ok(Answer::Processes(seen)) = &mut snapshot.result else { unreachable!() };
    seen.incomplete[0].push('x');
    let failure: wire::Processes = serde_json::from_slice(&snapshot.encode()).unwrap();
    assert_eq!(failure.request, snapshot.request);
    assert_eq!(failure.result.err().as_deref(), Some("too large to send"));
}
