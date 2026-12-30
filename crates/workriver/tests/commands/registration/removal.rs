// W7: what the removal of a machine writes, and what of the machine still reaches the data.
use super::*;
use crate::{store::rusqlite::types::Value as Cell};
use node::world::Team;

const REMOVED: &str = r#"{"kind":"machine_removed"}"#;

/// One read. A signal that interrupts it shows no silence: it is read again, for the whole time.
fn uninterrupted(peer: &mut Peer) -> tungstenite::Result<Message> {
    loop {
        match peer.read() {
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::Interrupted => {}
            got => return got,
        }
    }
}

impl Rig {
    pub(super) fn ask_page(&self, method: &str, path: &str) -> (u16, Value) { self.ask_with(method, path, "{}") }

    pub(super) fn ask_with(&self, method: &str, path: &str, body: &str) -> (u16, Value) {
        use axum::body::{Body, to_bytes};
        use hyper::service::Service;
        use hyper_util::service::TowerToHyperService;
        let token = node::fixture_user(self.w.n.b).unwrap();
        self.rt.block_on(async {
            let page = http::data_router(self.entry.clone(), self.server.clone());
            let req = axum::http::Request::builder().method(method).uri(path).header("host", "localhost")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {}", token.expose())).body(Body::from(body.to_string())).unwrap();
            let res = TowerToHyperService::new(page).call(req).await.unwrap();
            (res.status().as_u16(), serde_json::from_slice(&to_bytes(res.into_body(), 100_000).await.unwrap()).unwrap())
        })
    }

    pub(super) fn remove(&self, id: &str) -> (u16, Value) {
        self.ask_page("POST", &format!("/api/machines/{id}/remove"))
    }

    pub(super) fn rows(&self, sql: &str) -> Vec<Vec<Cell>> {
        let raw = self.w.n.raw();
        let mut st = raw.prepare(sql).unwrap();
        let n = st.column_count();
        st.query_map([], |r| (0..n).map(|i| r.get(i)).collect()).unwrap().map(Result::unwrap).collect()
    }

    /// Everything the removal may write, and everything it must leave.
    pub(super) fn all(&self) -> Vec<Vec<Vec<Cell>>> {
        ["machine", "project", "intent", "team", "agent", "token", "approval", "delivery", "message", "task", "sweep"]
            .iter().map(|t| self.rows(&format!("SELECT * FROM {t} ORDER BY 1"))).collect()
    }

    /// Put a running team on B without a consumer pass or a live link.
    fn moved(&self, title: &str) -> Team {
        let t = self.w.team(title);
        let db = self.w.n.raw();
        for sql in ["UPDATE intent SET machine_id=?1 WHERE id=?2", "UPDATE agent SET machine_id=?1 WHERE intent_id=?2"] {
            db.execute(sql, [B, t.intent.as_str()]).unwrap();
        }
        t
    }

    fn open_b(&self) -> Peer {
        let mut opening = self.opening();
        opening["machine"] = json!(B);
        opening["command_table"] = json!(new_id());
        opening["data"] = json!(self.w.n.dir.path().join("b"));
        self.opened(&opening)
    }
}

fn ahead(r: &Rig, id: &str) {
    let b = r.w.n.b;
    // A later proof is taken while the first already pauses the writes.
    access::reaching(b, |u| {
        let m = projects::machine(b, crate::store::Sqlite::view(u), &mid(id))?.unwrap();
        Ok::<_, Fault>(access::ahead(b, u, &m, "older.start", format!("{} is ahead", m.name)))
    }).unwrap();
}

fn text(s: &str) -> Cell { Cell::Text(s.into()) }

