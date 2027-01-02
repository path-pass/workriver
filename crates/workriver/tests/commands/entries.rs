//! One request at a time on a private store without a consumer. Count actual
//! transactions, including rollbacks. Settlement is a separate write on a
//! refusal or repeat, even when it has no notification to add.
use super::*;
use super::node::world::sha;
use crate::ids::AgentId;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering::Relaxed;

fn id(v: Value) -> String { v.as_str().unwrap().to_owned() }

impl Rig {
    fn command(&self, by: &AgentId, path: &str) -> Value {
        let mut h = self.head(self.state().0 + 1);
        h["path"] = json!(path);
        h["agent"] = json!(by);
        h
    }

    #[track_caller]
    fn twice(&self, h: &Value, body: &str, media: &str, business: usize) -> Value {
        let n = &self.w.n;
        let count = || n.b.writes.load(Relaxed);
        let send = || Self::answer(self.begin_as(h, media, body), h, 200);
        let before = count();
        let a = send();
        let first = count();
        assert_eq!(send(), a, "{h}");
        assert_eq!(count() - first, 1, "repeat needs settlement alone: {h}");
        assert_eq!(first - before, business + usize::from(a.get("refused").is_some()), "{h} -> {a}");
        let (seq, mark, stored) = n.b.read(|v| projects::last_command(n.b, v, &n.me)).unwrap();
        let decision: Value = serde_json::from_str(&stored.unwrap()).unwrap();
        assert_eq!((json!(seq), json!(mark)), (h["seq"].clone(), h["mark"].clone()));
        if let Some(reason) = a.get("refused") {
            assert_eq!(&decision["refused"]["reason"], reason);
        } else {
            assert_eq!(decision, json!({"recorded":a.get("recorded").unwrap()}));
        }
        a
    }

    fn json(&self, by: &AgentId, path: &str, body: Value) -> Value {
        let a = self.twice(&self.command(by, path), &body.to_string(), "application/json", 1);
        a.get("recorded").unwrap_or_else(|| panic!("{path}: {a}")).clone()
    }

    fn one(&self, sql: &str, args: &[&str]) {
        let count: i64 = self.w.n.raw().query_row(sql, crate::store::rusqlite::params_from_iter(args), |r| r.get(0)).unwrap();
        assert_eq!(count, 1, "{sql} {args:?}");
    }
}

