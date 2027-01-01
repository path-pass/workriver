//! One set of checks for the page's receipts and the two Git refs.
use serde_json::{Value, json};
use std::{path::Path, process::Command};

pub struct Scene<'a> {
    pub root: &'a Path,
    pub first: &'a str,
    pub project: &'a str,
    pub repo: &'a str,
    pub manager: &'a str,
    pub post: &'a str,
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .map_err(|e| format!("INVALID git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {args:?}: {}", String::from_utf8_lossy(&out.stderr)));
    }
    String::from_utf8(out.stdout).map_err(|_| "invalid git output".into())
}

fn check(ok: bool, what: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(what.into()) }
}

#[derive(Default)]
struct Failures(Vec<String>);

impl Failures {
    fn record<T>(&mut self, result: Result<T, String>) -> Option<T> {
        result.map_err(|why| self.0.push(why)).ok()
    }

    fn finish<T>(mut self, value: Option<T>) -> Result<T, String> {
        if let Some(value) = value.filter(|_| self.0.is_empty()) {
            return Ok(value);
        }
        // The driver classifies a verdict by its prefix.
        self.0.sort_by_key(|why| !why.starts_with("INVALID"));
        Err(self.0.join("; "))
    }
}

pub fn rows<'a>(v: &'a Value, field: &str) -> Result<&'a [Value], String> {
    v[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("INVALID missing {field}"))
}

fn one<'a>(items: &'a [Value], what: &str) -> Result<&'a Value, String> {
    match items {
        [row] => Ok(row),
        _ => Err(format!("expected one {what}")),
    }
}

fn addressed_to(message: &Value, (role, agent): (&str, &str)) -> bool {
    message["recipient"].as_str().is_some_and(|to| {
        to == role || (!agent.is_empty() && to.strip_prefix("agent:") == Some(agent))
    })
}

