//! Evidence and stop status of one CLI round.
use crate::evidence::Evidence;
use serde_json::{Value, json};
use std::path::Path;

pub enum Stop {
    Rig(String),
}

impl From<String> for Stop {
    fn from(reason: String) -> Self { Self::Rig(reason) }
}

pub struct Report {
    pub evidence: Evidence,
    pub summary: Value,
    pub cases: Vec<Value>,
}

impl Report {
    pub fn new(evidence: Evidence, summary: Value) -> Self {
        Self { evidence, summary, cases: vec![] }
    }

    pub fn output(&mut self, id: &str, rows: Value) {
        self.summary["key_shapes_masked"][id] = json!(self.evidence.output(id, &rows));
    }

    pub fn record(&mut self, row: Value) {
        self.evidence.json(&format!("cases/{}.json", row["case"].as_str().unwrap()), &row);
        self.cases.push(row);
    }

    pub fn end_version(&mut self, check: Result<Value, String>) {
        match check {
            Ok(end) => self.summary["version_at_end"] = end["programs"][0]["version"].clone(),
            Err(reason) => self.summary["version_check_error"] = json!(reason),
        }
    }

    pub fn finish(mut self, result: Result<(), Stop>, out: &Path, name: &str) -> i32 {
        let (code, reason) = match result {
            Err(Stop::Rig(why)) => (7, Some(why)),
            Ok(()) => (0, None),
        };
        self.summary["stopped"] = json!(reason);
        self.summary["cases"] = Value::Array(self.cases);
        self.evidence.json("summary.json", &self.summary);
        self.evidence.pack(out, name);
        code
    }
}
