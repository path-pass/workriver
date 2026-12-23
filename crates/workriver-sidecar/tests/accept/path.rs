//! A single project, using the page identity for setup, one post, approvals and the gate.
use super::{Driver, started};
use crate::{
    Harness,
    api::Api,
    control, path_script,
    path_verdict::{Scene, Wait, approval_receipts, check_request, close_team, git, models, pending, rows, settled, tool_refusal},
    report::{Report, Stop},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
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
    if stand.is_some() && (model.is_empty() || !model.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))) {
        return Err(Stop::Rig("invalid model id for scripted commands".into()));
    }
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
    let mut cards = Cards::default();
    let issued = cards.issued.clone();
    let mut script = None;
    let _stand = stand.map(|port| {
        let model = model.to_owned();
        control::serve(harness, port, false, move |text, out| {
            let Some(repo) = registered.get() else { return (None, false) };
            let script = script.get_or_insert_with(|| path_script::Script::new(harness.name(), &model, &dir, &me, repo));
            let command = script.next(text, out.trim_end_matches('>'));
            if harness == Harness::Claude
                && let Some(cmd) = &command
            {
                issued.lock().unwrap().push(cmd.clone());
            }
            (command, false)
        })
    });
    let program = json!({"harness":harness.name(),"model":model});
    let (status, made) = api.try_post("/api/projects", &json!({"title":"notes","manager":program,"lead":program}))?;
    if status != 200 {
        return Err(Stop::Rig(format!("create project: {made}")));
    }
    let project = made["project"]["id"].as_str().ok_or("missing project id".to_owned())?;
    let measured = (|| -> Result<(), Stop> {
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
        let opening = format!("{} Use {} with {model} for everyone. Pass the model explicitly when starting each worker.", path_script::OPEN, harness.name());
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
        let result = driver.walk(&scene, harness.name(), model, &mut record, &mut cards);
        record["approvals"] = json!(cards.receipts);
        report.summary["approval_count"] = json!(cards.receipts.len());
        let (log, omitted) = api.log.lock().unwrap().case();
        report.evidence.json("api.json", &json!({"exchanges":log,"omitted":omitted}));
        let mut manager_check = Err("INVALID missing manager output".to_owned());
        let mut count = 0;
        let mut refusals = vec![];
        let agents = driver.agents("live")?.into_iter().chain(driver.agents("closed")?);
        for a in agents {
            let id = a["id"].as_str().ok_or("missing agent".to_owned())?;
            let output = api.output(id)?;
            if id == manager && result.is_ok() {
                let guide = std::process::Command::new(crate::absolute("ACCEPT_PRODUCT"))
                    .args(["guide", "manager"]).output().map_err(|e| e.to_string())?;
                if !guide.status.success() {
                    return Err(Stop::Rig("cannot read manager guide".into()));
                }
                let hash = crate::product::sha256(&guide.stdout);
                report.summary["manager_guide_sha256"] = json!(hash);
                manager_check = scene.manager_output(&record["after"], &output, &hash);
            }
            for row in &output {
                if let Some(reason) = tool_refusal(row) {
                    refusals.push(json!({"agent":id, "seq":row["seq"], "reason":reason}));
                }
            }
            if stand.is_some() && harness == Harness::Claude {
                let requests = output.iter().filter(|row| row["kind"] == "request").count();
                let notices: Vec<_> = output
                    .iter()
                    .filter(|row| row["kind"] == "notice")
                    .map(|row| &row["body"]["text"])
                    .collect();
                crate::evidence::say(&format!(
                    "accept: Claude {} requests {requests}, notices {}",
                    a["role"],
                    json!(notices)
                ));
            }
            count += output.iter().filter(|row| row["kind"] == "prompt").count();
            report.evidence.json(&format!("output-{id}.json"), &Value::Array(output));
        }
        report.summary["delivered_prompts"] = json!(count);
        if stand.is_some() && harness == Harness::Claude {
            crate::evidence::say(&format!(
                "accept: {} approvals. {}",
                cards.receipts.len(),
                report.summary["claude_settings"]
            ));
        }
        let result = result.and(manager_check);
        let verdict = match &result {
            Ok(()) => "PASS",
            Err(reason) if reason.starts_with("INVALID") => "INVALID",
            Err(_) => "FAIL",
        };
        if !refusals.is_empty() {
            record["tool_refusals"] = json!(refusals);
            if stand.is_some() {
                crate::evidence::say(&format!("accept: tool refusals {}", record["tool_refusals"]));
            }
        }
        record["verdict"] = json!(verdict);
        record["why"] = json!(result.err());
        crate::evidence::say(&format!(
            "accept: cli_path {verdict}, {count} prompts, reason {}",
            record["why"]
        ));
        report.record(record);
        Ok(())
    })();
    // Freeze the verdict and evidence before the user's cleanup actions.
    let closed = api.try_read(&format!("/api/agents?project={project}&state=live")).and_then(|live| {
        close_team(rows(&live, "items")?.to_vec(), |id| super::close(api, id, 8))
    });
    if let Err(why) = &closed {
        report.summary["close_error"] = json!(why);
    }
    measured.and(closed.map_err(Stop::Rig))
}

