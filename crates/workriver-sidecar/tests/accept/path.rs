//! A single project, using the page identity only for setup, one post and the gate.
use super::{Driver, started};
use crate::{
    Harness,
    api::Api,
    control, path_script,
    path_verdict::{Scene, Wait, git, models, pending, rows, settled},
    report::{Report, Stop},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, OnceLock},
};

pub(super) fn run(
    api: &Api,
    session: &Value,
    root: &Path,
    harness: Harness,
    model: &str,
    stand: Option<u16>,
    report: &mut Report,
) -> Result<(), Stop> {
    let machine = session["machine"]["id"].as_str().ok_or("missing machine".to_owned())?;
    let base = root.join("notes");
    git(root, &["init", "--bare", "-b", "main", "origin"])?;
    git(root, &["clone", "origin", "notes"])?;
    git(&base, &["config", "user.name", "test"])?;
    git(&base, &["config", "user.email", "test@example.org"])?;
    fs::write(base.join("notes.txt"), "red\n").map_err(|e| e.to_string())?;
    git(&base, &["add", "notes.txt"])?;
    git(&base, &["commit", "-m", "red"])?;
    git(&base, &["push", "origin", "main"])?;
    let first = git(&base, &["rev-parse", "main"])?;

    let repo = Arc::new(OnceLock::<String>::new());
    let registered = repo.clone();
    let (dir, me) = (root.display().to_string(), machine.to_owned());
    let mut script = None;
    let _stand = stand.map(|port| {
        control::serve(harness, port, false, move |text, out| {
            let Some(repo) = registered.get() else { return (None, false) };
            let script = script.get_or_insert_with(|| path_script::Script::new(harness.name(), &dir, &me, repo));
            (script.next(text, out.trim_end_matches('>')), false)
        })
    });
    let program = json!({"harness":harness.name(),"model":model});
    let (status, made) = api.try_post("/api/projects", &json!({"title":"notes","manager":program,"lead":program}))?;
    if status != 200 {
        return Err(Stop::Rig(format!("create project: {made}")));
    }
    let project = made["project"]["id"].as_str().ok_or("missing project id".to_owned())?;
    let up = started(api, project, None)?;
    let manager = up["id"].as_str().ok_or("missing manager".to_owned())?;
    let mut driver = Driver {
        api,
        project,
        manager,
        machine,
        users: vec![],
        judged: vec![],
        leads: vec![],
        other_root: Arc::default(),
    };
    let id = driver.post(
        &format!("/api/projects/{project}/repositories"),
        json!({"name":"notes","source":{"kind":"local","path":base,"machine":machine}}),
        "repository",
    )?;
    repo.set(id.clone()).unwrap();
    let opening = format!("{} Use {} with {model} for everyone.", path_script::OPEN, harness.name());
    let post = driver.user(&format!("project:{project}"), "manager", &opening)?;
    let scene = Scene {
        root,
        first: first.trim(),
        project,
        repo: &id,
        manager,
        post: &post,
    };
    report.summary["model"] = json!(model);
    report.summary["identity"] = json!("All user actions must match the driver's own receipts.");
    for field in ["compaction_limit", "preparation_limit", "prompt_limit"] {
        report.summary.as_object_mut().unwrap().remove(field);
    }
    let mut record = json!({"case":"cli_path","project":project,"repository":id,"post":post,"first":scene.first});
    let result = driver.walk(&scene, harness.name(), model, &mut record);
    let (log, omitted) = api.log.lock().unwrap().case();
    report.evidence.json("api.json", &json!({"exchanges":log,"omitted":omitted}));
    let mut count = 0;
    let agents = driver.agents("live")?.into_iter().chain(driver.agents("closed")?);
    for a in agents {
        let id = a["id"].as_str().ok_or("missing agent".to_owned())?;
        let output = api.output(id)?;
        if stand.is_some() && harness == Harness::Claude {
            let requests = output.iter().filter(|row| row["kind"] == "request").count();
            let refusals: Vec<_> = output
                .iter()
                .filter(|row| row["kind"] == "notice")
                .map(|row| &row["body"]["text"])
                .collect();
            crate::evidence::say(&format!(
                "accept: Claude {} requests {requests}, notices {}",
                a["role"],
                json!(refusals)
            ));
        }
        count += output.iter().filter(|row| row["kind"] == "prompt").count();
        report.evidence.json(&format!("output-{id}.json"), &Value::Array(output));
    }
    report.summary["delivered_prompts"] = json!(count);
    let verdict = match &result {
        Ok(()) => "PASS",
        Err(reason) if reason.starts_with("INVALID") => "INVALID",
        Err(_) => "FAIL",
    };
    record["verdict"] = json!(verdict);
    record["why"] = json!(result.err());
    crate::evidence::say(&format!(
        "accept: cli_path {verdict}, {count} prompts, reason {}",
        record["why"]
    ));
    report.record(record);
    let (status, _) = api.try_post(
        &format!("/api/agents/{manager}/close"),
        &json!({"generation":up["generation"]}),
    )?;
    if status != 200 {
        return Err(Stop::Rig("manager close refused".into()));
    }
    api.wait(8, "manager close", || {
        Ok((api.try_read(&format!("/api/agents/{manager}"))?["agent"]["state"] == "closed").then_some(()))
    })?;
    Ok(())
}