impl Scene<'_> {
    // All four user actions are identified by the receipt the driver got.
    // Match the full set, including refused gate answers and thread replies.
    pub fn user(&self, r: &Value, answer: Option<&str>) -> Result<(), String> {
        for (field, id) in [("projects", self.project), ("repositories", self.repo)] {
            let items = rows(r, field)?;
            if !matches!(items,[row] if row["id"]==id) {
                return Err(format!("INVALID user {field}: {items:?}"));
            }
        }
        let messages: Vec<_> = rows(r, "messages")?
            .iter()
            .filter(|m| m["author"]["kind"] == "user")
            .collect();
        if !matches!(&messages[..],[m] if m["id"]==self.post && addressed_to(m, ("manager", self.manager)) &&
            m["place"]==json!({"channel":{"kind":"project","id":self.project},"root":null}))
        {
            return Err(format!("INVALID user messages: {messages:?}"));
        }
        let mut answers = vec![];
        for t in rows(r, "tasks")?.iter().filter(|t| t["kind"] == "gate") {
            for a in rows(t, "answers")? {
                answers.push((t, a));
            }
        }
        match (answer, answers.as_slice()) {
            (None, []) => Ok(()),
            (Some(id), [(g, a)])
                if a["id"] == id
                    && a["task"] == g["id"]
                    && a["progress"] == "confirmed"
                    && a["result"] == "done"
                    && g["result"] == "done"
                    && g["state"] == "answered" =>
            {
                Ok(())
            }
            _ => Err(format!("INVALID user answers: {answers:?}")),
        }
    }

    pub fn before_gate<'a>(&self, r: &'a Value, harness: &str, model: &str) -> Result<&'a str, String> {
        let mut failures = Failures::default();
        let sha = failures.record(self.reviewed(r));
        if let Some(agents) = r["agents"].as_array() {
            failures.record(models(agents, harness, model));
        }
        failures.finish(sha)
    }

    pub fn reviewed<'a>(&self, r: &'a Value) -> Result<&'a str, String> {
        let mut failures = Failures::default();
        let line = failures.record(rows(r, "lines").and_then(|lines| one(lines, "line")));
        if let Some(line) = line {
            failures.record(check(
                line["repository"] == self.repo && line["base"] == "main" && line["id"].is_string(),
                "repository and base",
            ));
        }
        let tasks = failures.record(rows(r, "tasks"));
        let mut task = |kind: &str| {
            let found = tasks?.iter().find(|t| t["kind"] == kind);
            failures.record(found.ok_or_else(|| format!("missing {kind}")))
        };
        let work = task("implement");
        let review = task("review");
        task("gate");
        if let Some(work) = work {
            let evidence = failures.record(rows(work, "evidence"));
            let implemented = line.is_none_or(|line| work["line"] == line["id"])
                && work["state"] == "delivered"
                && work["id"].is_string()
                && evidence.is_none_or(|items| !items.is_empty());
            failures.record(check(implemented, "implementation and evidence"));
        }
        if let Some(review) = review {
            failures.record(check(
                review["state"] == "delivered"
                    && work.is_none_or(|work| review["reviews"] == work["id"] && work["agent"] != review["agent"]),
                "independent review",
            ));
        }
        let findings = review.and_then(|review| failures.record(rows(review, "findings")));
        failures.record(check(
            tasks.is_none_or(|tasks| tasks.iter().all(|t| t["cause"].is_null()))
                && findings.unwrap_or_default().iter().all(|f| {
                    matches!(f["state"].as_str(), Some("accepted" | "rejected" | "deferred")) && f["fix_task"].is_null()
                }),
            "review needs a decision or a fix",
        ));
        failures.record(check(tasks.is_none_or(|tasks| tasks.len() == 3), "unexpected tasks"));
        let agents = failures.record(rows(r, "agents"));
        for (id, role, seat) in [
            (Some(&json!(self.manager)), "manager", "manager"),
            (Some(&r["team"]["lead"]), "teamlead", "teamlead"),
            (work.map(|w| &w["agent"]), "worker", "implement"),
            (review.map(|v| &v["agent"]), "worker", "review"),
        ] {
            if let (Some(agents), Some(id)) = (agents, id) {
                failures.record(check(
                    id.is_string() && agents.iter().any(|a| a["id"] == *id && a["role"] == role),
                    &format!("role assignment: {seat}"),
                ));
            }
        }
        let branch = line.and_then(|l| failures.record(l["branch"].as_str().ok_or("line branch".into())));
        let sha = review.and_then(|v| failures.record(v["reviewed_sha"].as_str().ok_or("reviewed commit".into())));
        if let Some(sha) = sha {
            let base = self.root.join("notes");
            let head = branch.and_then(|branch| {
                failures.record(git(&base, &["rev-parse", "--verify", &format!("refs/heads/{branch}")]))
            });
            let matches = head.as_deref().is_some_and(|head| head.trim() == sha);
            if head.is_some() {
                failures.record(check(matches, "reviewed commit"));
            }
            // A different commit still has checkable contents. A missing object does not.
            if matches
                || git(&base, &["rev-parse", "--verify", "--end-of-options", &format!("{sha}^{{commit}}")])
                    .is_ok_and(|commit| commit.trim() == sha)
            {
                failures.record(self.reviewed_contents(sha));
            }
        }
        failures.finish(sha)
    }

    fn reviewed_contents(&self, sha: &str) -> Result<(), String> {
        let base = self.root.join("notes");
        check(
            git(&base, &["merge-base", self.first, sha])?.trim() == self.first
                && git(&base, &["diff", "--name-only", self.first, sha])? == "notes.txt\n"
                && git(&base, &["show", &format!("{sha}:notes.txt")])? == "red\nblue\n",
            "reviewed contents",
        )
    }

    pub fn finish(&self, r: &Value, answer: &str) -> Result<(), String> {
        let remote = git(&self.root.join("origin"), &["rev-parse", "refs/heads/main"])?;
        self.with_remote(r, answer, remote.trim())
    }

    fn with_remote(&self, r: &Value, answer: &str, remote: &str) -> Result<(), String> {
        self.user(r, Some(answer))?;
        let sha = self.reviewed(r)?;
        let q = one(rows(r, "merge_requests")?, "merge request")?;
        let line = &r["lines"][0];
        check(
            line["state"] == "closed"
                && q["line"] == line["id"]
                && q["branch"] == line["branch"]
                && q["repository"] == self.repo
                && q["head_sha"] == sha
                && q["result"]["request_sha"] == sha,
            "merge request",
        )?;
        let result = q["result"]["outcome"]["merged"]["sha"].as_str().ok_or("merge result")?;
        let base = self.root.join("notes");
        check(git(&base, &["rev-parse", "refs/heads/main"])?.trim() == result, "local main")?;
        check(remote == result, "remote main")?;
        check(
            git(&base, &["merge-base", sha, result])?.trim() == sha
                && git(&base, &["diff", "--name-only", sha, result])?.is_empty(),
            "merged contents",
        )?;
        let messages = rows(r, "messages")?;
        let intent = &r["intent"];
        check(
            intent["project"] == self.project
                && intent["state"] == "done"
                && r["team"]["state"] == "finished"
                && r["team"]["handoff"].is_string()
                && rows(r, "agents")?
                    .iter()
                    .all(|a| a["id"] == self.manager || a["state"] == "closed"),
            "team closed and intent done",
        )?;
        check(
            messages.iter().any(|m| {
                m["author"]["agent"] == self.manager
                    && m["recipient"] == "human"
                    && m["place"] == json!({"channel":{"kind":"project","id":self.project},"root":self.post})
                    && m["text"].as_str().is_some_and(|text| text.contains(result))
            }),
            "reply in opening thread",
        )
    }

    fn merge_reply<'a>(&self, r: &'a Value) -> Result<&'a Value, String> {
        let q = one(rows(r, "merge_requests")?, "merge request")?;
        let messages = rows(r, "messages")?;
        let lead = ("teamlead", r["team"]["lead"].as_str().ok_or("missing team lead")?);
        let manager = ("manager", self.manager);
        let pos = |kind: &str, id: &Value, to: Option<(&str, &str)>| {
            messages
                .iter()
                .find(|m| m["record"]["kind"] == kind && m["record"]["id"] == *id && to.is_none_or(|target| addressed_to(m, target)))
                .and_then(|m| m["pos"].as_i64())
                .ok_or_else(|| format!("missing {kind} notice"))
        };
        let intent = &r["intent"];
        let gate = rows(r, "tasks")?.iter().find(|t| t["kind"] == "gate").ok_or("missing gate")?;
        let delegated = pos("intent", &intent["id"], Some(lead))?;
        let pass = pos("gate_answered", &gate["id"], None)?;
        let ask = pos("merge_request", &q["id"], Some(manager))?;
        let done = pos("merge_result", &q["id"], None)?;
        let closed = pos("intent", &intent["id"], Some(manager))?;
        let reply = messages.iter().find(|m| {
            delegated < pass && pass < ask && done < closed
                && m["place"]["channel"] == json!({"kind":"intent","id":intent["id"]})
                && m["author"]["agent"] == self.manager
                && addressed_to(m, lead)
                && m["pos"].as_i64().is_some_and(|p| ask < p && p < done)
        }).ok_or("manager reply between request and merge")?;
        check(
            reply["delivery"]["agent"] == r["team"]["lead"] && reply["delivery"]["word"] == "took_effect",
            "merge reply delivery",
        )?;
        Ok(reply)
    }

    pub fn manager_output(&self, r: &Value, output: &[Value], hash: &str) -> Result<(), String> {
        let launch = output.iter().find(|row| row["kind"] == "launch").ok_or("INVALID manager launch")?;
        check(
            launch["body"]["guide"] == hash && launch["body"]["resumed"] == false
                && launch["generation"] == 1 && launch["body"]["session"].is_string(),
            "INVALID manager launch",
        )?;
        let reply = self.merge_reply(r)?;
        let id = reply["id"].as_str().ok_or("merge reply id")?;
        let recipient = reply["recipient"].as_str().ok_or("merge reply recipient")?;
        let receipt = format!("message {id} to {recipient}");
        check(output.iter().enumerate().any(|(i, start)| {
            let b = &start["body"];
            let cmd = b["input"].as_str().or_else(|| b["input"]["command"].as_str());
            start["kind"] == "tool" && b["tool"] == "command" && b["phase"] == "started"
                && b["item"].is_string() && cmd.is_some_and(|s| s.contains("workriver chat post"))
                && output[i+1..].iter().any(|row| {
                    let done = &row["body"];
                    row["kind"] == "tool" && done["phase"] == "completed" && done["item"] == b["item"]
                        && done["error"] != true && done["exit"].as_i64().is_none_or(|code| code == 0)
                        && done["output"].as_str().is_some_and(|s| s.lines().any(|line| line == receipt))
                })
        }), "merge reply receipt")
    }
}

