//! The loop around the core: the process `workriver host --dir <dir>` runs (sidecar.md 2.3
//! to 2.8). One thread takes the next of a frame from the daemon, a line from the harness, a
//! timer, the harness's end, a signal, and hands it to the core as one input; then it
//! performs what the core returns, in order. Threads only read pipes and wait for the
//! harness's exit; the WebSocket's reader and writer are tasks of the same thread.
//!
//! A fail point named in the environment ([`FAIL`]) kills this process (SIGKILL) at one
//! step of a prompt's record (4.2), so the order of the steps can be tested with
//! the real process killed. **Only where the tests' controls are built** (the `testing`
//! feature): a product build reads no such variable ([`fail_point`]).

pub mod ending;
mod harness;
pub mod input;
pub mod lock;
pub mod tied;

pub(crate) use harness::LINE;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use crate::adapter::{Adapter, Environment};
use crate::backoff::Backoff;
use crate::core::{Core, Effect, Input, Retry, Timer};
use crate::file::{EntryKind, EntryWrite, Tx, Writer};
use crate::launch::{AGENT_TOKEN, Launch, SIDECAR_TOKEN};
use crate::protocol::FromDaemon;

/// Exit status: the instance lock was not taken (2.3).
pub const EXIT_LOCKED: i32 = 75;
/// Exit status: `launch.json` or the directory cannot be read.
pub const EXIT_LAUNCH: i32 = 78;
/// Exit status: the output file cannot be opened or written.
pub const EXIT_FILE: i32 = 74;
/// Exit status: the file records a close entry of this sidecar's own generation: a second
/// sidecar of a generation that is over (section 1, rule 1). Nothing was started or written.
pub const EXIT_SECOND: i32 = 76;

/// The fail point's variable: `before:todo`, `after:todo`, `after:begun`, `after:write`,
/// `before:ended`, `after:ended`, each for the entry of the first message the sidecar is
/// given; `after:begun:N` selects the Nth prompt made in this start instead.
/// Or `pause:close`, which holds the loop right after the first commit that begins a
/// close entry, until a file `resume` is in the instance directory (at most 60 s), so a test can see
/// what reaches the harness in that moment; or `early:drained`, with which the connection's
/// writer, before it sends the frame of `closed`, acknowledges what it sent before it (an
/// older count, as a writer whose queue emptied a moment earlier would) and sends that frame
/// 1.6 s later; or `start:output`, `start:errors`, `start:exit`: that helper thread of the
/// harness's start fails (harness::start); or `files`: while a file `freeze-<generation>` is
/// in the instance directory the loop holds, so the sidecar reads,
/// writes and answers nothing and keeps its lock: one that hangs, without a signal; and while
/// a file `unrecorded-<generation>` is there, the sidecar is killed between its harness's start
/// and the record that names it (harness::start).
pub const FAIL: &str = "WORKRIVER_SIDECAR_FAIL";

/// The fail point this process was started with, the one read of [`FAIL`]: only with the
/// `testing` feature; a product build has none.
fn fail_point() -> Option<String> {
    #[cfg(feature = "testing")]
    return std::env::var(FAIL).ok();
    #[cfg(not(feature = "testing"))]
    None
}

/// One frame: at most this (3.1).
pub const FRAME: usize = 64 * 1024 * 1024;
/// Ping, by both sides (3.1).
pub const PING: Duration = Duration::from_secs(15);
/// Nothing received for this long: the side closes the connection (3.1).
pub const SILENCE: Duration = Duration::from_secs(45);
/// Reconnect: 250 ms doubling to 5 s (3.1, [`Backoff`]); a refused or ended one every 60 s (2.5). The
/// doubling starts again from the first only after a connection that lived longer than the
/// longest wait: one hung up at its `hello`, every time, is retried at most every 5 s.
pub const RECONNECT_FIRST: Duration = Duration::from_millis(250);
pub const RECONNECT_MOST: Duration = Duration::from_secs(5);
pub const RECONNECT_SLOW: Duration = Duration::from_secs(60);
pub use ending::{CLOSE_ALL, CLOSE_KILL, CLOSE_TERM};
use ending::Ending;

/// What the threads and tasks hand to the loop.
pub(crate) enum Ev {
    LeaderExited(String),
    /// A write to the harness's input failed.
    InputFailed(String),
    /// A write that names this entry went into the harness's input whole.
    Written(String),
    Ws(u64, Ws),
}

pub(crate) enum Ws {
    Up(UnboundedSender<Message>),
    Frame(FromDaemon),
    /// The writer has sent everything handed to it: this many frames on this connection.
    Drained(u64),
    Down,
    Unauthorized,
}

/// Makes the adapter of a launch's harness, given the environment the host built for it
/// (14.1.3): the one value the harness is started with.
pub type Make<'a> = &'a dyn Fn(&Launch, &Environment) -> Result<Box<dyn Adapter>, String>;

/// The launch as the file lets it resume: a session created here with no record of
/// the harness taking input gives way to a new one (5.1). The
/// core and the adapter are made from what this returns, so "up" says `resumed: false`.
pub fn resumable(launch: Launch, loaded: &crate::file::Loaded) -> Launch {
    if loaded.fresh { Launch { resume: None, ..launch } } else { launch }
}

/// Runs the sidecar of the instance directory `dir` and returns its exit status. `lock_fd`:
/// the descriptor of the instance lock it was born holding (`--lock-fd`, 2.2); none when it
/// was started by hand, and then it opens the lock itself.
pub fn run(dir: &Path, lock_fd: Option<std::os::fd::RawFd>, make: Make) -> i32 {
    let log = |s: &str| eprintln!("sidecar {}: {s}", dir.display());
    // Its children kept waitable until it reaps them, before it starts anything (A3): a
    // harness the system reaped by itself could have its number taken before a signal.
    if let Err(e) = crate::process::keep_children() {
        log(&format!("{e}: nothing is started"));
        return EXIT_LAUNCH;
    }
    // The lock before anything else, once (2.3).
    let lock = match lock_fd.map_or_else(|| lock::try_once(dir), |fd| lock::adopt(dir, fd)) {
        Ok(l) => l,
        Err(lock::Refused::Held) => {
            log("the instance lock is held by another process");
            return EXIT_LOCKED;
        }
        Err(lock::Refused::NotTheLock(e)) => {
            log(&e);
            return EXIT_LOCKED;
        }
        Err(lock::Refused::Directory(e)) => {
            log(&e);
            return EXIT_LAUNCH;
        }
    };
    let launch = match Launch::read(dir) {
        Ok(l) => l,
        Err(e) => {
            log(&e);
            return EXIT_LAUNCH;
        }
    };
    // Who holds the lock, written into its file (2.3, item 2): the one record by which
    // anything else may call a process the sidecar of this agent (6.0, A1).
    if let Err(e) = lock::Holder::me(Some(launch.generation)).and_then(|h| h.write(lock.file(), &dir.join("lock"))) {
        log(&format!("who holds the lock cannot be written into it: {e}"));
        return EXIT_LAUNCH;
    }
    let sidecar_token = std::env::var(SIDECAR_TOKEN).unwrap_or_default();
    let agent_token = std::env::var(AGENT_TOKEN).unwrap_or_default();
    // SAFETY: no other thread runs yet; nothing reads the environment concurrently.
    unsafe {
        std::env::remove_var(SIDECAR_TOKEN);
        std::env::remove_var(AGENT_TOKEN);
    }
    let (writer, loaded) = match Writer::resuming(&dir.join("output.sqlite"), launch.generation, launch.resume.as_deref()) {
        Ok(w) => w,
        Err(e) => {
            // A file it cannot open for writing: there is no row to report `stopped` with.
            log(&e.to_string());
            return EXIT_FILE;
        }
    };
    let launch = resumable(launch, &loaded);
    // "One sidecar process per start of an agent, and never a second. [...] A new start
    // replaces a dead sidecar and tries to resume the session unless it is fresh (5.1)."
    // (Section 1, rule 1.) A sidecar of this generation already read any close of it in the
    // file, so the generation is over. This one starts no harness, connects to no daemon and
    // writes nothing; the daemon finds the generation dead and goes on as for any dead one.
    if crate::core::a_close_of(&loaded.entries, launch.generation) {
        log(&format!("the file records a close of generation {}: a second sidecar of it starts nothing", launch.generation));
        return EXIT_SECOND;
    }
    // The harness's environment, built once (rule C): the harness is started with it and the
    // adapter is made with it; nobody else builds it.
    let environment = harness::environment(&launch, &agent_token);
    drop(agent_token);
    let adapter = match make(&launch, &environment) {
        Ok(a) => a,
        Err(e) => {
            log(&e);
            return EXIT_LAUNCH;
        }
    };
    let core = Core::new(launch.clone(), adapter, loaded);
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            log(&format!("cannot start the loop: {e}"));
            return EXIT_LAUNCH;
        }
    };
    let (tx, rx) = unbounded_channel();
    let host = Host {
        dir: dir.to_path_buf(),
        launch,
        core,
        writer,
        sidecar_token,
        environment,
        fail: fail_point(),
        #[cfg(feature = "testing")]
        prompts: 0,
        target: None,
        closes: Vec::new(),
        tx,
        rx,
        conn: 0,
        ws: None,
        retry: Backoff::new(RECONNECT_FIRST, RECONNECT_MOST),
        up_at: None,
        reconnect_at: Some(Instant::now()),
        timers: Vec::new(),
        harness: None,
        leader: None,
        ending: None,
        set: None,
        inputs: VecDeque::new(),
        began: std::time::Instant::now(),
        shutdown_by: None,
        exit: None,
    };
    let status = rt.block_on(host.run());
    // A test's hold before the exit, the lock still held (sidecar.md 14.1.2, V10): a sidecar
    // that said `stopped` and has not exited. Only where the test's fail points are on.
    if fail_point().is_some() {
        while dir.join("hold-exit").try_exists().unwrap() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    drop(lock);
    status
}

