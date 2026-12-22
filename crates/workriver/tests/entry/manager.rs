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
