//! An agent's output file, written by the sidecar crate's own writer (`file::Writer`, the
//! file's one writer), from the same history as the agent's row: its generation, its session,
//! its model, its turns, and how the generation ended. The rows are the kinds sidecar.md 4.3
//! fixes that such a history has: the generation's `launch` and first `state`; each turn's
//! `prompt` (with its entry, which took effect at the model's first output), `turn` started
//! and ended (with its usage and its whole diff), `state`, `reasoning`, `delta`, `message`,
//! `tool` (a command with its process, a file change with its diff), now and then `notice`,
//! `compacted`, a raw `frame` and an `other`; and the end: `closed` for a closed agent,
//! `stopped` for one whose harness died, with the close's entry; every fifth turn, its quota
//! used up after it ended (`unusable`) and back before the next (`usable`), which leaves the
//! row as it is. `request` and `settled` are not in such a history: the inputs' kind raises
//! the requests later, and a kind changes no row of a kind before it. Times come from the
//! seed's clock.

use std::path::Path;
use std::time::{Duration, SystemTime};

use fastrand::Rng;
use serde_json::{Value, json};
use workriver_sidecar::file::{EntryKind, EntryResult, EntryWrite, FRAME, Row, Tx, Writer};
use workriver_sidecar::protocol::CloseOutcome;

use super::words;
use crate::store::clock;

/// How the generation stands at the file's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Last {
    /// Its last turn ended; it waits.
    Idle,
    /// A turn after the ended ones runs.
    Working,
    /// Its harness died.
    Stopped,
    /// It was closed, by the close of [`Life::close`].
    Closed,
}

/// What the agent's row says of the generation the file holds.
pub struct Life<'a> {
    pub generation: u32,
    pub harness: &'a str,
    pub session: &'a str,
    pub runs_model: &'a str,
    pub runs_version: &'a str,
    /// Turns 1 to `ended` ended.
    pub ended: u32,
    pub last: Last,
    /// The close's id (`close:<thing>`), for [`Last::Closed`].
    pub close: Option<String>,
}

impl Life<'_> {
    /// The row's `turn`: the last one started.
    pub fn turn(&self) -> u32 {
        self.ended + u32::from(self.last == Last::Working)
    }
}

