//! A project's rules over the API (permissions.md W2b to W2d, R2b): what each route takes and
//! answers, its codes, and what a message that shows a suggestion says of itself.
use super::*;

#[test]
fn the_rules_are_read_saved_suggested_and_answered() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let (rules, propose) = (format!("/api/projects/{p}/rules"), format!("/api/projects/{p}/rules/propose"));
    let none = |a: &str| json!({"audience": a, "version": 0, "text": "", "since": null, "suggestion": null});
    let all = ok(get(s.port, &rules, &user));
    assert_eq!(all, json!({"items": [none("everyone"), none("leads"), none("manager")], "most": 16384}));

    // W2b answers R2b's three texts.
    let saved = ok(post(s.port, &rules, &user, &json!({"audience": "leads", "on": 0, "text": "one\r\ntwo\n"})));
    let leads = saved["items"][1].clone();
    assert_eq!((&leads["version"], &leads["text"], &leads["suggestion"]), (&json!(1), &json!("one\ntwo"), &Value::Null));
    assert!(leads["since"].as_str().is_some_and(|at| at.ends_with('Z')), "{leads}");
    assert_eq!(ok(get(s.port, &rules, &user)), saved);

    // W2c answers what it made, and R2b has it beside the text in force.
    let made = ok(post(s.port, &propose, &fx.manager, &json!({"audience": "leads", "after": 1, "text": "three", "why": "It helps."})));
    assert_eq!((made.as_object().unwrap().len(), &made["no"]), (3, &json!(2)), "{made}");
    let waits = ok(get(s.port, &rules, &user))["items"][1].clone();
    assert_eq!(waits, json!({"audience": "leads", "version": 1, "text": "one\ntwo", "since": leads["since"],
        "suggestion": {"id": made["id"], "no": 2, "text": "three", "agent": fx.w.manager.id.as_str(), "message": made["message"]}}));

    // Its message names the suggestion, and which text it is for to the user alone: an open one,
    // and one that was answered.
    let card = |token: &str| ok(get(s.port, &format!("/api/messages/{}", made["message"].as_str().unwrap()), token));
    let id = made["id"].as_str().unwrap();
    for answered in [false, true] {
        if answered {
            let accepted = ok(post(s.port, &format!("/api/rules/{id}/accept"), &user, &json!({})));
            let leads = &accepted["items"][1];
            assert_eq!((&leads["version"], &leads["text"], &leads["suggestion"]), (&json!(2), &json!("three"), &Value::Null), "{accepted}");
        }
        let mine = card(&user);
        assert_eq!((&mine["message"]["text"], &mine["message"]["record"]), (&json!("It helps."), &json!({"kind": "rules", "id": id})), "{mine}");
        assert_eq!(mine["records"]["rules"], json!({id: {"audience": "leads"}}));
        assert_eq!(card(&fx.manager)["records"]["rules"], json!({}));
    }

    for (path, token, body, code) in [
        (rules.clone(), &user, json!({"audience": "leads", "on": 1, "text": "x"}), "projects.rules_changed"),
        (rules.clone(), &user, json!({"audience": "leads", "on": 2, "text": "x".repeat(16383)}), "projects.rules_too_long"),
        (propose.clone(), &fx.manager, json!({"audience": "leads", "after": 2, "text": "three", "why": "y"}), "projects.rules_same"),
        (propose.clone(), &fx.manager, json!({"audience": "leads", "after": 1, "text": "x", "why": "y"}), "projects.rules_changed"),
        (format!("/api/rules/{id}/accept"), &user, json!({}), "projects.rules_answered"),
        (format!("/api/rules/{id}/decline"), &user, json!({}), "projects.rules_answered"),
    ] {
        let a = post(s.port, &path, token, &body);
        assert_eq!((a.status, a.code().as_str()), (422, code), "{path}: {}", a.body);
    }
    let changed = post(s.port, &rules, &user, &json!({"audience": "leads", "on": 1, "text": "x"})).json();
    assert_eq!(changed["refused"]["params"]["no"], json!("2"), "the page reads the newest: {changed}");
    // A wrong audience, a field too many, one missing.
    for body in [json!({"audience": "workers", "on": 2, "text": "x"}), json!({"audience": "leads", "on": 2, "text": "x", "state": "in_force"}), json!({"audience": "leads", "text": "x"})] {
        assert_eq!(post(s.port, &rules, &user, &body).status, 422, "{body}");
    }

    // Every other principal is refused each route, with its row.
    for (who, token) in [("the manager", &fx.manager), ("the teamlead", &fx.teamlead), ("a worker", &fx.worker), ("a blind reviewer", &fx.blind)] {
        let mut refused = vec![
            (get(s.port, &rules, token), "R2b"),
            (post(s.port, &rules, token, &json!({"audience": "leads", "on": 2, "text": "x"})), "W2b"),
            (post(s.port, &format!("/api/rules/{id}/accept"), token, &json!({})), "W2d"),
            (post(s.port, &format!("/api/rules/{}/decline", workriver::ids::RulesId::new()), token, &json!({})), "W2d"),
        ];
        if who != "the manager" {
            refused.push((post(s.port, &propose, token, &json!({"audience": "leads", "after": 2, "text": "x", "why": "y"})), "W2c"));
        }
        for (a, row) in refused {
            assert_eq!((a.status, &a.json()["refused"]["params"]["row"]), (403, &json!(row)), "{who}: {}", a.body);
        }
    }
}
