//! The fake harness's protocol and its test adapter (sidecar.md 14.1: "a test program that
//! speaks a ten-line protocol through a test adapter, so the core is tested with no Codex at
//! all"). One JSON object per line, its type in `t`.
//!
//! To the harness: `begin`; `prompt {id, text}`; `stop {turn}`; `answer {req, payload}`;
//! `error {req}` (a refusal of a request the adapter does not know).
//!
//! From the harness: `up {session, model, version}`; `fail {reason}`; `started {turn}`;
//! `ended {turn, how}`; `echo {id, turn}`; `refused {id, error}`; `interrupted {turn}`;
//! `nothing {turn}`; `item {turn}`; `request {req, turn?, kind, options}`; `strange {req,
//! method}` (a request of a kind the adapter does not know); `proved {req}`;
//! `resolved {req}`; `withdrawn {req}`; `say {text}`; `quota {until?}`; `quota_back`;
//! `compacted`; `mixed` (two facts of one line: `compacted`, then output).

use std::path::PathBuf;

use serde_json::{Value, json};
use workriver_sidecar::adapter::{Adapter, Asked, Command, Event, Fact, HarnessEnd, HarnessRequest, Limits, Offer, Out, Span, Wrote};
use workriver_sidecar::launch::Launch;

fn line(v: Value) -> Vec<u8> {
    let mut b = v.to_string().into_bytes();
    b.push(b'\n');
    b
}

/// The test adapter of the fake harness.
#[derive(Default)]
pub struct Fake {
    /// The program to start, when not `harness_path`.
    pub program: Option<PathBuf>,
}

impl Adapter for Fake {
    fn command(&self, launch: &Launch) -> Command {
        Command { program: self.program.clone().unwrap_or_else(|| launch.harness_path.clone()), args: vec!["--fake-harness".into()], remove: vec!["FAKE_SESSION".into()] }
    }

    fn begin(&mut self, out: &mut Out) {
        out.write(line(json!({"t": "begin"})));
    }

    fn prompt(&mut self, action: &str, text: &str, out: &mut Out) {
        out.write(line(json!({"t": "prompt", "id": action, "text": text})));
    }

    fn stop(&mut self, span: &Span, out: &mut Out) -> Wrote {
        match &span.harness_turn {
            Some(h) => {
                out.write(line(json!({"t": "stop", "turn": h})));
                Wrote::Yes
            }
            None => Wrote::No,
        }
    }

    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) {
        out.write(line(json!({"t": "answer", "req": request.id, "payload": payload})));
    }

    fn read(&mut self, bytes: &[u8], out: &mut Out) -> Vec<Fact> {
        let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
            return vec![Fact::Output(Event { kind: "other".into(), body: json!({"native": String::from_utf8_lossy(bytes)}) })];
        };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        let o = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let id = || v.get("req").cloned().unwrap_or(Value::Null);
        vec![match v.get("t").and_then(Value::as_str).unwrap_or_default() {
            "up" => Fact::Up { session: s("session"), model: o("model"), version: o("version") },
            "fail" => Fact::Failed { reason: s("reason") },
            "started" => Fact::TurnStarted { turn: s("turn") },
            "ended" => Fact::TurnEnded {
                turn: s("turn"),
                how: match s("how").as_str() {
                    "interrupted" => HarnessEnd::Interrupted,
                    "failed" => HarnessEnd::Failed,
                    _ => HarnessEnd::Completed,
                },
                usage: v.get("usage").cloned(),
            },
            "echo" => Fact::Echo { action: s("id"), turn: s("turn") },
            "refused" => Fact::Refused { action: s("id"), error: s("error") },
            "interrupted" => Fact::Interrupted { turn: s("turn") },
            "nothing" => Fact::NothingToInterrupt { turn: s("turn") },
            "item" => Fact::ItemStarted { turn: s("turn") },
            "request" => Fact::Request(Box::new(Asked {
                id: id(),
                turn: o("turn"),
                kind: s("kind"),
                item: None,
                summary: s("summary"),
                why: None,
                why_kind: None,
                source: None,
                options: v
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|l| l.iter().filter_map(Value::as_str).map(|i| Offer { id: i.into(), label: None, payload: json!(i) }).collect())
                    .unwrap_or_default(),
                form: v.get("form").cloned(),
                native: v.clone(),
            })),
            "strange" => {
                // A request of a kind this adapter does not know: refused at once (5.5).
                out.write(line(json!({"t": "error", "req": id()})));
                return vec![
                    Fact::Output(Event { kind: "other".into(), body: json!({"native": v}) }),
                    Fact::Notice { text: format!("the agent asked for something workriver cannot show: {}", s("method")), level: "warning".into(), show: true },
                ];
            }
            "proved" => Fact::Proved { id: id() },
            "resolved" => Fact::Resolved { id: id() },
            "withdrawn" => Fact::Withdrawn { id: id() },
            "say" => Fact::Output(Event { kind: "message".into(), body: json!({"item": "m", "text": s("text")}) }),
            "quota" => Fact::Quota { until: o("until") },
            "quota_back" => Fact::QuotaBack,
            "compacted" => Fact::Compacted,
            // Two facts of one line: a row with a notice, then output.
            "mixed" => return vec![Fact::Compacted, Fact::Output(Event { kind: "delta".into(), body: json!({"item": "m", "text": "x"}) })],
            _ => Fact::Output(Event { kind: "other".into(), body: json!({"native": v}) }),
        }]
    }

    fn timer(&mut self, _: u32, _: &mut Out) -> Vec<Fact> {
        Vec::new()
    }

    fn limits(&self) -> Limits {
        Limits::default()
    }
}