struct Host {
    dir: PathBuf,
    launch: Launch,
    core: Core,
    writer: Writer,
    sidecar_token: String,
    environment: Environment,
    fail: Option<String>,
    #[cfg(feature = "testing")]
    prompts: usize,
    /// The prompt entry selected for the fail point.
    target: Option<String>,
    /// The close entries made: `pause:close` holds after the first commit that begins one.
    closes: Vec<String>,
    tx: UnboundedSender<Ev>,
    rx: UnboundedReceiver<Ev>,
    /// The present connection's number; events of an earlier one are dropped.
    conn: u64,
    ws: Option<UnboundedSender<Message>>,
    retry: Backoff,
    /// When the present connection came up.
    up_at: Option<Instant>,
    reconnect_at: Option<Instant>,
    timers: Vec<(Instant, Timer)>,
    harness: Option<harness::Harness>,
    /// The hold of this start's harness, from its start to the sidecar's exit, kept when the
    /// harness is let go (reaped, lost, or a start that failed): **whether it is known gone is
    /// this hold's state alone** ([`crate::process::ChildHold::known_gone`]); none when no
    /// harness was started.
    leader: Option<crate::process::ChildHold>,
    ending: Option<Ending>,
    /// What the end under way signals (6.1 step 3; 2.8): one process a signal.
    set: Option<crate::process::set::Set>,
    inputs: VecDeque<Input>,
    /// When the input being handled was taken: a close's forced end counts from it, so the
    /// commits before the end are within it (6.1).
    began: std::time::Instant,
    /// The one deadline of the forced end (6.1, 2.8): set when the sidecar first enters its
    /// shutdown (the fence, the harness's end, its leader's exit, or an exit that waits), and
    /// what every later wait of the shutdown is held to, the replay's and the connection's
    /// close included.
    shutdown_by: Option<Instant>,
    exit: Option<i32>,
}

fn now_text() -> String {
    humantime::format_rfc3339_millis(std::time::SystemTime::now()).to_string()
}

