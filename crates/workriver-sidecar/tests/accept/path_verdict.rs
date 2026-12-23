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
        if !matches!(&messages[..],[m] if m["id"]==self.post && m["recipient"]=="manager" &&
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
                    && a["result"] == "pass"
                    && g["result"] == "pass"
                    && g["state"] == "answered" =>
            {
                Ok(())
            }
            _ => Err(format!("INVALID user answers: {answers:?}")),
        }
    }

    pub fn reviewed<'a>(&self, r: &'a Value) -> Result<&'a str, String> {
        let line = one(rows(r, "lines")?, "line")?;
        check(
            line["repository"] == self.repo && line["base"] == "main" && line["id"].is_string(),
            "repository and base",
        )?;
        let tasks = rows(r, "tasks")?;
        let task = |kind: &str| {
            tasks
                .iter()
                .find(|t| t["kind"] == kind)
                .ok_or_else(|| format!("missing {kind}"))
        };
        let work = task("implement")?;
        let review = task("review")?;
        task("gate")?;
        check(
            work["line"] == line["id"]
                && work["state"] == "delivered"
                && work["id"].is_string()
                && !rows(work, "evidence")?.is_empty(),
            "implementation and evidence",
        )?;
        check(
            review["reviews"] == work["id"] && review["state"] == "delivered" && work["agent"] != review["agent"],
            "independent review",
        )?;
        check(
            !tasks.iter().any(|t| !t["cause"].is_null())
                && rows(review, "findings")?.iter().all(|f| {
                    matches!(f["state"].as_str(), Some("accepted" | "rejected" | "deferred")) && f["fix_task"].is_null()
                }),
            "review needs a decision or a fix",
        )?;
        check(tasks.len() == 3, "unexpected tasks")?;
        for (id, role) in [
            (&json!(self.manager), "manager"),
            (&r["team"]["lead"], "teamlead"),
            (&work["agent"], "worker"),
            (&review["agent"], "worker"),
        ] {
            check(
                id.is_string() && rows(r, "agents")?.iter().any(|a| a["id"] == *id && a["role"] == role),
                "role assignment",
            )?;
        }
        let base = self.root.join("notes");
        let branch = line["branch"].as_str().ok_or("line branch")?;
        let sha = review["reviewed_sha"].as_str().ok_or("reviewed commit")?;
        check(
            git(&base, &["rev-parse", "--verify", &format!("refs/heads/{branch}")])?.trim() == sha,
            "reviewed commit",
        )?;
        check(
            git(&base, &["merge-base", self.first, sha])?.trim() == self.first
                && git(&base, &["diff", "--name-only", self.first, sha])? == "notes.txt\n"
                && git(&base, &["show", &format!("{sha}:notes.txt")])? == "red\nblue\n",
            "reviewed contents",
        )?;
        Ok(sha)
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
        let pos = |kind: &str, id: &Value, to: Option<&str>| {
            messages
                .iter()
                .find(|m| m["record"]["kind"] == kind && m["record"]["id"] == *id && to.is_none_or(|t| m["recipient"] == t))
                .and_then(|m| m["pos"].as_i64())
                .ok_or_else(|| format!("missing {kind} notice"))
        };
        let intent = &r["intent"];
        let gate = rows(r, "tasks")?.iter().find(|t| t["kind"] == "gate").ok_or("missing gate")?;
        let delegated = pos("intent", &intent["id"], Some("teamlead"))?;
        let pass = pos("gate_answered", &gate["id"], None)?;
        let ask = pos("merge_request", &q["id"], Some("manager"))?;
        let done = pos("merge_result", &q["id"], None)?;
        let closed = pos("intent", &intent["id"], Some("manager"))?;
        let reply = messages.iter().find(|m| {
            delegated < pass && pass < ask && done < closed
                && m["place"]["channel"] == json!({"kind":"intent","id":intent["id"]})
                && m["author"]["agent"] == self.manager
                && m["recipient"] == "teamlead"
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
        let id = self.merge_reply(r)?["id"].as_str().ok_or("merge reply id")?;
        let receipt = format!("message {id} to teamlead");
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
