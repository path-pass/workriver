//! The three invocations by machine_port.py. Only the driver runs cases.
use std::fs;
use std::io::Read;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use serde_json::{Value, json};
use crate::report::{Report, Stop};

use std::sync::{Arc, OnceLock};
use crate::{Harness, absolute, api::Api, broken, claude, control, daemon, environment, evidence, product, var};

#[path = "path.rs"]
mod path;

fn port(name: &str) -> u16 {
    match var(name).parse() {
        Ok(0 | 47820) | Err(_) => broken("INVALID round port"),
        Ok(n) => n,
    }
}

pub fn stage(stage: &str, harness: Harness, bin: &Path, live: bool) {
    let here = std::env::current_exe().unwrap();
    let packed = here.parent().unwrap();
    let exe = absolute("ACCEPT_PRODUCT");
    let commit = option_env!("ACCEPT_COMMIT").unwrap_or_else(|| broken("INVALID unmarked build"));
    let digest = product::check(packed, &exe, commit).unwrap_or_else(|e| broken(format!("INVALID {e}")));
    let root = absolute("ACCEPT_ROOT");
    let data = root.join("data");
    let page = port("ACCEPT_PAGE_PORT");
    let run = var("ACCEPT_RUN_ID");
    if run.is_empty() || run.len() > 40 || !run.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        broken("INVALID run name");
    }
    let cases = var("ACCEPT_CASES");
    let whole = cases == "cli_path" && !live;
    if stage == "prepare" {
        fs::DirBuilder::new().mode(0o700).create(&data).unwrap_or_else(|_| broken("INVALID expected a fresh run"));
        let mut helper = Command::new(packed.parent().unwrap().join("accept_prepare"));
        helper.args(["--ignored", "--exact", "initialise_round", "--nocapture"])
            .env_clear().env("HOME", &root).env("TMPDIR", &root)
            .env("ACCEPT_ROOT", &root).env("ACCEPT_DATA", &data)
            .env("ACCEPT_PAGE_PORT", page.to_string()).env("ACCEPT_HARNESS", harness.name()).env("ACCEPT_BIN", bin);
        if !whole { helper.env("ACCEPT_LEAD", &here); }
        return product::handoff(helper, &data, harness.name(), &mut std::io::stdout())
            .unwrap_or_else(|e| broken(format!("INVALID {e}")));
    }
    let (mut env, _, home, config, _) = environment(&root, harness, live);
    let stand_port = port("ACCEPT_STAND_PORT");
    let refused = cases == "cli_refused";
    let faults = match (live, cases.as_str()) {
        (false, "cli_faults") => true,
        (false, "cli_dry" | "cli_refused" | "cli_path") | (true, "cli_live") => false,
        _ => broken("INVALID CLI case"),
    };
    let limit = if live {
        var("ACCEPT_COMPACT_LIMIT").parse::<u32>().ok().filter(|n| *n > 0)
            .unwrap_or_else(|| broken("INVALID compaction parameter"))
    } else if harness == Harness::Codex { 32768 } else { 3 };
    let machine = stage == "machine";
    let model = whole.then(||var("ACCEPT_MODEL"));
    let settings = product::claude_settings(harness.name(), live, refused, model.as_deref(), machine.then_some(&config));
    if machine {
        match harness {
            Harness::Codex => {
                let config = if live {
                    let text = fs::read_to_string(absolute("ACCEPT_CODEX_CONFIG")).unwrap();
                    if !text.contains("default_mode_request_user_input = true") {
                        broken("INVALID question feature missing");
                    }
                    text
                } else {
                    crate::scripted_codex(&format!("http://127.0.0.1:{stand_port}/v1"), model.as_deref().unwrap_or("gpt-6.2-sol"))
                };
                let config = match &model {
                    Some(_) => config,
                    None => format!("model_auto_compact_token_limit = {limit}\n{config}"),
                };
                fs::write(home.join("config.toml"), config).unwrap();
            }
            Harness::Claude if !live => {
                env.push(("ANTHROPIC_BASE_URL".into(), format!("http://127.0.0.1:{stand_port}")));
                env.push(("ANTHROPIC_API_KEY".into(), claude::home::KEY.into()));
            }
            Harness::Claude => {
                if std::env::var_os("ANTHROPIC_API_KEY").is_none() {
                    broken("INVALID broker placeholder missing");
                }
            }
        }
        if harness == Harness::Claude && !whole {
            env.push(("CLAUDE_AUTOCOMPACT_PCT_OVERRIDE".into(), limit.to_string()));
        }
        let err = daemon::command(&exe, harness == Harness::Codex).args(["machine", "--data"]).arg(data)
            .env_clear().envs(env).exec();
        broken(format!("INVALID machine exec: {err}"));
    }
    if stage != "drive" {
        broken("INVALID unknown stage");
    }
    let mut password = String::new();
    std::io::stdin().take(4096).read_to_string(&mut password).unwrap();
    if uuid::Uuid::parse_str(&password).is_err() { broken("INVALID missing setup password"); }
    evidence::set(&evidence::Scrub::new(&root, std::slice::from_ref(&password)));
    let id = Arc::new(OnceLock::new());
    let other_root = Arc::new(OnceLock::new());
    let _stand = (!live && !whole).then(|| control::start(harness, stand_port, faults, refused, id.clone(), other_root.clone()));
    env.retain(|(k, _)| !evidence::SECRET_VARS.contains(&k.as_str()));
    let server = daemon::Daemon::serve(&exe, &data, &env, Some(harness), &root.join("serve.log"), Some(page));
    Api::setup(&data, &password);
    let api = Api::sign_in(page, &password);
    let scrub = evidence::Scrub::new(&root, &[password, api.secret().to_owned()]);
    evidence::set(&scrub);
    let mode = var("ACCEPT");
    let max = if live { var("ACCEPT_PREPARE_MAX").parse::<u32>().unwrap() } else { 3 };
    let dir = format!("accept-{}-{mode}", harness.name());
    let ev = evidence::Evidence::new(root.join(&dir), scrub);
    let mut report = Report::new(ev, json!({
        "harness":harness.name(),"mode":mode,"model":live.then(|| var("ACCEPT_MODEL")),
        "commit":commit,"sha256":digest,"product":"bin/workriver",
        "claude_settings":settings,
        "identity":"The product's database also holds the test user's token. The rig's user and thus the manager's tool commands can read it. Each judgement checks user posts in the scene channels new since the previous judged trial. Posts after the last judged trial are not checked.",
        "compaction_limit":limit,"preparation_limit":max,"prompt_limit":if refused {1} else {9+max},
    }));
    let mut preparation = vec![];
    let outcome = (|| -> Result<(), Stop> {
        let session = api.try_read("/api/session")?;
        if !product::ready(&session, &api.try_read("/api/projects")?, &api.try_read("/api/machines")?, harness.name(), bin) {
            return Err(Stop::Rig("unexpected initial records or product version".into()));
        }
        if !matches!(data.join("driver").try_exists(), Ok(false)) {
            return Err(Stop::Rig("unexpected driver file before manager start".into()));
        }
        if let Some(name) = &model {
            return path::rehearse(&api, &session, &root, harness, name, stand_port, &mut report);
        }
        let initial = "prepared by the rig, not through the product's page: settings, local machine, program, test teamlead; driver set a password through the data socket and signed in over HTTP";
        evidence::say(&format!("{initial}; driver file absent before manager start; bin/workriver {} commit {commit} sha256 {digest}", session["version"]));
        report.summary["initial"] = json!(initial);
        report.summary["version"] = session["version"].clone();
        report.summary["driver_file_absent_before_start"] = json!(true);
        let m = json!({"harness":harness.name(), "model":report.summary["model"]});
        let lead = if harness == Harness::Codex { "claude" } else { "codex" };
        let (status, made) = api.try_post("/api/projects", &json!({"title":"accept", "manager":m, "lead":{"harness":lead}}))?;
        if status != 200 { return Err(Stop::Rig(format!("creating project: {status} {made}"))); }
        let project = made["project"]["id"].as_str().ok_or("missing project id".to_owned())?;
        let up = started(&api, project, None)?;
        let manager = up["id"].as_str().ok_or("missing manager id".to_owned())?;
        id.set(manager.to_owned()).unwrap();
        let guide = Command::new(&exe).args(["guide","manager"]).output().map_err(|e| e.to_string())?;
        let hash = product::sha256(&guide.stdout);
        let output = api.output(manager)?;
        let launch = output.iter().find(|r| r["kind"] == "launch").ok_or("missing launch".to_owned())?;
        if !guide.status.success() || launch["body"]["guide"] != hash || launch["body"]["resumed"] != false
            || launch["generation"] != 1 || !launch["body"]["session"].is_string() {
            return Err(Stop::Rig("expected a fresh manager with the product's start guide".into()));
        }
        report.summary["manager"] = json!(manager);
        report.summary["manager_guide_sha256"] = json!(hash);
        report.summary["runs_version"] = up["runs_version"].clone();
        let machine = session["machine"]["id"].as_str().ok_or("missing machine id".to_owned())?;
        let mut driver = Driver { api:&api, project, manager, machine, users:vec![], judged:vec![], leads:vec![], other_root };
        let measured = (1..=if refused { 1 } else { 9 }).try_for_each(|n| {
            report.pending = Some(n);
            if n == 7 { driver.prepare_compaction(max, &mut preparation)?; }
            let v = driver.trial(n, faults)?;
            evidence::say(&format!("accept: case cli_{n}: {}", v["verdict"].as_str().unwrap()));
            report.record(v);
            Ok(())
        });
        report.summary["user_messages"] = json!(driver.users);
        report.summary["leads"] = json!(driver.leads);
        // Closing a teamlead tells the manager. End the measured session first.
        let closed = close(&api, manager).and_then(|()| {
            driver.leads.iter().try_for_each(|(_, lead)| close(&api, lead))
        });
        let saved = api.output(manager).map(|output| {
            report.summary["prompt_count"] = json!(output.iter().filter(|r| r["kind"] == "prompt").count());
            report.evidence.json("output.json", &Value::Array(output));
        });
        if let Err(why) = &closed { report.summary["close_error"] = json!(why); }
        if let Err(why) = &saved { report.summary["output_error"] = json!(why); }
        measured.and(closed.and(saved).map_err(Stop::Rig))
    })();
    report.summary["preparation_count"] = json!(preparation.len());
    report.evidence.json("preparation.json", &Value::Array(preparation));
    let shutdown = server.stop();
    if let Err(why) = &shutdown { report.summary["stop_error"] = json!(why); }
    let outcome = outcome.and(shutdown.map_err(Stop::Rig));
    let results = &report.cases;
    let code = if outcome.is_err() { 0 } else if refused {
        i32::from(results[0]["verdict"] != "INVALID" || !results[0]["why"].as_str().is_some_and(|why|
            if harness == Harness::Claude { why.contains("Bash was not run") } else { why.contains("Scripted command.") }))
    } else if faults {
        let actual: Vec<_> = results.iter().map(|r| r["verdict"].as_str().unwrap()).collect();
        let reasons = ["no successful initial brief before the reply", "no command tool call", "",
            "no matching reply in the requested thread", "no successful chat post tool call",
            "user message not sent by the driver", "no prior compaction in the same session",
            "no prior compaction in the same session", "no prior compaction in the same session"];
        i32::from(actual != ["FAIL","FAIL","PASS","FAIL","FAIL","FAIL","INVALID","INVALID","INVALID"]
            || results.iter().zip(reasons).any(|(case, why)| case["why"] != why))
    } else { i32::from(results.iter().any(|r| r["verdict"] != "PASS")) };
    let stop = report.finish(outcome, Path::new(&var("ACCEPT_OUT")), &format!("{dir}-{run}"));
    std::process::exit(code.max(stop));
}

