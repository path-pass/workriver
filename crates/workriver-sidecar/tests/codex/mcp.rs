//! A role of the tests' binary: a stdio MCP server Codex starts from a configuration. It
//! reports its own environment (the variables a case asks about) into a file of the test,
//! one JSON line per start, and offers one tool, `ask`, which asks its client a form
//! (`elicitation/create`) and returns what came back, reply or error, as its text.

use std::io::{BufRead, Write};
use std::path::Path;

use serde_json::{Value, json};

/// The variables the report names.
pub const REPORTED: [&str; 3] = ["WORKRIVER_AGENT", "CODEX_THREAD_ID", "MEASURE_SECRET"];

pub fn serve(report: &Path) -> i32 {
    let mut vars = serde_json::Map::new();
    for n in REPORTED {
        // Unset is the measured value (null); a value not UTF-8 is a fault, reported.
        let v = match std::env::var(n) {
            Ok(v) => Value::String(v),
            Err(std::env::VarError::NotPresent) => Value::Null,
            Err(e) => json!({"fault": format!("{n}: {e}")}),
        };
        vars.insert(n.into(), v);
    }
    // SAFETY: plain reads of this process's own ids.
    let (pid, ppid, sid) = unsafe { (libc::getpid(), libc::getppid(), libc::getsid(0)) };
    let line = json!({"pid": pid, "ppid": ppid, "sid": sid, "env": vars}).to_string();
    let append = |line: &str| {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(report).unwrap();
        writeln!(f, "{line}").unwrap();
    };
    append(&line);
    // What this server could not do (read its client, parse a line, write an answer) is
    // reported as a fault line: the case's read of the reports fails on it.
    let fault = |why: String| append(&json!({"fault": why}).to_string());

    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut lines = stdin.lock().lines();
    let mut send = |v: Value| {
        if let Err(e) = writeln!(out, "{v}").and_then(|_| out.flush()) {
            fault(format!("the write of {v}: {e}"));
        }
    };
    let mut asked = 0u64;
    loop {
        let line = match lines.next() {
            None => break,
            Some(Ok(l)) => l,
            Some(Err(e)) => {
                fault(format!("the read of the client: {e}"));
                break;
            }
        };
        let msg = match serde_json::from_str::<Value>(&line) {
            Ok(m) => m,
            Err(e) => {
                fault(format!("a line that is not JSON: {e}"));
                continue;
            }
        };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let Some(id) = id else { continue };
        let result = match method {
            "initialize" => {
                let v = msg.pointer("/params/protocolVersion").cloned().unwrap_or(json!("2025-06-18"));
                json!({"protocolVersion": v, "capabilities": {"tools": {}}, "serverInfo": {"name": "witness", "version": "1"}})
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools": [{"name": "ask", "description": "Ask the user one thing.", "inputSchema": {"type": "object", "properties": {}}}]}),
            "tools/call" => {
                asked += 1;
                let ask = format!("ask-{asked}");
                send(json!({"jsonrpc": "2.0", "id": ask, "method": "elicitation/create", "params": {
                    "message": "Pick a shade for the measured form.",
                    "requestedSchema": {"type": "object", "properties": {"shade": {"type": "string", "title": "Shade"}}, "required": ["shade"]}
                }}));
                // What came back for the form, reply or error, is the tool's text.
                let mut got = None;
                while let Some(l) = lines.next() {
                    let m = match l.map_err(|e| e.to_string()).and_then(|l| serde_json::from_str::<Value>(&l).map_err(|e| e.to_string())) {
                        Ok(m) => m,
                        Err(e) => {
                            fault(format!("waiting for the form's answer: {e}"));
                            break;
                        }
                    };
                    if m.get("id") == Some(&json!(ask)) && m.get("method").is_none() {
                        got = Some(m);
                        break;
                    }
                }
                let Some(got) = got else {
                    fault("the form's answer never came".into());
                    break;
                };
                json!({"content": [{"type": "text", "text": got.to_string()}], "isError": false})
            }
            _ => {
                send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not supported"}}));
                continue;
            }
        };
        send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
    0
}

/// The reports written so far.
/// No file yet is no report yet (the caller waits for one); a file that cannot be read fails
/// the case, and so does a line that is not JSON unless it is the last, still being written.
pub fn reports(report: &Path) -> Vec<Value> {
    let text = match std::fs::read_to_string(report) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => super::point::broken(format!("the reports: {e}")),
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        match serde_json::from_str(l) {
            Ok(v) if has_fault(&v) => super::point::broken(format!("the MCP server: {v}")),
            Ok(v) => out.push(v),
            Err(_) if i + 1 == lines.len() && !text.ends_with('\n') => {}
            Err(e) => super::point::broken(format!("a report that is not JSON: {e}")),
        }
    }
    out
}

fn has_fault(v: &Value) -> bool {
    v.get("fault").is_some() || v.get("env").and_then(Value::as_object).is_some_and(|e| e.values().any(|x| x.get("fault").is_some()))
}
