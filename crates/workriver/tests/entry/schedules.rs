//! A project's schedules over the API (permissions.md W42, R28): what each route takes and
//! answers, its codes, and the way of a run from the user's instruction to the manager's answer.
use super::*;
use super::team::made;

const EVERY: i64 = 30;

fn every(minutes: i64) -> Value {
    json!({"kind": "every", "minutes": minutes})
}

/// The one schedule as the page reads it, once `f` holds of it.
fn until(s: &Serve, user: &str, project: &str, what: &str, f: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let all = ok(get(s.port, &format!("/api/projects/{project}/schedules"), user));
        let one = all["items"][0].clone();
        if f(&one) {
            return one;
        }
        assert!(Instant::now() < until, "{what}: {all}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn schedules_are_made_read_changed_run_and_deleted_by_the_user_alone() {
    let (fx, s, user) = served();
    // Its manager is closed: a run waits for its next start.
    let p = fx.ended_project.as_str();
    let all = format!("/api/projects/{p}/schedules");
    assert_eq!(ok(get(s.port, &all, &user)), json!({"items": [], "most": 8192}));

    // The first run of a daily rule, were it saved now: 08:00 four hours behind UTC.
    let first = ok(get(s.port, &format!("{all}/first?at=08:00&zone=Etc/GMT%2B4"), &user))["at_ms"].as_u64().unwrap();
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as u64;
    assert_eq!(first / 60_000 % 1440, 12 * 60);
    assert!(first > now - 60_000 && first <= now + 86_400_000);

    let made = ok(post(s.port, &all, &user, &json!({"text": "one\r\ntwo\n", "rule": {"kind": "daily", "at": "08:00", "zone": "etc/gmt+4"}})));
    let id = made["items"][0]["id"].as_str().unwrap().to_string();
    let daily = json!({"kind": "daily", "at": "08:00", "zone": "Etc/GMT+4"});
    assert_eq!(made["items"], json!([{"id": id, "text": "one\ntwo", "rule": daily, "state": "active", "next_at_ms": first, "last": null}]));
    assert_eq!(ok(get(s.port, &all, &user))["items"], made["items"]);

    let write = |what: &str, body: Value| post(s.port, &format!("/api/schedules/{id}/{what}"), &user, &body);
    // A new text alone keeps the time.
    let edited = ok(write("edit", json!({"text": "three", "rule": daily})));
    assert_eq!((&edited["items"][0]["text"], &edited["items"][0]["next_at_ms"]), (&json!("three"), &json!(first)));

    // Run now, pressed twice on a page that shows no run.
    ok(write("run", json!({"last": null})));
    let refused = |a: Answer| (a.status, a.code());
    let ran = until(&s, &user, p, "a run", |one| !one["last"].is_null());
    let run = ran["last"]["message"].as_str().unwrap().to_string();
    assert_eq!((&ran["last"]["said"]["word"], &ran["last"]["said"]["take_back"], &ran["next_at_ms"]), (&json!("not_delivered"), &Value::Null, &json!(first)), "{ran}");
    assert!(ran["last"]["sent_at"].as_str().is_some_and(|at| at.ends_with('Z')));
    assert_eq!(refused(write("run", json!({"last": null}))), (422, "projects.schedule_ran".into()));
    assert_eq!(refused(write("run", json!({"last": run}))), (422, "projects.schedule_running".into()));

    // Its card: workriver's, on the schedule. W25 refuses it; the schedule's pause asks it back,
    // and the card keeps saying so when the schedule is gone.
    let card = || ok(get(s.port, &format!("/api/messages/{run}"), &user));
    let m = card();
    assert_eq!((&m["message"]["author"]["kind"], &m["message"]["recipient"], &m["message"]["record"]), (&json!("system"), &json!("manager"), &json!({"kind": "schedule", "id": id})), "{m}");
    let text = m["message"]["text"].as_str().unwrap();
    assert!(text.starts_with("Scheduled instruction put in force by the user (daily at 08:00 Etc/GMT+4). Due ") && text.ends_with("\n\nThe instruction:\nthree"), "{text}");
    assert_eq!(refused(post(s.port, &format!("/api/messages/{run}/take-back"), &user, &json!({}))), (422, "chat.not_voidable".into()));
    let paused = ok(write("pause", json!({})));
    let one = &paused["items"][0];
    assert_eq!((&one["state"], &one["next_at_ms"], &one["last"]["said"]["take_back"]), (&json!("paused"), &Value::Null, &json!("asked")), "{one}");
    assert_eq!(refused(write("run", json!({"last": run}))), (422, "projects.schedule_paused".into()));
    let resumed = ok(write("resume", json!({})));
    assert_eq!((&resumed["items"][0]["state"], &resumed["items"][0]["next_at_ms"]), (&json!("active"), &json!(first)));
    let deleted = ok(write("delete", json!({})));
    assert_eq!(deleted["items"], json!([]));
    assert_eq!(refused(write("resume", json!({}))), (422, "projects.schedule_ended".into()));
    let m = card();
    assert!(m.to_string().contains("\"take_back\":\"asked\""), "{m}");
    assert_eq!(m["message"]["text"], json!(text));

    // What is no instruction and no rule, with the reason; nothing is kept of it.
    for (text, rule, code) in [
        (" \u{200b}\n", every(EVERY), "empty"),
        (&"長".repeat(2731), every(EVERY), "projects.schedule_too_long"),
        ("x", every(29), "projects.schedule_every"),
        ("x", every(45), "projects.schedule_every"),
        ("x", every(1441), "projects.schedule_every"),
        ("x", json!({"kind": "daily", "at": "8:00", "zone": "UTC"}), "projects.schedule_time"),
        ("x", json!({"kind": "daily", "at": "08:00", "zone": "Nowhere/Land"}), "projects.schedule_zone"),
    ] {
        assert_eq!(refused(post(s.port, &all, &user, &json!({"text": text, "rule": rule}))), (422, code.into()), "{rule}");
    }
    assert_eq!(refused(get(s.port, &format!("{all}/first?at=08:00"), &user)), (422, "projects.schedule_zone".into()));
    // A rule of two shapes or of none, a field too many, one missing.
    for body in [
        json!({"text": "x", "rule": {"kind": "every", "minutes": 30, "zone": "UTC"}}),
        json!({"text": "x", "rule": {"kind": "daily", "at": "08:00"}}),
        json!({"text": "x", "rule": {"kind": "weekly"}}),
        json!({"text": "x", "rule": every(EVERY), "state": "active"}),
        json!({"text": "x"}),
    ] {
        assert_eq!(post(s.port, &all, &user, &body).status, 422, "{body}");
    }
    assert_eq!(ok(get(s.port, &all, &user))["items"], json!([]));
    assert_eq!(post(s.port, &format!("/api/schedules/{}/pause", workriver::ids::ScheduleId::new()), &user, &json!({})).status, 404);

    // Every agent is refused each route, with its row: of its own project too.
    let ours = format!("/api/projects/{}/schedules", fx.w.project);
    let id = ok(post(s.port, &ours, &user, &json!({"text": "x", "rule": every(EVERY)})))["items"][0]["id"].as_str().unwrap().to_string();
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("a worker", &fx.worker), ("a blind reviewer", &fx.blind)] {
        let mut answers = vec![
            (get(s.port, &ours, token), "R28"),
            (get(s.port, &format!("{ours}/first?at=08:00&zone=UTC"), token), "R28"),
            (post(s.port, &ours, token, &json!({"text": "x", "rule": every(EVERY)})), "W42"),
        ];
        for (what, body) in [("edit", json!({"text": "y", "rule": every(EVERY)})), ("run", json!({"last": null})), ("pause", json!({})), ("resume", json!({})), ("delete", json!({}))] {
            answers.push((post(s.port, &format!("/api/schedules/{id}/{what}"), token, &body), "W42"));
        }
        for (a, row) in answers {
            assert_eq!((a.status, &a.json()["refused"]["params"]["row"]), (403, &json!(row)), "{who}: {}", a.body);
        }
    }
    let still = ok(get(s.port, &ours, &user));
    assert_eq!((still["items"].as_array().unwrap().len(), &still["items"][0]["text"], &still["items"][0]["state"]), (1, &json!("x"), &json!("active")));
}