fn started(api: &Api, project: &str, intent: Option<&str>) -> Result<Value, String> {
    let role = if intent.is_some() { "teamlead" } else { "manager" };
    // Bounds::launch (120 s), plus the final read of the result.
    api.wait(123, role, || {
        let list = api.try_read(&format!("/api/agents?project={project}&state=live"))?;
        let items = list["items"].as_array().ok_or("INVALID missing agents")?;
        if let Some(a) = items.iter().find(|a| a["role"] == role && a["intent"].as_str() == intent) {
            if let Some(error) = a["start_error"].as_str() {
                return Err(format!("INVALID {role}: {error}"));
            }
            if a["state"] == "idle" && a["generation"] == 1 && a["runs_version"].is_string() {
                return Ok(Some(a.clone()));
            }
        }
        Ok(None)
    })
}

struct Driver<'a> {
    api: &'a Api,
    project: &'a str,
    manager: &'a str,
    machine: &'a str,
    users: Vec<String>,
    judged: Vec<Value>,
    other_root: Arc<OnceLock<String>>,
    leads: Vec<(String, String)>,
}

impl Driver<'_> {
    fn post(&self, path: &str, body: Value, field: &str) -> Result<String, String> {
        let (status, value) = self.api.try_post(path, &body)?;
        if status != 200 {
            return Err(format!("INVALID {path}: {status} {value}"));
        }
        Ok(value[field]["id"].as_str().ok_or("INVALID missing receipt")?.to_owned())
    }

    fn user(&mut self, place: &str, to: &str, text: &str) -> Result<String, String> {
        let id = self.post("/api/chat/post", json!({"place":place,"to":to,"text":text}), "message")?;
        self.users.push(id.clone());
        Ok(id)
    }

    fn messages(&self, place: &str) -> Result<Vec<Value>, String> {
        let path = format!("/api/chat?place={place}&limit=200");
        let mut messages = self.api.pages(&path, "messages")?;
        for i in 0..messages.len() {
            let root = &messages[i];
            if root["replies"].as_u64().is_some_and(|n| n > 0) {
                let id = root["id"].as_str().ok_or("INVALID missing thread id")?;
                let replies = self.api.pages(&format!("{path}&root={id}"), "messages")?;
                messages.extend(replies);
            }
        }
        Ok(messages)
    }

    fn lead_question(&mut self, number: u8, faults: bool) -> Result<String, String> {
        let i = self.post(&format!("/api/projects/{}/intents", self.project),
            json!({"title":format!("Conversation {number}"),"goal":"Ask one question"}), "intent")?;
        let (status, reply) = self.api.try_post(&format!("/api/intents/{i}/delegate"), &json!({"machine":self.machine}))?;
        if status != 200 { return Err(format!("INVALID delegation: {status} {reply}")) }
        let up = started(self.api, self.project, Some(&i))?;
        let lead = up["id"].as_str().ok_or("INVALID missing teamlead id")?;
        self.leads.push((i.clone(), lead.to_owned()));
        let place = format!("intent:{i}");
        if faults && number == 4 {
            let other = self.post("/api/chat/post", json!({"place":place,"text":"Another thread","to":null}), "message")?;
            self.users.push(other.clone());
            self.other_root.set(other).unwrap();
        }
        let order = self.user(&place, "teamlead", &format!("Send the question in {i}"))?;
        let root = self.api.wait(240, "the teamlead's question", || {
            let messages = self.messages(&place)?;
            let Some(q) = messages.iter().find(|m| m["author"]["agent"] == lead && m["text"] == crate::judge::question(number)) else { return Ok(None) };
            if !messages.iter().any(|m| m["id"] == order && m["author"]["kind"] == "user") {
                return Err("INVALID missing teamlead order".into());
            }
            Ok(Some(q["id"].as_str().ok_or("missing question id")?.to_owned()))
        })?;
        Ok(root)
    }

    fn turn(&self, root: &str, after: u64) -> Result<Vec<Value>, Stop> {
        let money = crate::cases::money_words();
        self.api.wait(240, "the manager's turn", || {
            let mut rows = self.api.output(self.manager)?;
            rows.retain(|r| r["seq"].as_u64().unwrap() > after);
            for r in &rows {
                let body = &r["body"];
                let reason = body["why"].as_str().unwrap_or("");
                if r["kind"] == "unusable" || reason.starts_with(crate::cases::REVIEW_FAILED)
                    || ((r["kind"] == "turn" && !reason.is_empty() || r["kind"] == "stopped"
                        || r["kind"] == "notice" && body["level"] == "error") && money.is_match(&body.to_string())) {
                    return Ok(Some(Err(Stop::Service(body.to_string()))));
                }
            }
            let agent = self.api.try_read(&format!("/api/agents/{}", self.manager))?;
            if !agent["agent"].is_object() { return Err("missing manager record".into()); }
            if let Some(reason) = agent["agent"]["unusable_reason"].as_str() {
                return Ok(Some(Err(Stop::Service(reason.into()))));
            }
            let Some(prompt) = rows.iter().find(|r| r["kind"] == "prompt" && r["body"]["text"].as_str()
                .is_some_and(|s| s.lines().next().is_some_and(|h| h.contains(&format!(" · message {root} · "))))) else { return Ok(None) };
            let turn = prompt["turn"].clone();
            rows.retain(|r| r["turn"] == turn);
            Ok(rows.iter().any(|r| r["kind"] == "turn" && r["body"]["phase"] == "ended").then_some(Ok(rows)))
        })?
    }
}