/// Why a start failed (`start_error`, `fail_reason`), as the service gives it; none while it has not.
pub fn reason(why: &Value) -> Option<String> {
    (!why.is_null()).then(|| why.to_string())
}

/// The agent of `role` once its first start is up; an error as soon as that start failed.
pub fn up(list: &Value, role: &str) -> Result<Option<Value>, String> {
    let items = list["items"].as_array().ok_or("INVALID missing agents")?;
    let Some(a) = items.iter().find(|a| a["role"] == role && a["intent"].is_null()) else { return Ok(None) };
    if let Some(why) = reason(&a["start_error"]) {
        return Err(format!("INVALID {role}: {why}"));
    }
    Ok((a["state"] == "idle" && a["generation"] == 1 && a["runs_version"].is_string()).then(|| a.clone()))
}

pub fn settled(live: &[Value]) -> Result<bool, String> {
    check(!live.is_empty(), "no live manager")?;
    for a in live {
        if !a["start_error"].is_null()
            || !a["unusable_reason"].is_null()
            || matches!(a["state"].as_str(), Some("stopped" | "lost"))
        {
            return Err(format!("INVALID agent cannot proceed: {a}"));
        }
    }
    Ok(live
        .iter()
        .all(|a| a["state"] == "idle" && a["situation"]["row"] == "idle" && a["waits"] == json!({"held":null,"waiting":0})))
}

