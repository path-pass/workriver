//! The three invocations by machine_port.py. Only the driver runs cases.
use std::fs;
use std::io::Read;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use serde_json::{Value, json};

use std::sync::{Arc, OnceLock};
use crate::{Harness, absolute, api::Api, broken, claude, control, daemon, environment, evidence, product, var};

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
    if stage == "prepare" {
        fs::DirBuilder::new().mode(0o700).create(&data).unwrap_or_else(|_| broken("INVALID expected a fresh run"));
        let mut helper = Command::new(packed.parent().unwrap().join("accept_prepare"));
        helper.args(["--ignored", "--exact", "initialise_round", "--nocapture"])
            .env_clear().env("HOME", &root).env("TMPDIR", &root)
            .env("ACCEPT_ROOT", &root).env("ACCEPT_DATA", &data)
            .env("ACCEPT_PAGE_PORT", page.to_string()).env("ACCEPT_HARNESS", harness.name()).env("ACCEPT_BIN", bin).env("ACCEPT_LEAD", &here);
        return product::handoff(helper, &data, harness.name(), &mut std::io::stdout())
            .unwrap_or_else(|e| broken(format!("INVALID {e}")));
    }
    let (mut env, _, home, config, _) = environment(&root, harness, live);
    let stand_port = port("ACCEPT_STAND_PORT");
    let cases = var("ACCEPT_CASES");
    let refused = cases == "cli_refused";
    let rules = harness == Harness::Claude && !live && !refused;
    let faults = match (live, cases.as_str()) {
        (false, "cli_faults") => true,
        (false, "cli_dry" | "cli_refused") | (true, "cli_live") => false,
        _ => broken("INVALID CLI case"),
    };
    let limit = if live {
        var("ACCEPT_COMPACT_LIMIT").parse::<u32>().ok().filter(|n| *n > 0)
            .unwrap_or_else(|| broken("INVALID compaction parameter"))
    } else if harness == Harness::Codex { 32768 } else { 3 };
    if stage == "machine" {
        match harness {
            Harness::Codex => {
                let config = if live {
                    let text = fs::read_to_string(absolute("ACCEPT_CODEX_CONFIG")).unwrap();
                    if !text.contains("default_mode_request_user_input = true") {
                        broken("INVALID question feature missing");
                    }
                    text
                } else {
                    crate::scripted_codex(&format!("http://127.0.0.1:{stand_port}/v1"))
                };
                fs::write(home.join("config.toml"), format!("model_auto_compact_token_limit = {limit}\n{config}")).unwrap();
            }
            Harness::Claude if !live => {
                if rules {
                    let allow = ["Bash(workriver brief)", "Bash(workriver chat post:*)"];
                    fs::write(config.join("settings.json"), json!({"permissions":{"allow":allow}}).to_string()).unwrap();
                }
                env.push(("ANTHROPIC_BASE_URL".into(), format!("http://127.0.0.1:{stand_port}")));
                env.push(("ANTHROPIC_API_KEY".into(), claude::home::KEY.into()));
            }
            Harness::Claude => {
                if std::env::var_os("ANTHROPIC_API_KEY").is_none() {
                    broken("INVALID broker placeholder missing");
                }
            }
        }
        if harness == Harness::Claude {
            env.push(("CLAUDE_AUTOCOMPACT_PCT_OVERRIDE".into(), limit.to_string()));
        }
        let err = daemon::command(&exe, harness == Harness::Codex).args(["machine", "--data"]).arg(data)
            .env_clear().envs(env).exec();
        broken(format!("INVALID machine exec: {err}"));
    }
    if stage != "drive" {
        broken("INVALID unknown stage");
    }
    let mut token = String::new();
    std::io::stdin().take(4096).read_to_string(&mut token).unwrap();
    if token.is_empty() || token.len() == 4096 {
        broken("INVALID missing prepared user");
    }
    let api = Api::prepared(page, token);
    let scrub = evidence::Scrub::new(&root, &[api.secret().to_owned()]);
    evidence::set(&scrub);
    let id = Arc::new(OnceLock::new());
    let other_root = Arc::new(OnceLock::new());
    let _stand = (!live).then(|| control::start(harness, stand_port, faults, refused, id.clone(), other_root.clone()));
    env.retain(|(k, _)| !evidence::SECRET_VARS.contains(&k.as_str()));
    let server = daemon::Daemon::serve(&exe, &data, &env, Some(harness), &root.join("serve.log"), Some(page));
    let session = api.read("/api/session");
    if !product::ready(&session, &api.read("/api/projects"), &api.read("/api/machines"), harness.name(), bin) {
        broken("INVALID unexpected initial records or product version");
    }
    if !matches!(data.join("driver").try_exists(), Ok(false)) {
        broken("INVALID user file not removed before manager start");
    }
    evidence::say(&format!("prepared by the rig, not through the product's page: settings, local machine, {} program, test teamlead, standing user; driver file absent before manager start; bin/workriver {} commit {commit} sha256 {digest}", harness.name(), session["version"]));
    let model = live.then(|| var("ACCEPT_MODEL"));
    let m = json!({"harness":harness.name(), "model":model});
    let lead = if harness == Harness::Codex { "claude" } else { "codex" };
    let (status, made) = api.post("/api/projects", &json!({"title":"accept", "manager":m, "lead":{"harness":lead}}));
    if status != 200 {
        broken(format!("INVALID creating project: {status} {made}"));
    }
    let project = made["project"]["id"].as_str().unwrap_or_else(|| broken("INVALID no project id"));
    let up = started(&api, project, None);
    id.set(up["id"].as_str().unwrap().to_owned()).unwrap();
    let mode = var("ACCEPT");
    let max = if live { var("ACCEPT_PREPARE_MAX").parse::<u32>().unwrap() } else { 3 };
    let manager = id.get().unwrap();
    let guide = Command::new(&exe).args(["guide","manager"]).output().unwrap();
    let hash = product::sha256(&guide.stdout);
    let initial = api.output(manager);
    let launch = initial.iter().find(|r| r["kind"] == "launch")
        .unwrap_or_else(|| broken("INVALID missing launch"));
    if !guide.status.success() || launch["body"]["guide"] != hash || launch["body"]["resumed"] != false
        || launch["generation"] != 1 || !launch["body"]["session"].is_string() {
        broken("INVALID expected a fresh manager with the product's start guide");
    }
    let mut driver = Driver { api:&api, project, manager, machine:session["machine"]["id"].as_str().unwrap(), users:vec![], leads:vec![], other_root };
    let mut results = vec![];
    let mut preparation = vec![];
    let mut stopped = None;
    for n in 1..=if refused { 1 } else { 9 } {
        let result = if n == 7 {
            driver.prepare_compaction(max, &mut preparation).and_then(|_| driver.trial(n, faults))
        } else { driver.trial(n, faults) };
        match result {
            Ok(v) => {
                evidence::say(&format!("accept: case cli_{n}: {}", v["verdict"].as_str().unwrap()));
                results.push(v);
            }
            Err(reason) => { stopped = Some(reason); break }
        }
    }
    // Closing a teamlead tells the manager. End the measured session
    // first so cleanup cannot prompt the model.
    close(&api, manager);
    for (_, lead) in &driver.leads { close(&api, lead) }
    let output = api.output(manager);
    let prompt_count = output.iter().filter(|r| r["kind"] == "prompt").count();
    let dir = format!("accept-{}-{mode}", harness.name());
    let ev = evidence::Evidence::new(root.join(&dir), scrub);
    ev.json("output.json", &json!(output));
    ev.json("preparation.json", &json!(preparation));
    for r in &mut results {
        ev.json(&format!("cases/{}.json", r["case"].as_str().unwrap()), r);
        for field in ["rows","messages","reviews","commands"] { r.as_object_mut().unwrap().remove(field); }
    }
    let code = if stopped.is_some() { 3 } else if refused {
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
    let summary = json!({"harness":harness.name(),"mode":mode,"model":model,"runs_version":up["runs_version"],
        "manager_guide_sha256":hash,"commit":commit,"sha256":digest,"product":"bin/workriver","version":session["version"],
        "claude_settings":rules.then_some("The stand-in cannot run auto mode’s safety check. The only change to the product’s Claude launch is to allow Bash(workriver brief) and Bash(workriver chat post:*) in the temporary user settings."),
        "initial":"prepared by the rig, not through the product's page: settings, local machine, program, test teamlead, standing user",
        "driver_file_absent_before_start":true,
        "identity":"The product's database also holds the test user's token. The rig's user and thus the manager's tool commands can read it. Each verdict checks only new user writes in the scene channels during that trial.",
        "user_messages":driver.users,"manager":manager,"leads":driver.leads,
        "compaction_limit":limit,"preparation_limit":max,"prompt_count":prompt_count,"prompt_limit":if refused {1} else {9+max},"preparation_count":preparation.len(),
        "cases":results,"stopped":stopped});
    ev.json("summary.json", &summary);
    server.stop().unwrap_or_else(|e| broken(e));
    let run = var("ACCEPT_RUN_ID");
    if run.is_empty() || run.len() > 40 || !run.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        broken("INVALID run name");
    }
    ev.pack(Path::new(&var("ACCEPT_OUT")), &format!("{dir}-{run}"));
    std::process::exit(code);
}