#[test]
fn remove_in_one_write() {
    for mode in ["online", "cut", "paused"] {
        let r = Rig::new();
        let w = &r.w;
        let n = &w.n;
        let db = n.raw();
        // This machine's own team and manager are not the removed machine's.
        let here = w.team("here");

        let waiting = w.intent("waiting");
        db.execute("UPDATE intent SET state='delegated',machine_id=?1,start_try=2 WHERE id=?2", [B, waiting.as_str()]).unwrap();
        let starting = r.moved("starting");
        db.execute("UPDATE team SET state='starting' WHERE intent_id=?1", [starting.intent.as_str()]).unwrap();
        db.execute("UPDATE agent SET state='starting' WHERE id=?1", [starting.lead.id.as_str()]).unwrap();
        let working = w.team("working");
        let (busy, _) = w.worker(&working, &model("claude", None));
        let (closing, _) = w.worker(&working, &model("claude", None));
        let (closed, _) = w.worker(&working, &model("claude", None));
        n.set_life(&closed.id, "closed", true);
        n.ask(&busy.id, 1);
        w.delivered(&working, work::Kind::Implement, None, &busy.id, &n.caller_of(&busy), None);
        n.b.write(|u| crate::agents::close_by_user(n.b, u, crate::ids::ThingId::new(), &closing.id, 1)).unwrap();
        db.execute("UPDATE delivery SET state='begun',begun_at=created_at WHERE thing_id=(SELECT thing_id FROM delivery WHERE agent_id=?1 AND state='waiting' ORDER BY no LIMIT 1)", [busy.id.as_str()]).unwrap();
        let finished = w.team("finished");
        n.set_life(&finished.lead.id, "closed", false);
        db.execute("UPDATE team SET state='finished',handoff_message_id=(SELECT id FROM message LIMIT 1) WHERE intent_id=?1", [finished.intent.as_str()]).unwrap();
        for t in [&working, &finished] {
            db.execute("UPDATE intent SET machine_id=?1 WHERE id=?2", [B, t.intent.as_str()]).unwrap();
            db.execute("UPDATE agent SET machine_id=?1 WHERE intent_id=?2", [B, t.intent.as_str()]).unwrap();
        }
        // A start again the user asked for and nothing took up yet.
        db.execute("UPDATE intent SET start_try=start_try+3 WHERE id=?1", [working.intent.as_str()]).unwrap();

        let new = projects::NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None) };
        let second = projects::add_project(n.b, &w.here, &w.user, &crate::agents::RoleRows(n.b), &new).unwrap();
        db.execute("UPDATE agent SET machine_id=?1 WHERE project_id=?2", [B, second.as_str()]).unwrap();
        db.execute("UPDATE project SET start_try=2 WHERE id=?1", [second.as_str()]).unwrap();
        // Closed and settled before: one asked for again since, one not.
        let ended = ["three", "four"].map(|title| {
            let new = projects::NewProject { title: title.into(), manager: model("claude", None), lead: model("codex", None) };
            let id = projects::add_project(n.b, &w.here, &w.user, &crate::agents::RoleRows(n.b), &new).unwrap();
            let manager = n.b.read(|v| crate::agents::role(n.b, v, &id, None)).unwrap().unwrap().id;
            db.execute("UPDATE agent SET machine_id=?1,generation=1,(harness,dir,started_by)=(SELECT harness,dir,started_by FROM agent WHERE generation=1 LIMIT 1) WHERE project_id=?2", [B, id.as_str()]).unwrap();
            n.set_life(&manager, "closed", true);
            id
        });
        db.execute("UPDATE project SET start_try=start_try+2 WHERE id=?1", [ended[0].as_str()]).unwrap();
        node::world::sweep(w, &mid(B));
        projects::add_machine(n.b, &w.user, &mid(node::C), "c").unwrap();

        let _peer = match mode {
            "online" => Some(r.open_b()),
            "cut" => { drop(r.open_b()); r.disconnected(B); None }
            _ => {
                ahead(&r, B);
                // No proof of the pause is C's, so its removal lifts nothing.
                assert_eq!(r.remove(node::C).0, 422, "{mode}");
                ahead(&r, node::C);
                None
            }
        };
        assert_eq!(r.remove(A).1["refused"]["code"], "projects.machine_here", "{mode}");

        // The last write of the unit fails: nothing of it stays and the link does.
        let before = r.all();
        db.execute_batch("CREATE TRIGGER stop BEFORE UPDATE OF state ON machine WHEN NEW.state='removed' BEGIN SELECT RAISE(ABORT,'stop'); END").unwrap();
        assert!(r.remove(B).0 >= 500, "{mode}");
        assert_eq!(r.all(), before, "{mode}");
        assert_eq!(r.server.bound(&mid(B)).is_some(), mode == "online");
        assert_eq!(access::older(n.b).is_some(), mode == "paused");
        db.execute_batch("DROP TRIGGER stop").unwrap();

        let columns = "state,closed_generation,close_outcome,state_since,launch_try,start_error";
        let was: Vec<_> = ended.iter().map(|id| (id.clone(), r.rows(&format!("SELECT {columns} FROM agent WHERE project_id='{id}'")).remove(0))).collect();
        let (code, answer) = r.remove(B);
        assert_eq!((code, &answer["machine"]["state"]), (200, &json!("removed")), "{mode}: {answer}");
        assert_eq!(r.remove(B).0, 422, "{mode}: once");
        // A pass which saw B connected before removal must not reclaim its closed manager.
        if mode == "online" {
            let on_b = projects::Here { me: mid(B) };
            let agents = crate::agents::Agents { here: &on_b, ..r._open.parts().agents };
            for (_, started) in agents.start_managers().unwrap() { started.unwrap(); }
        }

        // Its agents: closed, each start accounted for, and nothing made up of what ended.
        let agent = |id: &str| r.rows(&format!("SELECT state,closed_generation,close_outcome,start_error FROM agent WHERE id='{id}'")).remove(0);
        for (id, error) in [(&starting.lead.id, text(REMOVED)), (&working.lead.id, Cell::Null), (&busy.id, Cell::Null), (&closing.id, Cell::Null)] {
            assert_eq!(agent(id.as_str()), [text("closed"), Cell::Integer(1), Cell::Null, error], "{mode}");
        }
        let manager = r.rows(&format!("SELECT state,closed_generation,close_outcome,start_error,launch_try FROM agent WHERE project_id='{second}'")).remove(0);
        assert_eq!(manager, [text("closed"), Cell::Integer(0), Cell::Null, text(REMOVED), Cell::Integer(2)], "{mode}");
        for (id, taken) in [(&ended[0], true), (&ended[1], false)] {
            let mut want = was.iter().find(|(of, _)| of == id).unwrap().1.clone();
            if taken { want[4] = r.rows(&format!("SELECT start_try FROM project WHERE id='{id}'")).remove(0).remove(0); want[5] = text(REMOVED); }
            assert_eq!(r.rows(&format!("SELECT {columns} FROM agent WHERE project_id='{id}'")).remove(0), want, "{mode}: {taken}");
        }
        // Its intents: a start not made failed; what ran keeps its state; what ended is not touched.
        let team = |id: &str| r.rows(&format!("SELECT t.state,t.fail_reason,t.tried=i.start_try FROM team t JOIN intent i ON i.id=t.intent_id WHERE i.id='{id}'")).remove(0);
        assert_eq!(team(waiting.as_str()), [text("failed"), text(REMOVED), Cell::Integer(1)], "{mode}");
        assert_eq!(team(starting.intent.as_str()), [text("failed"), text(REMOVED), Cell::Integer(1)], "{mode}");
        assert_eq!(team(working.intent.as_str()), [text("working"), text(REMOVED), Cell::Integer(1)], "{mode}");
        assert_eq!(team(finished.intent.as_str())[0], text("finished"), "{mode}");
        // Every credential and request of those agents is over; this machine's stay.
        let live = |id: &str| r.rows(&format!("SELECT count(*) FROM token WHERE ended_at IS NULL AND agent_id='{id}'")).remove(0).remove(0);
        for id in [&starting.lead.id, &working.lead.id, &busy.id, &closing.id] { assert_eq!(live(id.as_str()), Cell::Integer(0), "{mode}"); }
        assert!(live(here.lead.id.as_str()) != Cell::Integer(0), "{mode}");
        assert_eq!(r.rows("SELECT state,settled_how FROM approval"), [[text("settled"), text("gone")]], "{mode}");
        assert_eq!(n.row_of(&here.lead.id).state, crate::agents::AgentState::Idle, "{mode}");

        // Deliveries, messages, tasks and the sweep without an answer; rows closed before.
        let after = r.all();
        for i in [7, 8, 9, 10] { assert_eq!(after[i], before[i], "{mode}: table {i}"); }
        for id in [&closed.id, &finished.lead.id, &here.lead.id, &w.manager.id] {
            let row = |all: &Vec<Vec<Vec<Cell>>>| all[4].iter().find(|a| a[0] == text(id.as_str())).cloned();
            assert_eq!(row(&after), row(&before), "{mode}");
        }
        // What the page is told of each: why, the way out, and what nobody can confirm.
        let get = |path: String| { let (code, v) = r.ask_page("GET", &path); assert_eq!(code, 200, "{mode} {path}: {v}"); v };
        for lead in [&working.lead.id, &starting.lead.id] {
            let one = &get(format!("/api/agents/{lead}"))["agent"];
            assert_eq!([&one["situation"]["row"], &one["start_again"], &one["removed_machine"]], [&json!("machine_removed"), &json!(false), &json!("b")], "{mode}");
        }
        assert_eq!(get(format!("/api/agents/{}", busy.id))["agent"]["situation"]["row"], "machine_removed", "{mode}");
        let shown = |id: &str| get(format!("/api/projects/{}/sidebar", w.project))["items"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap()["shown"].clone();
        assert_eq!(shown(waiting.as_str()), json!({"word":"machine_removed","started":false}), "{mode}");
        assert_eq!(shown(working.intent.as_str()), json!({"word":"machine_removed","started":true}), "{mode}");
        let asked = r.all();
        for (path, code) in [(format!("intents/{}", waiting), "work.machine_removed"), (format!("projects/{second}"), "projects.manager_machine_removed")] {
            let (_, no) = r.ask_page("POST", &format!("/api/{path}/start-again"));
            // The proof c gave stands: it still holds every write.
            let want = if mode == "paused" { [&json!("older.start"), &json!("c")] } else { [&json!(code), &json!("b")] };
            assert_eq!([&no["refused"]["code"], &no["refused"]["params"]["machine"]], want, "{mode}: {no}");
        }
        assert_eq!(r.all(), asked, "{mode}: a refusal writes nothing");
        let machines = get("/api/machines".into());
        let gone = machines["items"].as_array().unwrap().iter().find(|m| m["id"] == B).unwrap();
        assert_eq!(gone["unanswered"][0]["word"], "cannot_be_confirmed", "{mode}: {gone}");
        // Only the pause this machine caused is lifted.
        let why = access::older(n.b).map(|w| w.to_string());
        assert_eq!(why.is_some(), mode == "paused", "{why:?}");
        if let Some(why) = why { assert!(why.contains("c is ahead"), "{why}"); }
    }
}