// Hold the first copy after its pre-read until the second commits the same number.
#[test]
fn same_number_copies_recheck_the_decision_in_the_write() {
    let r = Rig::new();
    let h = r.command(&r.w.manager.id, &format!("/api/projects/{}/todos", r.w.project));
    let body = r#"{"title":"once"}"#;
    let (ready, reached) = mpsc::channel();
    let (resume, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let first = std::sync::atomic::AtomicBool::new(true);
    r.server.gates.command_test.set(Box::new(move |_, stage, _| {
        if stage == "ready" && first.swap(false, Relaxed) {
            ready.send(()).unwrap();
            wait.lock().unwrap().recv().unwrap();
        }
    })).ok().unwrap();
    let held = r.begin(&h, body);
    reached.recv().unwrap();
    let second = r.send(&h, body, 200);
    let n = &r.w.n;
    let decision = || n.b.read(|v| projects::last_command(n.b, v, &n.me)).unwrap();
    let saved = decision();
    r.one("SELECT count(*) FROM todo WHERE id=?1", &[second["recorded"].as_str().unwrap()]);
    assert_eq!(serde_json::from_str::<Value>(saved.2.as_ref().unwrap()).unwrap(), json!({"recorded":second["recorded"]}));
    resume.send(()).unwrap();
    assert_eq!(Rig::answer(held, &h, 200), second);
    r.one("SELECT count(*) FROM todo", &[]);
    assert_eq!(decision(), saved);
}

#[test]
fn todo_start_and_answer_roll_back_together() {
    let r = Rig::new();
    let w = &r.w;
    let todo = projects::add_todo(w.n.b, &w.mc, &w.project, &projects::NewTodo { title:"start".into(), text:"goal".into(), size:None }).unwrap();
    let path = format!("/api/todos/{todo}/start");
    let h = r.command(&w.manager.id, &path);
    let c = w.n.raw();
    c.execute_batch("CREATE TRIGGER full BEFORE UPDATE OF command_seq ON machine BEGIN SELECT RAISE(ABORT,'full'); END").unwrap();
    r.send(&h, "{}", 503);
    r.one("SELECT count(*) FROM todo WHERE state='open' AND intent_id IS NULL AND NOT EXISTS(SELECT 1 FROM intent)
           AND NOT EXISTS(SELECT 1 FROM message) AND (SELECT max(command_seq) FROM machine)=0", &[]);
    c.execute_batch("DROP TRIGGER full").unwrap();
    let a = r.twice(&h, "{}", "application/json", 1);
    assert!(a["recorded"].is_object(), "{path}: {a}");
    r.one("SELECT count(*) FROM intent", &[]);
}

/// A suggestion of the rules whose answer was lost, given again as a new command.
#[test]
fn a_suggestion_of_the_rules_given_again_makes_no_second_one() {
    let r = Rig::new();
    let path = format!("/api/projects/{}/rules/propose", r.w.project);
    let body = json!({"audience":"leads","after":0,"text":"one","why":"it helps"});
    assert_eq!(r.json(&r.w.manager.id, &path, body.clone())["no"], 1);
    let again = r.twice(&r.command(&r.w.manager.id, &path), &body.to_string(), "application/json", 1);
    assert!(again["refused"].as_str().unwrap().contains("is number 1, not 0"), "{again}");
    r.one("SELECT count(*) FROM project_rules", &[]);
    r.one("SELECT count(*) FROM message", &[]);
}

/// Who may not suggest learns nothing of the rules from a kept command's refusal either.
#[test]
fn a_kept_suggestion_from_another_is_refused_the_same_with_and_without_rules() {
    use projects::Audience::Leads;
    let r = Rig::new();
    let w = &r.w;
    let (b, t) = (w.n.b, w.team("one"));
    let foreign = projects::add_project(b, &w.here, &w.user, &crate::agents::RoleRows(b),
        &projects::NewProject { title:"elsewhere".into(), manager:model("claude", None), lead:model("codex", None) }).unwrap();
    let outside = w.n.put_agent(access::Role::Manager, &foreign, None, &w.n.me, &model("claude", None));
    let (worker, _) = w.worker(&t, &model("codex", None));
    let (blind, root) = r.blind(&t);
    let refusals = || -> Vec<Value> {
        [&t.lead.id, &worker.id, &outside.id, &blind.id].into_iter().flat_map(|by| [(0, "x"), (2, "x"), (2, "one")].map(|(after, text)| {
            let mut h = r.command(by, &format!("/api/projects/{}/rules/propose", w.project));
            h["kept"] = json!(true);
            let a = r.send(&h, &json!({"audience":"leads","after":after,"text":text,"why":"y"}).to_string(), 200);
            assert!(a["refused"].is_string(), "{a}");
            if by == &blind.id {
                assert_eq!(r.notices(h["seq"].as_i64().unwrap(), by.as_str(), Some(&root)), 1);
            }
            a["refused"].clone()
        })).collect()
    };
    let without = refusals();
    projects::save_rules(b, &w.user, &w.project, Leads, 0, "one", &w.work()).unwrap();
    projects::propose_rules(b, &w.mc, &w.project, Leads, 1, "two", "why", &w.work()).unwrap();
    assert_eq!(refusals(), without);
    r.one("SELECT count(*)=2 FROM project_rules", &[]);
}

/// `--ask` and `chat settle` of an agent cut off: applied in their order, also after it was started
/// again; a settling the user's answer came before is refused, and both are once the agent is closed.
#[test]
fn a_kept_question_and_its_settling_are_applied_after_a_restart_and_refused_after_a_close() {
    let r = Rig::new();
    let w = &r.w;
    let m = &w.manager.id;
    let kept = |path: &str, body: Value| {
        let mut h = r.command(m, path);
        h["kept"] = json!(true);
        r.send(&h, &body.to_string(), 200)
    };
    let ask = |title: &str| kept("/api/chat/post", json!({"place":format!("project:{}", w.project),"text":"","ask":{"title":title}}));
    let settle = |card: &str| kept(&format!("/api/questions/{card}/settle"), json!({}));
    let mut row = w.n.row_of(m);
    row.generation += 1;
    w.n.put_row(&row);
    let [one, two] = ["One?", "Two?"].map(|title| id(ask(title)["recorded"].clone()));
    assert_eq!(settle(&one).get("refused"), None);
    let card = crate::ids::MessageId::parse(&two).unwrap();
    let answer = crate::inputs::Post {
        place: workriver_chat::Place::thread(workriver_chat::Channel::Project(w.project.clone()), card),
        to: Some(workriver_chat::Recipient::Agent(m.clone())), text: "yes".into(), draft: Some(crate::ids::DraftId::parse(&two).unwrap()), files: vec![], ask: None,
    };
    crate::inputs::post(w.n.b, w.n.chat, &w.user, &answer).unwrap();
    assert!(settle(&two)["refused"].as_str().unwrap().contains("was answered by the user"));
    r.one("SELECT count(*)=2 FROM question WHERE id=?1 AND state='settled' OR id=?2 AND state='answered'", &[&one, &two]);
    w.n.set_life(m, "closed", true);
    for refused in [ask("Three?"), settle(&two)] {
        assert_eq!(refused["refused"], format!("agent {m} is closed"));
    }
    r.one("SELECT count(*)=2 FROM question", &[]);
}

#[test]
fn delivery_returns_one_set_of_findings() {
    let r = Rig::new();
    let w = &r.w;
    let t = w.team("review");
    let task = w.task(&t, work::Kind::Review, None);
    w.work().start_task(&t.tl, &task).unwrap();
    let result = r.json(&t.lead.id, &format!("/api/tasks/{task}/deliver"),
        json!({"note":"seen","reviewed_sha":sha("abc"),"findings":[{"level":"p1","text":"broken","impact":"i","places":["a"]}]}));
    assert_eq!(result.as_array().unwrap().len(), 1);
    r.one("SELECT count(*) FROM finding", &[]);
    r.one("SELECT count(*) FROM task t JOIN finding f ON f.task_id=t.id JOIN message m ON m.id=t.delivery_message_id
           WHERE f.id=?1 AND t.state='delivered' AND m.author=?2 AND m.text='seen' AND m.thread_root=t.thread_root",
          &[result[0].as_str().unwrap(), t.lead.id.as_str()]);
}

/// Two copies of one delivery with a file: the one that comes to its checks after the other was
/// written is refused there ("not doing"), and answers what was written all the same.
#[test]
fn a_late_copy_of_a_delivery_with_a_file_answers_the_first() {
    let r = Rig::new();
    let w = &r.w;
    let t = w.team("copies");
    let task = w.task(&t, work::Kind::Implement, None);
    w.work().start_task(&t.tl, &task).unwrap();
    let h = r.command(&t.lead.id, &format!("/api/tasks/{task}/deliver"));
    let media = "multipart/form-data; boundary=B";
    let body = "--B\r\nContent-Disposition: form-data; name=\"deliver\"\r\n\r\n{\"note\":\"made\",\"files\":[0]}\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\nabc\r\n--B--\r\n";
    let (ready, reached) = mpsc::channel();
    let (resume, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let first = std::sync::atomic::AtomicBool::new(true);
    r.server.gates.command_test.set(Box::new(move |_, stage, _| {
        if stage == "ready" && first.swap(false, Relaxed) {
            ready.send(()).unwrap();
            wait.lock().unwrap().recv().unwrap();
        }
    })).ok().unwrap();
    let held = r.begin_as(&h, media, body);
    reached.recv().unwrap();
    let second = Rig::answer(r.begin_as(&h, media, body), &h, 200);
    assert_eq!(second["recorded"], json!([]));
    resume.send(()).unwrap();
    assert_eq!(Rig::answer(held, &h, 200), second);
    r.one("SELECT count(*) FROM attachment", &[]);
}

#[test]
fn close_answers_for_that_start_before_execution() {
    let r = Rig::new();
    let w = &r.w;
    let t = w.team("agents");
    let (a, _) = w.worker(&t, &model("claude", None));
    let path = format!("/api/agents/{}/close", a.id);
    let close = json!({"generation":a.generation});
    let h = r.command(&t.lead.id, &path);
    let future = json!({"generation":a.generation+1});
    let refused = r.twice(&h, &future.to_string(), "application/json", 1);
    assert!(refused["refused"].as_str().is_some_and(|why| why.contains("no generation")), "{refused}");
    assert_eq!(r.json(&t.lead.id, &path, close.clone()), "waits");
    r.one("SELECT count(*) FROM delivery WHERE kind='close' AND agent_id=?1 AND generation=?2 AND by=?3 AND state='waiting'",
          &[a.id.as_str(), &a.generation.to_string(), t.lead.id.as_str()]);
    w.n.set_life(&a.id, "closed", false);
    assert_eq!(r.json(&t.lead.id, &path, close), "already_closed");
}

#[test]
fn ordinary_page_writes_keep_their_identity_during_and_after_a_panic() {
    use hyper::service::Service;
    let r = Rig::new();
    let page = hyper_util::service::TowerToHyperService::new(http::data_router(r.entry.clone(), r.server.clone()));
    let user = node::fixture_user(r.w.n.b).unwrap();
    let path = format!("/api/projects/{}/todos", r.w.project);
    let add = |title| {
        let req = axum::extract::Request::post(&path).header("host","localhost")
            .header("authorization", format!("Bearer {}", user.expose()))
            .body(axum::body::Body::from(json!({"title":title}).to_string())).unwrap();
        let reply = r.rt.block_on(page.call(req)).unwrap();
        assert_eq!(reply.status(), 200);
        r.one("SELECT count(*) FROM todo WHERE title=?1 AND added_by='human'", &[title]);
    };
    let (tx, rx) = mpsc::channel();
    let (resume, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    r.server.gates.command_test.set(Box::new(move |_, stage, _| match stage {
        "ready" => { tx.send(()).unwrap(); wait.lock().unwrap().recv().unwrap(); }
        "posted" => panic!("rollback"),
        _ => {}
    })).ok().unwrap();
    let h = r.command(&r.w.manager.id, &path);
    let socket = r.begin(&h, r#"{"title":"rollback"}"#);
    rx.recv().unwrap();
    add("concurrent");
    resume.send(()).unwrap();
    let a = Rig::answer(socket, &h, 200);
    assert!(a["refused"].as_str().unwrap().contains("without an answer"), "{a}");
    add("after");
    assert_eq!(r.state().0, 1);
    r.one("SELECT count(*)=2 FROM todo", &[]);
}

#[test]
fn parse_failures_and_user_only_operations_never_enter_a_business_unit() {
    let r = Rig::new();
    let w = &r.w;
    for path in [format!("/api/projects/{}/todos", w.project), format!("/api/projects/{}/rules/propose", w.project), format!("/api/projects/{}/schedules/propose", w.project), format!("/api/intents/{}/edit", new_id()),
                 format!("/api/tasks/{}/deliver", new_id()), POST.to_owned()] {
        let a = r.twice(&r.command(&w.manager.id, &path), "{", "application/json", 0);
        assert_ne!(a["refused"], "no such route", "{path}");
        assert!(a["refused"].is_string(), "{a}");
    }
    for route in ["chat/read", "messages/{}/take-back", "projects", "projects/{}/edit", "projects/{}/archive",
                  "projects/{}/start-again", "projects/{}/repositories", "repositories/{}/edit", "repositories/{}/remove",
                  "machines", "machines/{}/remove", "machines/{}/harnesses", "machines/{}/sweep", "approvals/{}/answer",
                  "projects/{}/rules", "rules/{}/accept", "rules/{}/decline",
                  "projects/{}/schedules", "schedules/{}/accept", "schedules/{}/decline", "schedules/{}/edit", "schedules/{}/run", "schedules/{}/pause", "schedules/{}/resume", "schedules/{}/delete",
                  "tasks/{}/answer", "codes", "sign-in", "sign-out"] {
        let path = format!("/api/{}", route.replace("{}", w.project.as_str()));
        let a = r.twice(&r.command(&w.manager.id, &path), "{}", "application/json", 0);
        assert_eq!(a["refused"], "no such route", "{path}");
    }
}

// Compare the same inventory as tests/inventory.rs with successful requests.
// A row may name several routes, and a post with a file exercises two rows.
#[test]
fn every_agent_write_in_the_inventory_succeeds_once_and_refuses_outside_its_scope() {
    use access::{Role, Section, Who};
    let r = Rig::unbound();
    let _peer = r.opened(&r.opening());
    r.w.installed(&["codex"]);
    let w = &r.w;
    let p = &w.project;
    let m = &w.manager.id;
    let other = w.team("other");
    let foreign = projects::add_project(w.n.b, &w.here, &w.user, &crate::agents::RoleRows(w.n.b),
        &projects::NewProject { title:"elsewhere".into(), manager:model("claude", None), lead:model("codex", None) }).unwrap();
    let outside = w.n.put_agent(Role::Manager, &foreign, None, &w.n.me, &model("claude", None));
    let mut seen = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut call = |rows: &'static str, by: &AgentId, route: &'static str, target: &str, body: Value| {
        let path = format!("/api/{}", route.replace("{}", target));
        let (media, body) = if let Some(part) = crate::http::answer::files_part(&path) {
            let mut body = body;
            if part == "deliver" { body["files"] = json!([0]); }
            ("multipart/form-data; boundary=B", format!("--B\r\nContent-Disposition: form-data; name=\"{part}\"\r\n\r\n{body}\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\nabc\r\n--B--\r\n"))
        } else { ("application/json", body.to_string()) };
        let send = |agent, writes| r.twice(&r.command(agent, &path), &body, media, writes);
        // A delivery's or a check's files wait for the caller's right: refused before the write.
        let asked_first = path != POST && media != "application/json";
        let denied = send(if by == m { &outside.id } else { &other.lead.id }, usize::from(!asked_first));
        // A question's asker alone hears of it: to the others it is as one that is not there.
        let why = if route == "questions/{}/settle" { "not a message of this channel" } else { "outside" };
        assert!(denied["refused"].as_str().is_some_and(|s| s.contains(why)), "{rows} {route}: {denied}");
        let a = send(by, 1);
        let result = a.get("recorded").unwrap_or_else(|| panic!("{rows} {route}: {a}"));
        seen.extend(rows.split_whitespace());
        paths.insert(route);
        result.clone()
    };

    let todo = id(call("W18", m, "projects/{}/todos", p.as_str(), json!({"title":"todo"})));
    call("W18", m, "todos/{}/edit", &todo, json!({"text":"goal"}));
    call("W18", m, "todos/{}/rank", &todo, json!({"rank":7}));
    r.one("SELECT count(*) FROM todo WHERE id=?1 AND rank=7", &[&todo]);
    call("W18", m, "todos/{}/archive", &todo, json!({}));
    call("W18", m, "todos/{}/restore", &todo, json!({}));
    let start = call("W18a", m, "todos/{}/start", &todo, json!({}));
    r.one("SELECT count(*) FROM todo t JOIN intent i ON t.intent_id=i.id JOIN message c ON c.record_id=t.id
           WHERE t.id=?1 AND t.added_by=?2 AND t.state='started' AND i.id=?3 AND i.no=?4 AND i.goal='goal' AND c.id=?5",
          &[&todo, m.as_str(), &id(start["intent"].clone()), &start["no"].to_string(), &id(start["card"].clone())]);

    let rules = call("W2c", m, "projects/{}/rules/propose", p.as_str(), json!({"audience":"leads","after":0,"text":"our rules","why":"they help"}));
    r.one("SELECT count(*) FROM project_rules r JOIN message c ON r.message_id=c.id WHERE r.id=?1 AND r.no=?2 AND c.id=?3 AND r.state='proposed'
           AND r.text='our rules' AND r.agent_id=?4 AND c.author=?4 AND c.text='they help' AND c.record_kind='rules' AND c.record_id=r.id",
          &[&id(rules["id"].clone()), &rules["no"].to_string(), &id(rules["message"].clone()), m.as_str()]);

    let rule = json!({"kind":"daily","at":"08:00","zone":"UTC"});
    let schedule = call("W43", m, "projects/{}/schedules/propose", p.as_str(), json!({"text":"look","rule":rule,"why":"they wait","replaces":null}));
    r.one("SELECT count(*) FROM schedule s JOIN message c ON s.message_id=c.id WHERE s.id=?1 AND c.id=?2 AND s.state='proposed' AND s.text='look'
           AND s.agent_id=?3 AND c.author=?3 AND c.text='they wait' AND c.record_kind='schedule_suggestion' AND c.record_id=s.id",
          &[&id(schedule["id"].clone()), &id(schedule["message"].clone()), m.as_str()]);

    let new = json!({"title":"intent","goal":"test"});
    let i = id(call("W8", m, "projects/{}/intents", p.as_str(), new.clone()));
    call("W9", m, "intents/{}/edit", &i, json!({"title":"edited"}));
    call("W10", m, "intents/{}/lead", &i, json!({"harness":"codex","model":"chosen"}));
    call("W11", m, "intents/{}/rank", &i, json!({"rank":9}));
    call("W12", m, "intents/{}/delegate", &i, json!({"machine":node::A}));
    r.one("SELECT count(*) FROM intent WHERE id=?1 AND title='edited' AND lead_model='chosen' AND rank=9 AND state='delegated'", &[&i]);
    let split = id(call("W16", m, "intents/{}/split", &i, new.clone()));
    r.one("SELECT count(*) FROM intent WHERE id=?1 AND split_from=?2", &[&split, &i]);
    let next = id(call("W15", m, "intents/{}/supersede", &split, new));
    call("W14", m, "intents/{}/abandon", &next, json!({}));
    r.one("SELECT count(*) FROM intent WHERE id=?1 AND supersedes=?2 AND state='abandoned'", &[&next, &split]);
    let retry = w.team("retry");
    w.n.set_life(&retry.lead.id, "stopped", false);
    assert_eq!(call("W13", m, "intents/{}/start-again", retry.intent.as_str(), json!({})), 1);
    r.one("SELECT count(*) FROM intent WHERE id=?1 AND start_by=?2", &[retry.intent.as_str(), m.as_str()]);
    let done = w.team("done");
    let handoff = id(call("T1", &done.lead.id, "intents/{}/finish", done.intent.as_str(), json!({"handoff":"done"})));
    w.n.set_life(&done.lead.id, "closed", false);
    call("W17", m, "intents/{}/done", done.intent.as_str(), json!({}));
    r.one("SELECT count(*) FROM team t JOIN intent i ON t.intent_id=i.id WHERE handoff_message_id=?1 AND i.state='done'", &[&handoff]);

    let t = w.team("team");
    let (lead, intent) = (&t.lead.id, t.intent.as_str());
    w.installed(&["claude"]);
    let line = id(call("T2", lead, "intents/{}/lines", intent, json!({"title":"line","repository":w.remote,"branch":"feat/a","base":"main"})));
    call("T2", lead, "lines/{}/edit", &line, json!({"title":"changed"}));
    let closed = id(call("T3", lead, "lines/{}/close", &line, json!({"handoff":"ready"})));
    r.one("SELECT count(*) FROM line WHERE title='changed' AND handoff_message_id=?1", &[&closed]);
    w.merges_need(projects::MergeYes::None);
    for end in ["withdraw", "done", "failed"] {
        let req = id(call("T12", lead, "lines/{}/merge-requests", &line, json!({"branch":"feat/a","head_sha":sha("abc")})));
        match end {
            "withdraw" => call("T13", lead, "merge-requests/{}/withdraw", &req, json!({})),
            "done" => call("T13a", lead, "merge-requests/{}/done", &req, json!({"sha":sha("xyz"),"how":"fast_forward"})),
            _ => call("T13a", lead, "merge-requests/{}/failed", &req, json!({"text":"conflict"})),
        };
    }
    r.one("SELECT count(*) FROM merge_request WHERE state='withdrawn'", &[]);
    r.one("SELECT count(*) FROM merge_result WHERE merged_sha=?1", &[&sha("xyz")]);
    r.one("SELECT count(*) FROM merge_result WHERE note='conflict'", &[]);
    call("T4", lead, "lines/{}/reopen", &line, json!({}));
    call("T3", lead, "lines/{}/drop", &line, json!({"reason":"not needed"}));
    r.one("SELECT count(*) FROM line WHERE id=?1 AND state='dropped'", &[&line]);

    let worker = id(call("T14", lead, "intents/{}/agents", intent, json!({"name":"worker","harness":"claude"})));
    let a = AgentId::parse(&worker).unwrap();
    r.one("SELECT count(*) FROM agent WHERE id=?1 AND started_by=?2 AND state='starting'", &[&worker, lead.as_str()]);
    w.n.set_life(&a, "stopped", false);
    assert_eq!(call("T17", lead, "agents/{}/resume", &worker, json!({})), 2);
    w.n.set_life(&a, "running", false);
    let task = id(call("T5", lead, "intents/{}/tasks", intent, json!({"kind":"implement","title":"first","text":"make","line":line})));
    call("T5", lead, "tasks/{}/edit", &task, json!({"title":"edited"}));
    call("T6", lead, "tasks/{}/assign", &task, json!({"agent":worker}));
    call("T8", &a, "tasks/{}/start", &task, json!({}));
    r.one("SELECT count(*) FROM task WHERE id=?1 AND title='edited' AND agent_id=?2 AND state='doing'", &[&task, &worker]);
    let held = id(call("T5a", &a, "intents/{}/tasks", intent, json!({"kind":"gate","subkind":"test","title":"sign in","text":"sign in","blocks":task})));
    r.one("SELECT count(*) FROM task WHERE id=?1 AND blocks=?2 AND made_by=?3", &[&held, &task, &worker]);
    assert_eq!(call("T7a", &a, "tasks/{}/drop", &held, json!({"reason":"found another way"})), json!([]));
    let e = id(call("T10", &a, "tasks/{}/evidence", &task, json!({"command":"test","result":"pass"})));
    r.one("SELECT count(*) FROM evidence WHERE id=?1 AND agent_id=?2 AND task_id=?3", &[&e, &worker, &task]);
    assert_eq!(call("T9", &a, "tasks/{}/deliver", &task, json!({"note":"made"})), json!([]));
    let drop = w.task(&t, work::Kind::Implement, None);
    call("T7", lead, "tasks/{}/drop", drop.as_str(), json!({"reason":"over"}));
    r.one("SELECT count(*) FROM task WHERE id=?1 AND state='dropped' AND dropped_by=?2 AND dropped_why='over'", &[drop.as_str(), lead.as_str()]);
    let rev = id(call("T5", lead, "intents/{}/tasks", intent, json!({"kind":"review","title":"r","text":"review","line":line,"reviews":task,"blind":true})));
    let reviewer = id(call("T6a", lead, "tasks/{}/assign-new", &rev, json!({"name":"reviewer","harness":"claude"})));
    let blind = AgentId::parse(&reviewer).unwrap();
    r.one("SELECT count(*) FROM agent WHERE id=?1 AND blind_task_id=?2 AND started_by=?3", &[&reviewer, &rev, lead.as_str()]);
    w.n.set_life(&blind, "running", false);
    call("T8", &blind, "tasks/{}/start", &rev, json!({}));
    let f = call("T9", &blind, "tasks/{}/deliver", &rev, json!({"note":"seen","reviewed_sha":sha("abc"),"findings":[{"level":"p1","text":"bad","impact":"i","places":["a"]}]}));
    call("T11", lead, "findings/{}/decide", &id(f[0].clone()), json!({"decision":"accepted","note":"right"}));
    r.one("SELECT count(*) FROM finding WHERE task_id=?1 AND state='accepted'", &[&rev]);
    let note = id(call("T10 T20", &blind, "tasks/{}/notes", &rev, json!({"text":"detail"})));
    r.one("SELECT count(*) FROM note WHERE id=?1 AND agent_id=?2 AND task_id=?3", &[&note, &reviewer, &rev]);
    let added = id(call("T10 T20", &blind, "findings/{}/notes", &id(f[0].clone()), json!({"text":"more"})));
    r.one("SELECT count(*) FROM note WHERE id=?1 AND agent_id=?2 AND finding_id=?3", &[&added, &reviewer, &id(f[0].clone())]);
    let (hash, made) = ("ab".repeat(20), w.task(&t, work::Kind::Implement, Some(&w.line(&t, &w.remote))));
    w.work().link_commit(&w.n.caller_of(&t.lead), &made, &hash, true).unwrap();
    assert_eq!(call("T21", lead, "commits/unlink", "", json!({"commit":"abab","task":made})), json!(hash));
    r.one("SELECT count(*) FROM commit_link WHERE hash=?1 AND task_id=?2 AND ended_at IS NOT NULL AND by=?3", &[&hash, made.as_str(), lead.as_str()]);
    let wrong = r.command(&blind, &format!("/api/tasks/{task}/notes"));
    assert!(r.twice(&wrong, r#"{"text":"wrong"}"#, "application/json", 1)["refused"].as_str().unwrap().contains("outside"));

    let draft = json!({"place":format!("project:{p}"),"text":"draft","draft":new_id()});
    let message = call("W23 W32", m, "chat/post", "", draft.clone());
    assert_eq!(call("W23 W32", m, "chat/post", "", draft), message);
    let root: String = w.n.raw().query_row("SELECT thread_root FROM task WHERE id=?1", [&rev], |r| r.get(0)).unwrap();
    for (by, rows, thread) in [(lead,"T18 T20",None), (&a,"T18 T20",None), (&blind,"T19 T20",Some(root))] {
        let msg = id(call(rows, by, "chat/post", "", json!({"place":format!("intent:{intent}"),"root":thread,"text":"attached"})));
        r.one("SELECT count(*) FROM message m JOIN attachment f ON f.owner_id=m.id WHERE m.id=?1 AND author=?2 AND f.size=3", &[&msg, by.as_str()]);
    }
    // With the check's, the two deliveries' and the two notes', each once though its command was sent twice.
    r.one("SELECT count(*)=9 FROM attachment", &[]);
    for (by, place, [ask, settle]) in [(m, format!("project:{p}"), ["W23a W32", "W23b"]), (lead, format!("intent:{intent}"), ["T18a T20", "T18b"])] {
        let card = id(call(ask, by, "chat/post", "", json!({"place":place,"text":"why","ask":{"title":"Which?","options":["a","b"]}})));
        r.one("SELECT count(*) FROM question JOIN message m USING(id) WHERE id=?1 AND agent_id=?2 AND state='open' AND m.text='Which?'||char(10,10)||'why' AND m.recipient IS NULL", &[&card, by.as_str()]);
        assert_eq!(call(settle, by, "questions/{}/settle", &card, json!({})), Value::Null);
        r.one("SELECT count(*) FROM question WHERE id=?1 AND state='settled'", &[&card]);
    }
    r.one("SELECT count(*) FROM attachment WHERE owner='evidence' AND owner_id=?1", &[&e]);
    let stop = id(call("T15", lead, "agents/{}/stop", &worker, json!({"generation":2,"turn":1})));
    r.one("SELECT count(*) FROM delivery WHERE 'order:'||thing_id=?1 AND by=?2 AND generation=2 AND turn=1", &[&stop, lead.as_str()]);
    assert_eq!(call("T16", lead, "agents/{}/close", &worker, json!({"generation":2})), "waits");
    r.one("SELECT count(*) FROM delivery WHERE agent_id=?1 AND generation=2 AND by=?2 AND kind='close'", &[&worker, lead.as_str()]);

    let expected = access::rows().iter().filter(|row| matches!(row.section, Section::TeamMachine | Section::UserAndManagers)
        && row.allowed.iter().any(|(who, _)| *who != Who::User)).map(|row| row.id).collect::<BTreeSet<_>>();
    assert_eq!(seen, expected);
    assert_eq!(paths.len(), 46, "{paths:?}");
}
