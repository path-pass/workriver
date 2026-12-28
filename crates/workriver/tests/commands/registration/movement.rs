// W2a over the data service's user router, with both real bindings. The
// consumer does not run until the test takes the next claim explicitly.
use super::*;
use crate::agents::{self, AgentState};
use crate::store::rusqlite::types::Value as Cell;

struct Pair {
    r: Rig,
    _here: Peer,
    _there: Peer,
    table: String,
}

impl Pair {
    fn new() -> Self {
        let r = Rig::unbound();
        let mut opening = r.opening();
        opening["data"] = json!(r.w.n.data);
        let here = r.opened(&opening);
        let table = new_id();
        opening["machine"] = json!(B);
        opening["command_table"] = json!(table);
        opening["data"] = json!(r.w.n.dir.path().join("b"));
        let there = r.opened(&opening);
        r.w.installed(&["claude"]);
        install(&r);
        Self { r, _here: here, _there: there, table }
    }

    fn to(&self, target: &str) {
        let (status, result) = self.r.change(target);
        assert_eq!(status, 200, "{result}");
        let a = self.r.manager();
        assert_eq!(a.machine, Some(mid(target)));
        assert!(a.session.is_none());
    }

    fn start(&self, machine: &str, generation: u32) {
        self.r.again();
        self.r.pass(machine);
        let a = self.r.manager();
        assert_eq!((a.machine, a.generation, a.state), (Some(mid(machine)), generation, AgentState::Starting));
        assert!(a.session.is_none());
    }

    fn output(&self, machine: &str, body: Value, status: u16) -> String {
        let table = if machine == A { &self.r.table } else { &self.table };
        let answer = self.r.sent("output", machine, table, &body);
        assert!(answer.starts_with(&format!("HTTP/1.1 {status} ")), "{machine} {body}: {answer}");
        answer.split_once("\r\n\r\n").unwrap().1.to_string()
    }

    fn history(&self, owners: &[&str]) {
        for (i, &owner) in owners.iter().enumerate() {
            let g = i + 1;
            for machine in [A, B] {
                let file = if machine == A { "a" } else { "b" }.repeat(32);
                let agent = &self.r.w.manager.id;
                let right = owner == machine;
                self.output(machine, json!({"agent":agent,"generation":g,"file":file}), if right { 200 } else { 401 });
                let compared = self.output(machine, json!({"compare":[[agent,file,g,0]]}), 200);
                assert_eq!(compared.contains("[0,401]"), !right, "{machine} g={g} {compared}");
            }
        }
    }
}

fn install(r: &Rig) {
    let h = agents::Detected { harness: "claude".into(), path: "/bin/echo".into(), version: None, models: None };
    agents::record_harnesses(r.w.n.b, &mid(B), &[h]).unwrap();
}

impl Rig {
    fn manager(&self) -> agents::Agent {
        self.w.n.row_of(&self.w.manager.id)
    }

    fn life(&self, state: &str, human: bool) {
        let mut a = self.manager();
        a.session = Some("old-conversation".into());
        self.w.n.put_row(&a);
        self.w.n.set_life(&a.id, state, human);
    }

    fn change(&self, machine: &str) -> (u16, Value) {
        let token = node::fixture_user(self.w.n.b).unwrap();
        self.change_as(machine, token.expose())
    }

