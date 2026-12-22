//! GET /api/brief (R18), through the entry, with the credentials of the starts it made.
use super::*;

#[test]
fn manager_scope() {
    let (fx, s, user) = serve_fx(Fx::with(|w, team, worker| {
        w.n.ask(&worker.0.id, 1);
        let a = w.n.put_agent(Role::Worker, &w.project, Some(&team.intent), &w.n.me, &model("codex", None));
        let db = w.n.raw();
        db.execute("UPDATE agent SET unusable_reason = 'sign_in', unusable_since = '2026-01-01T00:00:00Z' WHERE id = ?1", [a.id.as_str()]).unwrap();
        db.execute("UPDATE machine_harness SET quota_seen_at = '2026-01-01T00:00:00Z', check_summary = 'private diagnostic' WHERE harness = 'codex'", []).unwrap();
    }));
    let (p, other, ended) = (fx.w.project.as_str(), fx.ended_project.as_str(), fx.finished.intent.as_str());
    let me = fx.w.n.me.as_str();
    let (approval, _) = the_request(&fx);
    let machines = ok(get(s.port, "/api/machines", &user));
    assert!(machines["items"].as_array().unwrap().iter().any(|m| m["sign_in"][0]["agents"] == 1));
    let foreign = ok(post(s.port, &format!("/api/projects/{other}/intents"), &user, &json!({"title":"foreign intent","goal":"elsewhere"})));
    let foreign_todo = some_todos(&s, &user, other, 1, 0);
    let done = ok(post(s.port, &format!("/api/intents/{ended}/done"), &fx.manager, &json!({"note":"shipped"})));
    assert_eq!(done["intent"]["state"], "done");

    // The two quotes of the JSON string, 247 bytes, an escaped quote and [cut] fill 256.
    let prefix = format!("{}\"", "a".repeat(247));
    let long = ok(post(s.port, &format!("/api/projects/{p}/todos"), &user, &json!({"title":format!("{prefix}{}", "中".repeat(100))})));
    let rest = some_todos(&s, &user, p, 30, 1);
    let got = get(s.port, "/api/brief", &fx.manager);
    let b = ok(got);
    let raw = b.to_string();
    for absent in [other, foreign["intent"]["id"].as_str().unwrap(), &foreign_todo[0], ended,
        &rest[29], &rest[30], "sign_in", "private diagnostic", "start_error", "close_outcome",
        "check_summary", "secret", &fx.manager, &user] {
        assert!(!raw.contains(absent), "manager saw a record outside its brief");
    }
    let agent = agent_row(&s, &user, fx.w.manager.id.as_str());
    for key in ["id", "name", "role", "generation", "turn"] {
        assert_eq!(b["agent"][key], agent[key], "{key}");
    }
    assert_eq!(b["project"]["id"], p);
    assert_eq!(b["project"]["title"], "one");
    assert_eq!(b["project"]["manager"]["harness"], "claude");
    assert_eq!(b["project"]["lead"], json!({"harness":"codex","model":"gpt-lead"}));
    let repos = b["repositories"]["items"].as_array().unwrap();
    let source = |id: &str| &repos.iter().find(|r| r["id"] == id).unwrap()["source"];
    assert_eq!(*source(fx.w.remote.as_str()), json!({"kind":"remote","url":"https://example.org/app.git"}));
    assert_eq!(*source(fx.w.local_here.as_str()), json!({"kind":"local","path":"/srv/tools","machine":me}));
    let intents = b["intents"]["items"].as_array().unwrap();
    assert_eq!(ids(intents), [fx.team.intent.as_str(), fx.other.intent.as_str()]);
    assert_eq!(intents[0]["state"], "delegated");
    assert_eq!(intents[0]["machine"], me);
    assert_eq!(intents[0]["cut_off"], false);
    let machines = b["machines"]["items"].as_array().unwrap();
    for (id, cut) in [(me, false), (B, true)] {
        assert_eq!(machines.iter().find(|x| x["id"] == id).unwrap()["cut_off"], cut);
    }
    let harnesses = b["harnesses"]["items"].as_array().unwrap();
    let harness = |name: &str| harnesses.iter().find(|h| h["machine"] == me && h["harness"] == name).unwrap();
    assert_eq!(harness("codex")["quota_seen_at_ms"], 1_767_225_600_000u64);
    assert!(harness("claude").get("quota_seen_at_ms").is_none());
    assert!(harness("codex").get("path").is_none());
    assert_eq!(b["gates"]["items"][0]["id"], fx.gate.as_str());
    assert_eq!(b["approvals"]["items"], json!([{"id":approval,"agent":fx.worker_id.as_str()}]));

    let todos = b["todos"]["items"].as_array().unwrap();
    assert_eq!(todos.len(), 30);
    assert_eq!(b["todos"]["more"], 1);
    assert_eq!(todos[0]["id"], long["todo"]["id"]);
    assert_eq!(todos[0]["title"], format!("{prefix}[cut]"));
    assert_eq!(ids(&todos[1..]), rest[..29]);
    assert_eq!(b["gates"]["more"], 0);

    // No selector can change who calls, even to another manager.
    let spoof = format!("/api/brief?agent={}&project={other}&role=manager", fx.ended_manager);
    let same = ok(get(s.port, &spoof, &fx.manager));
    assert_eq!(same["agent"]["id"], fx.w.manager.id.as_str());
    assert_eq!(same["project"], b["project"]);
    assert_eq!(same["intents"], b["intents"]);
    for token in [&fx.teamlead, &fx.worker, &fx.blind, &user, &session(&s)] {
        let a = get(s.port, "/api/brief", token);
        assert_eq!(a.status, 403);
        assert!(!a.body.contains(p));
        assert_eq!(get(s.port, &format!("/api/brief?agent={}&role=manager", fx.w.manager.id), token).status, 403);
    }
}