impl Host {
    async fn run(mut self) -> i32 {
        use tokio::signal::unix::{SignalKind, signal};
        let (mut term, mut int, mut hup) = match (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup())) {
            (Ok(a), Ok(b), Ok(c)) => (a, b, c),
            _ => {
                self.log("cannot listen for signals");
                return EXIT_LAUNCH;
            }
        };
        loop {
            while let Some(input) = self.inputs.pop_front() {
                self.feed(input);
                if self.exit.is_some() {
                    break;
                }
            }
            if let Some(status) = self.exit {
                self.flush().await;
                return status;
            }
            let files = self.fail.as_deref() == Some("files");
            if files {
                self.frozen();
            }
            let next = self.timers.iter().map(|(t, _)| *t).chain(self.reconnect_at).chain(self.ending.as_ref().map(|e| Instant::from_std(e.next_due()))).min();
            let sleep = tokio::time::sleep_until(next.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600)));
            let look = tokio::time::sleep(Duration::from_millis(20));
            tokio::select! {
                Some(line) = async { self.harness.as_mut()?.output.recv().await } => self.inputs.push_back(line),
                ev = self.rx.recv() => if let Some(ev) = ev { self.event(ev) },
                _ = sleep => self.due(),
                // The fail point `files` looks for its file this often.
                _ = look, if files => {}
                _ = term.recv() => self.inputs.push_back(Input::Signal),
                _ = int.recv() => self.inputs.push_back(Input::Signal),
                _ = hup.recv() => self.inputs.push_back(Input::Signal),
            }
        }
    }

    fn log(&self, s: &str) {
        eprintln!("sidecar {}/{}: {s}", self.launch.agent, self.launch.generation);
    }

    /// The fail point `files`: the loop, and with it the connection's tasks on this thread,
    /// holds while `freeze-<generation>` is in the instance directory.
    fn frozen(&self) {
        let file = self.dir.join(format!("freeze-{}", self.launch.generation));
        while file.try_exists().unwrap() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn event(&mut self, ev: Ev) {
        match ev {
            Ev::LeaderExited(status) => {
                // The harness died (2.8) or a close's end reached it. With no end under way it
                // died by itself: the members of its group, taken now while the leader is held
                // unreaped, are ended, each by a signal of its own.
                let now = std::time::Instant::now();
                let by = self.shutdown_by.get_or_insert(Instant::from_std(now + CLOSE_ALL)).into_std();
                if self.ending.is_none() {
                    let leader = self.harness.as_ref().map(|h| (h.hold.clone(), h.start));
                    let daemon = tied::reader(None, &self.launch, by);
                    let table = tied::table(&self.launch, &self.dir, by);
                    self.set = Some(tied::snapshot(&*table, tied::look(&self.launch, daemon, leader, tied::Moment::Died, by), None));
                    self.ending = Some(Ending::new(now, Duration::ZERO).within(by));
                }
                if let Some(e) = &mut self.ending {
                    e.leader_exited(status);
                }
            }
            Ev::InputFailed(e) => {
                self.log(&e);
                self.inputs.push_back(Input::InputBroken { reason: e });
            }
            Ev::Written(entry) => self.inputs.push_back(Input::Written { entry }),
            Ev::Ws(conn, ws) if conn == self.conn => match ws {
                Ws::Up(out) => {
                    self.ws = Some(out);
                    self.up_at = Some(Instant::now());
                    self.inputs.push_back(Input::Connected);
                }
                Ws::Frame(f) => self.inputs.push_back(Input::Frame(f)),
                Ws::Drained(taken) => self.inputs.push_back(Input::Drained { taken }),
                Ws::Down => {
                    self.ws = None;
                    self.inputs.push_back(Input::Disconnected);
                }
                Ws::Unauthorized => {
                    self.ws = None;
                    self.inputs.push_back(Input::Unauthorized);
                }
            },
            Ev::Ws(..) => {}
        }
    }

    fn due(&mut self) {
        let now = Instant::now();
        let (due, rest): (Vec<_>, Vec<_>) = self.timers.drain(..).partition(|(t, _)| *t <= now);
        self.timers = rest;
        for (_, t) in due {
            self.inputs.push_back(Input::Timer(t));
        }
        if self.reconnect_at.is_some_and(|t| t <= now) {
            self.reconnect_at = None;
            self.connect();
        }
        if self.ending.as_ref().is_some_and(|e| e.next_due() <= now.into_std()) {
            self.tick_ending(now);
        }
    }

    fn feed(&mut self, input: Input) {
        self.began = std::time::Instant::now();
        let effects = self.core.step(&now_text(), input);
        for e in effects {
            self.perform(e);
            if self.exit.is_some() {
                return;
            }
        }
    }

    fn point(&self, at: &str) {
        if self.fail.as_deref() == Some(at) {
            self.log(&format!("fail point {at}: killed"));
            // SAFETY: signals this very process.
            unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
        }
    }

    /// The fail point a transaction of the target's entry reaches: its last write in it.
    fn step_of(&mut self, tx: &Tx) -> Option<&'static str> {
        for e in &tx.entries {
            if let EntryWrite::Make { id, kind, .. } = e {
                match kind {
                    EntryKind::Prompt => {
                        #[cfg(feature = "testing")]
                        if let Some(n) = self.fail.as_deref().and_then(|f| f.strip_prefix("after:begun:")) {
                            self.prompts += 1;
                            if n.parse() != Ok(self.prompts) {
                                continue;
                            }
                            self.fail = Some("after:begun".into());
                        }
                        if self.target.is_none() {
                            self.target = Some(id.clone());
                        }
                    }
                    EntryKind::Close => self.closes.push(id.clone()),
                    EntryKind::Stop | EntryKind::Answer => {}
                }
            }
        }
        let target = self.target.as_deref()?;
        tx.entries.iter().rev().find_map(|e| match e {
            EntryWrite::Make { id, .. } => (id == target).then_some("todo"),
            EntryWrite::Begin { id, .. } => (id == target).then_some("begun"),
            EntryWrite::End { id, .. } => (id == target).then_some("ended"),
            // No fail point is at a put back or a take back.
            EntryWrite::PutBack { .. } | EntryWrite::Void { .. } => None,
        })
    }

    fn perform(&mut self, e: Effect) {
        match e {
            Effect::Commit(mut tx) => {
                processes_of_tools(&mut tx, self.harness.as_ref().map(|h| h.pid));
                let step = self.step_of(&tx);
                if let Some(s) = step {
                    self.point(&format!("before:{s}"));
                }
                if let Err(e) = self.writer.commit(&tx) {
                    // Nothing after it may be performed: what was to be durable is not.
                    self.log(&format!("a commit failed, the sidecar ends: {e}"));
                    self.exit = Some(EXIT_FILE);
                    return;
                }
                #[cfg(feature = "testing")]
                for row in tx.rows.iter().filter(|r| r.kind == "message") {
                    if let Some(word) = row.body["text"].as_str().filter(|s| s.starts_with("trace") && s.len() == 37) {
                        let dir = self.dir.join("../../measure");
                        if dir.is_dir() {
                            crate::testing::measure_mark(&dir, &format!("source {} {} {word}", self.launch.agent, row.seq));
                        }
                    }
                }
                if let Some(s) = step {
                    self.point(&format!("after:{s}"));
                }
                if self.fail.as_deref() == Some("pause:close") && tx.entries.iter().any(|e| matches!(e, EntryWrite::Begin { id, .. } if self.closes.contains(id))) {
                    let resume = self.dir.join("resume");
                    let until = std::time::Instant::now() + Duration::from_secs(60);
                    while !resume.exists() && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
            }
            Effect::Write { bytes, entry } => {
                let watched = entry.is_some() && entry == self.target && self.fail.as_deref() == Some("after:write");
                let written = match &self.harness {
                    Some(h) => h.write(bytes, entry, watched),
                    None => false,
                };
                if watched {
                    if written {
                        self.point("after:write");
                    } else {
                        self.log("fail point after:write not reached: the write failed");
                    }
                }
            }
            Effect::Send(frame) => {
                if let Some(ws) = &self.ws {
                    let _ = ws.send(Message::text(frame.encode()));
                }
            }
            Effect::SetTimer(t, after) => {
                // From the time the core was given with this input, not from now: the core's
                // instants (a request's limit, 4.5) are that time plus the duration.
                let mut at = Instant::from_std(self.began) + after;
                if t == Timer::Exit {
                    // An exit's wait is part of the shutdown's one deadline, whenever it began.
                    let by = *self.shutdown_by.get_or_insert(Instant::from_std(self.began) + CLOSE_ALL);
                    at = at.min(by);
                }
                self.timers.retain(|(_, x)| *x != t);
                self.timers.push((at, t));
            }
            Effect::StartHarness(command) => match harness::start(&self.dir, &self.launch, &command, &self.environment, self.tx.clone(), self.fail.as_deref()) {
                Ok(h) => {
                    let (pid, start, boot) = (h.pid, h.start, h.boot.clone());
                    self.keep(h);
                    self.inputs.push_back(Input::Spawned { pid, start, pgid: pid, sid: pid, boot });
                }
                Err(f) => {
                    let harness::Failed { reason, group, started } = *f;
                    // The failed start's end is the shutdown's: its deadline is the one every
                    // later wait is held to, the connection's close included (an end whose
                    // harness is not known gone ran to it, so nothing waits after it).
                    self.leader = started.map(|(hold, by)| {
                        self.shutdown_by.get_or_insert(Instant::from_std(by));
                        hold
                    });
                    self.inputs.push_back(Input::SpawnFailed { reason, group, leader_gone: self.leader_known_gone() })
                }
            },
            Effect::Fence => {
                self.shutdown_by.get_or_insert(Instant::from_std(self.began) + CLOSE_ALL);
                // Before the close's row is committed: when it is durable, nothing more can
                // reach the harness (6.1 step 1).
                if let Some(h) = &mut self.harness {
                    h.fence();
                }
            }
            Effect::EndHarness { leave } => {
                // The sidecar's one deadline: the snapshot, the end and its exit all within it.
                let by = self.shutdown_by.get_or_insert(Instant::from_std(self.began) + CLOSE_ALL).into_std();
                // The snapshot first, before the harness's input is closed, with the ties that
                // are certain now (6.1 step 3): the tree only while the leader lives, its
                // session while it is held; once it is reaped, or none was started, the two
                // markers alone. A close while the end of 2.8 runs adds to that end's set.
                let leader_lives = self.ending.as_ref().is_none_or(|e| !e.waited());
                let leader = self.harness.as_ref().map(|h| (h.hold.clone(), h.start));
                // One read of the daemon's identity per end: a close that joins the end under way
                // reads by that end's reader (6.0, A2).
                let daemon = tied::reader(self.set.as_ref(), &self.launch, by);
                let table = tied::table(&self.launch, &self.dir, by);
                // Within the first moments of the close (6.1.1): the harness is asked to exit in
                // its own way however slow the table is.
                let snap = tied::snapshot(&*table, tied::look(&self.launch, daemon, leader, tied::Moment::Close { leader_lives }, by), Some(self.began + ending::FIRST_LOOK));
                match &mut self.set {
                    Some(set) => set.join(snap),
                    None => self.set = Some(snap),
                }
                match &mut self.ending {
                    // What the close added gets moments of its own, from the close, within the
                    // end's deadline, which the join does not move.
                    Some(e) => e.join(self.began),
                    None => self.ending = Some(if self.harness.is_some() { Ending::new(self.began, CLOSE_TERM) } else { Ending::without_leader(self.began) }.within(by)),
                }
                // Step 4: `leave`, the one write after the fence, handed to the harness's input
                // and written by the end's looks (the first is due at once), each after its
                // moment. Step 5's clock is the close's, from when the host had these bytes:
                // `leave` moves no deadline.
                if let Some(h) = self.harness.as_mut() {
                    h.leave(leave);
                }
            }
            Effect::Reconnect(r) => {
                let lived = self.up_at.take().map_or(Duration::ZERO, |t| t.elapsed());
                self.reconnect_at = match r {
                    Retry::Soon => {
                        let wait = self.retry.after(lived);
                        self.log(&format!("connects again in {} ms, and a jitter (the connection lived {} ms)", wait.as_millis(), lived.as_millis()));
                        Some(Instant::now() + wait + jitter(wait))
                    }
                    Retry::Slowly => Some(Instant::now() + RECONNECT_SLOW),
                    Retry::Never => None,
                };
            }
            Effect::Exit(status) => self.exit = Some(status),
            Effect::Log(s) => self.log(&s),
        }
    }

    /// `leave` (6.1 step 4), the one place its bytes are written, the first included: called
    /// by each look at the end right after its moment, so the end's deadline is decided
    /// before every write. Once its leader is gone or a moment of it said signal, no byte of
    /// `leave` is written: what is unwritten is dropped and the harness's input is closed.
    /// Else what the pipe takes now is written, without waiting; the input is closed when it
    /// is written whole or the write fails.
    fn leave_on(&mut self) {
        let over = self.ending.as_ref().is_some_and(|e| e.waited() || e.signalled());
        let Some(h) = self.harness.as_mut() else { return };
        if !h.leaving() {
            return;
        }
        if over {
            return h.close_input();
        }
        h.go_on_leaving();
    }

    /// The end under way: at each moment the set is signalled and then scanned again for what
    /// is new, which is signalled too, one process a signal (TERM, then KILL; [`Ending::act`]);
    /// then the leader is reaped and the outcome is the set's (2.8, 6.1 steps 5 to 7).
    fn tick_ending(&mut self, now: Instant) {
        let Some(e) = self.ending.as_mut() else { return };
        let by = e.deadline();
        // Every read of this end bounded by its one deadline (6.1 step 5).
        let table = tied::table(&self.launch, &self.dir, by);
        let table = &*table;
        let sigs = e.moment(now.into_std());
        // `leave` written, this look's moment decided first (its TERM 1 s after step 4).
        self.leave_on();
        let e = self.ending.as_mut().expect("the end under way");
        let set = self.set.get_or_insert_with(|| tied::snapshot(table, tied::look(&self.launch, tied::reader(None, &self.launch, by), None, tied::Moment::Close { leader_lives: false }, by), None));
        // Decided on what is read after this look's signals, yielding to the next signal.
        let gone = e.act(set, table, &sigs);
        // Finished on the time after this look's work, never the time it began at.
        if let Some(f) = e.finish(std::time::Instant::now(), gone, self.harness.as_ref().is_none_or(harness::Harness::drained)) {
            let group = set.outcome(table);
            let left = e.deadline().saturating_duration_since(std::time::Instant::now());
            let leader_gone = self.leader_known_gone();
            if f.leader.is_some()
                && let Some(h) = self.harness.take()
            {
                h.reap();
            }
            self.ending = None;
            self.set = None;
            let unlisted = !group.incomplete.is_empty();
            self.inputs.push_back(Input::Ended { reason: f.leader.map(|r| format!("the harness {r}")), group, unlisted, left, leader_gone });
        }
    }

    /// The harness started, kept: it and its hold.
    fn keep(&mut self, h: harness::Harness) {
        self.leader = Some(h.hold.clone());
        self.harness = Some(h);
    }

    /// Whether this start's harness is known gone, by its hold alone: none was started, its
    /// exit was seen, or it was reaped. Never by a reason, and never by whether the host still
    /// has the harness (a lost one, or a failed start's, is let go and not gone).
    fn leader_known_gone(&self) -> bool {
        self.leader.as_ref().is_none_or(crate::process::ChildHold::known_gone)
    }

    fn connect(&mut self) {
        self.conn += 1;
        let conn = self.conn;
        let tx = self.tx.clone();
        let url = self.launch.daemon.clone();
        let token = self.sidecar_token.clone();
        let early = self.fail.as_deref() == Some("early:drained");
        let who = format!("sidecar {}/{}", self.launch.agent, self.launch.generation);
        tokio::spawn(async move {
            let ws = async {
                let mut req = url.into_client_request()?;
                req.headers_mut().insert(
                    "authorization",
                    format!("Bearer {token}").parse().map_err(|_| WsError::Url(tokio_tungstenite::tungstenite::error::UrlError::UnableToConnect("the token is not a header value".into())))?,
                );
                let config = WebSocketConfig::default().max_message_size(Some(FRAME)).max_frame_size(Some(FRAME));
                tokio_tungstenite::connect_async_with_config(req, Some(config), false).await
            };
            let stream = match ws.await {
                Ok((s, _)) => s,
                Err(WsError::Http(r)) if r.status() == 401 => {
                    let _ = tx.send(Ev::Ws(conn, Ws::Unauthorized));
                    return;
                }
                Err(_) => {
                    let _ = tx.send(Ev::Ws(conn, Ws::Down));
                    return;
                }
            };
            let (mut sink, mut source) = stream.split();
            let (out, mut outgoing) = unbounded_channel::<Message>();
            let _ = tx.send(Ev::Ws(conn, Ws::Up(out)));
            let drained = tx.clone();
            // Dropped when the writer ends, whatever ends it: the connection is then down.
            let (writer_alive, mut writer_gone) = tokio::sync::oneshot::channel::<()>();
            let writer = tokio::spawn(async move {
                let _alive = writer_alive;
                let mut ping = tokio::time::interval_at(Instant::now() + PING, PING);
                // The frames of the core sent on this connection.
                let mut sent: u64 = 0;
                loop {
                    tokio::select! {
                        m = outgoing.recv() => match m {
                            Some(m) => {
                                if early && matches!(&m, Message::Text(t) if t.contains("\"method\":\"closed\"")) {
                                    let _ = drained.send(Ev::Ws(conn, Ws::Drained(sent)));
                                    tokio::time::sleep(Duration::from_millis(1600)).await;
                                }
                                if sink.send(m).await.is_err() {
                                    return;
                                }
                                sent += 1;
                                // The core hands over at most a window of frames; it hears how
                                // many are sent when the queue is empty, by their count, so a
                                // late word releases only what it names.
                                if outgoing.is_empty() {
                                    let _ = drained.send(Ev::Ws(conn, Ws::Drained(sent)));
                                }
                            }
                            None => { let _ = sink.close().await; return }
                        },
                        _ = ping.tick() => if sink.send(Message::Ping(Default::default())).await.is_err() { return },
                    }
                }
            });
            loop {
                tokio::select! {
                    next = tokio::time::timeout(SILENCE, source.next()) => match next {
                        // A frame that does not decode is a program error (3.2): the connection
                        // ends as a lost one does, and nothing after it is read.
                        Ok(Some(Ok(Message::Text(t)))) => match FromDaemon::decode(&t) {
                            Ok(f) => {
                                let _ = tx.send(Ev::Ws(conn, Ws::Frame(f)));
                            }
                            Err(e) => {
                                // Where, not what: the error's text may quote the frame.
                                eprintln!("{who}: a frame of the data service does not decode ({:?} at column {}): the connection is ended", e.classify(), e.column());
                                break;
                            }
                        },
                        Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) | Err(_) => break,
                        Ok(Some(Ok(_))) => {}
                    },
                    // The writer failed, or ended: nothing more can be sent on it.
                    _ = &mut writer_gone => break,
                }
            }
            writer.abort();
            let _ = tx.send(Ev::Ws(conn, Ws::Down));
        });
    }

    /// Before exiting: the core has seen the writer send every notice up to the head (it
    /// exits on the writer's `Drained`, or at its time). The connection is closed, and its end
    /// is waited for, within a moment.
    async fn flush(&mut self) {
        let Some(ws) = self.ws.take() else { return };
        let _ = ws.send(Message::Close(None));
        drop(ws);
        let conn = self.conn;
        let rx = &mut self.rx;
        // Within a moment, and within the shutdown's deadline.
        let until = self.shutdown_by.map_or(Instant::now() + Duration::from_secs(1), |by| by.min(Instant::now() + Duration::from_secs(1)));
        let _ = tokio::time::timeout_at(until, async {
            while let Some(ev) = rx.recv().await {
                if matches!(ev, Ev::Ws(c, Ws::Down) if c == conn) {
                    return;
                }
            }
        })
        .await;
    }
}