    fn change_as(&self, machine: &str, token: &str) -> (u16, Value) {
        use axum::body::{Body, to_bytes};
        use hyper::service::Service;
        use hyper_util::service::TowerToHyperService;
        self.rt.block_on(async {
            let router = http::data_router(self.entry.clone(), self.server.clone());
            let req = axum::http::Request::post(format!("/api/projects/{}/manager-machine", self.w.project))
                .header("host", "localhost")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(json!({"machine":machine}).to_string()))
                .unwrap();
            let res = TowerToHyperService::new(router).call(req).await.unwrap();
            let status = res.status().as_u16();
            let body = to_bytes(res.into_body(), 100_000).await.unwrap();
            (status, if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() })
        })
    }

    fn refuse_move(&self, target: &str, code: &str) {
        let before = self.all();
        let (status, reply) = self.change(target);
        assert_eq!((status, &reply["refused"]["code"]), (422, &json!(code)), "{reply}");
        assert_eq!(self.all(), before);
    }

    fn pass(&self, machine: &str) {
        let here = projects::Here { me: mid(machine) };
        let ag = agents::Agents { here: &here, ..self._open.parts().agents };
        for (_, result) in ag.recover().unwrap().0 {
            result.unwrap();
        }
        for (_, result) in ag.start_managers().unwrap() {
            result.unwrap();
        }
    }

    fn again(&self) {
        let (status, answer) = self.ask_page("POST", &format!("/api/projects/{}/start-again", self.w.project));
        assert_eq!(status, 200, "{answer}");
    }

    fn moves(&self) -> Vec<(u32, String)> {
        let db = self.w.n.raw();
        let mut q =
            db.prepare("SELECT next_generation,old_machine_id FROM manager_move WHERE agent_id=?1 ORDER BY next_generation").unwrap();
        q.query_map([self.w.manager.id.as_str()], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect()
    }
}

#[test]
fn move_manager() {
    let pair = Pair::new();
    let r = &pair.r;
    let id = &r.w.manager.id;
    r.life("closed", true);
    r.refuse_move(A, "projects.manager_same_machine");
    r.refuse_move(node::C, "projects.machine_not_registered");
    let old = r.w.n.agent_token(&r.w.manager);
    let before = r.manager();
    assert!(before.session.is_some());
    assert_eq!(r.change_as(B, &old).0, 401);
    assert_eq!(r.manager(), before);

    // A failure at the end rolls the machine, session and history back too.
    let db = r.w.n.raw();
    db.execute_batch("CREATE TRIGGER full BEFORE UPDATE OF ended_at ON token BEGIN SELECT RAISE(ABORT,'full'); END").unwrap();
    assert!(r.change(B).0 >= 500);
    assert_eq!(r.manager(), before);
    assert!(r.moves().is_empty());
    db.execute_batch("DROP TRIGGER full").unwrap();
    pair.to(B);
    assert_eq!(r.manager(), agents::Agent { session: None, machine: Some(mid(B)), ..before });
    assert_eq!(r.rows(&format!("SELECT count(*) FROM token WHERE agent_id='{id}' AND ended_at IS NULL")), [[Cell::Integer(0)]]);
    r.pass(A);
    r.pass(B);
    assert_eq!(r.manager().state, AgentState::Closed);
    pair.start(B, 2);
    r.refuse_move(A, "projects.manager_not_ended");
}

#[test]
fn move_manager_refusals() {
    let r = Rig::new();
    r.life("running", false);
    r.refuse_move(B, "projects.manager_not_ended");
    r.life("lost", false);
    r.refuse_move(B, "projects.manager_lost");
    r.life("stopped", false);
    r.w.n.b.write(|u| agents::close_by_user(r.w.n.b, u, crate::ids::ThingId::new(), &r.w.manager.id, 1)).unwrap();
    r.refuse_move(B, "projects.manager_closing");
    r.life("closed", true);
    r.refuse_move(B, "machine.not_connected");
    let mut opening = r.opening();
    opening["machine"] = json!(B);
    opening["command_table"] = json!(new_id());
    let peer = r.opened(&opening);
    install(&r);
    agents::remove_harness(r.w.n.b, &r.w.user, &mid(B), "claude").unwrap();
    r.refuse_move(B, "projects.manager_missing");
    install(&r);
    drop(peer);
    r.disconnected(B);
    r.refuse_move(B, "machine.cut_off");
    assert_eq!(r.remove(B).0, 200);
    r.refuse_move(B, "projects.machine_removed");
    r.w.n.raw().execute("UPDATE project SET state='archived' WHERE id=?1", [r.w.project.as_str()]).unwrap();
    r.refuse_move(B, "projects.archived");
}

