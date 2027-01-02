//! Kept commands through the data service's real socket, without a consumer pass.
#[path = "../node/mod.rs"]
mod node;

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, mpsc};
use serde_json::{Value, json};
use workriver_unit::{Backend, Fault, new_id};
use crate::{access, http, projects, work, node as daemon};
use crate::link::server::Server;
use node::world::{Team, World, model};

pub(crate) struct Rig {
    data: daemon::DataDir,
    server: Arc<Server>,
    pub(crate) rt: tokio::runtime::Runtime,
    pub(crate) _open: daemon::Opened,
    pub(crate) entry: Arc<http::Entry>,
    pub(crate) table: String,
    pub(crate) w: World,
}

const POST: &str = "/api/chat/post";

impl Rig {
    pub(crate) fn new() -> Self {
        let r = Self::unbound();
        r.bind();
        r
    }

    fn bind(&self) {
        let n = &self.w.n;
        n.b.write(|u| projects::open_machine(n.b, u, &n.me, &self.table, &new_id(), None, false)).unwrap();
    }

    fn unbound() -> Self {
        let dir = workriver_sidecar::testing::output_dir();
        let data = dir.path().join("d");
        node::here(&data, &data, 0);
        let real = daemon::data_dir(&data).unwrap();
        let open = daemon::Node::data(&real, &data, daemon::serve_lock(&real).unwrap(), None).unwrap();
        let w = World::on(node::Node::over(dir, node::mid(node::A), open.parts()));
        let server = open.link().clone();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let _listener = open.listen(&rt).unwrap();
        let entry = Arc::new(http::Entry::new(open.parts(), Arc::default(), Arc::new(crate::code::Disk::named(Default::default()))));
        server.commands.set(http::commands(entry.clone())).unwrap();
        server.reads.set(http::agent_reads(entry.clone())).unwrap();
        let table = new_id();
        Self { w, data: real, server, rt, _open: open, entry, table }
    }

    fn sent(&self, path: &str, id: &str, table: &str, body: &Value) -> String {
        let body = body.to_string();
        let mut s = UnixStream::connect(self.w.n.data.join("api.sock")).unwrap();
        write!(s, "POST /api/v1/{path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-workriver-machine: {id}\r\nx-workriver-command-table: {table}\r\n\r\n{body}", body.len()).unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        answer
    }

    fn head(&self, seq: i64) -> Value {
        json!({"machine":node::A,"table":self.table,"seq":seq,"mark":new_id(),
               "agent":self.w.manager.id,"generation":1,"kept":false,"method":"POST","path":POST})
    }

    fn post(&self) -> String {
        json!({"place":format!("project:{}", self.w.project),"text":"hello","to":"manager"}).to_string()
    }

    fn begin(&self, h: &Value, body: &str) -> UnixStream {
        self.begin_as(h, "application/json", body)
    }