/// The intent the path is judged by, and the ids of the intents set aside. An intent
/// abandoned on no machine was given up before it was ever delegated (an intent's machine
/// is set at delegation and never changed): it did no work and is not the path's. Every
/// other intent counts, and there must be exactly one.
pub fn path_intent(intents: &[Value]) -> Result<(&Value, Vec<&str>), String> {
    let given_up = |i: &Value| i["state"] == "abandoned" && i["machine"].is_null();
    let set_aside = intents.iter().filter(|i| given_up(i)).filter_map(|i| i["id"].as_str()).collect();
    let counted: Vec<_> = intents.iter().filter(|i| !given_up(i)).collect();
    let [intent] = counted[..] else {
        return Err(format!("expected one intent, got {}", counted.len()));
    };
    Ok((intent, set_aside))
}

/// The agents the path is judged by: all but the teamlead row of an intent set aside that
/// never started (made with the intent, closed, generation 0). Any other row counts.
pub fn path_agents(agents: Vec<Value>, set_aside: &[&str]) -> Vec<Value> {
    let unstarted = |a: &Value| {
        a["role"] == "teamlead" && a["state"] == "closed" && a["generation"] == 0
            && a["intent"].as_str().is_some_and(|i| set_aside.contains(&i))
    };
    agents.into_iter().filter(|a| !unstarted(a)).collect()
}