#[test]
fn move_manager_and_restart_follow_commit_order() {
    for claimed in [false, true] {
        let pair = Pair::new();
        let r = &pair.r;
        r.life("closed", true);
        r.again();
        if claimed {
            r.pass(A);
            r.refuse_move(B, "projects.manager_not_ended");
            assert_eq!(r.manager().machine, Some(mid(A)));
        } else {
            pair.to(B);
            r.pass(A);
            assert_eq!(r.manager().generation, 1);
            r.pass(B);
            assert_eq!(r.manager().machine, Some(mid(B)));
        }
        assert_eq!((r.manager().state, r.manager().generation), (AgentState::Starting, 2));
    }
}

#[test]
fn move_manager_preserves_recovery_and_user_starts() {
    for state in ["stopped", "closed", "failed", "removed"] {
        let pair = Pair::new();
        let r = &pair.r;
        if state == "removed" {
            r.life("closed", true);
            pair.to(B);
            pair.start(B, 2);
            r.life("running", false);
            assert_eq!(r.remove(B).0, 200);
            pair.to(A);
            r.pass(A);
            assert_eq!((r.manager().state, r.manager().generation), (AgentState::Closed, 2));
            pair.start(A, 3);
            continue;
        }
        r.life(if state == "failed" { "stopped" } else { state }, false);
        if state == "failed" {
            let mut a = r.manager();
            a.launch_try = Some(0);
            a.start_error = Some("failed".into());
            r.w.n.put_row(&a);
        }
        pair.to(B);
        assert_eq!(r.manager().generation, 1);
        r.pass(B);
        if state == "failed" {
            assert_eq!(r.manager().generation, 1);
            pair.start(B, 2);
        }
        let m = r.manager();
        assert_eq!((m.generation, m.state), (2, AgentState::Starting));
        assert_eq!(m.start.unwrap().dir, projects::manager_dir(&r.w.n.dir.path().join("b"), &r.w.project).display().to_string());
    }
}

#[test]
fn move_manager_running_elsewhere_cannot_be_restarted() {
    let r = Rig::new();
    r.w.n.raw().execute("UPDATE agent SET machine_id=?1 WHERE id=?2", [B, r.w.manager.id.as_str()]).unwrap();
    let (_, agent) = r.ask_page("GET", &format!("/api/agents/{}", r.w.manager.id));
    let (code, answer) = r.ask_page("POST", &format!("/api/projects/{}/start-again", r.w.project));
    assert_eq!((code, &agent["agent"]["start_again"]), (422, &json!(false)), "{answer}");
    assert_eq!(answer["refused"]["code"], "projects.manager_not_ended");
}

#[test]
fn move_manager_recovers_with_the_present_programme() {
    for old_present in [true, false] {
        let pair = Pair::new();
        let r = &pair.r;
        r.life("stopped", false);
        let h = agents::Detected { harness: "codex".into(), path: "/bin/echo".into(), version: None, models: None };
        agents::record_harnesses(r.w.n.b, &mid(B), &[h]).unwrap();
        if !old_present {
            agents::remove_harness(r.w.n.b, &r.w.user, &mid(B), "claude").unwrap();
        }
        let model = projects::Model { harness: "codex".into(), model: Some("new".into()) };
        projects::edit_project(r.w.n.b, &r.w.user, &r.w.project, &projects::ProjectEdit { title: None, manager: Some(model), lead: None })
            .unwrap();
        pair.to(B);
        r.pass(B);
        let start = r.manager().start.unwrap();
        assert_eq!((start.harness.as_str(), start.model.as_deref()), ("codex", Some("new")));
    }
}

