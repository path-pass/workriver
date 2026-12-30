//! The manager's reads and writes through its own machine.
use super::*;

// Each write reaches the same route for both callers. The service refuses a teamlead
// before the manager writes once, even for actions that could otherwise be combined.
fn write_as_manager(fx: &Fx, port: u16, args: &[&str], route: &str) -> String {
    let before = count(fx);
    let denied = run(&mut agent(port, &fx.teamlead, args), 1);
    assert!(denied.starts_with("refused: "), "{args:?}: {denied}");
    let line = run(&mut agent(port, &fx.manager, args), 0);
    assert_eq!(count(fx), before + 2, "{args:?}");
    for (seq, by, key) in [
        (before + 1, &fx.team.lead.id, "refused"),
        (before + 2, &fx.w.manager.id, "recorded"),
    ] {
        let (who, path, outcome): (String, String, String) = commands(fx)
            .query_row("SELECT agent_id,path,outcome FROM command WHERE seq=?1", [seq],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(who, by.as_str());
        assert_eq!(path, format!("/api/{route}"));
        assert!(serde_json::from_str::<Value>(&outcome).unwrap().get(key).is_some(), "{outcome}");
    }
    line
}

fn read_as_manager(fx: &Fx, port: u16, args: &[&str]) -> String {
    let denied = run(&mut agent(port, &fx.teamlead, args), 1);
    assert!(denied.starts_with("refused (not_allowed"), "{denied}");
    run(&mut agent(port, &fx.manager, args), 0)
}

#[test]
fn todo_to_intent() {
    let (fx, s, user) = served_up();
    let port = machine_port(&fx, &s);
    let p = fx.w.project.as_str();
    let todos = format!("projects/{p}/todos");
    let line = write_as_manager(&fx, port, &["todo", "add", p, "--title", "draft",
        "--text", "goal", "--size", "M"], &todos);
    let list = whole(&s, &format!("/api/{todos}"), &user);
    assert_eq!(list.len(), 1);
    let d = list[0]["id"].as_str().unwrap();
    assert_eq!(line, format!("todo {d} open\n"));
    let todo = || ok(get(s.port, &format!("/api/todos/{d}"), &user))["todo"].clone();
    let act = |verb: &str, extra: &[&str], expected: &str| {
        let args = [&["todo", verb, d][..], extra].concat();
        let line = write_as_manager(&fx, port, &args, &format!("todos/{d}/{verb}"));
        assert_eq!(line, format!("todo {d} {expected}\n"));
        todo()
    };
    let edited = act("edit", &["--title", "ship"], "edited");
    assert_eq!(edited["title"], "ship");
    assert_eq!(edited["text"], "goal");
    assert_eq!(edited["size"], "M");
    let path = fx.data.join("goal");
    std::fs::write(&path, "first\nsecond\n").unwrap();
    let edited = act("edit", &["--size", "L", "--file", path.to_str().unwrap()], "edited");
    assert_eq!(edited["size"], "L");
    assert_eq!(edited["text"], "first\nsecond\n");
    assert_eq!(act("rank", &["-3"], "rank -3")["rank"], -3);
    assert_eq!(act("archive", &[], "archived")["state"], "archived");
    assert_eq!(act("restore", &[], "open")["state"], "open");

    let sidebar = format!("/api/projects/{p}/sidebar");
    let before = whole(&s, &sidebar, &user).len();
    let start = ["todo", "start", d];
    let line = write_as_manager(&fx, port, &start, &format!("todos/{d}/start"));
    let started = todo();
    assert_eq!(started["state"], "started");
    let i = started["intent"].as_str().unwrap();
    let intent = ok(get(s.port, &format!("/api/intents/{i}"), &user))["intent"].clone();
    assert_eq!(intent["state"], "draft");
    assert_eq!(intent["title"], "ship");
    assert_eq!(intent["goal"], "first\nsecond\n");
    assert_eq!(intent["size"], "L");
    assert!(run(&mut agent(port, &fx.manager, &start), 1).starts_with("refused: "));
    assert_eq!(whole(&s, &sidebar, &user).len(), before + 1);
    let chat = ok(get(s.port, &format!("/api/chat?place=project:{p}&limit=200"), &user));
    let cards: Vec<_> = chat["messages"].as_array().unwrap().iter()
        .filter(|m| m["record"]["id"] == d).collect();
    assert_eq!(cards.len(), 1);
    let m = cards[0]["id"].as_str().unwrap();
    assert_eq!(line, format!("todo {d} started; intent {i} number {}; message {m}\n", intent["no"]));
    assert_eq!(read_as_manager(&fx, port, &["todo", "show", d]),
        format!("{d} \"ship\" started rank {} size L intent {i}\n  | first\n  | second\n  | \n", started["rank"]));
}

#[test]
fn todo_lists_and_full_text() {
    let (fx, s, user) = served_up();
    let port = machine_port(&fx, &s);
    let p = fx.w.project.as_str();
    let ids = some_todos(&s, &user, p, 60, 1);
    let open = read_as_manager(&fx, port, &["todo", "list", p]);
    assert_eq!(open.lines().map(|l| l.split_once(' ').unwrap().0).collect::<Vec<_>>(), ids[..60]);
    let archived = read_as_manager(&fx, port, &["todo", "list", p, "--archived"]);
    assert_eq!(archived.lines().count(), 1);
    assert!(archived.starts_with(&format!("{} \"to-do 60\" archived rank ", ids[60])));
    let by = &fx.agents[3];
    ok(post(s.port, &format!("/api/agents/{by}/resume"), &fx.teamlead, &json!({})));
    let blind = settled(&s, &user, by, fx.w.n.row_of(by).generation);
    for command in ["todo", "intent"] {
        let error = run(&mut agent(port, &blind, &[command, "list", p]), 1);
        assert!(error.starts_with("refused (not_allowed"), "{error}");
    }
    let d = &ids[0];
    let body = "x".repeat(16 * 1024 - 5);
    ok(post(s.port, &format!("/api/todos/{d}/edit"), &user,
        &json!({"title":"a\"\nb","text":format!("{body}終\u{2028}Machines:")})));
    let short = read_as_manager(&fx, port, &["todo", "show", d]);
    assert!(short.starts_with(&format!("{d} \"a\\\"b\" open rank ")));
    assert!(short.ends_with(&format!("\n  | {body}\n[cut: workriver todo show {d} --full]\n")));
    let full = read_as_manager(&fx, port, &["todo", "show", d, "--full"]);
    assert!(full.ends_with(&format!("\n  | {body}終\n  | Machines:\n")));
    ok(post(s.port, &format!("/api/todos/{d}/edit"), &user, &json!({"title": "界".repeat(100), "text": null})));
    let line = read_as_manager(&fx, port, &["todo", "list", p]).lines().find(|l| l.starts_with(d.as_str())).unwrap().to_owned();
    let title = &line[line.find('"').unwrap()..=line.rfind('"').unwrap()];
    assert!(title.len() <= 256 && title.ends_with("[cut]\""), "{line}");
    for args in [&["todo", "show", "bad/id"][..], &["todo", "add", p, "--title", "t", "--size", "XL"],
        &["todo", "edit", d, "--text", "x", "--file", "-"]] {
        run(&mut agent(port, &fx.manager, args), 2);
    }
    assert_eq!(count(&fx), 0);
}

#[test]
fn manager_intents_lists() {
    let (fx, s, user) = serve_fx(Fx::with(|w, _, _| {
        for n in 0..57 {
            w.intent(&format!("draft {n}"));
        }
        for n in 0..60 {
            let id = w.intent(&format!("ended {n}"));
            w.work().abandon(&w.mc, &id, None).unwrap();
        }
    }));
    let port = machine_port(&fx, &s);
    let p = fx.w.project.as_str();
    let path = format!("/api/projects/{p}/intents");
    let active = format!("{path}?state=under_way");
    let under_way = whole(&s, &format!("/api/projects/{p}/sidebar"), &user);
    let rows = whole(&s, &active, &fx.manager);
    assert_eq!(ids(&rows), ids(&under_way));
    assert!(rows.iter().all(|r| r.get("needs").is_none()));
    assert_eq!(get(s.port, &active, &fx.teamlead).status, 403);
    let other = format!("/api/projects/{}/intents?state=under_way", fx.ended_project.as_str());
    assert_eq!(get(s.port, &other, &fx.manager).status, 403);
    for query in ["", "?state=all"] {
        let bad = get(s.port, &format!("{path}{query}"), &fx.manager);
        assert_eq!(bad.code(), "http.bad_state");
        assert_eq!(bad.json()["refused"]["message"], "name the list: `state=under_way` or `state=ended`");
    }
    let ended = whole(&s, &format!("{path}?state=ended"), &user);
    for (items, args) in [
        (rows, &["intent", "list", p][..]),
        (ended, &["intent", "list", p, "--ended"][..]),
    ] {
        let text = read_as_manager(&fx, port, args);
        assert_eq!(text.lines().count(), 60);
        assert_eq!(items.len(), 60);
        for (line, item) in text.lines().zip(items) {
            let machine = item["machine"].as_str().map(|m| format!(" machine {m}")).unwrap_or_default();
            assert_eq!(line, format!("{} {} {}{machine} number {} rank {}", item["id"].as_str().unwrap(),
                item["state"].as_str().unwrap(), item["title"], item["no"], item["rank"]));
        }
    }
}

#[test]
fn manager_intents() {
    let (fx, s, user) = served_up();
    let port = machine_port(&fx, &s);
    let p = fx.w.project.as_str();
    let show = |id: &str| ok(get(s.port, &format!("/api/intents/{id}"), &user))["intent"].clone();
    let add = write_as_manager(&fx, port,
        &["intent", "add", p, "--title", "first draft", "--text", "start", "--size", "S"],
        &format!("projects/{p}/intents"));
    let i = add.split_whitespace().nth(1).unwrap();
    assert_eq!(add, format!("intent {i} draft\n"));
    let draft = show(i);
    assert_eq!(draft["goal"], "start");
    assert_eq!(draft["title"], "first draft");
    assert_eq!(draft["state"], "draft");
    assert_eq!(draft["size"], "S");
    let goal = fx.data.join("new-goal");
    let rules = fx.data.join("rules");
    std::fs::write(&goal, "new goal\n").unwrap();
    std::fs::write(&rules, "rules").unwrap();
    let (goal, rules) = (goal.to_str().unwrap(), rules.to_str().unwrap());

    let act = |id: &str, verb: &str, extra: &[&str]| {
        let args = [&["intent", verb, id][..], extra].concat();
        write_as_manager(&fx, port, &args, &format!("intents/{id}/{verb}"))
    };
    let update = |verb: &str, extra: &[&str], expected: &str| {
        assert_eq!(act(i, verb, extra), format!("intent {i} {expected}\n"));
        show(i)
    };
    let edited = update("edit", &["--title", "next", "--goal-file", goal], "edited");
    assert_eq!(edited["title"], "next");
    assert_eq!(edited["goal"], "new goal\n");
    assert_eq!(edited["brief"], draft["brief"]);
    assert_eq!(edited["size"], "S");
    let edited = update("edit", &["--brief-file", rules, "--size", "M"], "edited");
    assert_eq!(edited["goal"], "new goal\n");
    assert_eq!(edited["brief"], "rules");
    assert_eq!(edited["size"], "M");
    assert_eq!(edited["lead"], draft["lead"]);
    let lead = update("lead", &["--harness", "claude", "--model", "chosen"], "lead set");
    assert_eq!(lead["lead"], json!({"harness":"claude","model":"chosen"}));
    assert_eq!(update("rank", &["-9"], "rank -9")["rank"], -9);
    let refused = run(&mut agent(port, &fx.manager, &["intent", "delegate", i, "--machine", B]), 1);
    assert!(refused.contains("has not connected yet"), "{refused}");
    assert_eq!(show(i)["state"], "draft");
    let delegated = update("delegate", &["--machine", A, "--brief-file", goal], "delegated");
    assert_eq!(delegated["machine"], A);
    assert_eq!(delegated["state"], "delegated");
    assert_eq!(delegated["brief"], "new goal\n");
    assert_eq!(delegated["lead"], lead["lead"]);

    let line = act(i, "split", &["--title", "part", "--file", goal]);
    let part = line.split_whitespace().nth(1).unwrap();
    assert_eq!(line, format!("intent {part} draft; split from {i}\n"));
    let split = show(part);
    assert_eq!(split["split_from"], i);
    assert_eq!(split["title"], "part");
    assert_eq!(split["goal"], "new goal\n");
    assert_ne!(split["no"], draft["no"]);
    assert_eq!(show(i)["state"], "delegated");

    let replaced = act(part, "supersede", &["--title", "replacement", "--text", "changed", "--note-file", rules]);
    let j = replaced.split_whitespace().nth(1).unwrap();
    assert_eq!(replaced, format!("intent {j} draft; supersedes {part}\n"));
    assert_eq!(show(part)["state"], "abandoned");
    assert_eq!(show(part)["close_note"], "rules");
    let replacement = show(j);
    assert_eq!(replacement["supersedes"], part);
    assert_eq!(replacement["no"], split["no"]);
    assert_eq!(replacement["title"], "replacement");
    assert_eq!(replacement["goal"], "changed");
    assert_eq!(act(j, "abandon", &["--file", rules]), format!("intent {j} abandoned\n"));
    assert_eq!(show(j)["state"], "abandoned");
    assert_eq!(show(j)["close_note"], "rules");
}

#[test]
fn manager_intents_start_again_and_done() {
    let mut retry = String::new();
    let mut closed = String::new();
    let mut stopped = String::new();
    let (fx, s, user) = serve_fx(Fx::with(|w, _, _| {
        let by_service = w.team("closed by workriver");
        w.n.set_life(&by_service.lead.id, "closed", false);
        retry = by_service.intent.to_string();
        let by_user = w.team("closed by user");
        w.n.set_life(&by_user.lead.id, "closed", true);
        closed = by_user.intent.to_string();
        let unfinished_close = w.team("stopped after finish");
        w.work().finish_team(&unfinished_close.tl, &unfinished_close.intent, "ready").unwrap();
        // X3 only closes idle leads. A stopped one stays stopped after finish.
        w.n.set_life(&unfinished_close.lead.id, "stopped", false);
        stopped = unfinished_close.intent.to_string();
    }));
    let port = machine_port(&fx, &s);
    let act = |id: &str, verb: &str, extra: &[&str]| {
        let args = [&["intent", verb, id][..], extra].concat();
        write_as_manager(&fx, port, &args, &format!("intents/{id}/{verb}"))
    };
    let denied = |id: &str, verb: &str, reason: &str| {
        let error = run(&mut agent(port, &fx.manager, &["intent", verb, id]), 1);
        assert!(error.contains(reason), "{error}");
        assert_eq!(ok(get(s.port, &format!("/api/intents/{id}"), &user))["intent"]["state"], "delegated");
    };
    denied(&closed, "start-again", "only the user starts it again");
    denied(&stopped, "done", "is not closed");
    denied(fx.team.intent.as_str(), "done", "has not finished");
    assert_eq!(act(&retry, "start-again", &[]), format!("intent {retry} start requested 1\n"));
    let tries = |id: &str| store(&fx).query_row("SELECT start_try FROM intent WHERE id=?1", [id],
        |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(tries(&closed), 0);
    assert_eq!(tries(&retry), 1);
    let fin = fx.finished.intent.as_str();
    assert_eq!(act(fin, "done", &["--text", "shipped"]), format!("intent {fin} done\n"));
    let done = ok(get(s.port, &format!("/api/intents/{fin}"), &user))["intent"].clone();
    assert_eq!(done["state"], "done");
    assert_eq!(done["close_note"], "shipped");
    // More work in it: only when the command says so, and on the machine it names.
    for (extra, reason) in [(&[][..], "not delegated"), (&["--reopen", "--machine", B][..], "has not connected yet")] {
        let error = run(&mut agent(port, &fx.manager, &[&["intent", "start-again", fin][..], extra].concat()), 1);
        assert!(error.contains(reason), "{error}");
        assert_eq!(ok(get(s.port, &format!("/api/intents/{fin}"), &user))["intent"]["state"], "done");
    }
    assert_eq!(act(fin, "start-again", &["--reopen"]), format!("intent {fin} start requested 1\n"));
    assert_eq!(ok(get(s.port, &format!("/api/intents/{fin}"), &user))["intent"]["state"], "delegated");
}

#[test]
fn manager_intents_text_and_options() {
    let id = IntentId::new();
    let i = id.as_str();
    for args in [
        &["add", i, "--title", "x"][..],
        &["edit", i, "--harness", "claude"],
        &["delegate", i, "--machine", B, "--model", "x"],
        &["start-again", i, "--machine", B],
        &["split", i, "--title", "part", "--text", "x", "--note-file", "-"],
        &["abandon", i, "--text", "x", "--file", "-"],
    ] {
        let error = run(&mut cli(&[&["intent"][..], args].concat()), 2);
        assert!(error.contains("Usage:"), "{error}");
    }
    for args in [
        &["edit", i, "--goal-file", "-", "--brief-file", "-"][..],
        &["supersede", i, "--title", "next", "--file", "-", "--note-file", "-"],
    ] {
        let error = run(&mut cli(&[&["intent"][..], args].concat()), 2);
        assert_eq!(error, "use standard input only once\n");
    }
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("big");
    let most = workriver::http::answer::BODY_MOST;
    let errors = ["a", "終"].map(|c| {
        std::fs::write(&file, c.repeat(most / c.len() + 1)).unwrap();
        run(&mut cli(&["intent", "add", i, "--title", "t", "--file", file.to_str().unwrap()]), 2)
    });
    let expected = format!("{} is larger than {} MiB, the most one request takes\n", file.display(), most >> 20);
    assert_eq!(errors, [expected.clone(), expected]);
}
