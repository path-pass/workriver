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
        projects::edit_project(r.w.n.b, &r.w.user, &r.w.project, &projects::ProjectEdit { manager: Some(model), ..Default::default() })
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

/// A suggestion of the rules that the machine the manager left still keeps comes after the
/// manager's next one: it is refused, and the next one stands.
#[test]
fn a_kept_suggestion_of_the_rules_does_not_push_a_newer_one_aside() {
    let pair = Pair::new();
    let r = &pair.r;
    let suggest = |mut head: Value, after: i64, text: &str| {
        head["path"] = json!(format!("/api/projects/{}/rules/propose", r.w.project));
        r.send(&head, &json!({"audience":"leads","after":after,"text":text,"why":"it helps"}).to_string(), 200)
    };
    assert!(suggest(r.head(1), 0, "the first")["recorded"].is_object());
    let mut kept = r.head(2);
    kept["kept"] = json!(true);
    r.life("closed", true);
    pair.to(B);
    pair.start(B, 2);
    r.life("running", false);
    let mut there = r.head(1);
    (there["machine"], there["table"], there["generation"]) = (json!(B), json!(pair.table), json!(2));
    assert!(suggest(there, 1, "from the new machine")["recorded"].is_object());
    let refused = suggest(kept, 1, "from the machine it left");
    assert!(refused["refused"].as_str().unwrap().contains("is number 2, not 1"), "{refused}");
    assert_eq!(r.rows("SELECT text FROM project_rules WHERE state='proposed'"), [[Cell::Text("from the new machine".into())]]);
    // The manager is told, as of any kept command that was refused.
    assert_eq!(r.rows("SELECT count(*) FROM message WHERE text LIKE '%Check command 2 on here.%'"), [[Cell::Integer(1)]]);
}

