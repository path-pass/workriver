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
        vars.insert(n.into(), std::env::var(n).map(Value::String).unwrap_or(Value::Null));
    }
    // SAFETY: plain reads of this process's own ids.
    let (pid, ppid, sid) = unsafe { (libc::getpid(), libc::getppid(), libc::getsid(0)) };
    let line = json!({"pid": pid, "ppid": ppid, "sid": sid, "env": vars}).to_string();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(report).unwrap();
    writeln!(f, "{line}").unwrap();
    drop(f);

    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut lines = stdin.lock().lines();
    let mut send = |v: Value| {
        let _ = writeln!(out, "{v}");
        let _ = out.flush();
    };
    let mut asked = 0u64;
    while let Some(Ok(line)) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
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
                let mut got = Value::Null;
                while let Some(Ok(l)) = lines.next() {
                    let Ok(m) = serde_json::from_str::<Value>(&l) else { continue };
                    if m.get("id") == Some(&json!(ask)) && m.get("method").is_none() {
                        got = m;
                        break;
                    }
                }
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
pub fn reports(report: &Path) -> Vec<Value> {
    std::fs::read_to_string(report).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}