/// From the user's form to the manager's work and its answer, with the fake harness: it reads the
/// instruction as its script, so a line of `call` is what its command line would do.
#[test]
fn the_users_schedule_starts_the_managers_work() {
    let (fx, s, user) = served_up();
    let port = machine_port(&fx, &s);
    let p = fx.w.project.as_str();
    let manager = |args: &[&str]| run(&mut agent(port, &fx.manager, args), 0);
    let text = format!("Note what you find.\ncall POST /api/projects/{p}/todos {}", json!({"title": "found by the schedule"}));
    let made_it = ok(post(s.port, &format!("/api/projects/{p}/schedules"), &user, &json!({"text": text, "rule": every(EVERY)})));
    let id = made_it["items"][0]["id"].as_str().unwrap().to_string();
    let write = |what: &str, body: Value| ok(post(s.port, &format!("/api/schedules/{id}/{what}"), &user, &body));
    write("run", json!({"last": null}));
    let ran = until(&s, &user, p, "the run's end", |one| one["last"]["said"]["word"] == "took_effect");
    let first = ran["last"]["message"].as_str().unwrap().to_string();
    let todos = || store(&fx).query_row("SELECT count(*) FROM todo WHERE title = 'found by the schedule'", [], |r| r.get::<_, i64>(0)).unwrap();
    let limit = Instant::now() + Duration::from_secs(60);
    while todos() == 0 {
        assert!(Instant::now() < limit, "the manager did nothing");
        std::thread::sleep(Duration::from_millis(50));
    }
    // What it reads of the run, and its answer in the run's thread.
    let shown = manager(&["chat", "show", &first]);
    assert!(shown.starts_with(&format!("[workriver] from workriver · message {first} · about schedule {id} · reply: --project {p}")), "{shown}");
    assert!(shown.contains("Scheduled instruction put in force by the user (every 0.5 hours). Due ") && shown.contains("This is the first run. ") && shown.contains("Note what you find."), "{shown}");
    manager(&["chat", "post", "--project", p, "--thread", &first, "--to", "nobody", "--text", "One thing noted."]);
    assert!(manager(&["chat", "read", "--project", p, "--thread", &first]).contains("One thing noted."));

    // An agent's copy of a run is an agent's message.
    let i = fx.team.intent.as_str();
    let copy = made(&manager(&["chat", "post", "--intent", i, "--to", "teamlead", "--text", &shown]), "message ");
    let copy = run(&mut agent(port, &fx.teamlead, &["chat", "show", copy.trim()]), 0);
    assert!(copy.starts_with("[workriver] from agent ") && !copy.contains("\n[workriver] from workriver"), "{copy}");

    // The manager is busy; the next run waits, and a change asks it back before it begins.
    ok(post(s.port, "/api/chat/post", &user, &json!({"place": format!("project:{p}"), "to": "manager", "text": "please hold"})));
    let limit = Instant::now() + Duration::from_secs(60);
    while agent_row(&s, &user, fx.w.manager.id.as_str())["state"] != "working" {
        assert!(Instant::now() < limit, "the manager is not busy");
        std::thread::sleep(Duration::from_millis(50));
    }
    write("run", json!({"last": first}));
    let waits = until(&s, &user, p, "the second run", |one| one["last"]["message"] != json!(first));
    let second = waits["last"]["message"].as_str().unwrap().to_string();
    assert_eq!(todos(), 1);
    write("edit", json!({"text": "Note nothing.", "rule": every(EVERY)}));
    until(&s, &user, p, "the second run's end", |one| one["last"]["said"]["word"] == "taken_back");
    let shown = manager(&["chat", "show", &second]);
    let lines: Vec<&str> = shown.lines().take(2).collect();
    assert!(lines[0].contains(&format!("about schedule {id}")) && lines[1] == "[workriver] The user asked this run back: start nothing from it.", "{shown}");
    assert!(!manager(&["chat", "show", &first]).contains("asked this run back"));
    assert_eq!(todos(), 1, "a run taken back starts nothing");
}