    fn begin_as(&self, h: &Value, media: &str, body: &str) -> UnixStream {
        let mut s = UnixStream::connect(self.w.n.data.join("api.sock")).unwrap();
        // An invalid command head can be refused before the body is read.
        let request = format!("POST /api/v1/command HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nx-workriver-command: {h}\r\nContent-Type: {media}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        s.write_all(request.as_bytes()).unwrap();
        s
    }

    fn send(&self, h: &Value, body: &str, code: u16) -> Value {
        Self::answer(self.begin(h, body), h, code)
    }

    fn answer(mut socket: UnixStream, h: &Value, code: u16) -> Value {
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        assert!(response.starts_with(&format!("HTTP/1.1 {code} ")), "{response}");
        let (_, body) = response.split_once("\r\n\r\n").unwrap();
        if code != 200 { return json!(body) }
        let v: Value = serde_json::from_str(body).unwrap();
        assert_eq!((&v["seq"], &v["mark"]), (&h["seq"], &h["mark"]));
        v
    }

    fn state(&self) -> (i64, i64, i64) {
        self.state_for("hello")
    }

    // One read transaction for the position, posts and deliveries.
    fn state_for(&self, text: &str) -> (i64, i64, i64) {
        self.w.n.b.read(|v| Ok::<_, Fault>(v.conn().query_row(
            "SELECT command_seq, (SELECT count(*) FROM message WHERE text=?2),
             (SELECT count(*) FROM delivery d JOIN message m ON d.thing_id=m.id WHERE m.text=?2)
             FROM machine WHERE id=?1", [node::A, text], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap())).unwrap()
    }

    fn limit_pages(&self) -> impl Fn() + Send + Sync + use<> {
        let b = self.w.n.b;
        let limit: i64 = b.write(|u| {
            let c = u.conn();
            let pages: i64 = c.pragma_query_value(None, "page_count", |row| row.get(0)).unwrap();
            let limit = c.pragma_query_value(None, "max_page_count", |row| row.get(0)).unwrap();
            c.pragma_update(None, "max_page_count", pages).unwrap();
            Ok::<_, Fault>(limit)
        }).unwrap();
        move || b.write(|u| {
            u.conn().pragma_update(None, "max_page_count", limit).unwrap();
            Ok::<_, Fault>(())
        }).unwrap()
    }

    // Let a refusal write succeed if attempted after the failed post.
    fn retry_after_handled(&self, text: &str, media: &str, body: &str, release: impl Fn() + Send + Sync + 'static) -> String {
        let released = Arc::new(std::sync::OnceLock::new());
        let once = released.clone();
        self.server.gates.command_test.set(Box::new(move |_, stage, _| {
            if stage == "handled" { once.get_or_init(&release); }
        })).ok().unwrap();
        let mut h = self.head(1);
        h["kept"] = json!(true);
        let send = |code| Self::answer(self.begin_as(&h, media, body), &h, code);
        send(503);
        assert!(released.get().is_some());
        assert_eq!(self.state_for(text), (0, 0, 0));
        let n = &self.w.n;
        assert_eq!(n.b.read(|v| projects::last_command(n.b, v, &n.me)).unwrap(), (0, None, None));
        assert_eq!(self.notices(1, self.w.manager.id.as_str(), None), 0);
        let c = n.raw();
        assert_eq!(c.query_row("SELECT count(*) FROM attachment", [], |r| r.get::<_, i64>(0)).unwrap(), 0);

        let answer = send(200);
        assert_eq!(self.state_for(text), (1, 1, 1));
        assert_eq!(send(200), answer);
        assert_eq!(self.state_for(text), (1, 1, 1));
        assert_eq!(self.notices(1, self.w.manager.id.as_str(), None), 0);
        let id: String = c.query_row("SELECT id FROM message WHERE text=?1", [text], |r| r.get(0)).unwrap();
        assert_eq!(answer["recorded"], id);
        id
    }

    /// A blind worker of `t` on a review, and the review's thread.
    fn blind(&self, t: &Team) -> (access::AgentRef, String) {
        let w = &self.w;
        let first = w.task(t, work::Kind::Implement, None);
        let review = w.work().add_task(&t.tl, &t.intent, &work::NewTask { blind: true, reviews: Some(first), ..w.new_task(t, work::Kind::Review,"review") }).unwrap();
        let (a, _) = w.blind_worker(t, &review, &model("claude", None));
        (a, w.n.b.read(|v| work::blind_task(w.n.b, v, &review)).unwrap().thread_root.to_string())
    }

    fn notices(&self, seq: i64, agent: &str, thread: Option<&str>) -> i64 {
        self.w.n.raw().query_row("SELECT count(*),m.author,m.recipient,m.thread_root,d.agent_id FROM message m
            LEFT JOIN delivery d ON d.thing_id=m.id WHERE m.text LIKE ?1", [format!("%workriver kept {seq}.")], |r| {
            let n = r.get(0)?;
            if n > 0 {
                assert_eq!(r.get::<_, String>(1)?, "system");
                assert_eq!(r.get::<_, String>(2)?, format!("agent:{agent}"));
                assert_eq!(r.get::<_, Option<String>>(3)?.as_deref(), thread);
                assert_eq!(r.get::<_, String>(4)?, agent);
            }
            Ok(n)
        }).unwrap()
    }
}

#[test]
fn one_post_and_one_decision() {
    let r = Rig::new();
    let h = r.head(1);
    let c = r.w.n.raw();
    c.execute_batch("CREATE TRIGGER full BEFORE UPDATE OF command_seq ON machine BEGIN SELECT RAISE(ABORT,'full'); END").unwrap();
    r.send(&h, &r.post(), 503);
    assert_eq!(r.state(), (0, 0, 0));
    c.execute_batch("DROP TRIGGER full").unwrap();
    let answer = r.send(&h, &r.post(), 200);
    let mut again = h.clone();
    again["kept"] = json!(true);
    assert_eq!(r.send(&again, &r.post(), 200), answer);
    assert_eq!(r.state(), (1, 1, 1));
    let (id, author): (String, String) = c.query_row("SELECT id,author FROM message WHERE text='hello'", [], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
    assert_eq!(answer["recorded"], id);
    assert_eq!(author, r.w.manager.id.as_str());
    assert_eq!(r.notices(1, &author, None), 0);
}

#[test]
fn complete_bad_commands_leave_no_business_rows() {
    let r = Rig::new();
    let bad_place = json!({"place":format!("project:{}", new_id()),"text":"hello"}).to_string();
    for (i, (path, body)) in [(POST,"{"), ("/api/gone","{}"), (POST, &bad_place), (POST, &r.post()), (POST, &r.post())].into_iter().enumerate() {
        let n = 2 * i as i64 + 1;
        let mut h = r.head(n);
        h["path"] = json!(path);
        if i == 3 { r.w.n.raw().execute_batch("CREATE TRIGGER midway AFTER INSERT ON message BEGIN SELECT RAISE(ABORT,'midway'); END").unwrap() }
        if i == 4 { r.server.gates.command_test.set(Box::new(move |seq, stage, _| {
            if seq == n && stage == "posted" { panic!("lost handler") }
        })).ok().unwrap() }
        let a = r.send(&h, body, 200);
        assert!(a["refused"].is_string(),"{a}");
        assert_eq!(r.send(&h, body, 200), a);
        assert_eq!(r.state(), (n, i as i64, i as i64));
        if i == 3 { r.w.n.raw().execute_batch("DROP TRIGGER midway").unwrap() }
        assert!(r.send(&r.head(n + 1), &r.post(), 200)["recorded"].is_string());
        assert_eq!(r.state(), (n + 1, i as i64 + 1, i as i64 + 1));
    }
}

#[test]
fn identity_before_apply_and_before_replay() {
    let r = Rig::new();
    let w = &r.w;
    use hyper::service::Service;
    let page = hyper_util::service::TowerToHyperService::new(http::data_router(r.entry.clone(), r.server.clone()));
    for path in ["/api/v1/command", "/api/chat/post?agent=user"] {
        let req = axum::extract::Request::post(path).header("host","localhost")
            .header("x-workriver-command", r.head(1).to_string()).body(axum::body::Body::from(r.post())).unwrap();
        let reply = r.rt.block_on(page.call(req)).unwrap();
        assert_eq!(reply.status(), if path == "/api/v1/command" { 404 } else { 401 });
    }
    let intent = w.intent("not delegated");
    let unassigned = w.n.b.read(|v| crate::agents::role(w.n.b, v, &w.project, Some(&intent))).unwrap().unwrap();
    assert_eq!(w.n.row_of(&unassigned.id).machine, None);
    let mut bad = r.head(1);
    bad["agent"] = json!(unassigned.id);
    r.send(&bad, &r.post(), 401);
    assert_eq!(r.state(), (0, 0, 0));
    let team = w.team("other");
    let peer = w.n.put_agent(access::Role::Worker, &w.project, Some(&team.intent), &node::mid(node::B), &model("claude", None));
    assert_eq!(w.n.row_of(&peer.id).machine, Some(node::mid(node::B)));
    bad["agent"] = json!(peer.id);
    bad["kept"] = json!(true);
    r.send(&bad, &json!({"place":format!("intent:{}", team.intent),"to":"teamlead","text":"hello"}).to_string(), 401);
    let mut local = r.head(1);
    let mut malformed = local.clone();
    malformed["generation"] = json!(0);
    r.send(&malformed, &r.post(), 400);
    // An earlier start may have left work. A start never issued cannot.
    malformed["generation"] = json!(w.manager.generation + 1);
    r.send(&malformed, &r.post(), 401);
    for (key, value) in [("machine", node::B.to_owned()), ("table", new_id())] {
        let mut other = local.clone();
        other[key] = json!(value);
        r.send(&other, &r.post(), 401);
    }
    assert_eq!(r.state(), (0, 0, 0));
    assert_eq!(r.notices(1, w.manager.id.as_str(), None), 0);
    // W24 is the user's alone.
    local["path"] = json!("/api/chat/read");
    let read = json!({"place":format!("project:{}", w.project),"upto":1}).to_string();
    assert_eq!(r.send(&local, &read, 200)["refused"],"no such route");
    assert_eq!(w.n.raw().query_row("SELECT count(*) FROM chat_read", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
    bad["mark"] = local["mark"].clone();
    r.send(&bad,"{}", 401);
    assert_eq!(r.notices(1, w.manager.id.as_str(), None), 0);
    assert!(r.send(&r.head(2), &r.post(), 200)["recorded"].is_string());
    assert_eq!(r.state(), (2, 1, 1));
}

/// Output is taken for a start the agent has had, in every form of the request.
#[test]
fn output_of_a_start_that_never_was_is_refused() {
    let r = Rig::new();
    let (id, file) = (&r.w.manager.id, "a".repeat(32));
    let had = r.w.n.row_of(id).generation;
    let row = |g: u32| json!({"Event":{"seq":1,"part":0,"generation":g,"turn":1,"kind":"delta","at":"then","body":"{}"}});
    for (g, wanted) in [(had + 1, "HTTP/1.1 401"), (0, "HTTP/1.1 400"), (had, "HTTP/1.1 200")] {
        for body in [
            json!({"agent":id,"generation":g,"file":file}),
            json!({"agent":id,"generation":g,"file":file,"stopped":"source"}),
            json!({"agent":id,"generation":g,"file":file,"page":{"Rows":{"after":0,"through":1,"rows":[row(g)]}}}),
        ] {
            let answer = r.sent("output", node::A, &r.table, &body);
            assert!(answer.starts_with(wanted), "{g} {body}: {answer}");
        }
        let answer = r.sent("output", node::A, &r.table, &json!({"compare":[[id,file,g,1]]}));
        match g {
            0 => assert!(answer.starts_with(wanted), "{answer}"),
            _ => assert_eq!(answer.contains("401"), g > had, "{g}: {answer}"),
        }
    }
}

#[test]
fn kept_refusal_tells_only_the_sender_once() {
    let r = Rig::new();
    let agent = r.w.manager.id.as_str();
    let mut h = r.head(1);
    let first = r.send(&h,"{", 200);
    assert!(first["refused"].is_string());
    assert_eq!(r.notices(1, agent, None), 0);
    let mut different = r.head(1);
    different["kept"] = json!(true);
    let reason = r.send(&different,"{", 409);
    assert!(reason.as_str().unwrap().contains("mark"));
    assert_eq!(r.server.command_refused(&r.w.n.me).unwrap().reason.text(), reason);
    assert_eq!(r.notices(1, agent, None), 0);
    h["kept"] = json!(true);
    let c = r.w.n.raw();
    c.execute_batch("CREATE TRIGGER full BEFORE UPDATE OF command_outcome ON machine BEGIN SELECT RAISE(ABORT,'full'); END").unwrap();
    r.send(&h,"{", 503);
    assert_eq!(r.notices(1, agent, None), 0);
    c.execute_batch("DROP TRIGGER full").unwrap();
    for _ in 0..2 {
        assert_eq!(r.send(&h,"{", 200), first);
        assert_eq!(r.notices(1, agent, None), 1);
    }
    let mut row = r.w.n.row_of(&r.w.manager.id);
    row.generation += 1;
    r.w.n.put_row(&row);
    let mut next = r.head(2);
    next["kept"] = json!(true);
    let success = r.send(&next, &r.post(), 200);
    assert!(success["recorded"].is_string());
    r.w.n.set_life(&row.id,"closed", true);
    assert_eq!(r.send(&next, &r.post(), 200), success);
    next["seq"] = json!(3);
    next["mark"] = json!(new_id());
    assert_eq!(r.send(&next, &r.post(), 200)["refused"], format!("agent {agent} is closed"));
    assert_eq!(r.notices(3, agent, None), 1);
    assert_eq!(r.state(), (3, 1, 1));
}

#[test]
fn building_the_page_router_does_not_install_commands() {
    let r = Rig::new();
    let _page = http::data_router(r.entry.clone(), r.server.clone());
    assert!(r.send(&r.head(1), &r.post(), 200)["recorded"].is_string());
}

#[test]
fn blind_refusal_stays_in_the_review_thread() {
    let r = Rig::new();
    let (a, root) = r.blind(&r.w.team("team"));
    let mut h = r.head(1);
    h["agent"] = json!(a.id);
    h["kept"] = json!(true);
    for _ in 0..2 {
        assert!(r.send(&h, &r.post(), 200)["refused"].is_string());
        assert_eq!(r.notices(1, a.id.as_str(), Some(&root)), 1);
    }
    assert_eq!(r.state(), (1, 0, 0));
}

#[test]
fn paused_or_out_of_order_never_decides() {
    let r = Rig::new();
    let b = r.w.n.b;
    let reason = r.send(&r.head(2), &r.post(), 409);
    assert!(reason.as_str().unwrap().contains("gap"));
    assert_eq!(r.server.command_refused(&r.w.n.me).unwrap().reason.text(), reason);
    b.write(|u| {
        let m = projects::machine(b, crate::store::Sqlite::view(u), &node::mid(node::B))?.unwrap();
        Ok::<_, Fault>(access::ahead(b, u, &m,"older.start","ahead".into()))
    }).unwrap();
    r.send(&r.head(1),"{", 503);
    r.send(&r.head(1), &r.post(), 503);
    assert_eq!(r.state(), (0, 0, 0));
}

// Hold the first complete copy before its write. Drop its socket and
// observe the service's own answer after the other requests have finished.
#[test]
fn disconnected_copy_cannot_take_a_newer_answer_or_overwrite_success() {
    for late in [true, false] {
        let r = Rig::new();
        let (tx, rx) = mpsc::channel();
        let (resume, waiting) = mpsc::channel();
        let waiting = Mutex::new(waiting);
        let first = std::sync::atomic::AtomicBool::new(true);
        r.server.gates.command_test.set(Box::new(move |_, stage, code| {
            if !late && stage == "posted" && first.load(std::sync::atomic::Ordering::SeqCst) { panic!("first copy rolled back") }
            if stage == (if late {"ready"} else {"settling"}) && first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                tx.send(0).unwrap();
                waiting.lock().unwrap().recv().unwrap();
            }
            if stage == "end" { tx.send(code).unwrap() }
        })).ok().unwrap();
        let h = r.head(1);
        let post = r.post();
        let socket = r.begin(&h, &post);
        assert_eq!(rx.recv().unwrap(), 0);
        drop(socket);
        let answer = r.send(&h, &post, 200);
        assert!(answer["recorded"].is_string());
        assert_eq!(rx.recv().unwrap(), 200);
        if late {
            assert!(r.send(&r.head(2), &post, 200)["recorded"].is_string());
            assert_eq!(rx.recv().unwrap(), 200);
        }
        resume.send(()).unwrap();
        assert_eq!(rx.recv().unwrap(), if late { 409 } else { 200 });
        if late {
            assert_eq!(r.state(), (2, 2, 2));
            assert!(r.server.command_refused(&r.w.n.me).is_none(), "a delayed copy is not a gap");
        } else {
            assert_eq!(r.send(&h, &post, 200), answer);
            assert_eq!(r.state(), (1, 1, 1));
        }
    }
}

#[test]
fn post_commit_read_failure_does_not_change_the_answer() {
    let r = Rig::new();
    let mut a = r.w.n.row_of(&r.w.manager.id);
    let b = r.w.n.b;
    a.state = crate::agents::AgentState::Closed;
    a.closed_generation = Some(a.generation);
    a.close_outcome = Some(crate::agents::CloseOutcome::default().json());
    let (tx, rx) = mpsc::channel();
    r.server.gates.command_test.set(Box::new(move |_, stage, _| {
        if stage == "committed" { b.write(|u| crate::agents::dev::put_agent(b, u, &a)).unwrap() }
        if stage == "not_read" { tx.send(()).unwrap() }
    })).ok().unwrap();
    let h = r.head(1);
    let answer = r.send(&h, &r.post(), 200);
    assert!(answer["recorded"].is_string());
    rx.try_recv().expect("the post-commit read was refused");
    assert_eq!(r.send(&h, &r.post(), 200), answer);
    assert_eq!(r.state(), (1, 1, 1));
}

#[test]
fn pause_lifted_before_settling_still_leaves_the_post_unanswered() {
    let r = Rig::new();
    let b = r.w.n.b;
    let other = node::mid(node::B);
    b.write(|u| {
        let m = projects::machine(b, crate::store::Sqlite::view(u), &other)?.unwrap();
        Ok::<_, Fault>(access::ahead(b, u, &m,"older.start","ahead".into()))
    }).unwrap();
    let user = r.w.user.clone();
    let me = r.w.n.me.clone();
    let lifted = Arc::new(std::sync::OnceLock::new());
    let lift = lifted.clone();
    r.server.gates.command_test.set(Box::new(move |_, stage, _| {
        if stage == "handled" {
            lift.get_or_init(|| crate::agents::remove_machine(b, &user, &me, &other));
        }
    })).ok().unwrap();
    let h = r.head(1);
    r.send(&h, &r.post(), 503);
    lifted.get().unwrap().as_ref().unwrap();
    assert!(access::older(b).is_none());
    assert_eq!(r.state(), (0, 0, 0));
    let answer = r.send(&h, &r.post(), 200);
    assert!(answer["recorded"].is_string());
    assert_eq!(r.send(&h, &r.post(), 200), answer);
    assert_eq!(r.state(), (1, 1, 1));
}

#[test]
fn a_complete_post_uses_the_post_budget() {
    let r = Rig::new();
    let big = " ".repeat(http::answer::BODY_MOST) + &r.post();
    let answer = r.send(&r.head(1), &big, 200);
    assert!(answer["recorded"].is_string(), "{answer}");
    assert_eq!(r.state(), (1, 1, 1));
}

#[test]
fn full_disk_during_a_post_leaves_no_decision() {
    let r = Rig::new();
    let text = "x".repeat(200_000);
    let body = json!({"place":format!("project:{}", r.w.project),"text":text,"to":"manager"}).to_string();
    r.retry_after_handled(&text, "application/json", &body, r.limit_pages());
}

#[test]
fn sqlite_rollback_during_a_post_leaves_no_decision() {
    let r = Rig::new();
    let rolled_back = Arc::new(std::sync::OnceLock::new());
    let once = rolled_back.clone();
    r.server.gates.after_command_save.set(Box::new(move |u| {
        // The caller misses SQLITE_FULL and returns Ok. The store must
        // still report TransactionLost for the post and its decision.
        once.get_or_init(|| {
            let c = u.conn();
            // One row by key: a multi-row UPDATE can roll back just the statement.
            let full = c.execute("UPDATE machine SET command_outcome=zeroblob(200000) WHERE id=?1", [node::A]).unwrap_err();
            assert_eq!(full.sqlite_error_code(), Some(crate::store::rusqlite::ErrorCode::DiskFull));
            assert!(c.is_autocommit());
        });
    })).ok().unwrap();
    let release = r.limit_pages();
    r.retry_after_handled("hello", "application/json", &r.post(), move || {
        assert!(rolled_back.get().is_some());
        release();
    });
}

#[test]
fn unwritable_attachment_directory_leaves_no_decision() {
    use std::os::unix::fs::PermissionsExt;
    let r = Rig::new();
    let dir = crate::files::dir(&r.w.n.data);
    std::fs::create_dir_all(&dir).unwrap();
    let was = std::fs::metadata(&dir).unwrap().permissions();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    assert!(std::fs::File::create(dir.join("probe")).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied),
        "expected PermissionDenied: this test needs an account bound by mode bits (not root)");
    let post = r.post();
    let body = format!("--B\r\nContent-Disposition: form-data; name=\"post\"\r\n\r\n{post}\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nabc\r\n--B--\r\n");
    let id = r.retry_after_handled("hello", "multipart/form-data; boundary=B", &body, move || {
        std::fs::set_permissions(&dir, was.clone()).unwrap()
    });
    let row: (i64, String, String, i64) = r.w.n.raw().query_row(
        "SELECT count(*), owner_id, name, size FROM attachment", [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
    assert_eq!(row, (1, id, "a.txt".into(), 3));
}

mod code;
mod entries;
mod lines;
pub(crate) mod machine;

mod registration;
