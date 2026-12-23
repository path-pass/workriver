//! Scripted replies for both harnesses on the same whole path.
use serde_json::json;
use crate::{Harness, claude, codex, shim};

pub enum Control {
    Codex(codex::stream::Stream),
    Claude(claude::stream::Stream),
}

pub fn serve(harness: Harness, port: u16,
    mut step: impl FnMut(&str, &str) -> Option<String> + Send + 'static) -> Control {
    let rec = shim::Rec::default();
    match harness {
        Harness::Codex => {
            use codex::stream::*;
            Control::Codex(Stream::start_on(rec, Box::new(move |c| {
                let id = format!("resp_{}", c.n);
                let item = format!("msg_{}", c.n);
                if c.reviewer() {
                    return items(&id, vec![message(&item, &json!({"risk_level":"low",
                        "user_authorization":"high",
                        "outcome":"allow","rationale":"Scripted command."}).to_string())]);
                }
                let output = c.inputs().iter().rev().find_map(|i|i["output"].as_str()).unwrap_or_default();
                let cmd = step(c.texts("user").last().map(String::as_str).unwrap_or_default(), output);
                let answer = match cmd {
                    Some(cmd) => escalated(&format!("call_{}", c.n), &cmd),
                    None => message(&item, "DONE"),
                };
                items(&id, vec![answer])
            }), port))
        }
        Harness::Claude => {
            use claude::stream::*;
            Control::Claude(Stream::start_on(rec, Box::new(move |c| {
                if !c.main() { return says("OK") }
                let messages = c.texts();
                let prompt = crate::path_script::claude_prompt(c.messages_list());
                let output = messages.iter().rev().find(|(role,_)| role == "user").map(|(_,s)|s.as_str()).unwrap_or_default();
                let cmd = step(prompt, output);
                if let Some(cmd) = cmd {
                    return message(vec![tool(&format!("toolu_{}", c.n), "Bash", json!({"command":cmd}))]);
                }
                says("DONE")
            }), port))
        }
    }
}