#[test]
fn move_manager_does_not_repeat_a_start_absorbed_by_removal() {
    let pair = Pair::new();
    let r = &pair.r;
    r.life("closed", true);
    pair.to(B);
    pair.start(B, 2);
    r.life("closed", false);
    r.again();
    assert_eq!(r.remove(B).0, 200);
    pair.to(A);
    let (_, agent) = r.ask_page("GET", &format!("/api/agents/{}", r.w.manager.id));
    assert_eq!(agent["agent"]["move_automatic"], false);
    r.pass(A);
    assert_eq!(r.manager().state, AgentState::Closed);
    pair.start(A, 3);
}

/// A prefix can arrive before the move and the final piece after it.
/// Using only the present machine would take both starts from B.
#[test]
fn move_once() {
    let pair = Pair::new();
    let r = &pair.r;
    let id = &r.w.manager.id;
    let t = r.w.team("next");
    let file = "a".repeat(32);
    let event =
        |part: u32, body: &str| json!({"Event":{"seq":1,"part":part,"generation":1,"turn":1,"kind":"delta","at":"then","body":body}});
    let piece = json!({"agent":id,"file":file,"generation":1,"page":{"Piece":{"after":0,"offset":0,"row":event(1,"{")}}});
    let finish = json!({"agent":id,"file":file,"generation":1,"page":{"Rows":{"after":0,"offset":1,"through":1,"rows":[event(2,"}")]}}});
    let source = json!({"agent":id,"generation":1,"file":file,"stopped":"source"});
    assert!(pair.output(A, piece.clone(), 200).contains("\"parts\":1"));
    let first = r.head(1);
    let original = r.send(&first, &r.post(), 200);
    assert!(original["recorded"].is_string());
    r.life("closed", true);
    pair.to(B);
    assert_eq!(r.moves(), [(2, A.to_string())]);
    pair.history(&[A]);
    pair.start(B, 2);
    r.life("running", false);
    pair.history(&[A, B]);
    for request in [piece, finish.clone(), source.clone(), json!({"agent":id,"generation":1,"stopped":"source"})] {
        pair.output(B, request, 401);
    }
    pair.output(A, source, 200);
    assert!(pair.output(A, finish, 200).contains("\"seq\":1"));
    pair.output(A, json!({"agent":id,"generation":2,"file":file}), 401);
    pair.output(B, json!({"agent":id,"generation":3,"file":file}), 401);
    // Neither a different table nor the present owner can take A's receipt.
    assert_eq!(r.send(&first, &r.post(), 200), original);
    assert_eq!(r.state(), (1, 1, 1));
    let mut bad = first.clone();
    bad["machine"] = json!(B);
    bad["table"] = json!(pair.table);
    r.send(&bad, &r.post(), 401);
    let mut next = r.head(2);
    next["generation"] = json!(2);
    r.send(&next, &r.post(), 401);
    let mut second = r.head(1);
    second["machine"] = json!(B);
    second["table"] = json!(pair.table);
    second["generation"] = json!(2);
    assert!(r.send(&second, &r.post(), 200)["recorded"].is_string());

    // An old command uses the author's present rights. The table advances
    // even for a refusal, which names the machine where the receipt lives.
    let mut prior = r.head(2);
    prior["kept"] = json!(true);
    assert!(r.send(&prior, &r.post(), 200)["recorded"].is_string());
    r.life("closed", true);
    let mut closed = r.head(3);
    closed["kept"] = json!(true);
    let refused = r.send(&closed, &r.post(), 200);
    assert!(refused["refused"].as_str().unwrap().contains("closed"), "{refused}");
    assert_eq!(r.send(&closed, &r.post(), 200), refused);
    assert_eq!(r.rows("SELECT count(*) FROM message WHERE text LIKE '%Check command 3 on here.%'"), [[Cell::Integer(1)]]);
    let mut other = r.head(4);
    other["agent"] = json!(t.lead.id);
    assert!(
        r.send(&other, &json!({"place":format!("intent:{}",t.intent),"to":"teamlead","text":"next"}).to_string(), 200)["recorded"]
            .is_string()
    );
}