fn started(api: &Api, project: &str, intent: Option<&str>) -> Value {
    let role = if intent.is_some() { "teamlead" } else { "manager" };
    // Bounds::launch (120 s), plus the final read of the result.
    api.wait(123, role, || {
        let list = api.read(&format!("/api/agents?project={project}&state=live"));
        let items = list["items"].as_array().unwrap_or_else(|| broken("INVALID missing agents"));
        if let Some(a) = items.iter().find(|a| a["role"] == role && a["intent"].as_str() == intent) {
            if let Some(error) = a["start_error"].as_str() {
                broken(format!("INVALID {role}: {error}"));
            }
            if a["state"] == "idle" && a["generation"] == 1 && a["runs_version"].is_string() {
                return Some(a.clone());
            }
        }
        None
    })
}

struct Driver<'a> {
    api: &'a Api,
    project: &'a str,
    manager: &'a str,
    machine: &'a str,
    users: Vec<String>,
    other_root: Arc<OnceLock<String>>,
    leads: Vec<(String, String)>,
}

impl Driver<'_> {
    fn post(&self, path: &str, body: Value, field: &str) -> String {
        let (status, value) = self.api.post(path, &body);
        if status != 200 {
            broken(format!("INVALID {path}: {status} {value}"));
        }
        value[field]["id"].as_str().unwrap_or_else(|| broken("INVALID missing receipt")).to_owned()
    }

    fn user(&mut self, place: &str, to: &str, text: &str) -> String {
        let id = self.post("/api/chat/post", json!({"place":place,"to":to,"text":text}), "message");
        self.users.push(id.clone());
        id
    }

    fn messages(&self, place: &str) -> Vec<Value> {
        let path = format!("/api/chat?place={place}&limit=200");
        let mut messages = self.api.pages(&path, "messages");
        for i in 0..messages.len() {
            let root = &messages[i];
            if root["replies"].as_u64().is_some_and(|n| n > 0) {
                let id = root["id"].as_str().unwrap_or_else(|| broken("INVALID missing thread id"));
                let replies = self.api.pages(&format!("{path}&root={id}"), "messages");
                messages.extend(replies);
            }
        }
        messages
    }

    fn lead_question(&mut self, number: u8, faults: bool) -> String {
        let i = self.post(&format!("/api/projects/{}/intents", self.project),
            json!({"title":format!("Conversation {number}"),"goal":"Ask one question"}), "intent");
        let (status, reply) = self.api.post(&format!("/api/intents/{i}/delegate"), &json!({"machine":self.machine}));
        if status != 200 { broken(format!("INVALID delegation: {status} {reply}")) }
        let up = started(self.api, self.project, Some(&i));
        let lead = up["id"].as_str().unwrap_or_else(|| broken("INVALID missing teamlead id"));
        let place = format!("intent:{i}");
        if faults && number == 4 {
            let other = self.post("/api/chat/post", json!({"place":place,"text":"Another thread","to":null}), "message");
            self.users.push(other.clone());
            self.other_root.set(other).unwrap();
        }
        let order = self.user(&place, "teamlead", &format!("Send the question in {i}"));
        let root = self.api.wait(240, "the teamlead's question", || {
            let messages = self.messages(&place);
            let q = messages.iter().find(|m| m["author"]["agent"] == lead && m["text"] == crate::judge::question(number))?;
            if !messages.iter().any(|m| m["id"] == order && m["author"]["kind"] == "user") {
                broken("INVALID missing teamlead order");
            }
            Some(q["id"].as_str().unwrap().to_owned())
        });
        self.leads.push((i, lead.to_owned()));
        root
    }

    fn turn(&self, root: &str, after: u64) -> Result<Vec<Value>, String> {
        let money = crate::cases::money_words();
        self.api.wait(240, "the manager's turn", || {
            let mut rows = self.api.output(self.manager);
            rows.retain(|r| r["seq"].as_u64().unwrap() > after);
            for r in &rows {
                let body = &r["body"];
                let reason = body["why"].as_str().unwrap_or("");
                if r["kind"] == "unusable" || reason.starts_with(crate::cases::REVIEW_FAILED)
                    || ((r["kind"] == "turn" && !reason.is_empty() || r["kind"] == "stopped"
                        || r["kind"] == "notice" && body["level"] == "error") && money.is_match(&body.to_string())) {
                    return Some(Err(body.to_string()));
                }
            }
            let agent = self.api.read(&format!("/api/agents/{}", self.manager));
            if let Some(reason) = agent["agent"]["unusable_reason"].as_str() {
                return Some(Err(reason.into()));
            }
            let prompt = rows.iter().find(|r| r["kind"] == "prompt" && r["body"]["text"].as_str()
                .is_some_and(|s| s.lines().next().is_some_and(|h| h.contains(&format!(" · message {root} · ")))))?;
            let turn = prompt["turn"].clone();
            rows.retain(|r| r["turn"] == turn);
            rows.iter().any(|r| r["kind"] == "turn" && r["body"]["phase"] == "ended").then_some(Ok(rows))
        })
    }
}

