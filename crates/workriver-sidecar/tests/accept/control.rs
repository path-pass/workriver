//! Scripted replies for the real harnesses. The high usage belongs to
//! one neutral turn only. The harness itself decides when to compact.
use std::sync::{Arc, OnceLock};
use serde_json::json;
use crate::{Harness, claude, codex, script::Script, shim};

pub const PREPARE: &str = "Continue. Reply with just OK.";

pub enum Control {
    Codex(codex::stream::Stream),
    Claude(claude::stream::Stream),
}

pub fn start(harness: Harness, port: u16, faults: bool, refused: bool, manager: Arc<OnceLock<String>>, other_root: Arc<OnceLock<String>>) -> Control {
    let mut script = Script::default();
    script.other_root = other_root;
    let mut high = false;
    serve(harness, port, refused, move |text, last| {
        // The one-command cases always use the last user message, even on tool turns.
        let text = if harness == Harness::Claude { last } else { text };
        let usage = !faults && !high && text.contains(PREPARE);
        high |= usage;
        let command = script.next(text, manager.get().map(String::as_str).unwrap_or_default(), faults);
        (command, usage)
    })
}

pub fn serve(harness: Harness, port: u16, refused: bool,
    mut step: impl FnMut(&str, &str) -> (Option<String>,bool) + Send + 'static) -> Control {
    let rec = shim::Rec::default();
    match harness {
        Harness::Codex => {
            use codex::stream::*;
            Control::Codex(Stream::start_on(rec, Box::new(move |c| {
                let id = format!("resp_{}", c.n);
                let item = format!("msg_{}", c.n);
                if c.reviewer() {
                    return items(&id, vec![message(&item, &json!({"risk_level":if refused {"high"} else {"low"},
                        "user_authorization":if refused {"low"} else {"high"},
                        "outcome":if refused {"deny"} else {"allow"},"rationale":"Scripted command."}).to_string())]);
                }
                let output = c.inputs().iter().rev().find_map(|i|i["output"].as_str()).unwrap_or_default();
                let (cmd, high) = step(c.texts("user").last().map(String::as_str).unwrap_or_default(), output);
                let answer = match cmd {
                    Some(cmd) => escalated(&format!("call_{}", c.n), &cmd),
                    None => message(&item, "DONE"),
                };
                items_with_input(&id, vec![answer], if high { 32767 } else { 1 })
            }), port))
        }
        Harness::Claude => {
            use claude::stream::*;
            Control::Claude(Stream::start_on(rec, Box::new(move |c| {
                if !c.main() { return says("OK") }
                let messages = c.texts();
                let prompt = messages.iter().rev().find(|(role,text)|role=="user" && text.contains("[workriver] from "));
                let output = messages.iter().rev().find(|(role,_)| role == "user").map(|(_,s)|s.as_str()).unwrap_or_default();
                let (cmd, high) = step(prompt.map(|(_,s)|s.as_str()).unwrap_or_default(), output);
                if let Some(cmd) = cmd {
                    return message(vec![tool(&format!("toolu_{}", c.n), "Bash", json!({"command":cmd}))]);
                }
                if high {
                    let mut steps = events(&[text("OK")], c.body["model"].as_str().unwrap(), c.n, None);
                    let Step::Event(start) = &mut steps[0] else { unreachable!() };
                    start["message"]["usage"]["input_tokens"] = json!(60_000);
                    return Reply::Steps(steps);
                }
                says("DONE")
            }), port))
        }
    }
}
