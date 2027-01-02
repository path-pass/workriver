// Machine openings, command order and R3 on the same data service.
use super::*;
use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest};
use std::time::{Duration, Instant};
use node::{A, B, mid};

pub(super) type Peer = tungstenite::WebSocket<UnixStream>;

/// One read. A signal that interrupts it shows no silence: it is read again, for the whole time.
pub(super) fn uninterrupted(peer: &mut Peer) -> tungstenite::Result<Message> {
    loop {
        match peer.read() {
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::Interrupted => {}
            got => return got,
        }
    }
}

pub(super) fn reply(peer: &mut Peer) -> Message {
    loop {
        match uninterrupted(peer).unwrap() {
            Message::Ping(_) => peer.flush().unwrap(),
            answer => return answer,
        }
    }
}

impl Rig {
    pub(super) fn opening(&self) -> Value {
        json!({"machine":A,"command_table":self.table,"start":new_id(),"version":"test-3","acted":[],"remaining":[]})
    }

    /// The status a removed machine's upgrade is answered with.
    fn turned_away(&self, id: &str) -> u16 {
        let mut req = "ws://localhost/api/v1/machine".into_client_request().unwrap();
        req.headers_mut().insert("x-workriver-machine", id.parse().unwrap());
        let socket = UnixStream::connect(self.w.n.data.join("api.sock")).unwrap();
        match tungstenite::client(req, socket) {
            Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(res))) => res.status().as_u16(),
            _ => panic!("{id} opened a link"),
        }
    }

    fn attempt(&self, id: &str, opening: &Value) -> Peer {
        let mut req = "ws://localhost/api/v1/machine".into_client_request().unwrap();
        req.headers_mut().insert("x-workriver-machine", id.parse().unwrap());
        let socket = UnixStream::connect(self.w.n.data.join("api.sock")).unwrap();
        socket.set_read_timeout(Some(crate::link::SILENCE + Duration::from_secs(1))).unwrap();
        let (mut peer, _) = tungstenite::client(req, socket).unwrap();
        peer.send(Message::text(opening.to_string())).unwrap();
        peer
    }

    pub(super) fn opened(&self, opening: &Value) -> Peer {
        let mut peer = self.attempt(opening["machine"].as_str().unwrap(), opening);
        assert_eq!(reply(&mut peer), Message::text(r#""opened""#));
        peer
    }

    fn rejected(&self, id: &str, opening: &Value) {
        let mut peer = self.attempt(id, opening);
        let Message::Close(Some(close)) = reply(&mut peer) else { panic!("opening accepted") };
        assert_eq!(close.reason, "machine opening refused");
    }

    fn cards(&self, token: &str) -> Value {
        use axum::body::{Body, to_bytes};
        use hyper::service::Service;
        use hyper_util::service::TowerToHyperService;
        self.rt.block_on(async {
            let page = http::data_router(self.entry.clone(), self.server.clone());
            let req = axum::http::Request::get("/api/machines").header("host","localhost")
                .header("authorization",format!("Bearer {token}")).body(Body::empty()).unwrap();
            let res = TowerToHyperService::new(page).call(req).await.unwrap();
            assert_eq!(res.status(), 200);
            serde_json::from_slice(&to_bytes(res.into_body(), 100_000).await.unwrap()).unwrap()
        })
    }

    fn card(&self, id: &str) -> Value {
        let token = node::fixture_user(self.w.n.b).unwrap();
        self.cards(token.expose())["items"].as_array().unwrap().iter().find(|m| m["id"] == id).unwrap().clone()
    }

    fn heard(&self, id: &str) -> Option<String> {
        self.w.n.raw().query_row("SELECT heard_at FROM machine WHERE id=?1", [id], |r| r.get(0)).unwrap()
    }

    fn disconnected(&self, id: &str) -> String {
        let until = Instant::now() + crate::link::SILENCE + Duration::from_secs(1);
        loop {
            if let Some(time) = self.heard(id) {
                assert!(self.server.bound(&mid(id)).is_none());
                return time
            }
            assert!(Instant::now() < until, "no disconnect recorded");
            std::thread::yield_now();
        }
    }
}

#[test]
fn last_opening_notice_sees_the_binding() {
    let r = Rig::unbound();
    let (tx, notices) = mpsc::channel();
    let server = Arc::downgrade(&r.server);
    let observe = move || { let _ = tx.send(server.upgrade().unwrap().connected().contains(&mid(A))); };
    // The page hears both the commit and the later publication of the binding.
    projects::watch(r.w.n.b, Box::new(observe.clone()));
    r._open.handle().on_notice(Box::new(move |kind| {
        if kind == "projects" { observe() }
    }));
    let _peer = r.opened(&r.opening());
    assert_eq!(notices.try_iter().last(), Some(true));
}

/// The warnings `f` logs.
fn warned(f: impl FnOnce()) -> String {
    use std::io::Seek;
    let mut log = tempfile::tempfile().unwrap();
    let subscriber = tracing_subscriber::fmt().without_time().with_target(false).with_ansi(false)
        .with_max_level(tracing::Level::WARN).with_writer(log.try_clone().unwrap()).finish();
    // Other tests hit these same sites without a subscriber. Keep both
    // dispatchers registered so tracing checks interest per thread.
    let _silent = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    tracing::subscriber::with_default(subscriber, f);
    log.rewind().unwrap();
    let mut text = String::new();
    log.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn heard_lifecycle() {
    for paused in [false, true] {
        let r = Rig::unbound();
        let b = r.w.n.b;
        let added = r.heard(B).unwrap();
        assert!(r.heard(A).is_some());
        if paused {
            b.write(|u| {
                let m = projects::machine(b, crate::store::Sqlite::view(u), &mid(B))?.unwrap();
                Ok::<_, Fault>(access::ahead(b, u, &m, "older.start", "ahead".into()))
            }).unwrap();
        }
        let opening = r.opening();
        let mut first = r.opened(&opening);
        assert_eq!(r.heard(A), None);
        let second = r.opened(&opening);
        assert!(matches!(reply(&mut first), Message::Close(_)));
        r.rejected(A, &r.opening());
        assert_eq!(r.heard(A), None);
        drop(second);
        let cut = r.disconnected(A);
        let db = r.w.n.raw();
        db.execute_batch("CREATE TRIGGER fail_write BEFORE UPDATE ON machine BEGIN SELECT RAISE(ROLLBACK,'full'); END").unwrap();
        r.rejected(A, &opening);
        assert!(r.server.bound(&mid(A)).is_none());
        assert_eq!(r.heard(A).as_ref(), Some(&cut));
        db.execute_batch("DROP TRIGGER fail_write").unwrap();
        let again = r.opened(&opening);
        assert_eq!(r.heard(A), None);
        drop(again);
        r.disconnected(A);
        let next = r.opening();
        let other = r.opened(&next);
        assert_eq!(r.heard(A), None);
        assert_eq!(r.heard(B), Some(added));
        drop(other);
        let cut = r.disconnected(A);
        if paused {
            assert_eq!(access::pending_restarts(b).len(), 1);
            crate::agents::remove_machine(b, &r.w.user, &mid(A), &mid(B)).unwrap();
            // One that fails says why in the log, where "needs you" sends the user.
            db.execute_batch("CREATE TRIGGER fail_write BEFORE UPDATE ON machine BEGIN SELECT RAISE(ROLLBACK,'full'); END").unwrap();
            let said = warned(|| assert_eq!(r.w.pass_failing(&r.w.here).len(), 1));
            assert!(said.contains("full"), "{said:?}");
            db.execute_batch("DROP TRIGGER fail_write").unwrap();
            r.w.pass();
            assert!(access::pending_restarts(b).is_empty());
            assert_eq!(r.heard(A), Some(cut));
        }
        let row = b.read(|v| projects::machine(b, v, &mid(A))).unwrap().unwrap();
        assert_eq!(row.service_start.as_deref(), next["start"].as_str());
    }
}

#[test]
fn heard_lifecycle_restart() {
    let r = Rig::new();
    let added = r.heard(B).unwrap();
    assert_eq!(r.heard(A), None);
    projects::local_machine(r.w.n.b, &mid(A), "here").unwrap();
    let cut = r.heard(A).unwrap();
    assert_eq!(r.heard(B), Some(added));
    projects::local_machine(r.w.n.b, &mid(A), "here").unwrap();
    assert_eq!(r.heard(A), Some(cut));
}

#[test]
fn refusals_are_independent() {
    if crate::alone::in_parent() { return }
    let r = Rig::unbound();
    let opening = r.opening();
    let _first = r.opened(&opening);
    let (tx, notices) = mpsc::channel();
    r._open.handle().on_notice(Box::new(move |kind| { let _ = tx.send(kind); }));
    r.rejected(A, &r.opening());
    assert_eq!(notices.try_recv().unwrap(), "projects");
    let refused = r.server.refused(&mid(A)).unwrap();
    r.send(&r.head(3), "{}", 409);
    assert_eq!(notices.try_recv().unwrap(), "projects");
    assert_eq!(r.server.refused(&mid(A)).unwrap().at, refused.at, "a gap displaced the opening refusal");
    let card = r.card(A);
    assert_eq!(card["connection_refused"]["reason"]["code"], "link.another_start");
    assert_eq!(card["command_refused"]["reason"]["code"], "link.command_gap");
    assert_eq!(card["command_refused"]["reason"]["params"], json!({"last":"0","n":"3"}));
    assert!(card["command_refused"]["at_ms"].is_number());
    let _again = r.opened(&opening);
    assert_eq!(r.card(A), card);
    assert!(r.send(&r.head(1), "{", 200)["refused"].is_string());
    assert!(r.send(&r.head(2), &r.post(), 200)["recorded"].is_string());
    r.send(&r.head(1), "{}", 409);
    assert_eq!(r.card(A), card);
    r.send(&r.head(2), "{}", 409);
    let changed = r.card(A);
    assert_eq!(changed["command_refused"]["reason"]["code"], "link.command_mark");
    assert_eq!(changed["command_refused"]["reason"]["params"], json!({"n":"2"}));
    assert_eq!(changed["connection_refused"], card["connection_refused"]);
    r.rejected(A, &json!({"secret":"never expose this"}));
    let last = r.card(A);
    assert_eq!(last["connection_refused"]["reason"]["code"], "link.invalid_frame");
    assert_eq!(last["command_refused"], changed["command_refused"]);
    assert!(!last.to_string().contains("never expose"));
    let manager = r.cards(&r.w.n.agent_token(&r.w.manager));
    assert!(manager.get("socket").is_none());
    for item in manager["items"].as_array().unwrap() {
        assert!(item.get("connection_refused").is_none() && item.get("command_refused").is_none());
    }
    assert!(r.card(B).get("command_refused").is_none());
    // Stop the listener and release the writer before reopening the same files.
    drop(r.rt);
    drop(r._open);
    let fresh = daemon::Node::data(&r.data, r.data.path(), daemon::serve_lock(&r.data).unwrap(), None).unwrap();
    assert!(fresh.link().refused(&mid(A)).is_none());
    assert!(fresh.link().command_refused(&mid(A)).is_none());
    let b = fresh.parts().b;
    let row = b.read(|v| projects::machine(b, v, &mid(A))).unwrap().unwrap();
    assert!(row.heard_at.is_some());
    assert_eq!(row.version.as_deref(), Some("test-3"));
}

#[test]
fn refusals_are_independent_opening_reasons() {
    let r = Rig::unbound();
    let mut opening = r.opening();
    opening["version"] = json!("9".repeat(64));
    let _live = r.opened(&opening);
    let a = new_id();
    for (key, value, code) in [
        ("version",json!("9".repeat(65)),"link.invalid_frame"),
        ("version",json!("é".repeat(32)),"link.invalid_frame"),
        ("version",json!("1 2"),"link.invalid_frame"),
        ("version",json!("1\u{2028}"),"link.invalid_frame"),
        ("version",json!("1\u{07}"),"link.invalid_frame"),
        ("version",json!("1\u{202e}"),"link.invalid_frame"),
        // It goes into a command the user pastes: never an option of ssh or a word of a shell.
        ("ssh",json!(""),"link.invalid_frame"),
        ("ssh",json!("-oProxyCommand=x"),"link.invalid_frame"),
        ("ssh",json!("me@-oProxyCommand=x"),"link.invalid_frame"),
        ("ssh",json!("a;b"),"link.invalid_frame"),
        ("ssh",json!("a b"),"link.invalid_frame"),
        ("ssh",json!("$(b)"),"link.invalid_frame"),
        ("ssh",json!("a'b"),"link.invalid_frame"),
        ("ssh",json!("a\nb"),"link.invalid_frame"),
        ("machine",json!(B),"link.different_machine"),
        ("start",json!("bad"),"link.invalid_start"),
        ("command_table",json!("bad"),"link.invalid_table"),
        ("remaining",json!([["bad",1]]),"link.invalid_agent"),
        ("remaining",json!([[a,0]]),"link.old_start"),
        ("acted",json!([[a,0]]),"link.highest_start"),
        ("acted",json!([[a,1],[a,2]]),"link.duplicate_start"),
        ("command_table",json!(new_id()),"projects.other_table"),
    ] {
        let mut bad = opening.clone();
        bad[key] = value;
        r.rejected(A, &bad);
        assert_eq!(r.card(A)["connection_refused"]["reason"]["code"], code);
    }
    let mut second = opening;
    second["machine"] = json!(B);
    r.rejected(B, &second);
    assert_eq!(r.card(B)["connection_refused"]["reason"]["code"], "projects.table_used");
    crate::agents::remove_machine(r.w.n.b, &r.w.user, &mid(A), &mid(B)).unwrap();
    assert!(r.card(B).get("connection_refused").is_none());
    assert_eq!(r.card(B)["state"], "removed");
    let last = r.server.refused(&mid(B)).unwrap();
    assert_eq!(r.turned_away(B), 410);
    assert_eq!(r.server.refused(&mid(B)).unwrap().reason.code(), last.reason.code());
}

/// For the command that upgrades that machine. One of before the name says none: no error.
#[test]
fn the_ssh_name_is_of_the_last_opening_and_the_users() {
    let r = Rig::unbound();
    let without = r.opening();
    let mut opening = without.clone();
    opening["ssh"] = json!("me@always-on.example");
    let first = r.opened(&opening);
    assert_eq!(r.card(A)["ssh"], "me@always-on.example");
    let manager = r.cards(&r.w.n.agent_token(&r.w.manager));
    assert!(manager.get("package").is_none() && !manager.to_string().contains("always-on.example"));
    drop(first);
    r.disconnected(A);
    assert_eq!(r.card(A)["ssh"], "me@always-on.example");
    let _again = r.opened(&without);
    assert!(r.card(A).get("ssh").is_none() && r.card(A).get("connection_refused").is_none());
}

/// For the same command. A folder install.sh would not take keeps nobody out: there is no command.
#[test]
fn the_data_folder_is_of_the_last_opening_and_the_users() {
    let r = Rig::unbound();
    let mut opening = r.opening();
    opening["machine"] = json!(B);
    assert!(r.card(B).get("data").is_none());
    for (said, card) in [("/srv/other-data", json!("/srv/other-data")), ("/srv/other data", Value::Null), ("/srv/a;b", Value::Null), ("srv/data", Value::Null)] {
        opening["data"] = json!(said);
        drop(r.opened(&opening));
        r.disconnected(B);
        assert_eq!(r.card(B).get("data"), Some(&card), "{said}");
        assert!(r.card(B).get("connection_refused").is_none(), "{said}");
    }
    opening["data"] = json!("/srv/other-data");
    let _live = r.opened(&opening);
    let manager = r.cards(&r.w.n.agent_token(&r.w.manager));
    assert!(manager["items"].as_array().unwrap().iter().all(|m| m.get("data").is_none()));
    // This machine's is the data service's own, with no connection.
    assert_eq!(r.card(A)["data"], json!(r.data.path()));
    // One of before says none.
    opening.as_object_mut().unwrap().remove("data");
    let _again = r.opened(&opening);
    assert!(r.card(B).get("data").is_none());
}

#[test]
fn heard_lifecycle_failed_disconnect() {
    use std::io::Seek;
    if crate::alone::in_parent() { return }
    let mut log = tempfile::tempfile().unwrap();
    tracing_subscriber::fmt().with_writer(log.try_clone().unwrap()).with_ansi(false)
        .with_max_level(tracing::Level::ERROR).init();
    let r = Rig::unbound();
    let opening = r.opening();
    let peer = r.opened(&opening);
    let token = node::fixture_user(r.w.n.b).unwrap();
    let db = r.w.n.raw();
    db.execute_batch("CREATE TRIGGER fail_cut BEFORE UPDATE ON machine BEGIN SELECT RAISE(ROLLBACK,'full'); END").unwrap();
    drop(peer);
    let until = Instant::now() + crate::link::SILENCE + Duration::from_secs(1);
    while r.server.bound(&mid(A)).is_some() {
        assert!(Instant::now() < until, "still bound");
        std::thread::yield_now();
    }
    // This M1 goes through the same turn after the disconnect's write has ended.
    r.rejected(A, &opening);
    assert!(r.server.refused(&mid(A)).is_none());
    log.rewind().unwrap();
    let mut text = String::new();
    log.read_to_string(&mut text).unwrap();
    assert!(text.contains("cannot record machine disconnect"), "{text}");
    assert!(!r.server.connected().contains(&mid(A)));
    let cards = r.cards(token.expose());
    let items = cards["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let card = items.iter().find(|m| m["id"] == A).unwrap();
    assert_eq!(card["connected"], false);
    assert_eq!(card["heard_at_ms"], Value::Null);
    db.execute_batch("DROP TRIGGER fail_cut").unwrap();
    let _again = r.opened(&opening);
    assert_eq!(r.card(A)["connected"], true);
    assert_eq!(r.card(A)["heard_at_ms"], Value::Null);
}

#[test]
fn panic_during_exchange_releases_binding() {
    let r = Rig::unbound();
    let mut peer = r.opened(&r.opening());
    let (tx, seen) = mpsc::channel();
    assert!(r.server.gates.notice.set(Arc::new(move |_| {
        tx.send(()).unwrap();
        panic!("injected failure receiving a machine report");
    })).is_ok());
    let report = crate::link::wire::Up::Exited {
        agent: r.w.manager.id.clone(), generation: 1, child: 1, error: None,
    };
    peer.send(Message::text(serde_json::to_string(&report).unwrap())).unwrap();
    seen.recv_timeout(crate::link::SILENCE + Duration::from_secs(1)).unwrap();
    // Join the runtime so that the panicking task has finished unwinding.
    drop(r.rt);
    assert!(!r.server.connected().contains(&mid(A)));
}

#[test]
fn failed_order_read_tells_the_page_the_binding_ended() {
    let r = Rig::unbound();
    let _peer = r.opened(&r.opening());
    let (tx, notices) = mpsc::channel();
    r._open.handle().on_notice(Box::new(move |kind| { let _ = tx.send(kind); }));
    // A read within another read is refused. Fail the launch lookup without touching its rows.
    r.w.n.b.read(|_| {
        r.server.order(crate::agents::MachineOrder::Kill(r.w.manager.id.clone(), 1));
        Ok::<_, Fault>(())
    }).unwrap();
    assert!(!r.server.connected().contains(&mid(A)));
    assert_eq!(notices.try_recv().unwrap(), "projects");
    assert_eq!(r.card(A)["connected"], false);
}

mod removal;
mod movement;
mod sidecar;
