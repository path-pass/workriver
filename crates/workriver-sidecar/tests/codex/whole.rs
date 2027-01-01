//! The whole sidecar on the real binary (sidecar.md 14.1.3, commit 7, "Acceptance": X1 to X6):
//! this test binary as the sidecar (`--host <dir>`: the loop of `workriver_sidecar::host` with
//! the adapters' table, as the product's `workriver host` will run it), the test daemon
//! endpoint of `tests/common/daemon.rs`, and the real Codex against the scripted stream, in the
//! temporary directories of [`super::home`]. What a case reads: the frames the endpoint got,
//! the sidecar's file, and what the stream received.

use std::io::{BufRead, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use workriver_sidecar::file::{Page, Read, Reader, Row};
use workriver_sidecar::launch::{AGENT_TOKEN, Guide, Launch, SIDECAR_TOKEN};
use workriver_sidecar::protocol::{EntryResult, EntryState, FromDaemon, Given, Live, ToDaemon};

use super::daemon::Daemon;
use super::home::Home;
use super::point::broken;
use super::{Case, STEP};

/// The sidecar's token at the endpoint.
const TOKEN: &str = "sidecar-token-for-codex-real";

/// The made-up agent token the sidecar is started with (X1): what the harness's tools get.
pub const AGENT: &str = "made-up-agent-token-c0ffee";

/// One agent's sidecar over the real binary: its data directory, its instance directory, the
/// endpoint, and the sidecar's process while it runs.
pub struct Whole {
    pub d: Daemon,
    pub dir: PathBuf,
    env: Vec<(String, String)>,
    child: Option<Child>,
    /// The last row of the file when the present start said `hello`.
    head: u64,
}

impl Drop for Whole {
    fn drop(&mut self) {
        self.kill();
    }
}

impl Whole {
    /// The directories under `home.root` and the endpoint; no sidecar yet.
    pub fn new(case: &Case, home: &Home) -> Whole {
        let data = home.root.join("data");
        let dir = data.join("agents").join(workriver_sidecar::testing::AGENT);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        // This process is the daemon: named in the data directory's lock as a daemon names
        // itself (2.1), so that a close's look may drop it (6.0, A2).
        let path = data.join("lock");
        let lock = workriver_sidecar::host::lock::open_file(&path).unwrap();
        workriver_sidecar::host::lock::Holder::me(None).unwrap().write(&lock, &path).unwrap();
        let _ = case;
        let mut env = super::client::environment(home);
        env.push((SIDECAR_TOKEN.into(), TOKEN.into()));
        env.push((AGENT_TOKEN.into(), AGENT.into()));
        // The tests' role: the loop with the adapters' table (G4).
        env.push(("FAKE_TABLE".into(), "1".into()));
        Whole { d: Daemon::start(TOKEN), dir, env, child: None, head: 0 }
    }

    /// The launch of start `generation` of the case's binary in the home's working directory.
    pub fn launch(&self, case: &Case, home: &Home, generation: u32, resume: Option<&str>, guide: Option<Guide>) -> Launch {
        let mut l = workriver_sidecar::testing::launch(generation, &case.binary, &self.d.url, &home.work);
        l.harness = "codex".into();
        l.resume = resume.map(str::to_owned);
        l.guide = guide;
        // The data directory, whose lock names the daemon (2.1): what a close's look reads.
        l.home = home.root.join("data");
        l.port = 47999;
        l.path = "/usr/bin:/bin:/usr/sbin:/sbin".into();
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos();
        l.marker = format!("{}/{generation}/{:012x}", workriver_sidecar::testing::AGENT, (u64::from(std::process::id()) << 30 | u64::from(nanos)) & 0xffff_ffff_ffff);
        l
    }

    /// Starts the sidecar of `launch`, and binds it: its `hello`, then `give` with
    /// `deliveries` and `events {after: 0}`.
    pub fn start(&mut self, launch: &Launch, deliveries: Vec<Given>) {
        std::fs::write(self.dir.join("launch.json"), serde_json::to_vec(launch).unwrap()).unwrap();
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("sidecar.log")).unwrap();
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.arg("--host").arg(&self.dir).env_clear().stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
        for (k, v) in &self.env {
            c.env(k, v);
        }
        self.child = Some(c.spawn().unwrap_or_else(|e| broken(format!("the sidecar did not start: {e}"))));
        let generation = launch.generation;
        let hello = self.needs("the sidecar's hello", STEP, |f| matches!(f, ToDaemon::Hello(h) if h.generation == generation));
        if let ToDaemon::Hello(h) = hello {
            self.head = h.head;
        }
        self.d.send(&FromDaemon::Give { deliveries });
        self.d.send(&FromDaemon::Events { after: 0 });
    }

    /// The harness up: this start's first `state` with a session (an earlier start's is in the
    /// file its `hello` names the head of), answered `recorded`; its session.
    pub fn up(&mut self) -> String {
        let head = self.head;
        match self.d.frame(STEP, |f| matches!(f, ToDaemon::State { seq, session: Some(_), .. } if *seq > head)) {
            Some(ToDaemon::State { seq, session: Some(s), .. }) => {
                self.d.send(&FromDaemon::Recorded { seq });
                s
            }
            _ => broken(format!("the harness not up: {:?}", self.d.frames())),
        }
    }

    pub fn give(&self, deliveries: Vec<Given>) {
        self.d.send(&FromDaemon::Give { deliveries });
    }

    /// Waits for a frame that matches `pred`; none is a run that could not collect.
    pub fn needs(&mut self, what: &str, within: Duration, pred: impl Fn(&ToDaemon) -> bool) -> ToDaemon {
        self.d.frame(within, pred).unwrap_or_else(|| broken(format!("{what}: not seen; the frames: {:?}", self.d.frames())))
    }

    /// Waits for `pred` on the frames so far, at most `within`.
    pub fn until(&mut self, within: Duration, pred: impl Fn(&[ToDaemon]) -> bool) -> bool {
        let end = Instant::now() + within;
        loop {
            self.d.drain();
            if pred(&self.d.frames()) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            self.d.wait(Duration::from_millis(200), |_| false);
        }
    }

    /// Every row of the file.
    pub fn rows(&self) -> Vec<Row> {
        rows(&self.dir.join("output.sqlite"))
    }

    /// Kills the sidecar (SIGKILL) and waits for it. Its harness, whose input then ends,
    /// exits by itself; the test kills its group too, so nothing is left.
    pub fn kill(&mut self) {
        let harness = self.harness_pid();
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(pid) = harness {
            // SAFETY: a signal to a process group this test started (the harness leads its own).
            unsafe {
                libc::killpg(pid as i32, libc::SIGKILL);
            }
        }
    }

    /// Waits for the sidecar's own exit.
    pub fn exits(&mut self, within: Duration) -> bool {
        let end = Instant::now() + within;
        while Instant::now() < end {
            match self.child.as_mut().map(|c| c.try_wait()) {
                Some(Ok(Some(_))) | None => {
                    self.child = None;
                    return true;
                }
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        false
    }

    fn harness_pid(&self) -> Option<u32> {
        let v: Value = serde_json::from_slice(&std::fs::read(self.dir.join("harness.json")).ok()?).ok()?;
        u32::try_from(v["pid"].as_u64()?).ok()
    }

    /// Closes start `generation` (a `close` delivery) and waits for the sidecar's end.
    pub fn close(&mut self, generation: u32) {
        self.give(vec![workriver_sidecar::testing::close(generation)]);
        self.needs("the close", STEP, |f| matches!(f, ToDaemon::Closed { .. }));
        if !self.exits(STEP) {
            broken("the sidecar did not exit after its close");
        }
    }
}

pub fn rows(path: &Path) -> Vec<Row> {
    let rd = Reader::open(path).unwrap_or_else(|e| broken(format!("the file: {e}")));
    let mut rows: Vec<Row> = Vec::new();
    loop {
        let after = rows.last().map_or(0, |r| r.seq);
        // With the harness's frames (`raw`), which a page leaves out unless asked.
        let mut q = Read::page(Page::After(after), 500);
        q.raw = true;
        let page: Vec<Row> = rd.read(&q).unwrap().items.into_iter().filter_map(|i| i.row().cloned()).collect();
        if page.is_empty() {
            return rows;
        }
        rows.extend(page);
    }
}

/// The result stated of entry `id`, the last.
pub fn result(frames: &[ToDaemon], id: &str) -> Option<EntryResult> {
    frames.iter().rev().find_map(|f| match f {
        ToDaemon::Entry(e) if e.id == id => match e.state {
            EntryState::Ended { result, .. } => Some(result),
            _ => None,
        },
        _ => None,
    })
}

/// Where in `frames` the first frame `pred` holds of is.
pub fn at(frames: &[ToDaemon], pred: impl Fn(&ToDaemon) -> bool) -> Option<usize> {
    frames.iter().position(pred)
}

pub fn idle(f: &ToDaemon) -> bool {
    matches!(f, ToDaemon::State { state: Live::Idle, .. })
}

pub fn blocked(f: &ToDaemon) -> bool {
    matches!(f, ToDaemon::State { state: Live::Blocked, .. })
}

/// The completed tool row of item `id`: its whole output.
pub fn output(rows: &[Row], id: &str) -> Option<String> {
    rows.iter().find(|r| r.kind == "tool" && r.body["item"] == id && r.body["phase"] == "completed").and_then(|r| r.body["output"].as_str().map(str::to_owned))
}

/// What the five variables the command of M19 printed say, by name.
pub fn printed(out: &str, name: &str) -> Option<String> {
    out.lines().find_map(|l| l.strip_prefix(&format!("{name}=")).map(str::to_owned))
}

pub fn json_of(v: &impl serde::Serialize) -> Value {
    serde_json::to_value(v).unwrap_or(json!(null))
}

// ---- X1 ---------------------------------------------------------------------------------

/// What one run of the whole sidecar leaves: the endpoint's frames, the file, and the bodies
/// the stream received.
pub struct Seen {
    pub frames: Vec<ToDaemon>,
    pub rows: Vec<Row>,
    pub calls: Vec<Value>,
}

/// X1, Real, the whole sidecar: a message to an agent, the sidecar started with a made-up
/// agent token in its own environment; the scripted model runs a command that prints the five
/// variables (M19's). Expected: the prompt's entry `effect`, then `turn_ended`, then `state`
/// idle; the command's output has that token, and a `PATH` that ends with the sidecar's own
/// directory before the launch's entries (Codex puts a folder of its own first: M19). Red: the
/// adapter's environment not the host's; the five lost.
pub fn x1_a_message_on_the_whole_sidecar(case: &Case) {
    let q = super::stream::Queue::new();
    q.call(super::stream::command("call_x1", crate::M19_PRINT));
    let (s, home, mut w) = begin(case, q.script(), "", "");
    let l = w.launch(case, &home, 1, None, None);
    w.start(&l, vec![workriver_sidecar::testing::prompt("prompt:x1", 1, "go")]);
    w.up();
    w.until(STEP, |f| result(f, "prompt:x1").is_some() && at(f, |x| matches!(x, ToDaemon::TurnEnded { .. })).is_some_and(|e| f[e..].iter().any(idle)));
    w.close(1);
    let seen = Seen { frames: w.d.frames(), rows: w.rows(), calls: s.calls() };
    let own = std::env::current_exe().unwrap().parent().unwrap().display().to_string();
    case.point(judge_x1(&seen, &format!("{own}:{}", l.path)));
}

pub fn judge_x1(s: &Seen, path_tail: &str) -> super::point::Point {
    use super::point::{Point, Seen as S};
    let f = &s.frames;
    let effect = at(f, |x| matches!(x, ToDaemon::Entry(e) if e.id == "prompt:x1" && matches!(e.state, EntryState::Ended { result: EntryResult::Effect, .. })));
    let ended = at(f, |x| matches!(x, ToDaemon::TurnEnded { .. }));
    let idle_after = ended.and_then(|e| f[e..].iter().position(idle).map(|i| e + i));
    let out = output(&s.rows, "call_x1");
    let path = out.as_deref().and_then(|o| printed(o, "PATH"));
    Point::new("X1 a message on the whole sidecar: effect, turn_ended, idle; the tool has the agent's token and the sidecar's PATH")
        .trigger("the command's output", S::is(Some(out.is_some()), format!("{out:?}")))
        .part("effect, then turn_ended, then idle", S::is(Some(effect.is_some() && effect < ended && idle_after.is_some()), format!("{effect:?} {ended:?} {idle_after:?}")))
        .part("the agent's token", S::eq(out.as_deref().and_then(|o| printed(o, "WORKRIVER_TOKEN")), AGENT.to_string()))
        .part("the sidecar's PATH, after Codex's own", S::is(path.as_ref().map(|p| p.ends_with(path_tail) && p != path_tail), format!("{path:?}")))
}

/// The frames of Codex the file kept, parsed, in order (each row's raw).
pub fn raws(rows: &[Row]) -> Vec<Value> {
    rows.iter().filter_map(|r| r.raw.as_ref()).filter_map(|b| serde_json::from_slice(b).ok()).collect()
}

/// The sidecar's turn of entry `id`, as its statements name it.
pub fn turn_of(frames: &[ToDaemon], id: &str) -> Option<u32> {
    frames.iter().find_map(|f| match f {
        ToDaemon::Entry(e) if e.id == id => e.turn,
        _ => None,
    })
}

/// A run's stream, home and sidecar, the case's paths hidden from what is printed.
fn begin(case: &Case, script: super::stream::Script, features: &str, tables: &str) -> (super::stream::Stream, Home, Whole) {
    let (s, home) = super::product::run_stream(case, script, features, "", tables);
    case.rec.hide(std::env::current_exe().unwrap().parent().unwrap().to_str().unwrap(), "<sidecar-dir>");
    let w = Whole::new(case, &home);
    (s, home, w)
}

// ---- X2 ---------------------------------------------------------------------------------

/// X2, Real, the whole sidecar: a stop mid-turn (the model's answer held); then, in a run of
/// its own, a close mid-turn with a command running (`sleep`, its shell's pid written by the
/// shell itself). Expected: the stop `effect`, the turn's end `interrupted`, Codex's own word;
/// the close's outcome lists the tool's shell `ended`. Red: the stop ended otherwise; the
/// shell left alive or unlisted.
pub fn x2_a_stop_and_a_close_mid_turn(case: &Case) {
    {
        let q = super::stream::Queue::new();
        let gate = super::stream::Gate::new();
        q.push(super::stream::held("resp_held", gate.clone(), vec![super::stream::message("msg_held", "late")]));
        let (_s, home, mut w) = begin(case, q.script(), "", "");
        let l = w.launch(case, &home, 1, None, None);
        w.start(&l, vec![workriver_sidecar::testing::prompt("prompt:x2", 1, "go")]);
        w.up();
        w.needs("the prompt begun", STEP, |f| matches!(f, ToDaemon::Entry(e) if e.id == "prompt:x2" && e.state == EntryState::Begun));
        gate.wait_held(STEP);
        let turn = turn_of(&w.d.frames(), "prompt:x2").unwrap_or_else(|| broken("the prompt's turn"));
        w.give(vec![workriver_sidecar::testing::stop("stop:x2", 1, turn)]);
        w.until(STEP, |f| result(f, "stop:x2").is_some() && at(f, |x| matches!(x, ToDaemon::TurnEnded { .. })).is_some());
        gate.release();
        w.close(1);
        case.point(judge_x2_stop(&w.d.frames()));
    }
    let q = super::stream::Queue::new();
    q.call(super::stream::command("call_sleep", "echo $$ > shell.pid; sleep 60"));
    let (_s, home, mut w) = begin(case, q.script(), "", "");
    let l = w.launch(case, &home, 1, None, None);
    w.start(&l, vec![workriver_sidecar::testing::prompt("prompt:x2c", 1, "go")]);
    w.up();
    let pid_file = home.work.join("shell.pid");
    let end = Instant::now() + STEP;
    let pid = loop {
        if let Some(p) = std::fs::read_to_string(&pid_file).ok().and_then(|t| t.trim().parse::<u32>().ok()) {
            break p;
        }
        if Instant::now() > end {
            broken("the command's shell did not start");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    w.close(1);
    // SAFETY: signal 0 only asks whether the process exists.
    let alive = unsafe { libc::kill(pid as i32, 0) } == 0;
    case.point(judge_x2_close(&w.d.frames(), pid, alive));
}

pub fn judge_x2_stop(f: &[ToDaemon]) -> super::point::Point {
    use super::point::{Point, Seen as S};
    let how = f.iter().find_map(|x| match x {
        ToDaemon::TurnEnded { how, .. } => Some(*how),
        _ => None,
    });
    Point::new("X2 a stop mid-turn: effect at its write, the turn's end Codex's interrupted")
        .part("the stop effect", S::eq(result(f, "stop:x2"), EntryResult::Effect))
        .part("the turn interrupted", S::eq(how, workriver_sidecar::protocol::TurnHow::Interrupted))
}

pub fn judge_x2_close(f: &[ToDaemon], pid: u32, alive: bool) -> super::point::Point {
    use super::point::{Point, Seen as S};
    let outcome = f.iter().find_map(|x| match x {
        ToDaemon::Closed { outcome, .. } => Some(outcome.clone()),
        _ => None,
    });
    Point::new("X2 a close mid-turn with a command running: its shell ended and listed so")
        .trigger("the close's outcome", S::is(Some(outcome.is_some()), ""))
        .part("the shell in ended", S::is(outcome.as_ref().map(|o| o.ended.iter().any(|p| p.pid == pid)), format!("{pid} in {outcome:?}")))
        .part("the shell gone", S::is(Some(!alive), ""))
}

// ---- X3 ---------------------------------------------------------------------------------

const QUESTION_ON: &str = "default_mode_request_user_input = true";

fn guide(name: &str) -> Guide {
    Guide { hash: format!("hash-{name}"), text: format!("GUIDE {name}: read the brief first.") }
}

/// X3, Real, the whole sidecar: start 1 (guide A) asks a question (the feature set) and its
/// sidecar is killed with the question open; the harness, its input ended, exits. Start 2 on
/// the same file and session, guide B; a prompt whose turn runs the command of M19 and
/// completes; then another prompt. Expected: the thread resumed (`resumed: true`, the same
/// session), the first model request carries an output after the old question's call;
/// up to the end of that turn no request of start 2 (the old question not asked
/// again); the model's input for that turn ends with one user message, guide B then the
/// delivery's text unchanged; the next prompt's input carries no guide; the command's output
/// has the five of start 2. Red: the environment not set at a resume; the guide not given,
/// or as developer instructions alone.
pub fn x3_a_killed_sidecar_resumed(case: &Case) {
    let q = super::stream::Queue::new();
    q.push(super::stream::items("resp_q", vec![crate::question_call("call_q", crate::shade_question())]));
    q.push(super::stream::items("resp_x3", vec![super::stream::command("call_x3", crate::M19_PRINT)]));
    let (s, home, mut w) = begin(case, q.script(), QUESTION_ON, "");
    let l1 = w.launch(case, &home, 1, None, Some(guide("A")));
    w.start(&l1, vec![workriver_sidecar::testing::prompt("prompt:x3a", 1, "go")]);
    let session = w.up();
    w.needs("the question open", STEP, |f| matches!(f, ToDaemon::PendingAdded(a) if a.pending.kind == "question"));
    w.kill_sidecar();
    let before = s.calls().len();
    let l2 = w.launch(case, &home, 2, Some(&session), Some(guide("B")));
    w.start(&l2, vec![workriver_sidecar::testing::prompt("prompt:x3b", 2, "next")]);
    w.up();
    w.until(STEP, |f| result(f, "prompt:x3b").is_some() && f.iter().filter(|x| matches!(x, ToDaemon::TurnEnded { .. })).count() >= 1 && f.iter().rev().take(3).any(idle));
    let rows_b = w.rows();
    let calls_b = s.calls();
    w.give(vec![workriver_sidecar::testing::prompt("prompt:x3c", 3, "again")]);
    w.until(STEP, |f| result(f, "prompt:x3c").is_some());
    w.until(STEP, |f| f.iter().filter(|x| matches!(x, ToDaemon::TurnEnded { .. })).count() >= 2);
    let calls = s.calls();
    w.close(2);
    case.point(judge_x3(&rows_b, &session, &calls_b[before..], &calls[calls_b.len()..], &l2));
}

impl Whole {
    /// Kills the sidecar alone (SIGKILL); its harness, its input ended, exits by itself
    /// within a step (else the run could not collect).
    pub fn kill_sidecar(&mut self) {
        let harness = self.harness_pid();
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let Some(pid) = harness else { broken("no harness.json") };
        let end = Instant::now() + STEP;
        // SAFETY: signal 0 only asks whether the process exists.
        while unsafe { libc::kill(pid as i32, 0) } == 0 {
            if Instant::now() > end {
                broken("the harness outlived its sidecar");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The user texts of a request to the model.
fn user_texts(body: &Value) -> Vec<String> {
    super::stream::Call { n: 0, body: body.clone() }.texts("user")
}

pub fn judge_x3(rows: &[Row], session: &str, turn_b: &[Value], after: &[Value], l2: &Launch) -> super::point::Point {
    use super::point::{Point, Seen as S};
    let launch = rows.iter().rev().find(|r| r.kind == "launch" && r.generation == 2);
    let resumed = launch.map(|r| r.body["resumed"] == true && r.body["session"] == session);
    let asked_again = rows.iter().any(|r| r.generation == 2 && r.kind == "request");
    let b = guide("B");
    let first = turn_b.first().map(user_texts);
    let answered = turn_b.first().and_then(|b| b["input"].as_array()).map(|input| {
        // An output after the last such call covers every occurrence of call_q.
        input.iter().rposition(|i| i["type"] == "function_call" && i["call_id"] == "call_q").is_some_and(|at| {
            input[at + 1..].iter().any(|i| i["type"] == "function_call_output" && i["call_id"] == "call_q")
        })
    });
    let last = first.as_ref().and_then(|t| t.last().cloned());
    let with_guide = first.as_ref().map(|t| t.iter().filter(|x| x.contains(&b.text)).count());
    let next = after.first().map(user_texts).and_then(|t| t.last().cloned());
    let out = output(rows, "call_x3");
    let five = out.as_deref().map(|o| printed(o, "WORKRIVER_TOKEN").as_deref() == Some(AGENT) && printed(o, "WORKRIVER_AGENT").as_deref() == Some(l2.marker.as_str()) && printed(o, "WORKRIVER_HOME").as_deref() == Some(&*l2.home.to_string_lossy()) && printed(o, "WORKRIVER_PORT") == Some(l2.port.to_string()) && printed(o, "PATH").is_some_and(|p| p.ends_with(&l2.path)));
    Point::new("X3 a killed sidecar's session resumed: the old question not asked again, the new guide in one user message, the five")
        .trigger("start 2's turn reached the model", S::is(Some(first.is_some()), ""))
        .part("resumed, the same session", S::is(resumed, format!("{:?}", launch.map(|r| &r.body))))
        .part("the old question's call has its output in start 2's first request", S::eq(answered, true))
        .part("no request of start 2 up to that turn's end", S::is(Some(!asked_again), ""))
        .part("one user message, guide B then the text", S::is(Some(with_guide == Some(1) && last.as_deref() == Some(&*format!("{}\n\nnext", b.text))), format!("{last:?}")))
        .part("the next prompt without a guide", S::eq(next, "again".to_string()))
        .part("the five at the resume", S::is(five, format!("{out:?}")))
}

// ---- X4, X5 -----------------------------------------------------------------------------

/// X4, Real, the whole sidecar (`auto`): a denied command nobody answers. Expected: the card
/// is added before the turn's end, the agent is never `blocked`, and the card is settled
/// `withdrawn` at its limit, the real minute (no knob is built for the test). Red: the card
/// holding its agent; a card never settled; settled before its minute.
pub fn x4_a_card_nobody_answers(case: &Case) {
    let q = super::stream::Queue::new();
    q.call(super::stream::escalated("call_x4", "/bin/echo x4"));
    let (_s, home, mut w) = begin(case, q.script(), "", "");
    let l = w.launch(case, &home, 1, None, None);
    w.start(&l, vec![workriver_sidecar::testing::prompt("prompt:x4", 1, "go")]);
    w.up();
    w.needs("the card", STEP, |f| matches!(f, ToDaemon::PendingAdded(a) if a.pending.kind == "denied"));
    let added = Instant::now();
    w.until(Duration::from_secs(90), |f| f.iter().any(|x| matches!(x, ToDaemon::PendingSettled { .. })));
    let waited = added.elapsed();
    w.close(1);
    case.point(judge_x4(&w.d.frames(), waited));
}

pub fn judge_x4(f: &[ToDaemon], waited: Duration) -> super::point::Point {
    use super::point::{Point, Seen as S};
    let added = at(f, |x| matches!(x, ToDaemon::PendingAdded(a) if a.pending.kind == "denied"));
    let ended = at(f, |x| matches!(x, ToDaemon::TurnEnded { .. }));
    let settled = f.iter().find_map(|x| match x {
        ToDaemon::PendingSettled { how, .. } => Some(*how),
        _ => None,
    });
    Point::new("X4 a card nobody answers: open while the turn goes on, never blocked, withdrawn at its minute")
        .trigger("the card", S::is(Some(added.is_some()), ""))
        .part("added before the turn's end", S::is(Some(added.is_some() && ended.is_some() && added < ended), format!("{added:?} {ended:?}")))
        .part("never blocked", S::is(Some(!f.iter().any(blocked)), ""))
        .part("withdrawn at its minute", S::is(settled.map(|h| h == workriver_sidecar::protocol::Settled::Withdrawn && waited >= Duration::from_secs(55)), format!("{settled:?} after {waited:?}")))
}

/// X5, Real, the whole sidecar (`auto`): a denied command, answered; the endpoint drops the
/// connection as soon as it gave the answer, and gives the same answer again at the next
/// `hello`; then a prompt. Expected: the model's input for that prompt carries one consent
/// (M20: one per call); one reply `{}` of Codex in the file, to the one call. Red: a second
/// call for a request given twice.
pub fn x5_an_answer_given_twice(case: &Case) {
    let q = super::stream::Queue::new();
    q.call(super::stream::escalated("call_x5", "/bin/echo x5"));
    let (s, home, mut w) = begin(case, q.script(), "", "");
    let l = w.launch(case, &home, 1, None, None);
    w.start(&l, vec![workriver_sidecar::testing::prompt("prompt:x5", 1, "go")]);
    w.up();
    let seq = match w.needs("the card", STEP, |f| matches!(f, ToDaemon::PendingAdded(a) if a.pending.kind == "denied")) {
        ToDaemon::PendingAdded(a) => a.pending.request,
        _ => unreachable!(),
    };
    w.until(STEP, |f| f.iter().any(|x| matches!(x, ToDaemon::TurnEnded { .. })) && f.iter().rev().take(2).any(idle));
    let answer = workriver_sidecar::testing::answer("answer:x5", 1, seq, "approve_retry");
    w.give(vec![answer.clone()]);
    w.d.close();
    let hellos = |f: &[ToDaemon]| f.iter().filter(|x| matches!(x, ToDaemon::Hello(_))).count();
    w.until(STEP, |f| hellos(f) >= 2);
    w.give(vec![answer]);
    w.d.send(&FromDaemon::Events { after: 0 });
    w.until(STEP, |f| result(f, "answer:x5").is_some());
    let before = s.calls().len();
    w.give(vec![workriver_sidecar::testing::prompt("prompt:x5b", 2, "next")]);
    w.until(STEP, |f| result(f, "prompt:x5b").is_some() && f.iter().filter(|x| matches!(x, ToDaemon::TurnEnded { .. })).count() >= 2);
    let calls = s.calls();
    let rows = w.rows();
    w.close(1);
    case.point(judge_x5(&w.d.frames(), calls.get(before), &rows));
}

pub fn judge_x5(f: &[ToDaemon], next: Option<&Value>, rows: &[Row]) -> super::point::Point {
    use super::point::{Point, Seen as S};
    let consents = next.map(|b| super::stream::Call { n: 0, body: b.clone() }.texts("developer").iter().filter(|d| d.contains("Approved action")).count());
    let replies = raws(rows).iter().filter(|r| r.get("method").is_none() && r.get("result") == Some(&json!({}))).count();
    Point::new("X5 an answer given twice, across a reconnection: one call, one consent")
        .trigger("the next prompt reached the model", S::is(Some(next.is_some()), ""))
        .part("the answer effect", S::eq(result(f, "answer:x5"), EntryResult::Effect))
        .part("one consent", S::eq(consents, 1))
        .part("one reply {} of Codex", S::eq(Some(replies), 1))
}

// ---- X6 ---------------------------------------------------------------------------------

/// X6, Real, the whole sidecar (M12's given): every request to the model answered 429. A
/// message; the endpoint drops the connection after the turn's end; one look at the real
/// minute (no knob is built for the test). The harness is started through `tee`, which keeps
/// every line the sidecar writes to it, so the look is seen as the sidecar sent it: its
/// method and its id. Expected at the endpoint: the entry begun, then to do; `unusable`
/// `quota` before `turn_ended`; `hello.unusable` `quota` after the drop. One
/// `account/rateLimits/read`, written no sooner than the minute after the note, and refused
/// by Codex (an error reply of its id) for want of an account: no `usable`, no second turn.
/// Red: the message ended at the failed turn; a prompt written while the read does not say
/// yes; another call's refusal taken for the look; a look before its minute.
pub fn x6_cannot_be_used_end_to_end(case: &Case) {
    let script: super::stream::Script = Box::new(|_c: &super::stream::Call| super::stream::Reply::Status(429, json!({"error": {"type": "usage_limit_reached", "message": "scripted quota", "resets_at": 1900000000, "plan_type": "plus"}})));
    let (_s, home, mut w) = begin(case, script, "", "");
    let mut l = w.launch(case, &home, 1, None, None);
    let written = home.root.join("to-codex.jsonl");
    l.harness_path = teed(&home, &case.binary, &written);
    w.start(&l, vec![workriver_sidecar::testing::prompt("prompt:x6", 1, "go")]);
    w.up();
    // The note: no later than when the endpoint is seen to have it.
    let noted = w.until(STEP, |f| at(f, |x| matches!(x, ToDaemon::Unusable { reason, .. } if reason == "quota")).is_some())
        .then(SystemTime::now);
    let end = Instant::now() + Duration::from_secs(90);
    w.until(STEP, |f| at(f, |x| matches!(x, ToDaemon::TurnEnded { .. })).is_some() && f.iter().any(|x| matches!(x, ToDaemon::Entry(e) if e.id == "prompt:x6" && e.state == EntryState::Todo)));
    w.d.close();
    w.until(STEP, |f| f.iter().filter(|x| matches!(x, ToDaemon::Hello(_))).count() >= 2);
    w.give(vec![]);
    w.d.send(&FromDaemon::Events { after: 0 });
    // Wait for the look's own reply. The tee records when it forwards the line.
    while Instant::now() < end {
        let calls = lines(&written);
        let id = calls.iter().find(|(_, c)| c["method"] == LOOK).map(|(_, c)| c["id"].clone());
        if id.is_some_and(|id| raws(&w.rows()).iter().any(|r| r.get("method").is_none() && r.get("id") == Some(&id))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_secs(2));
    let rows = w.rows();
    let calls = lines(&written);
    w.close(1);
    let looked = calls.iter().find(|(_, c)| c["method"] == LOOK)
        .and_then(|(at, _)| noted.map(|note| at.duration_since(note).unwrap_or_default()));
    let frames = calls.into_iter().map(|(_, c)| c).collect::<Vec<_>>();
    case.point(judge_x6(&w.d.frames(), &rows, &frames, looked));
}

/// The read that says whether Codex can be used again (8.2).
const LOOK: &str = "account/rateLimits/read";

/// The earliest a look may be written after the note was seen: the core's minute, less the
/// slack of the poll that saw the note and of scheduling.
const MINUTE_SEEN: Duration = Duration::from_secs(58);

/// A script in the home that starts `binary` with its arguments, its input passed through
/// `tee` into `written`: every line the sidecar writes to the harness, as written.
fn teed(home: &Home, binary: &Path, written: &Path) -> PathBuf {
    let q = |p: &Path| format!("'{}'", p.to_str().unwrap().replace('\'', "'\\''"));
    let script = home.root.join("teed-codex.sh");
    std::fs::write(&script, format!("#!/bin/sh\n{} --timestamp-tee {} | exec {} \"$@\"\n", q(&std::env::current_exe().unwrap()), q(written), q(binary))).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// Pass JSON lines through unchanged and record each with its forwarding time.
pub fn timestamp_tee(path: &Path) -> std::io::Result<()> {
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    let mut output = std::io::stdout().lock();
    let mut input = std::io::stdin().lock();
    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line)? != 0 {
        let micros = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_micros();
        output.write_all(&line)?;
        output.flush()?;
        write!(log, "{micros}\t")?;
        log.write_all(&line)?;
        line.clear();
    }
    Ok(())
}

/// Each complete forwarded line and the time recorded by the forwarding process.
fn lines(path: &Path) -> Vec<(SystemTime, Value)> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => panic!("cannot read tee log: {e}"),
    };
    bytes.split_inclusive(|b| *b == b'\n').filter(|line| line.ends_with(b"\n")).map(|line| {
        let (micros, json) = std::str::from_utf8(line).unwrap().split_once('\t').unwrap();
        (UNIX_EPOCH + Duration::from_micros(micros.parse().unwrap()), serde_json::from_str(json).unwrap())
    }).collect()
}

/// `calls`: every line the sidecar wrote to the harness; `looked`: how long after the note was
/// seen the tee forwarded the look.
pub fn judge_x6(f: &[ToDaemon], rows: &[Row], calls: &[Value], looked: Option<Duration>) -> super::point::Point {
    use super::point::{Point, Seen as S};
    let begun = at(f, |x| matches!(x, ToDaemon::Entry(e) if e.id == "prompt:x6" && e.state == EntryState::Begun));
    let todo = begun.and_then(|b| f[b..].iter().position(|x| matches!(x, ToDaemon::Entry(e) if e.id == "prompt:x6" && e.state == EntryState::Todo)).map(|i| b + i));
    let unusable = at(f, |x| matches!(x, ToDaemon::Unusable { reason, .. } if reason == "quota"));
    let ended = at(f, |x| matches!(x, ToDaemon::TurnEnded { .. }));
    let hello = f.iter().filter_map(|x| match x {
        ToDaemon::Hello(h) => Some(h.unusable.clone()),
        _ => None,
    }).nth(1);
    let looks: Vec<&Value> = calls.iter().filter(|c| c["method"] == LOOK).collect();
    let reply = looks.first().and_then(|c| raws(rows).into_iter().find(|r| r.get("method").is_none() && r.get("id") == Some(&c["id"])));
    let turns = raws(rows).iter().filter(|r| r.get("method").and_then(Value::as_str) == Some("turn/started")).count();
    Point::new("X6 cannot be used, end to end: to do again, unusable before turn_ended, hello says it, a refused look starts nothing")
        .trigger("the look written", S::is(Some(!looks.is_empty()), format!("{} calls written", calls.len())))
        .part("begun, then to do", S::is(Some(begun.is_some() && begun < todo), format!("{begun:?} {todo:?}")))
        .part("unusable quota before turn_ended", S::is(Some(unusable.is_some() && unusable < ended), format!("{unusable:?} {ended:?}")))
        .part("hello.unusable after the drop", S::is(hello.as_ref().map(|u| u.as_deref() == Some("quota")), format!("{hello:?}")))
        .part("one look", S::eq(Some(looks.len()), 1))
        .part("the look's own reply, an error", S::is(reply.as_ref().map(|r| r.get("error").is_some()), format!("{reply:?}")))
        .part("the look not before its minute", S::is(looked.map(|d| d >= MINUTE_SEEN), format!("{looked:?} after the note was seen")))
        .part("no usable, no second turn", S::is(Some(!f.iter().any(|x| matches!(x, ToDaemon::Usable { .. })) && turns == 1), format!("{turns} turns")))
        .part("the entry still to do", S::is(Some(result(f, "prompt:x6").is_none()), ""))
}

// ---- the counter rows -------------------------------------------------------------------

/// A frame to the daemon, from its wire form.
fn td(method: &str, params: Value) -> ToDaemon {
    serde_json::from_value(json!({"method": method, "params": params})).unwrap_or_else(|e| panic!("a counter frame {method}: {e}"))
}

fn entry(id: &str, state: Value) -> ToDaemon {
    let mut p = json!({"id": id, "generation": 1, "turn": 1});
    p.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
    td("entry", p)
}

fn effect(id: &str) -> ToDaemon {
    entry(id, json!({"state": "ended", "result": "effect"}))
}

fn turn_ended(how: &str) -> ToDaemon {
    td("turn_ended", json!({"seq": 1, "turn": 1, "how": how}))
}

fn state(s: &str) -> ToDaemon {
    td("state", json!({"seq": 1, "state": s, "turn": 1}))
}

fn row(seq: u64, generation: u32, kind: &str, body: Value, raw: Option<Value>) -> Row {
    Row { seq, generation, turn: 1, kind: kind.into(), at: "t".into(), body, raw: raw.map(|r| r.to_string().into_bytes()) }
}

/// A request to the model whose input is `messages`, `(role, text)`.
fn body(messages: &[(&str, &str)]) -> Value {
    json!({"input": messages.iter().map(|(r, t)| json!({"type": "message", "role": r, "content": [{"type": "input_text", "text": t}]})).collect::<Vec<_>>()})
}

pub fn counters() -> Vec<crate::Counter> {
    use super::Verdict::NotFound;
    let mut out = Vec::new();
    let mut add = |case: &'static str, point: &str, what: &str, base: super::Verdict, changed: super::Verdict| out.push(crate::row(case, point, what, base, changed, NotFound));

    // X1.
    let n = "X1 a message on the whole sidecar: effect, turn_ended, idle; the tool has the agent's token and the sidecar's PATH";
    let tail = "/sidecar:/usr/bin:/bin";
    let x1 = |frames: Vec<ToDaemon>, out: &str| judge_x1(&Seen { frames, rows: vec![row(5, 1, "tool", json!({"item": "call_x1", "phase": "completed", "output": out}), None)], calls: vec![] }, tail).verdict();
    let good = format!("WORKRIVER_TOKEN={AGENT}\nPATH=/codex:{tail}\n");
    let order = || vec![effect("prompt:x1"), turn_ended("finished"), state("idle")];
    let base = x1(order(), &good);
    add("x1", n, "the token lost", base, x1(order(), &format!("WORKRIVER_TOKEN=\nPATH=/codex:{tail}\n")));
    add("x1", n, "the launch's PATH alone", base, x1(order(), &format!("WORKRIVER_TOKEN={AGENT}\nPATH=/usr/bin:/bin\n")));
    add("x1", n, "idle never after the turn's end", base, x1(vec![effect("prompt:x1"), state("idle"), turn_ended("finished")], &good));

    // X2.
    let n = "X2 a stop mid-turn: effect at its write, the turn's end Codex's interrupted";
    let base = judge_x2_stop(&[effect("stop:x2"), turn_ended("interrupted")]).verdict();
    add("x2", n, "the turn finished", base, judge_x2_stop(&[effect("stop:x2"), turn_ended("finished")]).verdict());
    add("x2", n, "the stop not done", base, judge_x2_stop(&[entry("stop:x2", json!({"state": "ended", "result": "not_done", "reason": "turn_ended"})), turn_ended("interrupted")]).verdict());
    let n = "X2 a close mid-turn with a command running: its shell ended and listed so";
    let closed = |list: &str| td("closed", json!({"seq": 1, "outcome": {"ended": if list == "ended" { json!([{"pid": 5, "start": "1", "marker": ""}]) } else { json!([]) }, "alive": [], "unverifiable": if list == "ended" { json!([]) } else { json!([{"pid": 5, "start": "1", "marker": "", "why": "x"}]) }}}));
    let base = judge_x2_close(&[closed("ended")], 5, false).verdict();
    add("x2", n, "the shell unverifiable", base, judge_x2_close(&[closed("unverifiable")], 5, false).verdict());
    add("x2", n, "the shell alive", base, judge_x2_close(&[closed("ended")], 5, true).verdict());

    // X3.
    let n = "X3 a killed sidecar's session resumed: the old question not asked again, the new guide in one user message, the five";
    let mut l2 = workriver_sidecar::testing::launch(2, Path::new("/codex"), "ws://x", Path::new("/w"));
    l2.marker = "a7/2/0".into();
    l2.path = "/usr/bin:/bin".into();
    let five = format!("WORKRIVER_TOKEN={AGENT}\nWORKRIVER_AGENT=a7/2/0\nWORKRIVER_HOME=/w\nWORKRIVER_PORT=1\nPATH=/codex:/s:/usr/bin:/bin\n");
    let g = guide("B").text;
    let history = |messages: &[(&str, &str)]| {
        let mut first = body(&[("user", "go")]);
        let input = first["input"].as_array_mut().unwrap();
        input.push(crate::question_call("call_q", crate::shade_question()));
        input.push(json!({"type": "function_call_output", "call_id": "call_q", "output": "aborted"}));
        input.extend(body(messages)["input"].as_array().unwrap().iter().cloned());
        first
    };
    let x3 = |resumed: bool, request: bool, first: &Value, next: &str, out: &str| {
        let mut rows = vec![row(2, 2, "launch", json!({"resumed": resumed, "session": "s1"}), None), row(5, 2, "tool", json!({"item": "call_x3", "phase": "completed", "output": out}), None)];
        if request {
            rows.push(row(6, 2, "request", json!({}), None));
        }
        judge_x3(&rows, "s1", std::slice::from_ref(first), &[body(&[("user", next)])], &l2).verdict()
    };
    let joined = format!("{g}\n\nnext");
    let first = history(&[("user", &joined)]);
    let base = x3(true, false, &first, "again", &five);
    let mut missing = first.clone();
    missing["input"].as_array_mut().unwrap().retain(|i| i["type"] != "function_call_output");
    add("x3", n, "the old question has no output in the resumed history", base, x3(true, false, &missing, "again", &five));
    add("x3", n, "a new session", base, x3(false, false, &first, "again", &five));
    add("x3", n, "the question asked again", base, x3(true, true, &first, "again", &five));
    add("x3", n, "the guide a message of its own", base, x3(true, false, &history(&[("user", &g), ("user", "next")]), "again", &five));
    add("x3", n, "the guide given again", base, x3(true, false, &first, &format!("{g}\n\nagain"), &five));
    add("x3", n, "the five lost at the resume", base, x3(true, false, &first, "again", &five.replace(AGENT, "")));

    // X4.
    let n = "X4 a card nobody answers: open while the turn goes on, never blocked, withdrawn at its minute";
    let added = || td("pending_added", json!({"seq": 3, "request": 3, "turn": 1, "kind": "denied", "summary": "x", "options": [{"id": "approve_retry"}]}));
    let settled = |how: &str| td("pending_settled", json!({"seq": 9, "request": 3, "how": how}));
    let minute = Duration::from_secs(60);
    let base = judge_x4(&[added(), turn_ended("finished"), settled("withdrawn")], minute).verdict();
    add("x4", n, "blocked", base, judge_x4(&[added(), state("blocked"), turn_ended("finished"), settled("withdrawn")], minute).verdict());
    add("x4", n, "settled before its minute", base, judge_x4(&[added(), turn_ended("finished"), settled("withdrawn")], Duration::from_secs(5)).verdict());
    add("x4", n, "settled otherwise", base, judge_x4(&[added(), turn_ended("finished"), settled("gone")], minute).verdict());

    // X5.
    let n = "X5 an answer given twice, across a reconnection: one call, one consent";
    let consent = "Approved action: /bin/echo x5";
    let reply = || row(4, 1, "settled", json!({}), Some(json!({"id": 5, "result": {}})));
    let base = judge_x5(&[effect("answer:x5")], Some(&body(&[("developer", consent)])), &[reply()]).verdict();
    add("x5", n, "two consents", base, judge_x5(&[effect("answer:x5")], Some(&body(&[("developer", consent), ("developer", consent)])), &[reply()]).verdict());
    add("x5", n, "two calls", base, judge_x5(&[effect("answer:x5")], Some(&body(&[("developer", consent)])), &[reply(), reply()]).verdict());

    // X6.
    let n = "X6 cannot be used, end to end: to do again, unusable before turn_ended, hello says it, a refused look starts nothing";
    let hello = |unusable: Option<&str>| {
        let mut h = json!({"protocol": 1, "agent": "a7", "generation": 1, "harness": "codex", "turn": 0, "head": 0});
        if let Some(u) = unusable {
            h["unusable"] = json!(u);
        }
        td("hello", h)
    };
    let todo = || entry("prompt:x6", json!({"state": "todo"}));
    let frames = |second: Option<&str>, swap: bool| {
        let (a, b) = (td("unusable", json!({"seq": 7, "reason": "quota"})), turn_ended("finished"));
        let mid = if swap { vec![b, a] } else { vec![a, b] };
        let mut f = vec![hello(None), todo(), entry("prompt:x6", json!({"state": "begun"}))];
        f.extend(mid);
        f.extend([todo(), hello(second)]);
        f
    };
    let rows = |refused: &[u64], turns: usize| {
        let mut r: Vec<Row> = (0..turns).map(|k| row(2 + k as u64, 1, "frame", json!({}), Some(json!({"method": "turn/started"})))).collect();
        r.extend(refused.iter().map(|id| row(20 + id, 1, "frame", json!({}), Some(json!({"id": id, "error": {"message": "no account"}})))));
        r
    };
    let calls = |ids: &[(u64, &str)]| ids.iter().map(|(id, m)| json!({"id": id, "method": m, "params": {}})).collect::<Vec<_>>();
    let minute = Some(Duration::from_secs(60));
    let look = calls(&[(1, "initialize"), (9, LOOK)]);
    let base = judge_x6(&frames(Some("quota"), false), &rows(&[9], 1), &look, minute).verdict();
    add("x6", n, "hello without the note", base, judge_x6(&frames(None, false), &rows(&[9], 1), &look, minute).verdict());
    add("x6", n, "turn_ended before unusable", base, judge_x6(&frames(Some("quota"), true), &rows(&[9], 1), &look, minute).verdict());
    add("x6", n, "a second turn", base, judge_x6(&frames(Some("quota"), false), &rows(&[9], 2), &look, minute).verdict());
    add("x6", n, "two looks", base, judge_x6(&frames(Some("quota"), false), &rows(&[9], 1), &calls(&[(1, "initialize"), (9, LOOK), (10, LOOK)]), minute).verdict());
    let mut answered = rows(&[1], 1);
    answered.push(row(40, 1, "frame", json!({}), Some(json!({"id": 9, "result": {"rateLimits": {}}}))));
    add("x6", n, "another call refused, the look answered", base, judge_x6(&frames(Some("quota"), false), &answered, &look, minute).verdict());
    add("x6", n, "the look before its minute", base, judge_x6(&frames(Some("quota"), false), &rows(&[9], 1), &look, Some(Duration::from_secs(1))).verdict());
    let mut ended = frames(Some("quota"), false);
    ended.push(entry("prompt:x6", json!({"state": "ended", "result": "not_done", "reason": "turn_ended"})));
    add("x6", n, "the message ended", base, judge_x6(&ended, &rows(&[9], 1), &look, minute).verdict());
    out
}