/// Up to a quarter of `d`, from the clock's nanoseconds: enough to spread reconnects.
fn jitter(d: Duration) -> Duration {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.subsec_nanos()).unwrap_or(0) as u64;
    Duration::from_nanos(n % (d.as_nanos() as u64 / 4 + 1))
}

/// A command's process in a `tool` row (4.3, decision 97): the adapter gives `pid`; its
/// start time, its session and its session's leader's start are read here, when the row is
/// written (the core reads none), **and only when that process is then under the harness by
/// the parent walk** (the harness lives, so the walk is certain): a number reused between the
/// frame and the read would otherwise put another process's session into the record. `leader`
/// only when the leader could be read, followed by a second read of the session that gives
/// the same. A row may have `pid` alone.
fn processes_of_tools(tx: &mut Tx, harness: Option<u32>) {
    use crate::process::{System, Table};
    for r in tx.rows.iter_mut().filter(|r| r.kind == "tool") {
        let Some(pid) = r.body.get("pid").and_then(serde_json::Value::as_u64).and_then(|p| u32::try_from(p).ok()) else { continue };
        let Some(harness) = harness else { continue };
        let Some(row) = under(&System, pid, harness) else { continue };
        r.body["start"] = serde_json::json!(row.start);
        r.body["sid"] = serde_json::json!(row.session);
        let leader = match System.row(row.session) {
            Ok(Some(l)) if !l.exited => Some(l.start),
            _ => None,
        };
        // The session read again: the same, so the leader read is that session's.
        let again = matches!(System.row(pid), Ok(Some(x)) if x.start == row.start && x.session == row.session);
        if let (Some(leader), true) = (leader, again) {
            r.body["leader"] = serde_json::json!(leader);
        }
    }
}

