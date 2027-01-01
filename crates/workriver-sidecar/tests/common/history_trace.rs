//! Reproduce a random history using the clock, core inputs and observations of the
//! asynchronous pipe from its original run. All other decisions come from its seed.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use workriver_sidecar::core::Input;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Observation {
    Input { at: Duration, frame: usize },
    Read { bytes: usize, eof: bool, matched: bool },
    Written(u64),
    Broken(bool),
    /// The entries whose writes the pipe reported done whole since the last look.
    Done(Vec<String>),
}

#[derive(Default, Serialize, Deserialize)]
pub struct Trace {
    pub seed: u64,
    pub only: Option<String>,
    // Histories saved before simultaneous timers were shuffled used the sorted order.
    #[serde(default)]
    pub shuffle_timers: bool,
    // Large prompts can be sent hundreds of times in one history.
    frames: HashMap<String, usize>,
    events: Vec<Observation>,
    #[serde(skip)]
    replay: Option<usize>,
}

impl Trace {
    pub fn new(seed: u64, only: Option<String>) -> Self {
        Self { seed, only, shuffle_timers: true, ..Self::default() }
    }

    pub fn load(path: &Path) -> Self {
        let mut trace: Self = serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap();
        trace.replay = Some(0);
        trace
    }

    pub fn save(&self, file: std::fs::File) {
        let mut writer = std::io::BufWriter::new(file);
        serde_json::to_writer(&mut writer, self).unwrap();
        writer.flush().unwrap();
    }

    pub fn observe(&mut self, sample: impl FnOnce() -> Observation) -> Observation {
        if let Some(index) = self.replay.as_mut() {
            let observed = self.events.get(*index).expect("replay exhausted").clone();
            *index += 1;
            observed
        } else {
            let observed = sample();
            self.events.push(observed.clone());
            observed
        }
    }

    pub fn input(&mut self, at: Duration, input: &Input) {
        let next = self.frames.len();
        let frame = *self.frames.entry(format!("{input:?}")).or_insert(next);
        let sent = Observation::Input { at, frame };
        assert_eq!(self.observe(|| sent.clone()), sent, "core input differs from the recorded history");
    }

    pub fn end(&self) {
        if let Some(index) = self.replay {
            assert_eq!(index, self.events.len(), "replay ended early");
        }
    }
}