/// Suggested schedules that the machine the manager left still keeps come after the manager's next
/// ones: each takes the place of the one it names alone, and that only while it waits.
#[test]
fn a_kept_suggested_schedule_takes_nothing_newer_away() {
    let pair = Pair::new();
    let r = &pair.r;
    let suggest = |mut head: Value, text: &str, replaces: Option<&str>| {
        head["path"] = json!(format!("/api/projects/{}/schedules/propose", r.w.project));
        r.send(&head, &json!({"text":text,"rule":{"kind":"every","minutes":60},"why":"it helps","replaces":replaces}).to_string(), 200)
    };
    let first = suggest(r.head(1), "first", None)["recorded"]["id"].as_str().unwrap().to_owned();
    let [mut late, mut alone] = [2, 3].map(|n| r.head(n));
    (late["kept"], alone["kept"]) = (json!(true), json!(true));
    r.life("closed", true);
    pair.to(B);
    pair.start(B, 2);
    r.life("running", false);
    let mut there = r.head(1);
    (there["machine"], there["table"], there["generation"]) = (json!(B), json!(pair.table), json!(2));
    assert!(suggest(there, "from the new machine", Some(&first))["recorded"].is_object());
    let refused = suggest(late, "late, for the first", Some(&first));
    assert!(refused["refused"].as_str().unwrap().contains("is no suggested schedule of this project that waits"), "{refused}");
    assert!(suggest(alone, "late, for none", None)["recorded"].is_object());
    let states = r.rows("SELECT text || ' ' || state FROM schedule ORDER BY created_at, id");
    assert_eq!(states, ["first outdated", "from the new machine proposed", "late, for none proposed"].map(|s| [Cell::Text(s.into())]));
    // The manager is told, as of any kept command that was refused.
    assert_eq!(r.rows("SELECT count(*) FROM message WHERE text LIKE '%Check command 2 on here.%'"), [[Cell::Integer(1)]]);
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
    let edit = projects::ProjectEdit { manager: Some(projects::Model { harness: "codex".into(), model: None }), ..Default::default() };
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

// --- W13 --reopen on another machine: what is true of a manager's move is true of a teamlead's ---

impl Pair {
    /// A team here that finished, its teamlead `life`, and its intent reopened on B over the
    /// page's route. No pass has run since: the teamlead is B's and has not started there.
    fn taken(&self, life: &str) -> node::world::Team {
        let r = &self.r;
        let h = agents::Detected { harness: "codex".into(), path: "/bin/echo".into(), version: None, models: None };
        agents::record_harnesses(r.w.n.b, &mid(B), &[h]).unwrap();
        let t = r.w.team("goes to b");
        let _ = r.w.work().finish_team(&t.tl, &t.intent, "the first round").unwrap();
        r.w.n.set_life(&t.lead.id, life, false);
        self.reopen(&t, B);
        t
    }

    fn reopen(&self, t: &node::world::Team, machine: &str) {
        let body = json!({"reopen":{"machine":machine}}).to_string();
        let (status, answer) = self.r.ask_with("POST", &format!("/api/intents/{}/start-again", t.intent), &body);
        assert_eq!(status, 200, "{answer}");
        assert_eq!(self.r.w.n.row_of(&t.lead.id).machine, Some(mid(machine)));
    }

    fn pass_on(&self, machine: &str) { self.r.w.pass_on(&projects::Here { me: mid(machine) }) }

    /// What the page says of the intent of `t`: its word and acts in the sidebar, its row under
    /// "Needs you", and its teamlead's situation with whether it can be started again.
    fn said(&self, t: &node::world::Team) -> (Value, Value, Value, Value) {
        let get = |path: String| { let (code, v) = self.r.ask_page("GET", &path); assert_eq!(code, 200, "{path}: {v}"); v };
        let of = |items: &Value, id: &str| items.as_array().unwrap().iter().find(|i| i[id] == t.intent.as_str()).cloned().unwrap_or_default();
        let side = of(&get(format!("/api/projects/{}/sidebar", self.r.w.project))["items"], "id");
        let need = of(&get("/api/needs".into())["leads"], "intent");
        let agent = get(format!("/api/agents/{}", t.lead.id))["agent"].clone();
        (side["shown"].clone(), side["acts"].clone(), need["shown"].clone(), json!([agent["situation"]["row"], agent["start_again"], agent["removed_machine"]]))
    }
}

/// X3 reads the team again in its own unit: a pass that saw it finished closes nobody once the
/// intent is open again.
#[test]
fn a_teamlead_the_pass_saw_finished_is_not_closed_after_a_reopening() {
    for reopened in [true, false] {
        let r = Rig::new();
        let t = r.w.team("goes on");
        let _ = r.w.work().finish_team(&t.tl, &t.intent, "the first round").unwrap();
        r.w.n.raw().execute("DELETE FROM delivery WHERE agent_id=?1", [t.lead.id.as_str()]).unwrap();
        if reopened { r.w.work().reopen(&r.w.user, &t.intent, None).unwrap(); }
        for (_, closed) in r._open.parts().agents.close_finished_teamleads(std::slice::from_ref(&t.lead.id)).unwrap() { closed.unwrap(); }
        assert_eq!(r.rows(&format!("SELECT count(*) FROM delivery WHERE agent_id='{}' AND kind='close'", t.lead.id)), [[Cell::Integer(i64::from(!reopened))]]);
    }
}

/// Its first start stays the old machine's: that machine's output, commands and late reports of
/// it are taken as before, and the new machine has the next start, with no conversation.
#[test]
fn a_moved_teamlead_starts_there_and_its_past_stays_the_old_machines() {
    let pair = Pair::new();
    let r = &pair.r;
    let t = pair.taken("closed");
    let id = &t.lead.id;
    let file = |m: &str| if m == A { "a" } else { "b" }.repeat(32);
    let at = |m: &str, g: u32, status: u16| { pair.output(m, json!({"agent":id,"generation":g,"file":file(m)}), status); };
    at(A, 1, 200);
    at(B, 1, 401);
    pair.pass_on(A);
    assert_eq!(r.w.n.row_of(id).generation, 1);
    pair.pass_on(B);
    let row = r.w.n.row_of(id);
    assert_eq!((row.machine.clone(), row.generation, row.state, row.session.clone()), (Some(mid(B)), 2, AgentState::Starting, None));
    for (m, g, status) in [(A, 1, 200), (B, 1, 401), (A, 2, 401), (B, 2, 200)] { at(m, g, status); }
    // The report of the first start, late.
    let start = json!({"Start":{"agent":id,"generation":1,"result":{"Ok":1},"before":agents::CloseOutcome::default(),"left":{"Ok":null}}});
    assert!(r.sent("outcome", B, &pair.table, &start).starts_with("HTTP/1.1 401"));
    assert!(r.sent("outcome", A, &r.table, &start).starts_with("HTTP/1.1 200"));
    assert_eq!(r.w.n.row_of(id), row);
    // A command it gave there and the machine kept is still the teamlead's.
    let mut kept = r.head(1);
    kept["agent"] = json!(id);
    kept["kept"] = json!(true);
    let said = r.send(&kept, &json!({"place":format!("intent:{}", t.intent),"to":"manager","text":"late"}).to_string(), 200);
    assert!(said["recorded"].is_string(), "{said}");
}

/// Stopped on the old machine, it is known dead there, and the new one has nothing of it to
/// sweep: a close before its start there is over at once, the user's own or that of an
/// abandoned intent.
#[test]
fn a_close_before_a_moved_teamlead_starts_needs_no_sweep() {
    for how in ["close", "abandon"] {
        let pair = Pair::new();
        let r = &pair.r;
        let t = pair.taken("stopped");
        let id = &t.lead.id;
        if how == "close" {
            let (status, answer) = r.ask_with("POST", &format!("/api/agents/{id}/close"), r#"{"generation":1}"#);
            assert_eq!((status, &answer["agent"]["situation"]["row"]), (200, &json!("closed")), "{answer}");
        } else {
            let _ = r.w.work().abandon(&r.w.user, &t.intent, None).unwrap();
            pair.pass_on(A);
            assert_eq!(r.w.n.row_of(id).state, AgentState::Stopped, "it is no longer its team's machine");
            pair.pass_on(B);
        }
        let row = r.w.n.row_of(id);
        assert_eq!((row.state, row.closed_generation, row.close_outcome), (AgentState::Closed, Some(1), None), "{how}");
        let open = r.w.n.b.read(|v| crate::delivery::closes_open(r.w.n.b, v, id)).unwrap();
        assert!(open.is_empty(), "{how}: {open:?}");
        assert_eq!(r.rows(&format!("SELECT count(*) FROM delivery WHERE agent_id='{id}' AND kind='close'")), [[Cell::Integer(1)]], "{how}");
        pair.pass_on(B);
        assert_eq!(r.w.n.row_of(id).generation, 1, "{how}: nothing starts it");
    }
}

/// That close has no outcome, as a removal's has none; only a machine that was removed is said
/// to have been.
#[test]
fn a_moved_teamlead_the_user_closed_is_not_said_to_have_lost_its_machine() {
    let pair = Pair::new();
    let r = &pair.r;
    let t = pair.taken("stopped");
    let id = &t.lead.id;
    assert_eq!(r.ask_with("POST", &format!("/api/agents/{id}/close"), r#"{"generation":1}"#).0, 200);
    let closed = json!({"word":"teamlead_closed","by":{"kind":"user"}});
    let (word, acts, need, agent) = pair.said(&t);
    assert_eq!((&word, &need), (&closed, &closed));
    assert!(acts.as_array().unwrap().contains(&json!("start_again")), "{acts}");
    assert_eq!(agent, json!(["closed", true, null]));
    // The button starts it on the new machine.
    assert_eq!(r.ask_page("POST", &format!("/api/intents/{}/start-again", t.intent)).0, 200);
    pair.pass_on(B);
    let row = r.w.n.row_of(id);
    assert_eq!((row.machine, row.generation, row.state), (Some(mid(B)), 2, AgentState::Starting));

    // Beside it, a machine that is gone.
    r.w.n.set_life(id, "running", false);
    assert_eq!(r.remove(B).0, 200);
    let gone = json!({"word":"machine_removed","started":true});
    let (word, acts, need, agent) = pair.said(&t);
    assert_eq!((&word, &need), (&gone, &gone));
    assert!(!acts.as_array().unwrap().contains(&json!("start_again")), "{acts}");
    assert_eq!(agent, json!(["machine_removed", false, "b"]));
}

/// The machine it finished on was removed: it is opened again on another, and no longer said to
/// have lost its machine.
#[test]
fn a_finished_intent_of_a_removed_machine_is_reopened_on_another() {
    let pair = Pair::new();
    let r = &pair.r;
    let t = pair.taken("closed");
    pair.pass_on(B);
    r.w.n.set_life(&t.lead.id, "running", false);
    let tl = r.w.n.caller_of(&t.lead);
    let _ = crate::work::Work { here: &projects::Here { me: mid(B) }, ..r.w.work() }.finish_team(&tl, &t.intent, "the second round").unwrap();
    assert_eq!(r.remove(B).0, 200);
    let path = format!("/api/intents/{}/start-again", t.intent);
    for body in [json!({"reopen":{}}), json!({"reopen":{"machine":B}})] {
        let (status, no) = r.ask_with("POST", &path, &body.to_string());
        assert_eq!((status, &no["refused"]["code"]), (422, &json!("projects.machine_removed")), "{no}");
    }
    r.w.installed(&["codex"]);
    pair.reopen(&t, A);
    let (word, _, need, agent) = pair.said(&t);
    for said in [&word, &need] { assert_ne!(said["word"], "machine_removed"); }
    assert_ne!(agent[0], "machine_removed");
    assert_eq!(agent[2], Value::Null);
    pair.pass_on(A);
    let row = r.w.n.row_of(&t.lead.id);
    assert_eq!((row.machine, row.generation, row.state, row.session), (Some(mid(A)), 3, AgentState::Starting, None));
}

/// A manager's machine was cut off and kept its command to start a team that had failed; the
/// team was started, finished, and the intent is done before the command comes. It opens nothing.
#[test]
fn a_late_restart_opens_no_done_intent() {
    let r = Rig::new();
    let t = r.w.team("done meanwhile");
    let _ = r.w.work().finish_team(&t.tl, &t.intent, "the first round").unwrap();
    r.w.n.set_life(&t.lead.id, "closed", false);
    r.w.work().done(&r.w.user, &t.intent, None).unwrap();
    let state = || (r.rows(&format!("SELECT state, start_try FROM intent WHERE id='{}'", t.intent)), r.rows(&format!("SELECT count(*) FROM message WHERE intent_id='{}'", t.intent)));
    let before = state();
    let mut late = r.head(1);
    late["kept"] = json!(true);
    late["path"] = json!(format!("/api/intents/{}/start-again", t.intent));
    let answer = r.send(&late, "{}", 200);
    assert!(answer["refused"].as_str().unwrap().contains("not delegated"), "{answer}");
    assert_eq!(state(), before);
    // One that says so is what somebody asked for.
    let mut asked = r.head(2);
    asked["kept"] = json!(true);
    asked["path"] = late["path"].clone();
    let answer = r.send(&asked, r#"{"reopen":{}}"#, 200);
    assert!(answer["refused"].is_null(), "{answer}");
    assert_eq!(state().0[0][0], Cell::Text("delegated".into()));
}

/// The same command, come when the intent was opened again and X1 has not looked yet: it is
/// the restart of a team that works, one more request for the same start. Sent again, the
/// machine is answered as before; only a new one counts.
#[test]
fn a_late_restart_after_a_reopening_adds_no_second_start() {
    let r = Rig::new();
    let t = r.w.team("goes on");
    let _ = r.w.work().finish_team(&t.tl, &t.intent, "the first round").unwrap();
    r.w.n.set_life(&t.lead.id, "closed", false);
    let kept = |seq: i64| {
        let mut head = r.head(seq);
        head["kept"] = json!(true);
        head["path"] = json!(format!("/api/intents/{}/start-again", t.intent));
        head
    };
    let late = kept(1);
    r.w.work().reopen(&r.w.user, &t.intent, None).unwrap();
    let requests = || r.rows(&format!("SELECT start_try FROM intent WHERE id='{}'", t.intent));
    let answer = r.send(&late, "{}", 200);
    assert!(answer["refused"].is_null(), "{answer}");
    assert_eq!(requests(), [[Cell::Integer(2)]]);
    assert_eq!(r.send(&late, "{}", 200), answer);
    assert_eq!(requests(), [[Cell::Integer(2)]], "sent again, it is the same one");
    let another = r.send(&kept(2), "{}", 200);
    assert!(another["refused"].is_null(), "{another}");
    assert_eq!(requests(), [[Cell::Integer(3)]]);
    assert_eq!(r.w.n.row_of(&t.lead.id).generation, 1, "X1 has not looked");
    for _ in 0..2 {
        r.w.pass();
        assert_eq!(r.w.n.teamleads(&t.intent), [(t.lead.id.clone(), 2, crate::work::Life::Starting)]);
    }
    let told = r.rows(&format!("SELECT count(*) FROM message WHERE intent_id='{}' AND text LIKE 'This intent is open again%'", t.intent));
    assert_eq!(told, [[Cell::Integer(1)]]);
}