impl Driver<'_> {
    fn list(&self, path: &str) -> Result<Vec<Value>, String> {
        Ok(rows(&self.api.try_read(path)?, "items")?.to_vec())
    }

    fn agents(&self, state: &str) -> Result<Vec<Value>, String> {
        self.list(&format!("/api/agents?project={}&state={state}", self.project))
    }

    // A new subscription begins with a notice. Switch its deadline only when
    // the step changes, never on a stream event or a model tool call.
    fn snapshot(&self) -> Result<Value, String> {
        let mut waiting = Wait::Model;
        let (mut agents, mut r) = loop {
            let limit = waiting.seconds().map(std::time::Duration::from_secs);
            let (next, live, r) = self.api.observe(limit, "team", || {
                let live = self.agents("live")?;
                let r = if settled(&live)? { self.records()? } else { Value::Null };
                let next = pending(&live, &r)?;
                Ok((next.as_ref() != Some(&waiting)).then_some((next, live, r)))
            })?;
            match next {
                Some(step) => waiting = step,
                None => break (live, r),
            }
        };
        agents.extend(self.agents("closed")?);
        let p = self.project;
        let id = r["intent"]["id"].as_str().ok_or("INVALID missing intent")?;
        let mut messages = self.messages(&format!("project:{p}"))?;
        messages.extend(self.messages(&format!("intent:{id}"))?);
        r["agents"] = Value::Array(agents);
        r["projects"] = Value::Array(self.list("/api/projects")?);
        r["repositories"] = Value::Array(self.list(&format!("/api/projects/{p}/repositories"))?);
        r["messages"] = Value::Array(messages);
        Ok(r)
    }

    fn records(&self) -> Result<Value, String> {
        let p = self.project;
        let mut intents = self.list(&format!("/api/projects/{p}/intents?state=under_way"))?;
        intents.extend(self.list(&format!("/api/projects/{p}/intents?state=ended"))?);
        let [intent] = &intents[..] else {
            return Err(format!("expected one intent, got {}", intents.len()));
        };
        let id = intent["id"].as_str().ok_or("INVALID missing intent")?;
        let path = format!("/api/intents/{id}");
        let mut r = self.api.try_read(&path)?;
        if let Some(reason) = r["team"]["fail_reason"].as_str() {
            return Err(format!("INVALID team: {reason}"));
        }
        let mut tasks = vec![];
        for t in self.list(&format!("{path}/tasks"))? {
            let task = t["id"].as_str().ok_or("INVALID missing task")?;
            tasks.push(self.api.try_read(&format!("/api/tasks/{task}"))?["task"].take());
        }
        r["tasks"] = Value::Array(tasks);
        Ok(r)
    }

    fn walk(&self, scene: &Scene<'_>, harness: &str, model: &str, record: &mut Value) -> Result<(), String> {
        record["before"] = self.snapshot()?;
        let before = &record["before"];
        scene.user(before, None)?;
        let checked = scene.reviewed(before)?.to_owned();
        models(rows(before, "agents")?, harness, model)?;
        let gate = rows(before, "tasks")?
            .iter()
            .find(|t| t["kind"] == "gate" && t["state"] == "waiting")
            .and_then(|g| g["id"].as_str())
            .ok_or("gate not waiting")?;
        for dir in ["origin", "notes"] {
            if git(&scene.root.join(dir), &["rev-parse", "refs/heads/main"])?.trim() != scene.first {
                return Err("main changed before gate".into());
            }
        }
        let answer = self.post(&format!("/api/tasks/{gate}/answer"), json!({"result":"pass"}), "answer")?;
        record["answer"] = json!(answer);
        record["after"] = self.snapshot()?;
        let after = &record["after"];
        scene.finish(after, &answer)?;
        scene.controls(after, &answer)?;
        if scene.reviewed(after)? != checked {
            return Err("changed after gate".into());
        }
        models(rows(after, "agents")?, harness, model)
    }
}
