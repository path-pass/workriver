//! What the sidecar's tests share: the fake harness's adapter, a rig that drives the real core
//! one input at a time over a real output file, and requests as the daemon writes them.
#![allow(dead_code)]

pub mod daemon;
pub mod fake;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use workriver_sidecar::core::{Core, Effect, Input};
use workriver_sidecar::file::{Loaded, Writer};
use workriver_sidecar::launch::Launch;
use workriver_sidecar::protocol::{FromDaemon, How, Request, ToDaemon, What};

pub const AGENT: &str = "a7";

/// A `launch.json` for the fake harness at `harness`, connecting to `daemon`.
pub fn launch(generation: u32, harness: &Path, daemon: &str, dir: &Path) -> Launch {
    Launch {
        protocol: 1,
        agent: AGENT.into(),
        generation,
        role: "worker".into(),
        name: "w1".into(),
        harness: "fake".into(),
        harness_path: harness.to_path_buf(),
        model: None,
        dir: dir.to_path_buf(),
        approvals: "ask".into(),
        resume: None,
        daemon: daemon.into(),
        home: dir.to_path_buf(),
        port: 1,
        path: "/usr/bin:/bin".into(),
        marker: format!("{AGENT}/{generation}/000000000000"),
    }
}

pub fn prompt(id: &str, generation: u32, text: &str) -> Request {
    Request { action: id.into(), generation, what: What::Prompt { text: text.into() } }
}

pub fn stop(id: &str, generation: u32, turn: u32) -> Request {
    Request { action: id.into(), generation, what: What::Stop { turn } }
}

pub fn close(generation: u32) -> Request {
    Request { action: format!("close:{AGENT}/{generation}"), generation, what: What::Close }
}

pub fn answer(id: &str, generation: u32, request: u64, option: &str) -> Request {
    Request { action: id.into(), generation, what: What::Answer { request, answer: json!({"option": option}) } }
}

/// The real core over a real file, with the fake adapter. The test is the loop: it gives one
/// input, and the rig performs the commits on the file and keeps what was sent and written.
pub struct Rig {
    pub core: Core,
    pub writer: Writer,
    pub path: PathBuf,
    _dir: Option<tempfile::TempDir>,
    /// Every frame sent, in order.
    pub sent: Vec<ToDaemon>,
    /// Every write to the harness, parsed, with the action it carried.
    pub written: Vec<(Value, Option<String>)>,
    /// Every effect, in order.
    pub effects: Vec<Effect>,
    pub exited: Option<i32>,
    pub generation: u32,
    clock: u64,
}

impl Rig {
    pub fn new(generation: u32) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        let mut r = Rig::on(&path, generation);
        r._dir = Some(dir);
        r
    }

    /// A rig on the file at `path`, which may hold earlier generations.
    pub fn on(path: &Path, generation: u32) -> Rig {
        let (writer, loaded): (Writer, Loaded) = Writer::open(path, generation).unwrap();
        let l = launch(generation, Path::new("/nonexistent"), "ws://127.0.0.1:1/api/sidecar", path.parent().unwrap());
        Rig {
            core: Core::new(l, Box::new(fake::Fake::default()), loaded),
            writer,
            path: path.to_path_buf(),
            _dir: None,
            sent: Vec::new(),
            written: Vec::new(),
            effects: Vec::new(),
            exited: None,
            generation,
            clock: 0,
        }
    }

    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        self.clock += 1;
        let at = format!("2026-12-01T00:00:{:02}.{:03}Z", (self.clock / 1000) % 60, self.clock % 1000);
        let effects = self.core.step(&at, input);
        for e in &effects {
            match e {
                Effect::Commit(tx) => self.writer.commit(tx).expect("every transaction the core makes commits"),
                Effect::Send(f) => self.sent.push(f.clone()),
                Effect::Write { bytes, action } => self.written.push((serde_json::from_slice(bytes).unwrap(), action.clone())),
                Effect::Exit(s) => self.exited = Some(*s),
                _ => {}
            }
        }
        self.effects.extend(effects.iter().cloned());
        effects
    }

    pub fn frame(&mut self, f: FromDaemon) -> Vec<Effect> {
        self.step(Input::Frame(f))
    }

    pub fn owed(&mut self, requests: Vec<Request>) -> Vec<Effect> {
        self.frame(FromDaemon::Owed { requests })
    }

    pub fn ask(&mut self, request: Request) -> Vec<Effect> {
        self.frame(FromDaemon::Ask { request })
    }

    pub fn harness(&mut self, v: Value) -> Vec<Effect> {
        self.step(Input::Line(v.to_string().into_bytes()))
    }

    /// Connected, `hello`, the first `owed` (empty), `events {after: 0}`, the harness started
    /// and up.
    pub fn up(&mut self) {
        self.step(Input::Connected);
        self.owed(vec![]);
        self.frame(FromDaemon::Events { after: 0 });
        self.step(Input::Spawned { pid: 1, start: 1, pgid: 1, sid: 1 });
        self.harness(json!({"t": "up", "session": "s1", "model": "m", "version": "v"}));
    }

    /// The outcomes sent for `action`, in order.
    pub fn outcomes(&self, action: &str) -> Vec<How> {
        self.sent.iter().filter_map(|f| match f {
            ToDaemon::Outcome { action: a, how, again: false, .. } if a == action => Some(*how),
            _ => None,
        }).collect()
    }

    /// The prompts written to the harness for `action`.
    pub fn prompt_writes(&self, action: &str) -> usize {
        self.written.iter().filter(|(v, _)| v["t"] == "prompt" && v["id"] == action).count()
    }

    pub fn turn_ends(&self) -> Vec<ToDaemon> {
        self.sent.iter().filter(|f| matches!(f, ToDaemon::TurnEnded { .. })).cloned().collect()
    }

    pub fn clear(&mut self) {
        self.sent.clear();
        self.written.clear();
        self.effects.clear();
    }
}