/// Replacing a boundary would give A's first start to B. Counting
/// processes instead of claims would forget B's failed second start.
#[test]
fn move_without_start() {
    for claim in [false, true] {
        let pair = Pair::new();
        let r = &pair.r;
        r.life("closed", true);
        pair.to(B);
        if claim {
            pair.start(B, 2);
            let mut a = r.manager();
            a.state = AgentState::Stopped;
            a.start_error = Some("launch failed".into());
            r.w.n.put_row(&a);
        }
        pair.to(A);
        r.pass(A);
        if claim {
            assert_eq!(r.moves(), [(2, A.to_string()), (3, B.to_string())]);
            assert_eq!(r.manager().state, AgentState::Stopped);
            pair.history(&[A, B]);
        } else {
            assert_eq!(r.moves(), [(2, A.to_string())]);
            assert_eq!(r.manager().state, AgentState::Closed);
            pair.history(&[A]);
        }
    }
}

/// A lookup by the last move would give generation one to B.
#[test]
fn move_back() {
    let pair = Pair::new();
    let r = &pair.r;
    let group = r.w.team("keep");
    let task = r.w.task(&group, work::Kind::Implement, None);
    let message = r.send(&r.head(1), &r.post(), 200)["recorded"].as_str().unwrap().to_string();
    let original = r.manager().id;
    r.life("closed", true);
    pair.to(B);
    pair.start(B, 2);
    r.life("closed", true);
    pair.to(A);
    pair.start(A, 3);
    assert_eq!(r.manager().id, original);
    assert_eq!(r.moves(), [(2, A.to_string()), (3, B.to_string())]);
    pair.history(&[A, B, A]);
    assert_eq!(r.rows(&format!("SELECT count(*) FROM task WHERE id='{task}'")), [[Cell::Integer(1)]]);
    assert_eq!(r.rows(&format!("SELECT count(*) FROM message WHERE id='{message}'")), [[Cell::Integer(1)]]);
}

#[test]
fn move_once_rejects_late_reports_for_another_owner() {
    let pair = Pair::new();
    let r = &pair.r;
    let id = &r.w.manager.id;
    r.life("closed", true);
    pair.to(B);
    let close = r.rows(&format!("SELECT thing_id FROM delivery WHERE agent_id='{id}' AND kind='close'"));
    let Cell::Text(thing) = &close[0][0] else { panic!() };
    pair.start(B, 2);
    let before = r.manager();
    let sweep = |action: String| {
        json!({"Sweep":agents::Swept {
            action:agents::ActionId(action),of:None,outcome:vec![],incomplete:vec![],superseded:false,failed:Some("failed".into())
        }})
    };
    let refused = |m: &str, body: Value| {
        let ans = r.sent("outcome", m, if m == A { &r.table } else { &pair.table }, &body);
        assert!(ans.starts_with("HTTP/1.1 401"), "{m} {body}: {ans}");
    };
    refused(B, sweep(format!("close:{thing}")));
    for (m, g) in [(B, 1), (A, 2), (A, 3), (B, 3)] {
        refused(m, json!({"End":{"agent":id,"generation":g,"result":"NoChild","not_started":true}}));
        refused(m, sweep(agents::ActionId::launch(id, g).0));
        if (m, g) != (B, 3) {
            refused(
                m,
                json!({"Start":{"agent":id,"generation":g,"result":{"Ok":1},"before":agents::CloseOutcome::default(),"left":{"Ok":null}}}),
            );
        }
    }
    assert_eq!(r.manager(), before);
    assert!(access::older(r.w.n.b).is_none());
}