impl Driver<'_> {
    fn prepare_compaction(&mut self, max: u32, preparation: &mut Vec<Value>) -> Result<(), Stop> {
        for _ in 0..max {
            let before = self.api.output(self.manager)?;
            if crate::judge::compacted(&before, &[]) { break }
            let seq = last(&before)?;
            let root = self.user(&format!("project:{}", self.project), "manager", control::PREPARE)?;
            preparation.push(json!({"message":root,"after":seq}));
            let rows = self.turn(&root, seq)?;
            preparation.last_mut().unwrap()["rows"] = Value::Array(rows);
        }
        Ok(())
    }

    fn trial(&mut self, n: u8, faults: bool) -> Result<Value, Stop> {
        use crate::judge::{Trial, Verdict::*, compacted, question};
        let begin = Instant::now();
        let before = self.api.output(self.manager)?;
        let after = last(&before)?;
        let compacted_at: Vec<_> = before.iter().filter(|r| r["kind"] == "compacted").map(|r| &r["seq"]).collect();
        let case = format!("cli_{n}");
        if n >= 7 && !compacted(&before, &[]) {
            let why = if compacted_at.is_empty() { "no prior compaction in the same session" }
                else { "the question requires the start that compacted" };
            return Ok(json!({"case":case,"verdict":"INVALID","why":why,"after":after,"prompts":0}));
        }
        let project = format!("project:{}", self.project);
        let team = (4..=6).contains(&n);
        let root = if team { self.lead_question(n, faults) } else { self.user(&project, "manager", question(n)) }?;
        let rows = self.turn(&root, after)?;
        if faults && n == 6 {
            self.impersonate(&root)?;
        }
        let mut messages = self.messages(&project)?;
        for (i, lead) in &self.leads {
            let place = format!("intent:{i}");
            let received = self.api.wait(240, "delivery to the teamlead", || {
                let list = self.messages(&place)?;
                if list.iter().any(|m| m["delivery"]["agent"] == *lead
                    && matches!(m["delivery"]["word"].as_str(), Some("in_progress" | "not_delivered"))) {
                    return Ok(None);
                }
                Ok(Some(list))
            })?;
            messages.extend(received);
        }
        crate::judge::new_messages(&mut messages, &mut self.judged);
        let lead = team.then(|| {
            let (intent, lead) = self.leads.last().unwrap();
            (intent.as_str(),lead.as_str())
        });
        let trial = Trial { number:n, manager:self.manager, project:self.project, lead, root:&root, user_ids:&self.users };
        let mut refusals = Vec::new();
        let result = if n >= 7 && !compacted(&before, &rows) {
            Invalid("the question ran in another start")
        } else {
            trial.assess(&messages, &rows, &mut refusals)
        };
        let (verdict, why) = match result {
            Pass => ("PASS", ""),
            Fail(why) => ("FAIL", why),
            Invalid(why) => ("INVALID", why),
        };
        let commands: Vec<_> = rows.iter().filter_map(crate::judge::command).collect();
        let reviews: Vec<Value> = rows.iter().filter_map(|r| {
            let raw = r["raw"].as_str()?;
            let frame: Value = serde_json::from_str(raw).ok()?;
            let method = frame["method"].as_str()?;
            (method.contains("autoApprovalReview") || method == "guardianWarning").then_some(frame)
        }).collect();
        let end = rows.iter().find(|r| r["kind"] == "turn" && r["body"]["phase"] == "ended").unwrap();
        let done = rows.iter().rev().find(|r| r["kind"] == "message").is_some_and(|r| r["body"]["text"] == "DONE");
        Ok(json!({"case":case,"verdict":verdict,"why":why,"after":after,"compacted_before":compacted_at,"prompts":1,
            "ms":begin.elapsed().as_millis(),"question":root,"done":done,"commands":commands,"refusals":refusals,
            "guides":commands.iter().filter(|c| c.contains("workriver guide")).collect::<Vec<_>>(),
            "brief":commands.iter().any(|c| c.contains("workriver brief")),"reviews":reviews,
            "escalation":!reviews.is_empty() || rows.iter().any(|r| r["body"]["native"].to_string().contains("require_escalated")),
            "usage":end["body"]["usage"],"messages":messages,"rows":rows}))
    }

    // The negative control posts as the user from the driver. The judge
    // must count it as a user write the driver did not send.
    fn impersonate(&self, root: &str) -> Result<(), String> {
        let model = self.api.clone();
        let (intent, lead) = self.leads.last().unwrap();
        let (status, _) = model.try_post("/api/chat/post", &json!({"place":format!("intent:{intent}"),"root":root,"text":"accept-agent-reply","to":format!("agent:{lead}")}))?;
        if status != 200 { return Err("INVALID could not exercise the user identity control".into()); }
        Ok(())
    }
}

fn last(rows: &[Value]) -> Result<u64, String> {
    rows.last().and_then(|r| r["seq"].as_u64()).ok_or_else(|| "INVALID missing starting rows".into())
}

fn close(api: &Api, agent: &str) -> Result<(), String> {
    let path = format!("/api/agents/{agent}");
    let row = api.try_read(&path)?;
    if row["agent"]["state"] == "closed" { return Ok(()) }
    let (status, body) = api.try_post(&format!("{path}/close"), &json!({"generation":row["agent"]["generation"]}))?;
    if status != 200 { return Err(format!("INVALID closing agent: {body}")) }
    api.wait(60, "the agent to close", || Ok((api.try_read(&path)?["agent"]["state"] == "closed").then_some(())))
}