#[test]
fn manager_scope_messages() {
    let (fx, s, user) = served_up();
    let p = &fx.w.project;
    let send = |text: &str| ok(post(s.port, "/api/chat/post", &user,
        &json!({"place":format!("project:{p}"),"text":text,"draft":workriver::ids::DraftId::new().as_str()})))["message"]["id"].clone();
    // The fake harness leaves a silent prompt unconfirmed. Both that delivery and the
    // one behind it belong in the brief. Neither is among the ten most recent posts.
    let a = send("say nothing silent");
    let b = send("second\nnot a preview");
    let posts: Vec<_> = (0..11).map(|i| {
        ok(post(s.port, "/api/chat/post", &fx.manager, &json!({"place":format!("project:{p}"),"text":format!("post {i}\nprivate second line")})))["message"]["id"].clone()
    }).collect();
    let brief = ok(get(s.port, "/api/brief", &fx.manager));
    let waiting = &brief["waiting"]["items"];
    assert_eq!(waiting.as_array().unwrap().len(), 2);
    assert_eq!(waiting[0]["id"], a);
    assert_eq!(waiting[1]["id"], b);
    assert_eq!(waiting[1]["author"]["kind"], "user");
    assert_eq!(waiting[1]["recipient"], "manager");
    assert_eq!(waiting[1]["text"], "second[cut]");
    let recent = brief["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 10);
    for (n, m) in recent.iter().enumerate() {
        assert_eq!(m["id"], posts[n + 1]);
        assert_eq!(m["author"]["agent"], fx.w.manager.id.as_str());
        assert_eq!(m["text"], format!("post {}[cut]", n + 1));
    }
}

#[test]
fn manager_scope_merge_results() {
    let (fx, s, _) = served();
    let [first, second] = [&fx.requests[0], &fx.requests[1]];
    ok(post(s.port, &format!("/api/merge-requests/{first}/done"), &fx.teamlead, &json!({"sha":"m1","how":"fast_forward"})));
    ok(post(s.port, &format!("/api/merge-requests/{second}/failed"), &fx.other_teamlead, &json!({"text":"conflict"})));
    let read = || ok(get(s.port, "/api/brief", &fx.manager))["merges"]["items"].clone();
    let requests = read();
    assert_eq!(ids(requests.as_array().unwrap()), [first.as_str(), second.as_str()]);
    assert_eq!(requests[0]["repository"], fx.w.remote.as_str());
    assert_eq!(requests[0]["intent"], fx.team.intent.as_str());
    assert_eq!(requests[0]["head_sha"], "a1");
    assert_eq!(requests[0]["result"]["outcome"], json!({"merged":{"sha":"m1","how":"fast_forward"}}));
    assert_eq!(requests[1]["result"]["outcome"], json!({"failed":{"note":"conflict"}}));
    // Put the later request's intent first. Request order alone would give the reverse.
    ok(post(s.port, &format!("/api/intents/{}/rank", fx.other.intent), &fx.manager, &json!({"rank":-100})));
    assert_eq!(ids(read().as_array().unwrap()), [second.as_str(), first.as_str()]);
    ok(post(s.port, &format!("/api/intents/{}/abandon", fx.other.intent), &fx.manager, &json!({"note":"stop"})));
    assert_eq!(ids(read().as_array().unwrap()), [first.as_str()]);
}