/// The third race: the connection of the removed machine, the read it has not answered, its
/// id and its command table.
#[test]
fn remove_races_the_link_ends() {
    let r = Rig::new();
    let team = r.moved("on b");
    let mut opening = r.opening();
    opening["machine"] = json!(B);
    opening["command_table"] = json!(new_id());
    let table = opening["command_table"].as_str().unwrap().to_owned();
    let mut peer = r.opened(&opening);
    std::thread::scope(|s| {
        let read = s.spawn(|| r.ask_page("GET", &format!("/api/machines/{B}/processes")));
        let Message::Text(asked) = reply(&mut peer) else { panic!("no read arrived") };
        assert!(asked.contains("Processes"), "{asked}");
        assert_eq!(r.remove(B).0, 200);
        // Released by the removal itself, not by the peer going away.
        assert!(r.server.bound(&mid(B)).is_none());
        let (code, answer) = read.join().unwrap();
        assert_eq!((code, &answer["refused"]["code"]), (422, &json!("projects.machine_removed")), "{answer}");
        assert!(matches!(reply(&mut peer), Message::Close(_)));
    });
    // The clear answer a machine must have before it stops keeping work.
    assert_eq!(r.turned_away(B), 410);
    // A new id cannot take over the old table.
    projects::add_machine(r.w.n.b, &r.w.user, &mid(node::C), "c").unwrap();
    opening["machine"] = json!(node::C);
    r.rejected(node::C, &opening);
    assert_eq!(r.server.refused(&mid(node::C)).unwrap().reason.code(), "projects.table_used");

    // Whatever it names, nothing more is taken from it, by its own table or another.
    let file = "a".repeat(32);
    let row = json!({"Event":{"seq":1,"part":0,"generation":1,"turn":1,"kind":"delta","at":"then","body":"{}"}});
    let page = |g: u32| json!({"agent":team.lead.id,"generation":g,"file":file,"page":{"Rows":{"after":0,"through":1,"rows":[row]}}});
    let before = r.all();
    for body in [
        page(0), page(1), page(2),
        json!({"agent":team.lead.id,"generation":1,"file":file}),
        json!({"agent":team.lead.id,"generation":1,"file":file,"stopped":"source"}),
        json!({"compare":[[team.lead.id,file,1,1]]}),
    ] {
        for table in [table.as_str(), &new_id()] {
            let answer = r.sent("output", B, table, &body);
            assert!(answer.starts_with("HTTP/1.1 410"), "{body}: {answer}");
        }
    }
    let output = crate::store::rusqlite::Connection::open(r.w.n.data.join("output.sqlite")).unwrap();
    assert_eq!(output.query_row("SELECT (SELECT count(*) FROM output)+(SELECT count(*) FROM output_file)", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    // A result waits for no confirmation that cannot come, and a kept command for no answer.
    let result = json!({"Selected":{"request":new_id(),"swept":{"of":null,"action":format!("order:{}", new_id()),
        "outcome":[],"incomplete":[],"superseded":false,"failed":null}}});
    let end = json!({"End":{"agent":team.lead.id,"generation":1,"result":"NoChild","not_started":false}});
    let never = json!({"End":{"agent":team.lead.id,"generation":0,"result":"NoChild","not_started":false}});
    for body in [&result, &end, &never] {
        for table in [table.as_str(), &new_id()] {
            let over = r.sent("outcome", B, table, body);
            assert!(over.starts_with("HTTP/1.1 410"), "{body}: {over}");
        }
    }
    // The same of a machine that is not removed, or not known, stays an ordinary refusal.
    for id in [A, node::C] {
        let refused = r.sent("outcome", id, &new_id(), &end);
        assert!(refused.starts_with("HTTP/1.1 401"), "{id}: {refused}");
    }
    let mut head = r.head(1);
    head["machine"] = json!(B);
    head["table"] = json!(table);
    head["agent"] = json!(team.lead.id);
    let mut answer = String::new();
    r.begin(&head, &r.post()).read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 410"), "{answer}");
    head["generation"] = json!(0);
    r.send(&head, &r.post(), 410);
    assert_eq!(r.all(), before);
    assert!(r.server.bound(&mid(B)).is_none());
}

/// The removal's commit comes before the end of the link. What the page asks between the two
/// never reaches the machine, and what it asked before is not answered by it any more.
#[test]
fn remove_races_a_live_read_before_the_link_ends() {
    let r = Rig::new();
    let mut opening = r.opening();
    opening["machine"] = json!(B);
    opening["command_table"] = json!(new_id());
    let table = opening["command_table"].as_str().unwrap().to_owned();
    let mut peer = r.opened(&opening);
    let load = || r.ask_page("GET", &format!("/api/machines/{B}/load"));
    let answered = |asked: Message| {
        let Message::Text(asked) = asked else { panic!("no read arrived") };
        let asked: Value = serde_json::from_str(&asked).unwrap();
        let answer = json!({"request":asked["Processes"]["request"],"result":{"Ok":{"Load":{"samples":[],"error":null}}}});
        let got = r.sent("processes", B, &table, &answer);
        assert!(got.starts_with("HTTP/1.1 200"), "{got}");
    };
    std::thread::scope(|s| {
        let read = s.spawn(load);
        answered(reply(&mut peer));
        assert_eq!(read.join().unwrap().0, 200, "the machine answers before it is removed");
        let read = s.spawn(load);
        let asked = reply(&mut peer);
        // The commit alone: the route ends the link after it.
        crate::agents::remove_machine(r.w.n.b, &r.w.user, &r.w.n.me, &mid(B)).unwrap();
        answered(asked);
        let removed = |(code, answer): (u16, Value)| assert_eq!((code, &answer["refused"]["code"]), (422, &json!("projects.machine_removed")), "{answer}");
        removed(read.join().unwrap());
        let late = s.spawn(load);
        // A request handed over would stand before the close.
        peer.get_ref().set_read_timeout(Some(Duration::from_millis(300))).unwrap();
        match uninterrupted(&mut peer) {
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Ok(Message::Ping(_)) => {}
            other => { r.server.removed(&mid(B)); panic!("the machine was asked: {other:?}") }
        }
        removed(late.join().unwrap());
    });
}

/// The user's acts on its programs say what became of it, not that nobody knows it.
#[test]
fn a_removed_machines_programs_are_refused_by_name() {
    let r = Rig::new();
    assert_eq!(r.remove(B).0, 200);
    for (id, code) in [(B, "projects.machine_removed"), (node::C, "projects.machine_not_registered")] {
        for (method, path) in [("POST", "harnesses/codex/remove"), ("POST", "harnesses")] {
            let (status, answer) = r.ask_with(method, &format!("/api/machines/{id}/{path}"), r#"{"programs":[{"harness":"codex","path":null}]}"#);
            assert_eq!((status, &answer["refused"]["code"]), (422, &json!(code)), "{method} {path}: {answer}");
        }
    }
}

/// An M6 body in flight can arrive after the link goes away. The position
/// stays open until its machine can actually take the worker's start.
#[test]
fn a_worker_start_waits_for_its_link() {
    let r = Rig::unbound();
    let t = r.w.team("here");
    r.w.installed(&["claude"]);
    let first = r.w.task(&t, work::Kind::Implement, None);
    let review = r.w.work().add_task(&t.tl, &t.intent, &work::NewTask {
        blind: true, reviews: Some(first), ..r.w.new_task(&t, work::Kind::Review, "review")
    }).unwrap();
    let (worker, _) = r.w.worker(&t, &model("claude", None));
    r.w.n.set_life(&worker.id, "stopped", false);
    let opening = r.opening();
    let mut peer = r.opened(&opening);
    for (seq, path, body) in [
        (1, format!("/api/intents/{}/agents", t.intent), json!({"name":"author","harness":"claude"})),
        (2, format!("/api/tasks/{review}/assign-new"), json!({"name":"reader","harness":"claude"})),
        (3, format!("/api/agents/{}/resume", worker.id), json!({})),
    ] {
        drop(peer);
        r.disconnected(A);
        let mut head = r.head(seq);
        head["agent"] = json!(t.lead.id);
        head["path"] = json!(path);
        let before = r.all();
        r.send(&head, &body.to_string(), 503);
        assert_eq!(r.all(), before);
        peer = r.opened(&opening);
        let answer = r.send(&head, &body.to_string(), 200);
        assert!(!answer["recorded"].is_null(), "{path}: {answer}");
    }
}

/// After W7 commits but before unbinding, a queued order can still find the
/// old connection. A deadline, like a launch, must not be handed to it.
#[test]
fn removal_blocks_redispatch_before_unbinding() {
    use crate::agents::{MachineOrder, reads::Machines};
    let r = Rig::new();
    let team = r.moved("on b");
    let mut peer = r.open_b();
    let send = || r.server.order_on(&mid(B),MachineOrder::Deadline { agent: team.lead.id.clone(), generation: 1 });
    send();
    assert!(matches!(reply(&mut peer),Message::Text(t) if t.contains("Deadline")));
    crate::agents::remove_machine(r.w.n.b,&r.w.user,&r.w.n.me,&mid(B)).unwrap();
    send();
    peer.get_ref().set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    match uninterrupted(&mut peer) {
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(),std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {}
        Ok(Message::Ping(_)) => {}
        other => panic!("order sent after removal: {other:?}"),
    }
    r.server.removed(&mid(B));
}

/// A pass picked B before W7. Run each reaction after the commit, while
/// the link is still bound, and compare with the same pass on active B.
#[test]
fn removal_leaves_a_stale_pass_nothing_to_write() {
    fn checked<K>(each: access::Each<K>) {
        for (_, result) in each { result.unwrap(); }
    }

    for removed in [false, true] {
        let r = Rig::new();
        let w = &r.w;
        let db = w.n.raw();
        let _peer = r.open_b();
        let run = r.moved("run");
        let (idle, _) = w.worker(&run, &model("claude", None));
        db.execute("UPDATE agent SET machine_id=?1 WHERE id=?2", [B, idle.id.as_str()]).unwrap();
        let gate = w.task(&run, work::Kind::Gate, None);
        db.execute("UPDATE agent SET state='idle',state_since='2020-01-01T00:00:00.000Z' WHERE machine_id=?1", [B]).unwrap();
        let dead = r.moved("dead");
        db.execute("UPDATE agent SET state='stopped' WHERE id=?1", [dead.lead.id.as_str()]).unwrap();
        let fresh = w.intent("fresh");
        let on_b = projects::Here { me: mid(B) };
        w.work().delegate(&w.mc, &fresh, &on_b.me, None, None).unwrap();
        let ag = crate::agents::Agents { here: &on_b, ..r._open.parts().agents };
        let ids = [run.lead.id, idle.id, dead.lead.id.clone()];
        if removed { crate::agents::remove_machine(w.n.b, &w.user, &w.n.me, &on_b.me).unwrap(); }
        assert!(r.server.bound(&on_b.me).is_some());

        // This separate connection sees commits by the service to any table.
        let version = || db.query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0)).unwrap();
        let before = version();
        checked(ag.work.start_teams(&on_b.me).unwrap());
        if !removed {
            assert_ne!(version(), before);
            let team = w.n.b.read(|v| work::team(w.n.b, v, &fresh, &on_b.me)).unwrap().unwrap();
            assert_eq!(team.state, work::TeamState::Starting);
        }
        checked(ag.work.stop_teams(&on_b.me).unwrap());
        checked(ag.close_for_stopped(&ids).unwrap());
        checked(ag.close_finished_teamleads(&ids).unwrap());
        checked(ag.recover().unwrap().0);
        checked(ag.start_managers().unwrap());
        checked(ag.stop_managers().unwrap());
        checked(ag.work.make_gates_wait(&on_b.me).unwrap());
        checked(ag.remind(crate::ids::now()).unwrap().each);

        let task = r.rows(&format!("SELECT state,card_message_id IS NOT NULL FROM task WHERE id='{gate}'"));
        if removed {
            assert_eq!(task, [[text("todo"), Cell::Integer(0)]]);
            assert_eq!(version(), before, "a stale pass wrote after removal");
        } else {
            assert_eq!(w.n.row_of(&dead.lead.id).generation, 2);
            assert_eq!(task, [[text("waiting"), Cell::Integer(1)]]);
        }
        let (status, side) = r.ask_page("GET", &format!("/api/projects/{}/sidebar", w.project));
        assert_eq!(status, 200, "{side}");
        let item = side["items"].as_array().unwrap().iter().find(|i| i["id"] == run.intent.as_str()).unwrap();
        // The gate's row, or, on a removed machine, the intent's own: it is the user's to
        // supersede (page.md 10).
        let word = if removed { "machine_removed" } else { "needs_you" };
        assert_eq!(item["shown"]["word"], word);
        assert_eq!(item["needs"], 1);
    }
}