/// The row of `pid` when it stands under `harness` by the parent walk of 6.1 step 3: each
/// link taken with its start and read again after its child, the same process still.
pub(crate) fn under(table: &dyn crate::process::Table, pid: u32, harness: u32) -> Option<crate::process::Row> {
    let first = table.row(pid).ok()??;
    if first.exited || !first.mine || pid == harness {
        return None;
    }
    let mut links = vec![first.clone()];
    let mut parent = first.parent;
    for _ in 0..64 {
        if parent == harness {
            // Every link read again after its child: the same process, so the child is its.
            let same = links.iter().all(|l| matches!(table.row(l.pid), Ok(Some(r)) if r.start == l.start && !r.exited && r.parent == l.parent));
            return same.then_some(first);
        }
        if parent <= 1 {
            return None;
        }
        let r = table.row(parent).ok()??;
        parent = r.parent;
        links.push(r);
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::process::Identity;

    /// A host of the instance directory `dir` as `run` makes it, with the fake adapter and no
    /// harness, connection or loop: its events and effects are called by the test.
    fn host(dir: &Path) -> Host {
        let launch: Launch = serde_json::from_value(serde_json::json!({
            "protocol": 1, "agent": "a1", "generation": 1, "role": "worker", "name": "a", "harness": "fake",
            "harness_path": "unused", "dir": dir, "daemon": "ws://127.0.0.1:9/api/sidecar",
            "home": dir, "port": 9, "path": "", "marker": "a1/1/host-test"
        }))
        .unwrap();
        let (writer, loaded) = Writer::open(&dir.join("output.sqlite"), launch.generation).unwrap();
        let core = Core::new(launch.clone(), Box::new(crate::testing::fake::Fake::default()), loaded);
        let (tx, rx) = unbounded_channel();
        Host {
            dir: dir.to_path_buf(),
            launch,
            core,
            writer,
            sidecar_token: String::new(),
            environment: Environment::new(Vec::new()),
            fail: None,
            #[cfg(feature = "testing")]
            prompts: 0,
            target: None,
            closes: Vec::new(),
            tx,
            rx,
            conn: 0,
            ws: None,
            retry: Backoff::new(RECONNECT_FIRST, RECONNECT_MOST),
            up_at: None,
            reconnect_at: None,
            timers: Vec::new(),
            harness: None,
            leader: None,
            ending: None,
            set: None,
            inputs: VecDeque::new(),
            began: std::time::Instant::now(),
            shutdown_by: None,
            exit: None,
        }
    }

    /// The test's own end of a harness it started: when the test returns, an assertion's
    /// panic included, the harness is sent KILL while it is held and still runs, under the
    /// lock every signal to it takes, so a script that waits for a file the test never wrote
    /// does not run on after it. The product's end of a harness is not used for this.
    struct Ends(crate::process::ChildHold);

    impl Drop for Ends {
        fn drop(&mut self) {
            if let Some(live) = self.0.live().filter(|l| l.running()) {
                // SAFETY: the test's own child, held unreaped under `live`: its pid names nothing else.
                unsafe { libc::kill(live.pid() as libc::pid_t, libc::SIGKILL) };
            }
        }
    }

    #[test]
    fn closed_pipes_are_not_drained_until_the_last_line_is_taken() {
        let tmp = tempfile::tempdir().unwrap();
        let mut h = host(tmp.path());
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), r"printf 'a\nb\n'".into()], remove: Vec::new() };
        let mut child = harness::start(tmp.path(), &h.launch, &command, &h.environment, h.tx.clone(), None).unwrap();
        let _ends = Ends(child.hold.clone());
        assert!(matches!(h.rx.blocking_recv(), Some(Ev::LeaderExited(_))));
        // Taking the first line frees the only slot for the last line, so both readers can finish.
        let first = child.output.blocking_recv();
        while !child.output.is_closed() {
            std::thread::yield_now();
        }
        let drained_before = child.drained();
        let last = child.output.blocking_recv();
        let drained_after = child.drained();
        child.reap();
        assert!(matches!(first, Some(Input::Line(line)) if line.as_slice() == b"a"));
        assert!(!drained_before);
        assert!(matches!(last, Some(Input::Line(line)) if line.as_slice() == b"b"));
        assert!(drained_after);
    }

    /// A tool writes one GiB across both pipes. A slow consumer checks each line
    /// while the readers push back on the tool instead of buffering its output.
    #[test]
    fn a_gibibyte_of_tool_output_does_not_queue_up() {
        let tmp = tempfile::tempdir().unwrap();
        let mut h = host(tmp.path());
        // Standard output closes first. The error pipe still has half the data to give.
        let script = r#"
            write='BEGIN {
                s = "x"
                while (length(s) < 16384) s = s s
                s = substr(s, 2)
                for (i = 0; i < 32768; i++) print s
            }'
            /usr/bin/awk "$write"
            exec /usr/bin/awk "$write" >&2
        "#;
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()], remove: Vec::new() };
        let mut child = harness::start(tmp.path(), &h.launch, &command, &h.environment, h.tx.clone(), None).unwrap();
        let _ends = Ends(child.hold.clone());
        let mut bytes = [0usize; 2];
        let expected = vec![b'x'; 16383];
        while !child.drained() {
            let Some(line) = child.output.blocking_recv() else { break };
            let (stream, line) = match line {
                Input::Line(line) => (0, line),
                Input::Stderr(s) => (1, s.into_bytes()),
                _ => panic!("unexpected pipe event"),
            };
            assert!(line == expected, "corrupt output line");
            bytes[stream] += line.len() + 1;
            assert!(child.output.len() <= 1, "output queued behind the reader");
        }
        assert_eq!(bytes, [1 << 29; 2]);
        assert!(matches!(h.rx.blocking_recv(), Some(Ev::LeaderExited(_))));
        child.reap();
    }

    /// 6.1 step 4, "`leave`, bounded": the deadline is decided first, and once the moment
    /// says signal no byte of `leave` is written. A `leave` larger than any pipe is partly
    /// written; the harness then reads all the pipe holds before the TERM's moment, so at
    /// that moment the pipe can take more: nothing more reaches it, and its input ends.
    #[test]
    fn no_byte_of_leave_is_written_once_the_moment_says_signal() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let mut h = host(&dir);
        // A harness that does not read until `go` is there, then reads its input to its end
        // into `got`; it and what it runs ignore TERM, so the TERM's moment ends nothing.
        let script = "trap '' TERM; while [ ! -e go ]; do sleep 0.01; done; exec cat > got";
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()], remove: Vec::new() };
        h.keep(harness::start(&dir, &h.launch, &command, &h.environment, h.tx.clone(), None).unwrap());
        let _ends = Ends(h.harness.as_ref().unwrap().hold.clone());
        h.began = std::time::Instant::now();
        h.perform(Effect::EndHarness { leave: vec![b'l'; 1 << 20] });
        // The loop's first look at the end, due at once: its moment, then the write. Its
        // instant is the end's own beginning, on the same time line as the TERM's moment
        // below, so how long the steps before it took does not decide what it writes.
        h.tick_ending(Instant::from_std(h.began));
        assert!(h.harness.as_ref().unwrap().leaving(), "a leave larger than the pipe is partly written");
        std::fs::write(dir.join("go"), "").unwrap();
        let got = || std::fs::metadata(dir.join("got")).map(|m| m.len()).unwrap_or(0);
        // What the pipe held, read whole: its size stays the same for 300 ms.
        let (mut last, mut since) = (got(), std::time::Instant::now());
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while last == 0 || since.elapsed() < Duration::from_millis(300) {
            assert!(std::time::Instant::now() < until, "the harness never read its input");
            std::thread::sleep(Duration::from_millis(10));
            if got() != last {
                (last, since) = (got(), std::time::Instant::now());
            }
        }
        // The TERM's moment, the pipe empty.
        h.tick_ending(Instant::from_std(h.began + CLOSE_TERM + Duration::from_millis(10)));
        assert!(!h.harness.as_ref().unwrap().leaving());
        // The harness reads its input to its end and exits.
        let until = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match h.rx.try_recv() {
                Ok(Ev::LeaderExited(_)) => break,
                Ok(_) => {}
                Err(_) => {
                    assert!(std::time::Instant::now() < until, "the harness never saw its input end");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        h.harness.take().unwrap().reap();
        assert_eq!(got(), last, "bytes of leave written at the TERM's moment");
    }

    /// 6.1 step 4: the first write of `leave` asks the end's moment too. A close whose end
    /// began (when the close was taken) longer ago than the TERM's moment, as when what was
    /// done before its effect took that long, writes no byte of `leave`: its input is closed.
    #[test]
    fn no_byte_of_leave_is_written_when_its_first_write_would_come_after_the_term() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let mut h = host(&dir);
        let script = "trap '' TERM; while [ ! -e go ]; do sleep 0.01; done; exec cat > got";
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()], remove: Vec::new() };
        h.keep(harness::start(&dir, &h.launch, &command, &h.environment, h.tx.clone(), None).unwrap());
        let _ends = Ends(h.harness.as_ref().unwrap().hold.clone());
        h.began = std::time::Instant::now() - CLOSE_TERM - Duration::from_millis(50);
        h.perform(Effect::EndHarness { leave: b"leave".to_vec() });
        h.due();
        std::fs::write(dir.join("go"), "").unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match h.rx.try_recv() {
                Ok(Ev::LeaderExited(_)) => break,
                Ok(_) => {}
                Err(_) => {
                    assert!(std::time::Instant::now() < until, "the harness never saw its input end");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
        h.harness.take().unwrap().reap();
        let got = std::fs::metadata(dir.join("got")).map(|m| m.len()).unwrap_or(0);
        assert_eq!(got, 0, "bytes of leave written after the TERM's moment");
    }

    /// A timer counts from the time the core was given with the input that asked for it, not
    /// from when the effect runs (4.5: a request's limit is the instant its row records, the
    /// row's `at` plus the limit): an input begun 500 ms before its effects run asks for a
    /// 300 ms timer, which is due at once.
    #[test]
    fn a_timer_counts_from_the_input_that_asked_for_it() {
        let tmp = tempfile::tempdir().unwrap();
        let mut h = host(tmp.path());
        h.began = std::time::Instant::now() - Duration::from_millis(500);
        h.perform(Effect::SetTimer(Timer::Request(7), Duration::from_millis(300)));
        h.due();
        assert_eq!(h.inputs.pop_front(), Some(Input::Timer(Timer::Request(7))), "the timer is not due at the instant its input set");
    }

    /// One read of the daemon's identity per end (6.0, A2), through the host itself: the
    /// harness's own death starts the end of 2.8, whose read of `<data>/lock` hangs past its
    /// share; a close then joins that end, and starts no second read of the file while the
    /// first hangs; once it has ended, the next read is a fresh one.
    #[test]
    fn a_close_joining_the_hosts_end_starts_no_second_read() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let (calls, release) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (c, g) = (calls.clone(), release.clone());
        let named = Identity { pid: 1_000_000, start: 1, boot: "b".into() };
        let answer = named.clone();
        tied::tests::read_file_by(&dir.join("lock"), Arc::new(move || {
            if c.fetch_add(1, Ordering::SeqCst) == 0 {
                while !g.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            Ok(answer.clone())
        }));
        let mut h = host(&dir);
        h.event(Ev::LeaderExited("exit status: 0".into()));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "the end's scan reads the daemon once");
        h.began = std::time::Instant::now();
        h.perform(Effect::EndHarness { leave: Vec::new() });
        assert_eq!(calls.load(Ordering::SeqCst), 1, "the joining close started a second read while the first hung");
        release.store(true, Ordering::SeqCst);
        // The read has ended when its reader says so, after the function it ran returned.
        let daemon = h.set.as_ref().unwrap().daemon().clone();
        let stop = std::time::Instant::now() + Duration::from_secs(2);
        while daemon.reading() {
            assert!(std::time::Instant::now() < stop, "the first read never ended");
            std::thread::sleep(Duration::from_millis(1));
        }
        let by = std::time::Instant::now() + Duration::from_secs(2);
        assert_eq!(h.set.as_ref().unwrap().daemon().now_by(Some(by)), Ok(named), "a fresh read once the first has ended");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    // ---- a close on a slow table (sidecar.md 6.1.1) ---------------------------------------

    use std::sync::Mutex;

    use crate::process::{Env, Holds, Row, Table};
    use crate::process::table::{FileId, Hold, NoHold};

    /// What a test asks of the table an end of its host reads ([`Seen`]).
    #[derive(Default)]
    struct Shown {
        /// The real processes shown: this one (the harness the test started) and what stands
        /// under it in the real listing; no other process of the machine is shown or read.
        ours: Option<u32>,
        /// Rows of this account that are no process, shown before the real ones.
        unrelated: Vec<Row>,
        /// What each read of one process's row or environment takes, over the reads made: a sleep
        /// can last three times what it is asked (33 ms for 10 on GitHub's macOS).
        delay: Duration,
        /// Of those reads' time, in seconds, what is not slept yet; under 0, slept ahead.
        owed: f64,
        /// A KILL to the held child is refused, as the system refuses a signal.
        refuse_child_kill: bool,
        /// Every listing and every signal, in order.
        trace: Vec<String>,
        /// Each real process of ours the table showed, by pid: its start and its parent, as
        /// shown (who the test's processes were, whenever they ended).
        seen: std::collections::HashMap<u32, (u64, u32)>,
    }

    /// The machine's table under the end's deadline, as [`Shown`] says (the seam of
    /// `tied::table`).
    struct Seen {
        real: crate::process::Until,
        shown: Arc<Mutex<Shown>>,
    }

    impl Seen {
        fn note(&self, what: String) {
            self.shown.lock().unwrap().trace.push(what);
        }

        fn delay(&self) {
            let owed = {
                let mut shown = self.shown.lock().unwrap();
                shown.owed += shown.delay.as_secs_f64();
                shown.owed
            };
            if owed > 0.0 {
                let t = std::time::Instant::now();
                std::thread::sleep(Duration::from_secs_f64(owed));
                self.shown.lock().unwrap().owed -= t.elapsed().as_secs_f64();
            }
        }

        fn unrelated(&self, pid: u32) -> Option<Row> {
            self.shown.lock().unwrap().unrelated.iter().find(|r| r.pid == pid).cloned()
        }

        fn seen(&self, pid: u32) -> bool {
            self.shown.lock().unwrap().seen.contains_key(&pid)
        }

        /// Kept: a real process of ours as it was shown.
        fn shown_as(&self, pid: u32, start: u64, parent: u32) {
            self.shown.lock().unwrap().seen.insert(pid, (start, parent));
        }

        /// Of the real rows, ours alone: the harness and what stands under it.
        fn ours<R: Clone>(&self, rows: &[R], pid: impl Fn(&R) -> u32, parent: impl Fn(&R) -> u32) -> Vec<R> {
            let Some(top) = self.shown.lock().unwrap().ours else { return Vec::new() };
            let parents: std::collections::HashMap<u32, u32> = rows.iter().map(|r| (pid(r), parent(r))).collect();
            let under = |mut p: u32| {
                for _ in 0..64 {
                    if p == top {
                        return true;
                    }
                    match parents.get(&p) {
                        Some(&q) if q > 1 => p = q,
                        _ => return false,
                    }
                }
                false
            };
            rows.iter().filter(|r| under(pid(r))).cloned().collect()
        }
    }

    impl Table for Seen {
        fn boot(&self) -> std::io::Result<String> {
            self.real.boot()
        }

        /// Each row of this account read as the system's listing reads it, one by one: the
        /// unrelated first, then ours, each after its delay, none begun past `by`.
        fn list(&self, by: Option<std::time::Instant>) -> std::io::Result<Vec<Row>> {
            self.note("list".into());
            let real = self.real.list(by)?;
            let mut rows = self.shown.lock().unwrap().unrelated.clone();
            let ours = self.ours(&real, |r| r.pid, |r| r.parent);
            for r in &ours {
                self.shown_as(r.pid, r.start, r.parent);
            }
            rows.extend(ours);
            for _ in &rows {
                if by.is_some_and(|b| std::time::Instant::now() >= b) {
                    return Err(std::io::Error::other(crate::process::table::LATE));
                }
                self.delay();
            }
            Ok(rows)
        }

        /// The whole table in one read, as the system gives it (macOS): the unrelated first,
        /// then ours, none of it delayed.
        fn listing(&self, by: Option<std::time::Instant>) -> std::io::Result<crate::process::Listed> {
            let crate::process::Listed::Whole(real) = self.real.listing(by)? else { return Ok(crate::process::Listed::Rows(self.list(by)?)) };
            self.note("brief".into());
            let mut rows: Vec<crate::process::Brief> = self.shown.lock().unwrap().unrelated.iter().map(crate::process::Brief::from).collect();
            let ours = self.ours(&real, |r| r.pid, |r| r.parent);
            for r in &ours {
                self.shown_as(r.pid, r.start, r.parent);
            }
            rows.extend(ours);
            Ok(crate::process::Listed::Whole(rows))
        }

        fn row(&self, pid: u32) -> std::io::Result<Option<Row>> {
            self.delay();
            match self.unrelated(pid) {
                Some(r) => Ok(Some(r)),
                None => {
                    let row = self.real.row(pid)?;
                    let ours = self.shown.lock().unwrap().ours;
                    if let Some(r) = row.as_ref().filter(|r| ours == Some(r.pid) || self.seen(r.parent)) {
                        self.shown_as(r.pid, r.start, r.parent);
                    }
                    Ok(row)
                }
            }
        }

        fn env(&self, pid: u32, names: &[&str]) -> Env {
            self.delay();
            match self.unrelated(pid) {
                Some(_) => Env::Values(vec![None; names.len()]),
                None => self.real.env(pid, names),
            }
        }

        fn holds(&self, pid: u32, file: FileId) -> std::io::Result<Holds> {
            self.real.holds(pid, file)
        }

        fn hold(&self, pid: u32) -> Result<Hold, NoHold> {
            self.real.hold(pid)
        }

        fn signal(&self, hold: &Hold, sig: libc::c_int) -> std::io::Result<bool> {
            self.note(format!("signal {} {sig}", hold.pid));
            self.real.signal(hold, sig)
        }

        fn signal_child(&self, pid: u32, sig: libc::c_int) -> std::io::Result<bool> {
            self.note(format!("signal {pid} {sig}"));
            if sig == libc::SIGKILL && self.shown.lock().unwrap().refuse_child_kill {
                return Err(std::io::Error::from_raw_os_error(libc::EPERM));
            }
            self.real.signal_child(pid, sig)
        }
    }

    /// A host of `dir` whose ends read the table `shown` describes, and whose daemon is
    /// named as no process is (nothing stands under it).
    fn seen_host(dir: &Path, shown: &Arc<Mutex<Shown>>) -> Host {
        let boot = crate::process::boot().unwrap();
        tied::tests::read_file_by(&dir.join("lock"), Arc::new(move || Ok(Identity { pid: 99_999_999, start: 1, boot: boot.clone() })));
        let s = Arc::clone(shown);
        tied::tests::table_by(dir, Arc::new(move |by| Box::new(Seen { real: crate::process::Until(by), shown: Arc::clone(&s) }) as Box<dyn Table>));
        host(dir)
    }

    /// `n` rows of this account that are no process (pids no system gives), each its own
    /// session and group under pid 1, with no marker.
    fn unrelated(n: u32) -> Vec<Row> {
        (0..n).map(|i| 100_000_000 + i).map(|pid| Row { pid, start: 1, parent: 1, group: pid, session: pid, exited: false, mine: true, name: "unrelated".into() }).collect()
    }

    /// Processes a test started, each by its pid and the start read when it was first seen
    /// under its parent: sent KILL when the test returns, if still that process.
    #[derive(Default)]
    struct Started(Mutex<Vec<(String, u32, u64)>>);

    impl Started {
        /// The process `pid` that a line of the script named `role`, under `parent`: as the
        /// test's table showed it to the close, whenever it ended.
        fn take(&self, role: &str, pid: u32, parent: u32, shown: &Shown) {
            let &(start, under) = shown.seen.get(&pid).unwrap_or_else(|| panic!("{role} {pid} was never shown to the close"));
            assert_eq!(under, parent, "{role} {pid} is not under {parent}");
            self.0.lock().unwrap().push((role.into(), pid, start));
        }

        fn of(&self, role: &str) -> Option<(u32, u64)> {
            self.0.lock().unwrap().iter().find(|(r, ..)| r == role).map(|(_, p, s)| (*p, *s))
        }

        fn alive(&self, role: &str) -> bool {
            let (pid, start) = self.of(role).unwrap();
            crate::process::System.row(pid).ok().flatten().is_some_and(|r| r.start == start && !r.exited)
        }
    }

    impl Drop for Started {
        fn drop(&mut self) {
            for (_, pid, start) in self.0.lock().unwrap().iter() {
                crate::testing::signal_checked(*pid, *start, libc::SIGKILL);
            }
        }
    }

    /// The loop of `run` for an end under way: the threads' events taken as they come, the end
    /// looked at when it is due, until the end hands the core its `Ended` (or its start's
    /// failure). The end finishes by its own deadline: that deadline and [`MARGIN`] (for the
    /// loop's own turn) bound the wait, and the hand-over is asserted by it.
    fn until_ended(h: &mut Host) -> Input {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let mut stop = None;
        loop {
            if let Some(i) = h.inputs.iter().position(|i| matches!(i, Input::Ended { .. } | Input::SpawnFailed { .. })) {
                return h.inputs.remove(i).unwrap();
            }
            let stop = *stop.get_or_insert_with(|| h.ending.as_ref().expect("an end under way").deadline() + MARGIN);
            let now = std::time::Instant::now();
            assert!(now < stop, "the end did not hand over by its deadline");
            if h.ending.as_ref().is_some_and(|e| e.next_due() <= now) {
                h.tick_ending(Instant::now());
                continue;
            }
            // As `run` waits: a line of the harness, an event, or the end's next look.
            let next = h.ending.as_ref().map_or(stop, |e| e.next_due()).min(stop);
            rt.block_on(async {
                tokio::select! {
                    Some(line) = async { h.harness.as_mut()?.output.recv().await } => h.inputs.push_back(line),
                    ev = h.rx.recv() => if let Some(ev) = ev { h.event(ev) },
                    _ = tokio::time::sleep_until(Instant::from_std(next)) => {}
                }
            });
        }
    }

    /// What a test's loop may take past an end's own deadline to hand its end over (a failed
    /// start's end, run within its start, the same): its own turn, never the end's.
    const MARGIN: Duration = Duration::from_millis(500);

    /// The processes a test's script starts loop while `alive` is there: the guard removes
    /// it when the test returns, failed or not, and each ends by itself, whether the test ever
    /// learnt its pid or not.
    struct Alive(std::path::PathBuf);

    impl Drop for Alive {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// **A check of the deadlines, against the machine's clock.** What a close must do, in which
    /// order and what it says when its time runs out, is held on any machine by `process/tests.rs`
    /// (`a_slow_table_does_not_keep_the_signals_from_what_the_close_holds` and the test after it).
    /// Here KILL is due 3 s after the close and the end 5 s after it: a machine that stalls across
    /// either makes this red though the close is right, so it is run by its name, apart from the
    /// suite (CI's `macos-rust` has a step for it).
    ///
    /// A real harness on a table where reading every row takes longer than the close (each of
    /// 550 unrelated rows of this account takes 10 ms to read, shown before ours, as a machine
    /// under load reads them). The harness ignores TERM and outlives its input; its child, in a
    /// session of its own, and that child's child ignore TERM too; and the harness forks again
    /// once its input is closed. Each of the four gets one TERM and one KILL, and all are seen
    /// gone before the close's deadline, `ended` in its outcome.
    ///
    /// macOS: the listing read in one call is macOS's (Linux reads each pid's record).
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "against the machine's clock: run by its name"]
    fn in_real_time_a_close_on_a_slow_table_keeps_its_deadlines() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let shown = Arc::new(Mutex::new(Shown { unrelated: unrelated(550), delay: Duration::from_millis(10), ..Shown::default() }));
        let mut h = seen_host(&dir, &shown);
        std::fs::write(dir.join("alive"), "").unwrap();
        let _alive = Alive(dir.join("alive"));
        // Each process ignores TERM before it is noted, and lives while `alive` is there. The
        // harness says `ready` once its child and grandchild are noted.
        let script = r#"
use POSIX ();
$SIG{TERM} = 'IGNORE';
$| = 1;
sub note { open(my $f, '>>', 'pids') or die; print $f "@_\n"; close $f; }
sub live { while (-e 'alive') { select(undef, undef, undef, 0.02); } POSIX::_exit(0); }
my $c = fork();
if ($c == 0) {
    POSIX::setsid();
    my $g = fork();
    if ($g == 0) { live(); }
    note("grandchild $g $$");
    live();
}
note("child $c $$");
until (do { local $/; open(my $f, '<', 'pids'); <$f> } =~ /grandchild/) { select(undef, undef, undef, 0.01); }
print "ready\n";
while (<STDIN>) {}
my $l = fork();
if ($l == 0) { POSIX::setsid(); live(); }
note("late $l $$");
live();
"#;
        let command = crate::adapter::Command { program: "/usr/bin/perl".into(), args: vec!["-e".into(), script.into()], remove: Vec::new() };
        h.keep(harness::start(&dir, &h.launch, &command, &h.environment, h.tx.clone(), None).unwrap());
        let _ends = Ends(h.harness.as_ref().unwrap().hold.clone());
        let leader = h.harness.as_ref().unwrap().pid;
        shown.lock().unwrap().ours = Some(leader);
        ready(&mut h);
        h.began = std::time::Instant::now();
        h.perform(Effect::EndHarness { leave: Vec::new() });
        let ended = until_ended(&mut h);
        let Input::Ended { group, .. } = ended else { panic!("{ended:?}") };
        let started = Started::default();
        {
            let shown = shown.lock().unwrap();
            started.take("harness", leader, std::process::id(), &shown);
            for l in std::fs::read_to_string(dir.join("pids")).unwrap().lines() {
                let w: Vec<&str> = l.split_whitespace().collect();
                started.take(w[0], w[1].parse().unwrap(), w[2].parse().unwrap(), &shown);
            }
        }
        let trace = shown.lock().unwrap().trace.clone();
        let roles = ["harness", "child", "grandchild", "late"];
        let pid = |role: &str| started.of(role).unwrap_or_else(|| panic!("the script never forked {role}")).0;
        let at = |what: &str| trace.iter().position(|t| t == what);
        let lists: Vec<usize> = trace.iter().enumerate().filter(|(_, t)| *t == "list" || *t == "brief").map(|(i, _)| i).collect();
        // The snapshot's listing, the TERM's and the KILL's.
        assert_eq!(lists.len(), 3, "{trace:?}");
        for role in roles {
            for sig in [libc::SIGTERM, libc::SIGKILL] {
                let n = trace.iter().filter(|t| **t == format!("signal {} {sig}", pid(role))).count();
                assert_eq!(n, 1, "{role} was sent signal {sig} {n} times: {trace:?}\n{group:?}");
            }
            assert!(!started.alive(role), "{role} is still running: {group:?}");
            // `ended` is said only of what was read gone before the deadline: past it nothing
            // is read, and what is still open is `unverifiable`.
            assert!(group.ended.iter().any(|p| p.pid == pid(role)), "{role} is not ended in {group:?}");
        }
        // What was held at a moment had its signal before that moment's listing.
        for role in ["harness", "child", "grandchild"] {
            let term = at(&format!("signal {} {}", pid(role), libc::SIGTERM)).unwrap();
            assert!(term < lists[1], "{role}'s TERM after the TERM's listing: {trace:?}");
        }
        for role in roles {
            let kill = at(&format!("signal {} {}", pid(role), libc::SIGKILL)).unwrap();
            assert!(kill < lists[2], "{role}'s KILL after the KILL's listing: {trace:?}");
        }
    }

    /// The inputs the core is given in `run`, its effects performed as `run` performs them,
    /// but for those that reach a harness or a connection (none here): each committed row kept.
    fn give(h: &mut Host, rows: &mut Vec<crate::file::Row>, input: Input) {
        h.began = std::time::Instant::now();
        for e in h.core.step(&now_text(), input) {
            match e {
                Effect::Commit(tx) => {
                    rows.extend(tx.rows.iter().cloned());
                    h.perform(Effect::Commit(tx));
                }
                Effect::EndHarness { .. } | Effect::Exit(_) | Effect::Fence => h.perform(e),
                _ => {}
            }
        }
    }

    /// The end waits for the harness's output to be drained, as `run` drains it (re-check
    /// P2-9): a harness that writes two lines (one more than the channel holds) and exits at the
    /// end of its input. Its exit seen and its first line taken, the readers finish and the
    /// channel is closed with the last line in it (re-check P2-6): a look does not finish the
    /// end; once the loop has taken that line too, the next look finishes it, before the
    /// deadline, its exit seen.
    #[test]
    fn an_end_finishes_once_the_harness_s_lines_are_taken() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let shown = Arc::new(Mutex::new(Shown::default()));
        let mut h = seen_host(&dir, &shown);
        let mut rows = Vec::new();
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), "echo one; echo two; read x; exit 0".into()], remove: Vec::new() };
        h.keep(harness::start(&dir, &h.launch, &command, &h.environment, h.tx.clone(), None).unwrap());
        let _ends = Ends(h.harness.as_ref().unwrap().hold.clone());
        give(&mut h, &mut rows, Input::Signal);
        // The end's first look closes the input (no `leave`); the harness exits.
        h.tick_ending(Instant::now());
        loop {
            match h.rx.blocking_recv().expect("the host's events") {
                ev @ Ev::LeaderExited(_) => break h.event(ev),
                ev => h.event(ev),
            }
        }
        let output = &mut h.harness.as_mut().unwrap().output;
        let first = output.blocking_recv().expect("the first line");
        while !output.is_closed() {
            std::thread::yield_now();
        }
        assert_eq!(output.len(), 1, "the last line is not in the closed channel");
        h.inputs.push_back(first);
        h.tick_ending(Instant::now());
        assert!(!h.inputs.iter().any(|i| matches!(i, Input::Ended { .. })), "the end finished with the harness's last line not taken");
        while let Some(line) = h.harness.as_mut().unwrap().output.blocking_recv() {
            h.inputs.push_back(line);
        }
        h.tick_ending(Instant::now());
        let lines = h.inputs.iter().filter(|i| matches!(i, Input::Line(_))).count();
        assert_eq!(lines, 2, "the harness's lines were not taken");
        let Some(Input::Ended { left, leader_gone, reason, .. }) = h.inputs.iter().find(|i| matches!(i, Input::Ended { .. })) else { panic!("no end once the lines were taken") };
        assert!(leader_gone, "the harness's exit was not seen: {reason:?}");
        assert!(!left.is_zero(), "the end waited for its deadline");
    }

    /// A harness that ignores TERM and whose KILL the system refuses (here, the test's table):
    /// its exit is never seen. Its TERM waits for its notice that the trap is set ([`DEAF`]).
    fn deaf_harness(dir: &Path) -> (Host, Arc<Mutex<Shown>>) {
        let shown = Arc::new(Mutex::new(Shown { refuse_child_kill: true, ..Shown::default() }));
        let h = seen_host(dir, &shown);
        (h, shown)
    }

    /// Set the trap before either notice. Write the line a normal close waits for before
    /// creating `member`: as soon as the start fail point sees the file it drops the stdout
    /// reader, so a later echo could kill the harness with SIGPIPE.
    const DEAF: &str = "trap '' TERM; echo member; : > member; exec sleep 60";

    /// The harness's first line, its notice that it is ready, taken before anything of the end
    /// begins (60 s: only against a script that hangs).
    fn ready(h: &mut Host) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let line = rt.block_on(async { tokio::time::timeout(Duration::from_secs(60), h.harness.as_mut().unwrap().output.recv()).await });
        assert!(matches!(line, Ok(Some(Input::Line(_)))), "the harness never said it was ready: {line:?}");
    }

    /// The host's last step (`run`'s, after its exit was set), the connection up and not
    /// drained (it never says it is down), on a paused clock: how long it waited.
    fn last_step(h: &mut Host) -> Duration {
        let (ws, _undrained) = unbounded_channel::<Message>();
        h.ws = Some(ws);
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
        rt.block_on(async {
            let t = Instant::now();
            h.flush().await;
            t.elapsed()
        })
    }

    /// 6.1.1, the state: a close whose harness is still running at the deadline (its KILL
    /// refused, so its exit is not known) is not said `closed`: the sidecar writes a warning
    /// with what it found, leaves the close begun, and exits on time; the data service's
    /// own path settles it (2.6, 6.5).
    #[test]
    fn a_close_whose_leader_is_not_known_gone_is_not_said_closed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let (mut h, shown) = deaf_harness(&dir);
        let mut rows = Vec::new();
        give(&mut h, &mut rows, Input::Connected);
        give(&mut h, &mut rows, Input::Frame(crate::protocol::FromDaemon::Give { deliveries: vec![] }));
        give(&mut h, &mut rows, Input::Frame(crate::protocol::FromDaemon::Events { after: 0 }));
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), DEAF.into()], remove: Vec::new() };
        h.keep(harness::start(&dir, &h.launch, &command, &h.environment, h.tx.clone(), None).unwrap());
        let _ends = Ends(h.harness.as_ref().unwrap().hold.clone());
        ready(&mut h);
        let close = crate::testing::close(1);
        give(&mut h, &mut rows, Input::Frame(crate::protocol::FromDaemon::Give { deliveries: vec![close.clone()] }));
        assert!(h.ending.is_some(), "the close began no end");
        let ended = until_ended(&mut h);
        assert!(h.harness.as_ref().is_some_and(|x| x.hold.state() == crate::process::ChildState::Running), "the harness is not running");
        give(&mut h, &mut rows, ended);
        let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
        assert!(!kinds.contains(&"closed") && !kinds.contains(&"stopped"), "{kinds:?}: {:?}", shown.lock().unwrap().trace);
        assert!(rows.iter().any(|r| r.kind == "notice" && r.body["level"] == "warning" && r.body["text"].as_str().is_some_and(|t| t.contains("not confirmed"))), "{rows:?}");
        let c = rusqlite::Connection::open_with_flags(dir.join("output.sqlite"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let state: String = c.query_row("SELECT state FROM entry WHERE id = ?1", [&close.id], |r| r.get(0)).unwrap();
        assert_eq!(state, "begun", "the close is not left begun");
        assert_eq!(h.exit, Some(0), "the sidecar does not exit");
    }

    /// 6.1.1, the reviewers' path: a start that failed with its harness not known gone, the
    /// connection up and not yet given the rows, then the close that waited while the start's
    /// end held the loop. The failed start is final: the sidecar exits with the warning, and the
    /// close begins no end with no harness to hold, which would say `closed` while it runs.
    #[test]
    fn a_close_after_a_failed_start_not_known_gone_says_no_closed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let (mut h, _shown) = deaf_harness(&dir);
        h.fail = Some("start:output".into());
        let mut rows = Vec::new();
        give(&mut h, &mut rows, Input::Connected);
        give(&mut h, &mut rows, Input::Frame(crate::protocol::FromDaemon::Give { deliveries: vec![] }));
        give(&mut h, &mut rows, Input::Frame(crate::protocol::FromDaemon::Events { after: 0 }));
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), DEAF.into()], remove: Vec::new() };
        h.perform(Effect::StartHarness(command));
        let returned = Instant::now();
        // The guard first, so that a failed assertion leaves no process behind.
        let recorded: crate::launch::HarnessFile = serde_json::from_slice(&std::fs::read(dir.join(crate::launch::HARNESS_FILE)).unwrap()).unwrap();
        let started = Started::default();
        started.0.lock().unwrap().push(("harness".into(), recorded.pid.unwrap(), recorded.start.unwrap()));
        // The failed start's end began once the harness said it was ready (the fail point waits
        // for it); its deadline, from then, is the shutdown's.
        let by = h.shutdown_by.expect("the failed start's end gave the shutdown its deadline");
        assert!(returned <= by + MARGIN, "the failed start's end returned {:?} past its deadline", returned - by);
        let failed = until_ended(&mut h);
        assert!(matches!(failed, Input::SpawnFailed { leader_gone: false, .. }), "{failed:?}");
        give(&mut h, &mut rows, failed);
        let close = crate::testing::close(1);
        give(&mut h, &mut rows, Input::Frame(crate::protocol::FromDaemon::Give { deliveries: vec![close] }));
        if h.ending.is_some() {
            let ended = until_ended(&mut h);
            give(&mut h, &mut rows, ended);
        }
        let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
        assert!(started.alive("harness"), "the harness is not running at the end");
        assert!(!kinds.contains(&"closed") && !kinds.contains(&"stopped"), "written while the harness runs, never known gone: {kinds:?}");
        assert_eq!(h.exit, Some(0), "the sidecar did not exit with the warning");
    }

    /// The same at a start that failed (2.4): its harness still running at the deadline, its
    /// KILL refused, is not said `stopped`.
    #[test]
    fn a_failed_start_whose_leader_is_not_known_gone_is_not_said_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = std::fs::canonicalize(tmp.path()).unwrap();
        let (mut h, _shown) = deaf_harness(&dir);
        h.fail = Some("start:output".into());
        let mut rows = Vec::new();
        let command = crate::adapter::Command { program: "/bin/sh".into(), args: vec!["-c".into(), DEAF.into()], remove: Vec::new() };
        h.perform(Effect::StartHarness(command));
        let returned = Instant::now();
        // The guard first, so that a failed assertion leaves no process behind.
        let recorded: crate::launch::HarnessFile = serde_json::from_slice(&std::fs::read(dir.join(crate::launch::HARNESS_FILE)).unwrap()).unwrap();
        let started = Started::default();
        started.0.lock().unwrap().push(("harness".into(), recorded.pid.unwrap(), recorded.start.unwrap()));
        // The failed start's end began once the harness said it was ready (the fail point waits
        // for it); its deadline, from then, is the shutdown's.
        let by = h.shutdown_by.expect("the failed start's end gave the shutdown its deadline");
        assert!(returned <= by + MARGIN, "the failed start's end returned {:?} past its deadline", returned - by);
        let failed = until_ended(&mut h);
        assert!(started.alive("harness"), "the harness is not running");
        give(&mut h, &mut rows, failed);
        let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
        assert!(!kinds.contains(&"stopped") && !kinds.contains(&"closed"), "{kinds:?}");
        assert!(rows.iter().any(|r| r.kind == "notice" && r.body["level"] == "warning" && r.body["text"].as_str().is_some_and(|t| t.contains("not confirmed"))), "{rows:?}");
        // Final for the start (re-check P2-3): the sidecar exits, and its last step does not wait
        // for the connection, whatever it has taken.
        assert_eq!(h.exit, Some(0), "the sidecar does not exit");
        assert_eq!(last_step(&mut h), Duration::ZERO, "the last step waited for the connection");
    }
}
