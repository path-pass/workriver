//! The backup over the API (permissions.md W45, W46, R29): what each route takes and answers, its
//! codes, a run from the user's press to the copy in the folder, and its failure in what waits for
//! the user.
use super::*;

/// The one backup as the page reads it, once its newest run has ended and `n` runs are there.
fn ended(s: &Serve, user: &str, n: usize) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let backup = ok(get(s.port, "/api/jobs", user))["backup"].clone();
        let runs = backup["runs"].as_array().unwrap();
        if runs.len() == n && !runs[0]["ended_at_ms"].is_null() {
            return backup;
        }
        assert!(Instant::now() < until, "{backup}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_backup_is_set_up_run_changed_and_deleted_by_the_user_alone() {
    let (fx, s, user) = served();
    let refused = |a: Answer| (a.status, a.code());
    let chosen = tempfile::tempdir().unwrap();
    let real = chosen.path().canonicalize().unwrap();
    let (folder, root) = (real.to_str().unwrap(), real.join("workriver-backup"));
    let needs = || ok(get(s.port, "/api/needs", &user))["job"].clone();
    assert_eq!(ok(get(s.port, "/api/jobs", &user)), json!({"backup": null, "hung": false}));
    assert_eq!(needs(), Value::Null);

    // Tried: nothing is changed.
    let attempt = |folder: &str| post(s.port, "/api/jobs/folder", &user, &json!({"folder": folder}));
    assert_eq!(ok(attempt(chosen.path().to_str().unwrap())), json!({"folder": folder, "copies": 0, "newest": null}));
    assert_eq!(refused(attempt(&format!("{folder}/none"))), (422, "jobs.folder_absent".into()));
    assert_eq!(refused(attempt(fx.data.to_str().unwrap())), (422, "jobs.folder_data".into()));
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 0);

    let set = |body: Value| post(s.port, "/api/jobs/backup", &user, &body);
    let new = json!({"folder": folder, "at": "03:30", "zone": "utc", "copies": 14});
    for (body, code) in [
        (json!({"folder": folder, "at": "3:30", "zone": "UTC", "copies": 14}), "projects.schedule_time"),
        (json!({"folder": folder, "at": "03:30", "zone": "UTC", "copies": 0}), "jobs.copies"),
        (json!({"folder": "here", "at": "03:30", "zone": "UTC", "copies": 14}), "jobs.folder_path"),
    ] {
        assert_eq!(refused(set(body)), (422, code.into()));
    }
    // A field too many, one missing, one of another type.
    for body in [json!({"folder": folder, "at": "03:30", "zone": "UTC", "copies": 1, "kind": "clear"}), json!({"folder": folder, "at": "03:30", "zone": "UTC"}), json!({"folder": folder, "at": "03:30", "zone": "UTC", "copies": -1})] {
        assert_eq!(set(body.clone()).status, 422, "{body}");
    }
    assert!(!root.exists());

    // The next 03:30 by the clock of UTC.
    let now = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    let before = now();
    let backup = ok(set(new.clone()))["backup"].clone();
    let id = backup["id"].as_str().unwrap().to_string();
    let next = backup["next_at_ms"].as_u64().unwrap();
    assert!(next > before && next <= now() + 86_400_000 && next % 86_400_000 == 12_600_000, "{backup}");
    assert_eq!(backup, json!({"id": id, "state": "active", "folder": folder, "copies": 14, "at": "03:30", "zone": "UTC", "next_at_ms": next, "runs": [], "failing_since_ms": null}));
    assert_eq!(refused(set(new)), (422, "jobs.set_up".into()));

    // Run now: a whole copy in the folder.
    let write = |what: &str, body: Value| post(s.port, &format!("/api/jobs/{id}/{what}"), &user, &body);
    ok(write("run", json!({"last": null})));
    let run = ended(&s, &user, 1)["runs"][0].clone();
    assert_eq!((&run["state"], &run["by"], &run["failed"], &run["folder"]), (&json!("done"), &json!("user"), &Value::Null, &json!(folder)), "{run}");
    let copy = run["done"]["copy"].as_str().unwrap().to_string();
    let (whole, ways_in, _) = store::copy_of_backup(&root.join("database").join(&copy));
    assert_eq!((whole.as_str(), ways_in, &run["done"]["copies"]), ("ok", 0, &json!(1)));
    assert!(run["done"]["bytes"].as_u64().unwrap() > 0 && run["begun_at_ms"].as_u64().unwrap() >= run["due_at_ms"].as_u64().unwrap());
    assert!(!fx.data.join("backup.part").exists());
    assert_eq!(refused(write("run", json!({"last": null}))), (422, "jobs.ran".into()));
    assert_eq!(ok(attempt(folder)), json!({"folder": folder, "copies": 1, "newest": copy}));

    // Its disk is away: the run fails, and waits for the user until one is done.
    let away = real.with_extension("away");
    std::fs::rename(&real, &away).unwrap();
    ok(write("run", json!({"last": run["id"]})));
    let backup = ended(&s, &user, 2);
    let (failed, since) = (&backup["runs"][0], &backup["failing_since_ms"]);
    assert_eq!((&failed["state"], &failed["failed"], &failed["done"], &failed["ended_at_ms"]), (&json!("failed"), &json!({"why": "folder_missing"}), &Value::Null, since));
    assert_eq!(needs(), json!({"job": id, "failed": {"why": "folder_missing"}, "since_ms": since}));
    assert!(!real.exists(), "no folder is made where the disk was");
    std::fs::rename(&away, &real).unwrap();
    ok(write("run", json!({"last": failed["id"]})));
    assert_eq!((&ended(&s, &user, 3)["failing_since_ms"], needs()), (&Value::Null, Value::Null));

    let edited = ok(write("edit", json!({"copies": 1, "daily": {"at": "04:00", "zone": "UTC"}})))["backup"].clone();
    assert_eq!((&edited["copies"], &edited["at"], &edited["folder"]), (&json!(1), &json!("04:00"), &json!(folder)));
    assert_eq!(edited["next_at_ms"].as_u64().unwrap() % 86_400_000, 4 * 3_600_000);
    assert_eq!(refused(write("edit", json!({"folder": "/no/such/folder"}))), (422, "jobs.folder_absent".into()));
    assert_eq!(write("edit", json!({"state": "deleted"})).status, 422);
    let paused = ok(write("pause", json!({})))["backup"].clone();
    assert_eq!((&paused["state"], &paused["next_at_ms"]), (&json!("paused"), &Value::Null));
    assert_eq!(refused(write("run", json!({"last": paused["runs"][0]["id"]}))), (422, "jobs.paused".into()));
    assert_eq!(ok(write("resume", json!({})))["backup"]["next_at_ms"], edited["next_at_ms"]);

    // Every agent is refused each route, with its row.
    let still = ok(get(s.port, "/api/jobs", &user));
    let body = json!({"folder": folder, "at": "03:30", "zone": "UTC", "copies": 1});
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("a worker", &fx.worker), ("a blind reviewer", &fx.blind)] {
        let mut answers = vec![(get(s.port, "/api/jobs", token), "R29"), (post(s.port, "/api/jobs/backup", token, &body), "W45"), (post(s.port, "/api/jobs/folder", token, &json!({"folder": folder})), "W46")];
        for (what, body) in [("edit", json!({"copies": 9})), ("run", json!({"last": null})), ("pause", json!({})), ("resume", json!({})), ("delete", json!({}))] {
            answers.push((post(s.port, &format!("/api/jobs/{id}/{what}"), token, &body), "W45"));
        }
        for (a, row) in answers {
            assert_eq!((a.status, &a.json()["refused"]["params"]["row"]), (403, &json!(row)), "{who}: {}", a.body);
        }
    }
    assert_eq!(ok(get(s.port, "/api/jobs", &user)), still);

    assert_eq!(ok(write("delete", json!({}))), json!({"backup": null, "hung": false}));
    assert_eq!(refused(write("resume", json!({}))), (422, "jobs.deleted".into()));
    assert_eq!(write("run", json!({"last": "x"})).status, 422);
    assert_eq!(post(s.port, &format!("/api/jobs/{}/pause", workriver::ids::JobId::new()), &user, &json!({})).status, 404);
    assert!(root.join("database").join(&copy).exists(), "its copies stay in the folder");
}