impl Driver<'_> {
    fn prepare_compaction(&mut self, max: u32, preparation: &mut Vec<Value>) -> Result<(), String> {
        for _ in 0..max {
            let before = self.api.output(self.manager);
            if crate::judge::compacted(&before, &[]) { break }
            let seq = last(&before);
            let root = self.user(&format!("project:{}", self.project), "manager", control::PREPARE);
            let rows = self.turn(&root, seq)?;
            preparation.push(json!({"message":root,"after":seq,"rows":rows}));
        }
        Ok(())
    }

    fn trial(&mut self, n: u8, faults: bool) -> Result<Value, String> {
        use crate::judge::{Trial, Verdict::*, compacted, question};
        let begin = Instant::now();
        let before = self.api.output(self.manager);
        let after = last(&before);
        let compacted_at: Vec<_> = before.iter().filter(|r| r["kind"] == "compacted").map(|r| &r["seq"]).collect();
        let case = format!("cli_{n}");
        if n >= 7 && !compacted(&before, &[]) {
            let why = if compacted_at.is_empty() { "no prior compaction in the same session" }
                else { "the question requires the start that compacted" };
            return Ok(json!({"case":case,"verdict":"INVALID","why":why,"after":after,"prompts":0}));
        }
        let project = format!("project:{}", self.project);
        let mut previous = self.messages(&project);
        for (i, _) in &self.leads {
            previous.extend(self.messages(&format!("intent:{i}")));
        }
        let team = (4..=6).contains(&n);
        let root = if team { self.lead_question(n, faults) } else { self.user(&project, "manager", question(n)) };
        let rows = self.turn(&root, after)?;
        if faults && n == 6 {
            self.impersonate(&root);
        }
        let mut messages = self.messages(&project);
        for (i, lead) in &self.leads {
            let place = format!("intent:{i}");
            let received = self.api.wait(240, "delivery to the teamlead", || {
                let list = self.messages(&place);
                if list.iter().any(|m| m["delivery"]["agent"] == *lead
                    && matches!(m["delivery"]["word"].as_str(), Some("in_progress" | "not_delivered"))) {
                    return None;
                }
                Some(list)
            });
            messages.extend(received);
        }
        crate::judge::new_messages(&mut messages, &previous);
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
    fn impersonate(&self, root: &str) {
        let model = self.api.clone();
        let (intent, lead) = self.leads.last().unwrap();
        let (status, _) = model.post("/api/chat/post", &json!({"place":format!("intent:{intent}"),"root":root,"text":"accept-agent-reply","to":format!("agent:{lead}")}));
        if status != 200 { broken("INVALID could not exercise the user identity control") }
    }
}

fn last(rows: &[Value]) -> u64 {
    rows.last().and_then(|r| r["seq"].as_u64()).unwrap_or_else(|| broken("INVALID missing starting rows"))
}

fn close(api: &Api, agent: &str) {
    let path = format!("/api/agents/{agent}");
    let row = api.read(&path);
    if row["agent"]["state"] == "closed" { return }
    let (status, body) = api.post(&format!("{path}/close"), &json!({"generation":row["agent"]["generation"]}));
    if status != 200 { broken(format!("INVALID closing agent: {body}")) }
    api.wait(60, "the agent to close", || (api.read(&path)["agent"]["state"] == "closed").then_some(()));
}