#[test]
fn move_once_only_the_present_machine_can_prove_data_behind() {
    let pair = Pair::new();
    let r = &pair.r;
    let id = &r.w.manager.id;
    r.life("closed", true);
    pair.to(B);
    pair.start(B, 2);
    drop(pair._here);
    r.disconnected(A);
    let mut opening = r.opening();
    for g in [2, 3] {
        opening["acted"] = json!([[id, g]]);
        r.rejected(A, &opening);
        assert!(access::older(r.w.n.b).is_none());
    }
    opening["acted"] = json!([[id, 1]]);
    let _here = r.opened(&opening);
    assert!(access::older(r.w.n.b).is_none());
    let before = r.manager();
    let start =
        |g| json!({"Start":{"agent":id,"generation":g,"result":{"Ok":1},"before":agents::CloseOutcome::default(),"left":{"Ok":null}}});
    assert!(r.sent("outcome", A, &r.table, &start(1)).starts_with("HTTP/1.1 200"));
    assert_eq!(r.manager(), before);
    assert!(r.sent("outcome", B, &pair.table, &start(3)).starts_with("HTTP/1.1 503"));
    assert!(access::older(r.w.n.b).is_some());
}

fn stopped_on_target(pair: &Pair) {
    let r = &pair.r;
    r.life("stopped", false);
    let mut a = r.manager();
    a.start_error = Some("failed on the old machine".into());
    a.launch_try = Some(0);
    r.w.n.put_row(&a);
    pair.to(B);
}

fn no_sweep(r: &Rig) {
    let a = r.manager();
    assert_eq!(a.state, AgentState::Closed);
    assert_eq!(a.closed_generation, Some(1));
    assert_eq!(a.close_outcome, None);
    let pending = r.w.n.b.read(|v| crate::delivery::closes_open(r.w.n.b, v, &a.id)).unwrap();
    assert!(pending.is_empty());
    assert_eq!(r.rows(&format!("SELECT count(*) FROM delivery WHERE agent_id='{}' AND kind='close'", a.id)), [[Cell::Integer(1)]]);
}