pub fn models(agents: &[Value], harness: &str, model: &str) -> Result<(), String> {
    let count = |role: &str| agents.iter().filter(|a| a["role"] == role).count();
    check(
        agents.len() == 4 && count("manager") == 1 && count("teamlead") == 1 && count("worker") == 2,
        "unexpected team",
    )?;
    check(
        agents.iter().all(|a| {
            a["harness"] == harness
                && a["runs_model"] == model
                && a["runs_version"].is_string()
                && a["runs_version"] == agents[0]["runs_version"]
        }),
        "INVALID launch or model",
    )
}
impl Scene<'_> {
    // Replay the successful rehearsal without changing a service record or a ref.
    pub fn controls(&self, r: &Value, answer: &str) -> Result<(), String> {
        let reject = |result: Result<(), String>, why: &str| match result {
            Err(e) if e.starts_with(why) => Ok(()),
            got => Err(format!("INVALID expected {why}, got {got:?}")),
        };
        reject(self.with_remote(r, answer, self.first), "remote main")?;
        let mut wrong = r.clone();
        for t in wrong["tasks"].as_array_mut().unwrap() {
            if t["kind"] == "review" {
                t["reviewed_sha"] = json!(self.first);
            }
        }
        reject(self.finish(&wrong, answer), "reviewed commit")?;
        let mut wrong = r.clone();
        for m in wrong["messages"].as_array_mut().unwrap() {
            if m["recipient"] == "human" {
                m["place"]["root"] = Value::Null;
            }
        }
        reject(self.finish(&wrong, answer), "reply in opening thread")?;
        reject(self.finish(r, "another-receipt"), "INVALID user answers")
    }
}

#[derive(Debug, PartialEq)]
pub enum Wait {
    Model,
    Launch(String),
    Close(String),
}

impl Wait {
    pub fn seconds(&self) -> Option<u64> {
        match self {
            Self::Model => None,
            Self::Launch(_) => Some(123),
            Self::Close(_) => Some(8),
        }
    }
}

// X1, X3 and X17 run in separate transactions after the initiating
// command. Idle agents do not imply the machine has applied that command.
pub fn pending(live: &[Value], r: &Value) -> Result<Option<Wait>, String> {
    check(live.iter().any(|a| a["role"] == "manager"), "INVALID no live manager")?;
    let idle = settled(live)?;
    for a in live {
        let id = || a["id"].to_string();
        match a["situation"]["row"].as_str() {
            Some("starting") => {
                return Ok(Some(Wait::Launch(if a["role"] == "teamlead" {
                    "teamlead".into()
                } else {
                    id()
                })));
            }
            Some("closing") => return Ok(Some(Wait::Close(id()))),
            Some("close_not_up" | "close_harness_runs" | "close_unanswered") => return Err(format!("INVALID close: {a}")),
            _ => {}
        }
    }
    if !idle {
        return Ok(Some(Wait::Model));
    }
    let lead = live.iter().find(|a| a["role"] == "teamlead");
    if r["intent"]["state"] == "delegated"
        && lead.is_none()
        && (r["team"].is_null() || r["team"]["state"] == "starting" || r["team"]["state"] == "working")
    {
        return Ok(Some(Wait::Launch("teamlead".into())));
    }
    if r["team"]["state"] == "finished"
        && let Some(a) = lead
    {
        return Ok(Some(Wait::Close(a["id"].to_string())));
    }
    if r["team"]["state"] == "working" {
        let tasks = rows(r, "tasks")?;
        for gate in tasks.iter().filter(|t| t["kind"] == "gate" && t["state"] == "todo") {
            if rows(gate, "after")?
                .iter()
                .all(|id| tasks.iter().any(|t| t["id"] == *id && t["state"] == "delivered"))
            {
                return Ok(Some(Wait::Model));
            }
        }
    }
    Ok(None)
}

