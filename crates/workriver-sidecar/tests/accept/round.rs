//! The three invocations by machine_port.py. Only the driver runs cases.
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use crate::report::{Report, Stop};

use crate::{Harness, absolute, api::Api, broken, claude, daemon, environment, evidence, product, var};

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
    if var("ACCEPT_CASES") != "cli_path" { broken("INVALID CLI case"); }
    if stage == "prepare" {
        let mut init = Command::new(&exe);
        init.args(["init", "--data"]).arg(&data).args(["--name", "here", "--page-port"]).arg(page.to_string())
            .env_clear().env("HOME", &root).env("TMPDIR", &root);
        return product::handoff(init, &data, &mut std::io::stdout())
            .unwrap_or_else(|e| broken(format!("INVALID {e}")));
    }
    let (mut env, _, home, config, _) = environment(&root, harness, live);
    let stand_port = port("ACCEPT_STAND_PORT");
    let machine = stage == "machine";
    let model = var("ACCEPT_MODEL");
    let settings = product::claude_settings(harness.name(), live, &model, machine.then_some(&config));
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
                    crate::scripted_codex(&format!("http://127.0.0.1:{stand_port}/v1"), &model)
                };
                fs::write(home.join("config.toml"), config).unwrap();
            }
            Harness::Claude if !live => {
                env.push(("ANTHROPIC_BASE_URL".into(), format!("http://127.0.0.1:{stand_port}")));
                env.push(("ANTHROPIC_API_KEY".into(), claude::home::KEY.into()));
            }
            Harness::Claude => {
                if std::env::var_os("ANTHROPIC_API_KEY").is_none() {
                    broken("INVALID Claude key missing");
                }
            }
        }
        let err = daemon::command(&exe, harness == Harness::Codex).args(["machine", "--data"]).arg(data)
            .env_clear().envs(env).exec();
        broken(format!("INVALID machine exec: {err}"));
    }
    if stage != "drive" {
        broken("INVALID unknown stage");
    }
    env.retain(|(k, _)| !evidence::SECRET_VARS.contains(&k.as_str()));
    let server = daemon::Daemon::serve(&exe, &data, &env, Some(harness), &root.join("serve.log"), Some(page));
    println!("serve up");
    std::io::stdout().flush().unwrap();
    let mut password = String::new();
    std::io::stdin().take(4096).read_to_string(&mut password).unwrap();
    if uuid::Uuid::parse_str(&password).is_err() { broken("INVALID missing setup password"); }
    evidence::set(&evidence::Scrub::new(&root, std::slice::from_ref(&password)));
    Api::setup(&data, &password);
    let api = Api::sign_in(page, &password);
    let scrub = evidence::Scrub::new(&root, &[password, api.secret().to_owned()]);
    evidence::set(&scrub);
    let mode = var("ACCEPT");
    let dir = format!("accept-{}-{mode}", harness.name());
    let ev = evidence::Evidence::new(root.join(&dir), scrub);
    let mut report = Report::new(ev, json!({
        "harness":harness.name(),"mode":mode,"model":model,
        "commit":commit,"sha256":digest,"product":"bin/workriver",
        "claude_settings":settings,
    }));
    let outcome = (|| -> Result<(), Stop> {
        let session = api.try_read("/api/session")?;
        let machine = session["machine"]["id"].as_str().ok_or("missing machine".to_owned())?;
        let checked = product::add_harness(machine, harness.name(), bin, |route, body| api.try_post(route, body))?;
        report.summary["version_at_start"] = checked["programs"][0]["version"].clone();
        report.summary["harness_check"] = checked;
        if !product::ready(&session, &api.try_read("/api/projects")?, &api.try_read("/api/machines")?, harness.name(), bin) {
            return Err(Stop::Rig("unexpected initial records or product version".into()));
        }
        if !matches!(data.join("driver").try_exists(), Ok(false)) {
            return Err(Stop::Rig("unexpected driver file before manager start".into()));
        }
        let result = path::run(&api, &session, &root, harness, &model, (!live).then_some(stand_port), &mut report);
        if harness == Harness::Claude {
            // A second inspection runs --version again, without confirming a new registration.
            match product::inspect(machine, harness.name(), bin, |route, body| api.try_post(route, body)) {
                Ok(end) => report.summary["version_at_end"] = end["programs"][0]["version"].clone(),
                Err(reason) => {
                    report.summary["version_check_error"] = json!(reason);
                    return result.and(Err(Stop::Rig(reason)));
                }
            }
        }
        result
    })();
    let (log, omitted) = api.log.lock().unwrap().case();
    report.evidence.json("api.json", &json!({"exchanges":log,"omitted":omitted}));
    let shutdown = server.stop();
    if let Err(why) = &shutdown { report.summary["stop_error"] = json!(why); }
    let outcome = outcome.and(shutdown.map_err(Stop::Rig));
    let code = i32::from(report.cases.iter().any(|r| r["verdict"] != "PASS"));
    let stop = report.finish(outcome, Path::new(&var("ACCEPT_OUT")), &format!("{dir}-{run}"));
    std::process::exit(code.max(stop));
}

fn started(api: &Api, project: &str) -> Result<Value, String> {
    let role = "manager";
    // Bounds::launch (120 s), plus the final read of the result.
    api.wait(123, role, || {
        let list = api.try_read(&format!("/api/agents?project={project}&state=live"))?;
        let items = list["items"].as_array().ok_or("INVALID missing agents")?;
        if let Some(a) = items.iter().find(|a| a["role"] == role && a["intent"].is_null()) {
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
}

impl Driver<'_> {
    fn post(&self, path: &str, body: Value, field: &str) -> Result<String, String> {
        let (status, value) = self.api.try_post(path, &body)?;
        if status != 200 {
            return Err(format!("INVALID {path}: {status} {value}"));
        }
        Ok(value[field]["id"].as_str().ok_or("INVALID missing receipt")?.to_owned())
    }

    fn user(&self, place: &str, to: &str, text: &str) -> Result<String, String> {
        self.post("/api/chat/post", json!({"place":place,"to":to,"text":text}), "message")
    }

    fn messages(&self, place: &str) -> Result<Vec<Value>, String> {
        let path = format!("/api/chat?place={place}&limit=200");
        crate::api::with_threads(self.api.pages(&path, "messages")?, |id| {
            self.api.pages(&format!("{path}&root={id}"), "messages")
        })
    }
}

fn close(api: &Api, agent: &str, seconds: u64) -> Result<(), String> {
    let path = format!("/api/agents/{agent}");
    let row = api.try_read(&path)?;
    if row["agent"]["state"] == "closed" { return Ok(()) }
    let (status, body) = api.try_post(&format!("{path}/close"), &json!({"generation":row["agent"]["generation"]}))?;
    if status != 200 { return Err(format!("INVALID closing agent: {body}")) }
    api.wait(seconds, "the agent to close", || Ok((api.try_read(&path)?["agent"]["state"] == "closed").then_some(())))
}