#[test]
fn move_manager_close_after_move_needs_no_sweep() {
    let pair = Pair::new();
    let r = &pair.r;
    stopped_on_target(&pair);
    let path = format!("/api/agents/{}", r.w.manager.id);
    let (_, before) = r.ask_page("GET", &path);
    let (status, result) = r.ask_with("POST", &format!("{path}/close"), r#"{"generation":1}"#);
    assert_eq!(status, 200, "{result}");
    no_sweep(r);
    assert_eq!(before["agent"]["stopped_on"], "here");
    assert_eq!(result["agent"]["situation"]["row"], "closed");
    r.pass(B);
    assert_eq!(r.manager().generation, 1);
    pair.start(B, 2);
}

#[test]
fn move_manager_close_after_move_takes_up_the_pending_start() {
    let pair = Pair::new();
    let r = &pair.r;
    stopped_on_target(&pair);
    r.again();
    let path = format!("/api/agents/{}/close", r.w.manager.id);
    let (status, result) = r.ask_with("POST", &path, r#"{"generation":1}"#);
    assert_eq!(status, 200, "{result}");
    no_sweep(r);
    r.pass(B);
    assert_eq!((r.manager().generation, r.manager().state), (1, AgentState::Closed));
    pair.start(B, 2);
}

#[test]
fn move_manager_archive_after_move_needs_no_sweep() {
    let pair = Pair::new();
    let r = &pair.r;
    stopped_on_target(&pair);
    projects::archive_project(r.w.n.b, &r.w.user, &r.w.project).unwrap();
    let here = projects::Here { me: mid(B) };
    let ag = agents::Agents { here: &here, ..r._open.parts().agents };
    for (_, result) in ag.stop_managers().unwrap() {
        result.unwrap();
    }
    no_sweep(r);
}

#[test]
fn move_manager_ordinary_stop_and_return_still_owe_a_sweep() {
    for back in [false, true] {
        let pair = Pair::new();
        let r = &pair.r;
        if back {
            stopped_on_target(&pair);
            pair.to(A);
        } else {
            r.life("stopped", false);
        }
        let path = format!("/api/agents/{}/close", r.w.manager.id);
        assert_eq!(r.ask_with("POST", &path, r#"{"generation":1}"#).0, 200);
        assert_eq!(r.manager().state, AgentState::Stopped);
        assert_eq!(r.w.n.b.read(|v| crate::delivery::closes_open(r.w.n.b, v, &r.w.manager.id)).unwrap().len(), 1);
        r.refuse_move(B, "projects.manager_closing");
    }
}

/// W2 changes the programme after the user has picked a machine. It must
/// not be possible to submit the stale choice with yesterday's programme.
#[test]
fn move_manager_rechecks_the_saved_programme() {
    let pair = Pair::new();
    let r = &pair.r;
    r.life("closed", true);
    let edit = projects::ProjectEdit { title: None, manager: Some(projects::Model { harness: "codex".into(), model: None }), lead: None };
    projects::edit_project(r.w.n.b, &r.w.user, &r.w.project, &edit).unwrap();
    r.refuse_move(B, "projects.manager_missing");
    let (_, reason) = r.change(B);
    assert_eq!(reason["refused"]["params"]["harness"], "codex");
    assert!(r.moves().is_empty());
    let h = agents::Detected { harness: "codex".into(), path: "/bin/echo".into(), version: None, models: None };
    agents::record_harnesses(r.w.n.b, &mid(B), &[h]).unwrap();
    pair.to(B);
    pair.start(B, 2);
    assert_eq!(r.manager().start.unwrap().harness, "codex");
}

/// No W2a for an agent even with an authenticated live token and a
/// manager otherwise ready to move.
#[test]
fn move_manager_live_agent_cannot_move_a_closed_manager() {
    let pair = Pair::new();
    let r = &pair.r;
    let team = r.w.team("live");
    let caller = r.w.n.agent_token(&team.lead);
    r.life("closed", true);
    let before = r.manager();
    let (status, reason) = r.change_as(B, &caller);
    assert_eq!(status, 403, "{reason}");
    assert_eq!(r.manager(), before);
    assert!(r.moves().is_empty());
}

/// Even a real start owned by B and its original table lose the right
/// to supply output, commands and reports when B is removed.
#[test]
fn move_back_removal_outranks_the_old_start() {
    let pair = Pair::new();
    let r = &pair.r;
    r.life("closed", true);
    pair.to(B);
    pair.start(B, 2);
    r.life("closed", true);
    pair.to(A);
    pair.start(A, 3);
    let id = &r.w.manager.id;
    let before = r.manager();
    let pos = json!({"agent":id,"generation":2,"file":"b".repeat(32)});
    pair.output(B, pos.clone(), 200);
    assert_eq!(r.remove(B).0, 200);
    pair.output(B, pos, 410);
    let mut h = r.head(1);
    h["machine"] = json!(B);
    h["table"] = json!(pair.table);
    h["generation"] = json!(2);
    r.send(&h, &r.post(), 410);
    let end = json!({"End":{"agent":id,"generation":2,"result":"NoChild","not_started":true}});
    assert!(r.sent("outcome", B, &pair.table, &end).starts_with("HTTP/1.1 410"));
    assert_eq!(r.manager(), before);
}

/// What waits for a machine (page.md 7.2) after a move: a recovery it will make by itself, or a
/// start asked for; not a manager that only stopped somewhere else.
#[test]
fn move_manager_waits_for_the_new_machine_only_with_a_start() {
    for (error, waits) in [(None, 1), (Some("failed"), 0)] {
        let pair = Pair::new();
        let r = &pair.r;
        r.life("stopped", false);
        let mut a = r.manager();
        a.launch_try = Some(0);
        a.start_error = error.map(str::to_owned);
        r.w.n.put_row(&a);
        let waiting = || r.w.n.b.read(|v| agents::waiting_on(r.w.n.b, v, &mid(B))).unwrap();
        assert_eq!(waiting(), 0);
        pair.to(B);
        assert_eq!(waiting(), waits, "{error:?}");
        r.again();
        assert_eq!(waiting(), 1);
    }
}
