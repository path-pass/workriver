//! Evidence and stop status of one CLI round.
use crate::evidence::Evidence;
use serde_json::{Value, json};
use std::path::Path;

pub enum Stop {
    Rig(String),
    Service(String),
}

impl From<String> for Stop {
    fn from(reason: String) -> Self { Self::Rig(reason) }
}

pub struct Report {
    pub evidence: Evidence,
    pub summary: Value,
    pub cases: Vec<Value>,
    pub pending: Option<u8>,
}

impl Report {
    pub fn new(evidence: Evidence, summary: Value) -> Self {
        Self { evidence, summary, cases: vec![], pending: None }
    }

    pub fn record(&mut self, mut row: Value) {
        self.evidence.json(&format!("cases/{}.json", row["case"].as_str().unwrap()), &row);
        for field in ["rows", "messages", "reviews", "commands"] {
            row.as_object_mut().unwrap().remove(field);
        }
        self.cases.push(row);
        self.pending = None;
    }

    pub fn finish(mut self, result: Result<(), Stop>, out: &Path, name: &str) -> i32 {
        let (code, reason) = match result {
            Err(Stop::Rig(why)) => (7, Some(why)),
            Err(Stop::Service(why)) => (3, Some(why)),
            Ok(()) if self.summary["prompt_count"].as_u64() > self.summary["prompt_limit"].as_u64() =>
                (7, Some("prompt limit exceeded".into())),
            Ok(()) => (0, None),
        };
        if let Some(n) = self.pending {
            self.record(json!({"case":format!("cli_{n}"),"verdict":"STOPPED","why":reason}));
        }
        self.summary["stopped"] = json!(reason);
        self.summary["cases"] = Value::Array(self.cases);
        self.evidence.json("summary.json", &self.summary);
        self.evidence.pack(out, name);
        code
    }
}