/// The rows of one agent's file for `life`, from `at`. How many rows were written.
pub fn write(dir: &Path, r: &mut Rng, mut at: SystemTime, life: &Life<'_>) -> anyhow::Result<usize> {
    let path = dir.join("output.sqlite");
    let g = life.generation;
    let (mut w, loaded) = Writer::open(&path, g).map_err(|e| anyhow::anyhow!("{}: {e:?}", path.display()))?;
    let mut seq = loaded.head;
    let mut rows: Vec<Row> = Vec::new();
    let mut entries: Vec<EntryWrite> = Vec::new();
    let mut push = |rows: &mut Vec<Row>, turn: u32, kind: &str, body: Value, raw: Option<Vec<u8>>, at: &mut SystemTime| -> u64 {
        seq += 1;
        *at += Duration::from_millis(400);
        rows.push(Row { seq, generation: g, turn, kind: kind.into(), at: clock::text(*at), body, raw });
        seq
    };
    let pid = 30_000 + r.u32(..20_000);
    push(&mut rows, 0, "launch", json!({"harness": life.harness, "version": life.runs_version, "model": life.runs_model, "session": life.session, "resumed": false, "pid": pid, "start": null, "pgid": pid, "sid": pid}), None, &mut at);
    push(&mut rows, 0, "state", json!({"state": "idle", "session": life.session, "runs_model": life.runs_model, "runs_version": life.runs_version}), None, &mut at);
    for t in 1..=life.turn() {
        let running = t > life.ended;
        let id = format!("prompt:seeded-{g}-{t}");
        let text = words::sentence(r, 12);
        entries.push(EntryWrite::Make { id: id.clone(), kind: EntryKind::Prompt, what: json!({"prompt": {"text": text}}), order_no: 1000, no: i64::from(t), void: false, at: clock::text(at) });
        push(&mut rows, t, "prompt", json!({"id": id, "text": text}), None, &mut at);
        entries.push(EntryWrite::Begin { id: id.clone(), generation: g, turn: t, at: clock::text(at) });
        push(&mut rows, t, "turn", json!({"phase": "started"}), None, &mut at);
        push(&mut rows, t, "state", json!({"state": "working"}), None, &mut at);
        push(&mut rows, t, "reasoning", json!({"item": format!("r{t}"), "text": words::sentence(r, 10)}), None, &mut at);
        let item = format!("m{t}");
        for k in 0..r.usize(1..4) {
            push(&mut rows, t, "delta", json!({"item": item, "of": "message", "text": words::sentence(r, 5)}), None, &mut at);
            if k == 0 {
                // The model's first output: the message took effect.
                entries.push(EntryWrite::End { id: id.clone(), result: EntryResult::Effect, at: clock::text(at) });
            }
        }
        if running {
            break;
        }
        push(&mut rows, t, "message", json!({"item": item, "text": words::sentence(r, 20)}), None, &mut at);
        let diff = format!("--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -{t} +{t} @@\n-old {t}\n+new {t}\n");
        if t % 2 == 0 {
            let c = format!("c{t}");
            push(&mut rows, t, "tool", json!({"item": c, "tool": "command", "phase": "started", "title": "cargo test", "input": "cargo test --workspace", "pid": pid + t}), None, &mut at);
            push(&mut rows, t, "tool", json!({"item": c, "tool": "command", "phase": "completed", "title": "cargo test", "output": "test result: ok", "exit": 0, "pid": pid + t}), None, &mut at);
        }
        let f = format!("f{t}");
        push(&mut rows, t, "tool", json!({"item": f, "tool": "file", "phase": "started", "title": "src/lib.rs"}), None, &mut at);
        push(&mut rows, t, "tool", json!({"item": f, "tool": "file", "phase": "completed", "title": "src/lib.rs", "diff": diff}), None, &mut at);
        if t % 3 == 0 {
            push(&mut rows, t, "compacted", json!({}), None, &mut at);
            let raw = json!({"jsonrpc": "2.0", "method": "thread/tokenUsage", "params": {"used": r.u32(1000..90_000)}}).to_string();
            push(&mut rows, t, FRAME, json!({}), Some(raw.into_bytes()), &mut at);
        }
        if t % 4 == 1 {
            let native = json!({"method": "thread/heartbeat", "params": {"n": t}});
            push(&mut rows, t, "other", json!({"native": native}), Some(native.to_string().into_bytes()), &mut at);
        }
        if t % 4 == 0 {
            push(&mut rows, t, "notice", json!({"text": "the model's context was summarized", "level": "info", "show": true}), None, &mut at);
        }
        let usage = json!({"input_tokens": r.u32(500..50_000), "output_tokens": r.u32(50..5000)});
        push(&mut rows, t, "turn", json!({"phase": "ended", "how": "finished", "usage": usage, "diff": diff}), None, &mut at);
        push(&mut rows, t, "state", json!({"state": "idle"}), None, &mut at);
        if t % 5 == 0 && t < life.turn() {
            push(&mut rows, t, "unusable", json!({"reason": "quota", "text": "You've hit your usage limit."}), None, &mut at);
            push(&mut rows, t, "usable", json!({}), None, &mut at);
        }
    }
    match life.last {
        Last::Idle | Last::Working => {}
        Last::Stopped => {
            push(&mut rows, life.turn(), "stopped", json!({"reason": "the harness exited", "group": CloseOutcome::default()}), None, &mut at);
        }
        Last::Closed => {
            let id = life.close.clone().ok_or_else(|| anyhow::anyhow!("a closed generation's file needs its close"))?;
            let outcome = serde_json::to_value(CloseOutcome::default())?;
            entries.push(EntryWrite::Make { id: id.clone(), kind: EntryKind::Close, what: json!({"close": {"generation": g}}), order_no: 100, no: 0, void: false, at: clock::text(at) });
            entries.push(EntryWrite::Begin { id: id.clone(), generation: g, turn: life.turn(), at: clock::text(at) });
            entries.push(EntryWrite::End { id, result: EntryResult::Effect, at: clock::text(at) });
            push(&mut rows, life.turn(), "closed", json!({"outcome": outcome}), None, &mut at);
        }
    }
    let n = rows.len();
    w.commit(&Tx { rows, entries })?;
    Ok(n)
}
