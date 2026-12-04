//! An agent's output file, written by the sidecar crate's own writer (`file::Writer`, the
//! file's one writer) with rows of every kind sidecar.md 4.3 fixes: the fake harness's
//! (`prompt`, `turn`, `state`, `delta`, `message`, `tool`, `notice`) and the real
//! harnesses' that the fake cannot make (`compacted`, a raw `frame`, usage on a turn's end,
//! the model a harness says it runs). Times come from the seed's clock.

use std::path::Path;
use std::time::{Duration, SystemTime};

use fastrand::Rng;
use serde_json::{Value, json};
use workriver_sidecar::file::{FRAME, Row, Tx, Writer};

use super::words;
use crate::dev::clock;

/// The rows of one agent's file: `turns` turns of generation 1 from `at`, then the state
/// `last` (`idle`, `working`) at the end. How many rows were written.
pub fn write(path: &Path, r: &mut Rng, mut at: SystemTime, turns: usize, last: &str) -> anyhow::Result<usize> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let (mut w, loaded) = Writer::open(path, 1).map_err(|e| anyhow::anyhow!("{}: {e:?}", path.display()))?;
    let mut seq = loaded.head;
    let mut rows: Vec<Row> = Vec::new();
    let mut push = |rows: &mut Vec<Row>, turn: u32, kind: &str, body: Value, raw: Option<Vec<u8>>, at: &mut SystemTime| {
        seq += 1;
        *at += Duration::from_millis(400);
        rows.push(Row { seq, generation: 1, turn, kind: kind.into(), at: clock::text(*at), body, raw });
    };
    push(&mut rows, 0, "state", json!({"state": "idle", "session": format!("session-{}", r.u32(..)), "runs_model": "made-up-model-2", "runs_version": "0.9.1"}), None, &mut at);
    for t in 1..=turns as u32 {
        let action = format!("a{t}");
        push(&mut rows, t, "prompt", json!({"action": action, "text": words::sentence(r, 12)}), None, &mut at);
        push(&mut rows, t, "turn", json!({"phase": "started"}), None, &mut at);
        push(&mut rows, t, "state", json!({"state": "working"}), None, &mut at);
        for _ in 0..r.usize(1..4) {
            push(&mut rows, t, "delta", json!({"item": "m", "text": words::sentence(r, 5)}), None, &mut at);
        }
        push(&mut rows, t, "message", json!({"item": "m", "text": words::sentence(r, 20)}), None, &mut at);
        if t % 2 == 0 {
            let item = format!("tool-{t}");
            push(&mut rows, t, "tool", json!({"item": item, "tool": "command", "phase": "started", "title": "cargo test", "pid": 40_000 + t}), None, &mut at);
            push(&mut rows, t, "tool", json!({"item": item, "tool": "command", "phase": "completed", "title": "cargo test", "pid": 40_000 + t, "diff": "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1 +1 @@\n-old\n+new\n"}), None, &mut at);
        }
        if t % 3 == 0 {
            push(&mut rows, t, "compacted", json!({}), None, &mut at);
            let raw = json!({"jsonrpc": "2.0", "method": "thread/tokenUsage", "params": {"used": r.u32(1000..90_000)}}).to_string();
            push(&mut rows, t, FRAME, json!({}), Some(raw.into_bytes()), &mut at);
        }
        if t % 4 == 0 {
            push(&mut rows, t, "notice", json!({"text": "the model's context was summarized", "level": "info", "show": true}), None, &mut at);
        }
        let usage = json!({"input_tokens": r.u32(500..50_000), "output_tokens": r.u32(50..5000)});
        push(&mut rows, t, "turn", json!({"phase": "ended", "how": "finished", "stopped_by": null, "usage": usage, "posts": "complete"}), None, &mut at);
        if t as usize != turns || last == "idle" {
            push(&mut rows, t, "state", json!({"state": "idle"}), None, &mut at);
        }
    }
    if last == "working" {
        let t = turns as u32 + 1;
        push(&mut rows, t, "prompt", json!({"action": format!("a{t}"), "text": words::sentence(r, 12)}), None, &mut at);
        push(&mut rows, t, "turn", json!({"phase": "started"}), None, &mut at);
        push(&mut rows, t, "state", json!({"state": "working"}), None, &mut at);
        push(&mut rows, t, "delta", json!({"item": "m", "text": words::sentence(r, 5)}), None, &mut at);
    }
    let n = rows.len();
    w.commit(&Tx { rows, actions: Vec::new() })?;
    Ok(n)
}