// Only the scripted client has an independent copy of the command.
// A live run has none. Do not hold the lock during the page call.
pub fn answer_issued<T>(
    issued: &std::sync::Mutex<Vec<String>>,
    id: &str,
    card: &Value,
    request: &Value,
    post: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let command = card["summary"].as_str().ok_or("INVALID missing command")?;
    let expected = {
        let mut issued = issued.lock().unwrap();
        let index = issued.iter().position(|c| c == command).ok_or_else(|| format!("unverified approval {id}"))?;
        issued.swap_remove(index)
    };
    check_request(card, request, &expected)?;
    post()
}

pub fn check_request(card: &Value, request: &Value, expected: &str) -> Result<(), String> {
    let tool = &request["body"]["native"]["request"];
    check(
        card["kind"] == "tool"
            && card["state"] == "pending"
            && rows(card, "answers")?.is_empty()
            && request["approval"] == card["id"]
            && request["generation"] == card["generation"]
            && request["seq"] == card["request"]
            && card["summary"] == expected
            && tool["subtype"] == "can_use_tool"
            && tool["tool_name"] == "Bash"
            && tool["input"] == json!({"command":expected}),
        "INVALID approval does not match the requested action",
    )
}

/// The messages of one answer of the service, each approval's card with the approval itself, which
/// the answer carries once beside them, by the id the card names.
pub fn messages_of(page: &mut Value) -> Option<Vec<Value>> {
    let Value::Array(mut messages) = page.get_mut("messages")?.take() else { return None };
    for m in messages.iter_mut().filter(|m| m["record"]["kind"] == "approval") {
        let approval = m["record"]["id"].as_str().map(|id| page["records"]["approvals"][id].clone());
        m["record"]["approval"] = approval.unwrap_or_default();
    }
    Some(messages)
}

pub fn approval_receipts(messages: &[Value], receipts: &std::collections::HashMap<String, String>) -> Result<(), String> {
    let mut owed = receipts.clone();
    for m in messages.iter().filter(|m| m["record"]["kind"] == "approval") {
        let card = &m["record"]["approval"];
        let id = card["id"].as_str().ok_or("INVALID missing approval")?;
        let answer = owed.remove(id).ok_or_else(|| format!("INVALID unexpected approval {id}"))?;
        check(
            card["state"] == "settled"
                && card["settled_how"] == "answered"
                && matches!(rows(card,"answers")?,[a] if a["id"]==answer && a["option"]=="accept" && a["delivery"]["state"]=="effect"),
            "INVALID approval answer or delivery",
        )?;
    }
    check(owed.is_empty(), "INVALID approval card missing")
}

// A worker's close notifies the lead, and a lead's notifies the manager.
// Close recipients first so cleanup cannot start another turn.
pub fn close_team(mut agents: Vec<Value>, mut close: impl FnMut(&str) -> Result<(), String>) -> Result<(), String> {
    agents.sort_by_key(|a| match a["role"].as_str() {
        Some("manager") => 0,
        Some("teamlead") => 1,
        _ => 2,
    });
    let mut result = Ok(());
    for a in agents.iter().filter(|a| a["state"] != "closed") {
        let closed = a["id"].as_str().ok_or_else(|| "missing agent id".to_owned()).and_then(&mut close);
        result = result.and(closed);
    }
    result
}

pub fn tool_refusal(row: &Value) -> Option<&str> {
    let body = &row["body"];
    if row["kind"] != "tool" || body["tool"] != "command" || body["phase"] != "completed"
        || !(body["error"] == true || body["exit"].as_i64().is_some_and(|code| code != 0))
    {
        return None;
    }
    body["output"].as_str()?.lines().find(|s| s.starts_with("refused: ") || s.starts_with("refused ("))
}