#[derive(Default)]
struct Cards {
    issued: Arc<Mutex<Vec<String>>>,
    receipts: HashMap<String, String>,
}

impl Driver<'_> {
    fn approvals(&self, cards: &mut Cards) -> Result<(), String> {
        let needs = self.api.try_read("/api/needs")?;
        for item in rows(&needs, "approvals")? {
            let id = item["approval"]["id"].as_str().ok_or("INVALID approval id")?;
            if cards.receipts.contains_key(id) {
                continue;
            }
            let path = format!("/api/approvals/{id}");
            let card = &self.api.try_read(&path)?["approval"];
            let (status, v) = self.api.try_get(&format!("{path}/request"))?;
            // The page's full request comes from the output copy; it can trail the card.
            if status == 404 && v["refused"]["code"] == "inputs.request_not_here" {
                continue;
            }
            if status != 200 {
                return Err(format!("INVALID reading approval {status}"));
            }
            let command = card["summary"].as_str().ok_or("INVALID missing command")?;
            // A card cannot authorize itself. Only a command actually issued by
            // the scripted client has an independent copy for comparison.
            let expected = {
                let mut issued = cards.issued.lock().unwrap();
                let index = issued
                    .iter()
                    .position(|c| c == command)
                    .ok_or_else(|| format!("unverified approval {id}"))?;
                issued.swap_remove(index)
            };
            check_request(card, &v["request"], &expected)?;
            let (status, given) = self.api.try_post(&format!("{path}/answer"), &json!({"option":"accept"}))?;
            if status != 200 {
                return Err(format!("INVALID approval answer {status}"));
            }
            let receipt = given["answer"].as_str().ok_or("INVALID missing approval receipt")?;
            cards.receipts.insert(id.into(), receipt.into());
        }
        Ok(())
    }

    fn list(&self, path: &str) -> Result<Vec<Value>, String> {
        Ok(rows(&self.api.try_read(path)?, "items")?.to_vec())
    }

    fn agents(&self, state: &str) -> Result<Vec<Value>, String> {
        self.list(&format!("/api/agents?project={}&state={state}", self.project))
    }

    // A new subscription begins with a notice. Switch its deadline only when
    // the step changes, never on a stream event or a model tool call.
    fn snapshot(&self, cards: &mut Cards) -> Result<Value, String> {
        let mut waiting = Wait::Model;
        let (mut agents, mut r) = loop {
            let limit = waiting.seconds().map(std::time::Duration::from_secs);
            let (next, live, r) = self.api.observe(limit, "team", || {
                let live = self.agents("live")?;
                if live.iter().any(|a| a["state"] == "blocked") {
                    self.approvals(cards)?;
                }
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
        approval_receipts(&messages, &cards.receipts)?;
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

    fn walk(&self, scene: &Scene<'_>, harness: &str, model: &str, record: &mut Value, cards: &mut Cards) -> Result<(), String> {
        record["before"] = self.snapshot(cards)?;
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
        record["after"] = self.snapshot(cards)?;
        let after = &record["after"];
        scene.finish(after, &answer)?;
        scene.controls(after, &answer)?;
        if scene.reviewed(after)? != checked {
            return Err("changed after gate".into());
        }
        models(rows(after, "agents")?, harness, model)
    }
}
