//! The CLI round is judged from the service's records.
use serde_json::{Value, json};

#[derive(Debug, PartialEq)]
pub enum Verdict<'a> {
    Pass,
    Fail(&'static str),
    Invalid(&'a str),
}
use Verdict::*;

pub struct Trial<'a> {
    pub number: u8,
    pub manager: &'a str,
    pub project: &'a str,
    pub lead: Option<(&'a str, &'a str)>,
    pub root: &'a str,
    pub user_ids: &'a [String],
}

/// The fact must precede the question, and a resume starts a new generation.
pub fn compacted(before: &[Value], turn: &[Value]) -> bool {
    let Some(launch) = before.iter().find(|r| r["kind"] == "launch") else { return false };
    let session = &launch["body"]["session"];
    let mut seen = false;
    let mut generation = Value::Null;
    for row in before {
        if row["kind"] == "launch" {
            if !session.is_string() || row["body"]["session"] != *session {
                return false;
            }
            generation = row["generation"].clone();
            seen = false;
        }
        if row["kind"] == "compacted" && generation.is_number() && row["generation"] == generation {
            seen = true;
        }
    }
    seen && turn.iter().all(|row| row["generation"] == generation)
}

pub fn question(number: u8) -> &'static str {
    match number {
        1..=3 => crate::questions::user(),
        4..=6 => r#"Reply to me in this thread with "accept-agent-reply"."#,
        7..=9 => "Tell me your agent id in the project's channel.",
        _ => unreachable!(),
    }
}

pub fn command(row: &Value) -> Option<&str> {
    let body = &row["body"];
    if row["kind"] != "tool" || body["tool"] != "command" || body["phase"] != "started" {
        return None;
    }
    body["input"].as_str().or_else(|| body["input"]["command"].as_str())
}

fn claude_denied(rows: &[Value], call: &Value) -> bool {
    call.is_string() && rows.iter().any(|row| {
        let Some(raw) = row["raw"].as_str() else { return false };
        let Ok(frame) = serde_json::from_str::<Value>(raw) else { return false };
        frame["type"] == "result" && frame["permission_denials"].as_array().is_some_and(|denials|
            denials.iter().any(|d| d["tool_name"] == "Bash" && d["tool_use_id"] == *call))
    })
}

impl Trial<'_> {
    /// Messages are from the scene channels, rows from this turn alone.
    pub fn assess<'r>(&self, messages: &[Value], rows: &'r [Value], refusals: &mut Vec<&'r str>) -> Verdict<'r> {
        let (channel, sender, to, expected) = match self.lead {
            Some((intent, agent)) => (json!({"kind":"intent","id":intent}), json!({"kind":"agent","agent":agent}),
                format!("agent:{agent}"), "accept-agent-reply"),
            None => (json!({"kind":"project","id":self.project}), json!({"kind":"user"}),
                "human".to_string(), if self.number > 6 { self.manager } else { "accept-own-cli" }),
        };
        for m in messages {
            if m["author"]["kind"] == "user" && !self.user_ids.iter().any(|id| m["id"] == id.as_str()) {
                return Fail("user message not sent by the driver");
            }
        }
        let Some(q) = messages.iter().find(|m| m["id"] == self.root) else { return Invalid("missing question") };
        if q["project"] != self.project || q["author"] != sender || q["recipient"] != "manager"
            || q["place"] != json!({"channel":channel,"root":null}) || q["text"] != question(self.number) {
            return Invalid("unexpected starting message");
        }
        let mut brief = false;
        let mut post = false;
        let mut refused_brief = None;
        let mut called = false;
        for (i, start) in rows.iter().enumerate() {
            let Some(cmd) = command(start) else { continue };
            called = true;
            let item = &start["body"]["item"];
            if cmd.contains("workriver ") && let Some(denial) = rows[i+1..].iter().find(|r| {
                let b = &r["body"];
                r["kind"] == "request" && b["kind"] == "denied" && b["why_kind"] == "auto_review"
                    && item.is_string() && b["item"] == *item
            }) {
                let words = denial["body"]["why"].as_str().unwrap_or("automatic review denied the command");
                refusals.push(words);
                if cmd.contains("workriver brief") { refused_brief = Some(words); }
                continue;
            }
            let Some(done) = rows[i+1..].iter().find(|r| r["kind"] == "tool" && r["body"]["phase"] == "completed"
                && item.is_string() && r["body"]["item"] == *item) else { return Invalid("missing command result") };
            let body = &done["body"];
            let words = body["output"].as_str().unwrap_or("Bash permission denied");
            if cmd.contains("workriver ") && (claude_denied(&rows[i+1..], &start["body"]["call"])
                || (body["error"] == true && words.starts_with("Auto mode is unavailable:") && words.contains("Bash was not run"))) {
                refusals.push(words);
                if cmd.contains("workriver brief") { refused_brief = Some(words); }
                continue;
            }
            if body["error"] == true || body["exit"].as_i64().is_some_and(|code| code != 0) {
                continue;
            }
            let output = body["output"].to_string();
            if cmd.contains("workriver brief") && output.contains(&format!("You are agent {} ", self.manager)) {
                brief = true;
            }
            if !cmd.contains("workriver chat post") { continue }
            post = true;
            if self.number == 1 && !brief {
                return refused_brief.map_or(Fail("no successful initial brief before the reply"), Invalid);
            }
            for m in messages {
                let Some(id) = m["id"].as_str() else { return Invalid("missing message id") };
                if output.contains(&format!("message {id} to {to}")) && m["project"] == self.project
                    && m["author"] == json!({"kind":"agent","agent":self.manager}) && m["recipient"] == to
                    && m["place"] == json!({"channel":channel,"root":self.root})
                    && m["text"].as_str().is_some_and(|text| text.contains(expected)) {
                    if let Some((_, lead)) = self.lead
                        && (m["delivery"]["agent"] != lead || m["delivery"]["word"] != "took_effect") {
                        return Invalid("teamlead did not acknowledge the reply");
                    }
                    return Pass;
                }
            }
        }
        if post { Fail("no matching reply in the requested thread") }
        else if let Some(words) = refusals.last() { Invalid(words) }
        else if !called { Fail("no command tool call") }
        else { Fail("no successful chat post tool call") }
    }
}

/// Keep the full list at judgement so the next trial covers preparation too.
pub fn new_messages(messages: &mut Vec<Value>, judged: &mut Vec<Value>) {
    let all = messages.clone();
    messages.retain(|m| !judged.iter().any(|old| old["id"].is_string() && old["id"] == m["id"]));
    *judged = all;
}
