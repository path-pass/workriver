//! `workriver-next seed --data <dir> --profile empty|small|year|demo --seed N` (page.md 21.3, A0;
//! perf.md 5): a new data directory holding a profile of made-up records, written through
//! the owners' functions.
//!
//! **How.** One store, in `<dir>`; every machine of the profile is a set of the modules over
//! it with its own id. A record is written by the machine's modules that write it, by the
//! principal that writes it (the user and the managers on the first machine, a team on its
//! machine), through the module's command. What only the consumer writes is written by its
//! owner's own functions: an agent's state by `agents::dev`, a delivery's state by what its
//! sidecar would state (`Deliveries::stated`). The agents' output files are written by the sidecar crate's writer, for the
//! agents of the first machine.
//!
//! **The same seed, the same rows.** The ids and every time come from the seed
//! (`workriver_unit::seeded`, `store::clock`); the content from a generator seeded with it;
//! the work is done in one order on one thread. What is not the same twice is what the
//! records do not hold: the tokens' secrets (random, local, never compared) and the store's
//! file layout.
//!
//! **A kind added later moves no row of the kinds before it.** The kinds the generator wrote
//! first (everything up to the managers' last turns in `generate`) share the run's own
//! stream of ids, its clock and its content generator, and stay as they are: making them
//! independent of each other would change today's rows. Each kind added since has its own:
//! it runs after all of them, inside `workriver_unit::seeded::kind` with its name (its ids
//! counted apart, its time its own), and draws its words from a generator seeded with
//! `seeded::of(seed, name)`; it reads no time and no randomness of the run's. So a profile's
//! rows of the earlier kinds are the same with it and without it, and what it adds is rows of
//! its own (the to-dos' drafts and cards are rows of tables that existed). A slice that adds a kind
//! does the same, after the last kind added, and extends the pin of the earlier rows
//! (`tests/dev.rs`, `earlier_rows`) by its own rows and columns, never by changing a digest.
//! The to-dos are the first such kind. The machines' harnesses are the second; they are
//! written at the setup, before any agent, since a blind review's worker is claimed only with a
//! harness installed (T6a): their own stream keeps that order from moving the run's rows.
//! The receipts (`receipts` below) are the third, after the to-dos; the inputs (`inputs.rs`)
//! the fourth, after the receipts; the attachments (`attachments.rs`) the fifth, after the
//! inputs; the checks that failed (`failed_checks` in `inputs.rs`) the sixth, after those; the
//! files of records (`record_files` in `attachments.rs`) the seventh; what is added to findings
//! (`additions` there) the eighth; the tasks dropped and what the user added (`drops` there) the
//! ninth; two questions with options (`questions` there) the tenth. What the user picked of the findings put off (`pick` there)
//! runs among the first kinds' tasks, on a stream of its own: a task that answers one must come
//! after its review and the pick. So do the merge gates with the user's yes (`agree` there): a request
//! comes after its yes.

mod attachments;
mod inputs;
mod output;
pub mod profile;
pub(super) mod words;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, anyhow, bail};
use fastrand::Rng;
use workriver_chat::{Addressee, Channel, Chat, Place, Quiet, Recipient};
use crate::store::Sqlite;
use workriver_unit::{Backend, seeded};

use crate::access::chat::Routed;
use crate::access::{self, AgentRef, Bound, Caller, Connection};
use crate::agents::{self, AccessFacts, Agent, AgentState, AgentThings, By, Detected, RoleScope, Start, WorkFacts};
use crate::delivery::{self, ChatNotices, Deliveries, New, Order, Origin, Sender, State as DState, Statement};
use crate::ids::{AgentId, FindingId, IntentId, LineId, MachineId, MessageId, ProjectId, RepositoryId, TaskId, ThingId};
use crate::merges::{self, Merges, Way};
use crate::projects::{self, Here, Model, NewProject, NewTodo, Size, Source};
use crate::work::{self, External, FindingState, Kind, Level, NewFinding, NewIntent, NewLine, NewTask, Suggested, Suggestion, Work};
pub use profile::Profile;

type Calling = Caller<'static, Sqlite>;

/// The year the generated records begin in: 2026-01-01T00:00:00Z.
const BEGIN: u64 = 1_767_225_600;
/// How many posts one unit writes at most.
const BATCH: usize = 200;
/// The states of the live intents' workers, in turn: as their daemon left them when it
/// stopped (what `serve` makes of each is the profile document's).
const LIVE: [AgentState; 5] = [AgentState::Stopped, AgentState::Working, AgentState::Idle, AgentState::Lost, AgentState::Idle];
/// The user's message that the fake harness holds a turn open on: its script is the text's
/// last word (`hold`).
const HOLD: &str = "Run the long check and keep the turn open: hold";

/// What a run wrote and how long it took.
#[derive(Debug)]
pub struct Report {
    pub profile: String,
    pub seed: u64,
    pub seconds: f64,
    /// Rows per table of the first machine's store.
    pub rows: Vec<(String, i64)>,
    /// The store's size on disk (the database and its log), in bytes.
    pub bytes: u64,
    pub output_files: usize,
    pub output_rows: usize,
    /// Where the time went beside the owners' commands.
    pub spent: Spent,
}

/// One machine of the profile: its store and the modules over it, as `node` puts them
/// together.
struct Mach {
    me: MachineId,
    name: &'static str,
    data: PathBuf,
    /// The data directory the records name (an agent's directory is under it).
    root: PathBuf,
    b: &'static Sqlite,
    chat: &'static Chat<Sqlite>,
    facts: &'static AccessFacts<'static, Sqlite>,
    others: &'static WorkFacts<'static, Sqlite>,
    here: &'static Here,
    posts: &'static work::ChatPosts<'static, Sqlite>,
    merge_posts: &'static merges::ChatPosts<'static, Sqlite>,
    deliveries: &'static Deliveries<'static, Sqlite>,
}

fn leak<T>(t: T) -> &'static T {
    // The generator runs once per process, and the modules borrow for that long.
    Box::leak(Box::new(t))
}

impl Mach {
    /// Machine `me`'s modules over the one store `shared`. The first machine's agents' places
    /// are under the data directory; the others' under a made-up one.
    fn open(shared: &std::sync::Arc<Sqlite>, data: &Path, me: MachineId, name: &'static str, first: bool) -> anyhow::Result<Mach> {
        let shared = std::sync::Arc::clone(shared);
        let b: &'static Sqlite = leak::<std::sync::Arc<Sqlite>>(std::sync::Arc::clone(&shared));
        let team_of: workriver_chat::TeamOf<Sqlite> = |b, v, i| work::team_of(b, v, i).map(|t| t.map(|(project, _)| project));
        // The first machine's agents' places are under its data directory, where `serve` starts
        // them; another machine's are under a made-up one, the same in every run and nobody's
        // path (nothing starts them here).
        let root = if first { data.to_path_buf() } else { Path::new("/srv/workriver").join(name) };
        let facts: &'static AccessFacts<'static, Sqlite> = leak(AccessFacts { b });
        let here: &'static Here = leak(Here { me: me.clone() });
        let things: &'static AgentThings<'static, Sqlite> = leak(AgentThings { b });
        let chat: &'static Chat<Sqlite> = leak(Chat::<Sqlite>::new(shared, team_of, delivery::deliverer(b, things, facts)));
        let notices = leak(ChatNotices { b, chat, facts, things });
        let deliveries = leak(Deliveries { b, chat, things, notices, facts });
        let others: &'static WorkFacts<'static, Sqlite> = leak(WorkFacts { runtime: None, b, chat, data: leak(root.clone()) });
        let posts = leak(work::ChatPosts { b, chat });
        let merge_posts = leak(merges::ChatPosts { b, chat });
        Ok(Mach { me, name, data: data.to_path_buf(), root, b, chat, facts, others, here, posts, merge_posts, deliveries })
    }

    /// A message posted in the caller's unit, as a route posts one; chat writes its delivery
    /// row. No daemon runs while the generator writes: no sidecar is there to be told `more`.
    fn post(&self, u: &mut crate::store::Unit<'_>, scope: &workriver_chat::Scope, place: Place, text: &str, routed: Routed) -> anyhow::Result<()> {
        routed.post(self.chat, u, scope, place, text, None, None).map_err(|e| anyhow!("post: {e}"))?;
        Ok(())
    }

    fn work(&self) -> Work<'_, Sqlite> {
        Work { b: self.b, here: self.here, others: self.others, posts: self.posts }
    }

    fn merges(&self) -> Merges<'_, Sqlite> {
        Merges { b: self.b, here: self.here, posts: self.merge_posts }
    }

    /// An agent's caller, from a token of its generation issued on its machine.
    fn caller(&self, a: &AgentRef) -> anyhow::Result<Calling> {
        let bound = Bound::Agent { agent: a.id.clone(), generation: a.generation };
        let secret = self.b.write(|u| access::issue(self.b, u, &bound)).map_err(|e| anyhow!("a token for {}: {e}", a.id))?;
        let cred = access::authenticate(self.b, secret.expose()).map_err(|e| anyhow!("{e}"))?;
        Ok(Caller::new(cred, Connection::default(), self.facts))
    }

    fn agent(&self, id: &AgentId) -> anyhow::Result<Agent> {
        self.b.read(|v| agents::agent(self.b, v, id))?.ok_or_else(|| anyhow!("agent {id} is not here"))
    }

    fn put_agent(&self, a: &Agent) -> anyhow::Result<()> {
        Ok(self.b.write(|u| agents::dev::put_agent(self.b, u, a))?)
    }
}

/// An error of a module as this run's.
fn m<T, E: std::fmt::Display>(what: &str, r: Result<T, E>) -> anyhow::Result<T> {
    r.map_err(|e| anyhow!("{what}: {e}"))
}

/// A reaction run over all its targets, as the daemon's pass runs it (the seed writes with
/// no daemon): every target done, or the first failure.
fn ran<K: std::fmt::Display>(what: &str, r: Result<access::Each<K>, access::Error>) -> anyhow::Result<()> {
    for (k, r) in m(what, r)? {
        m(&format!("{what}: {k}"), r)?;
    }
    Ok(())
}

/// A finding of `text` with what it needs besides: a place or two, a suggestion two times in
/// three, now and then its number in a tracker.
fn finding(r: &mut Rng, level: Level, text: String) -> NewFinding {
    let places = (0..r.usize(1..3)).map(|_| format!("src/{}.rs:{}", ["entry", "store", "queue", "view"][r.usize(..4)], r.usize(1..400))).collect();
    let suggested = [Some(Suggested::Accept), Some(Suggested::Defer), None][r.usize(..3)];
    let suggestion = suggested.map(|decision| Suggestion { decision, reason: words::sentence(r, 8) });
    let external = (r.usize(..8) == 0).then(|| External { system: "jira".into(), key: format!("ABC-{}", r.usize(1..900)), url: None });
    NewFinding { level, text, impact: words::sentence(r, 10), places, suggestion, external }
}

/// `total` split into `n` parts that differ by at most one, the larger first.
fn split(total: usize, n: usize) -> Vec<usize> {
    if n == 0 {
        return Vec::new();
    }
    (0..n).map(|i| total / n + usize::from(i < total % n)).collect()
}

/// The sizes the seeded intents and to-dos go round.
const SIZES: [Option<Size>; 4] = [None, Some(Size::S), Some(Size::M), Some(Size::L)];

/// What one intent is to become.
#[derive(Clone, Debug)]
struct Plan {
    project: usize,
    machine: usize,
    end: End,
    lines: usize,
    tasks: usize,
    findings: usize,
    workers: usize,
    /// Messages of chatter in its channel, and in its first task's thread.
    chatter: usize,
    thread: usize,
    gate: bool,
    /// Its size (decision 130): the intents go round none, S, M and L.
    size: Option<Size>,
}

impl Plan {
    /// The implements and their reviews; the last three of a live intent are still open.
    fn pairs(&self) -> (usize, usize) {
        let pairs = self.tasks / 2;
        (pairs, if self.end == End::Live { pairs.saturating_sub(3) } else { pairs })
    }

    /// The reviews that are blind: every tenth delivered one of an ended intent, each given
    /// to a worker made for it (and closed with its team).
    fn blind(&self) -> usize {
        if self.end == End::Live { 0 } else { self.pairs().1.div_ceil(10) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Draft,
    Abandoned,
    Done,
    Live,
}

/// Where a run's time went, beside the owners' commands: writing the output files.
#[derive(Debug, Default, Clone, Copy)]
pub struct Spent {
    pub output: Duration,
}

/// An agent of a team as the generator holds it.
struct Member {
    a: AgentRef,
    c: Calling,
}

struct Gen {
    p: Profile,
    seed: u64,
    r: Rng,
    machines: Vec<Mach>,
    user: Calling,
    projects: Vec<(ProjectId, Vec<RepositoryId>, Member)>,
    now: SystemTime,
    output: crate::store::output::Output,
    launches: Vec<(AgentId,u32)>,
    output_rows: usize,
    /// Where the run's time went, beside the owners' commands.
    spent: Spent,
    /// The workers made for a blind review whose review is delivered.
    blind_done: Vec<AgentId>,
    /// The odd tasks made: which kind the next one is.
    odd: usize,
    /// Seconds of the clock for one minute of [`Gen::minutes`]: what fits an intent's work
    /// into its share of the profile's days.
    pace: f64,
    /// The live intents' workers so far: their states go round the cycle across the run.
    live_workers: usize,
    /// The project and intent whose teamlead received `HOLD` on the first machine.
    held: Option<(ProjectId, IntentId)>,
}

/// The harnesses `seed` was given by path (`--harness NAME=PATH`): each names an adapter of
/// the table (`codex`, `claude`) once, with an absolute path to a file that can be read. Checked
/// before anything is touched; a wrong one is refused with one line.
pub fn harnesses(args: &[String], exe: &Path) -> anyhow::Result<Vec<Detected>> {
    let mut out: Vec<(String, std::path::PathBuf)> = Vec::new();
    for g in args {
        let Some((name, path)) = g.split_once('=') else { anyhow::bail!("--harness {g}: give it as NAME=PATH") };
        if !workriver_sidecar::adapter::PROGRAMS.contains(&name) {
            anyhow::bail!("--harness {g}: no adapter for the harness {name:?} (codex, claude)");
        }
        let path = std::path::PathBuf::from(path);
        if !path.is_absolute() {
            anyhow::bail!("--harness {g}: the path must be absolute");
        }
        let meta = std::fs::metadata(&path).with_context(|| format!("--harness {g}: {} cannot be read", path.display()))?;
        if !meta.is_file() {
            anyhow::bail!("--harness {g}: {} is not a regular file", path.display());
        }
        if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 == 0 {
            anyhow::bail!("--harness {g}: {} is not executable", path.display());
        }
        if out.iter().any(|(n, _)| n == name) {
            anyhow::bail!("--harness {g}: {name} is given twice");
        }
        out.push((name.to_owned(), path));
    }
    // The fake harness under both names the agents are started with, but a harness given by
    // path, whose version is not read (its handshake says it).
    let path = exe.display().to_string();
    let detected: Vec<Detected> = workriver_sidecar::adapter::PROGRAMS
        .iter()
        .map(|h| match out.iter().find(|(n, _)| n == h) {
            Some((_, p)) => Detected { harness: (*h).into(), path: p.display().to_string(), version: None, models: None },
            None => Detected { harness: (*h).into(), path: path.clone(), version: Some("fake".into()), models: None },
        })
        .collect();
    Ok(detected)
}

/// Writes profile `p` with `seed` into the new data directory `data`.
pub fn run(data: &Path, p: Profile, seed: u64, local: &[Detected]) -> anyhow::Result<Report> {
    let began = Instant::now();
    p.check().map_err(|e| anyhow!("{e}"))?;
    let given = std::path::absolute(data).with_context(|| format!("{} cannot be made absolute", data.display()))?;
    let checked = crate::node::data_dir(&given)?;
    let data = checked.path();
    if data.join("workriver.sqlite").try_exists()? {
        bail!("{} holds a store already: seed writes a new data directory", data.display());
    }
    let at = UNIX_EPOCH + Duration::from_secs(BEGIN);
    workriver_unit::seeded::start(seed, at);
    // The directory and its machine (the seed's first id), held until the run ends: no daemon
    // opens it meanwhile.
    let result = super::claim(&checked, &given).and_then(|claim| {
        super::publish(&data.join(super::SEEDED), data.as_os_str().as_encoded_bytes())?;
        generate(data, claim.settings, p, seed, at, local)
    });
    workriver_unit::seeded::stop();
    let (p, launches, rows, counted, spent) = result?;
    // The machine record gets its own identity outside the seeded id stream.
    let files = launches.len();
    if files != 0 {
        crate::store::machine::sample_launches(data,&launches).map_err(anyhow::Error::msg)?;
    }
    let bytes = ["workriver.sqlite", "workriver.sqlite-wal"].iter().filter_map(|f| std::fs::metadata(data.join(f)).ok()).map(|m| m.len()).sum();
    Ok(Report { profile: p.name, seed, seconds: began.elapsed().as_secs_f64(), rows: counted, bytes, output_files: files, output_rows: rows, spent })
}

fn generate(data: &Path, settings: crate::settings::Settings, p: Profile, seed: u64, at: SystemTime, local: &[Detected]) -> anyhow::Result<(Profile, Vec<(AgentId,u32)>, usize, Vec<(String, i64)>, Spent)> {
    let shared = std::sync::Arc::new(Sqlite::open(&data.join("workriver.sqlite"), &crate::store::schema()).context("the store cannot be opened")?);
    // The seeded clock on the store's one write connection.
    shared.write(|u| crate::store::clock::install(u))?;
    let mut machines = Vec::new();
    machines.push(Mach::open(&shared, data, settings.machine_id, leak(settings.machine_name), true)?);
    for i in 1..p.machines {
        let me = MachineId::parse(&workriver_unit::new_id()).expect("a UUIDv7 is a machine id");
        machines.push(Mach::open(&shared, data, me, words::MACHINES[i], false)?);
    }
    let user = Caller::seed_user();
    let output = crate::store::output::Output::fixture(data)?;
    let mut g = Gen { output, seed, r: Rng::with_seed(seed), machines, user, projects: Vec::new(), now: at, launches: Vec::new(), output_rows: 0, blind_done: Vec::new(), odd: 0, spent: Spent::default(), p, pace: 60.0, live_workers: 0, held: None };
    g.setup(local)?;
    if g.p.projects == 0 {
        let counted = crate::store::seed::count(g.page().b)?;
        return Ok((g.p, Vec::new(), 0, counted, g.spent));
    }
    g.intents()?;
    g.top_up()?;
    // The managers have taken in all but their newest message.
    let managers: Vec<AgentId> = g.projects.iter().map(|p| p.2.a.id.clone()).collect();
    for id in &managers {
        g.settle(0, id, 1)?;
        let turns = g.turns();
        g.lived(0, id, turns, output::Last::Idle, None)?;
    }
    // The kinds added later, each on its own stream, after every kind before them.
    g.todos()?;
    g.receipts()?;
    g.inputs()?;
    g.attachments()?;
    g.failed_checks()?;
    g.record_files()?;
    g.additions()?;
    g.drops()?;
    g.questions()?;
    crate::store::seed::met(g.page().b, &g.p)?;
    let counted = crate::store::seed::count(g.page().b)?;
    Ok((g.p, g.launches, g.output_rows, counted, g.spent))
}

/// The ends the receipts' kind gives a message, one message each: what the kinds before it
/// never reach (page.md section 9).
const RECEIPTS: [(DState, Option<&str>); 6] = [
    (DState::NotDone, Some(delivery::reason::REFUSED)),
    (DState::NotDone, Some(delivery::reason::NO_OUTPUT)),
    (DState::NotDone, Some(delivery::reason::TURN_ENDED)),
    (DState::NotDone, Some(delivery::reason::CANNOT_READ)),
    (DState::Unknown, None),
    (DState::TakenBack, None),
];

impl Gen {
    fn page(&self) -> &Mach {
        &self.machines[0]
    }

    /// The clock moves on by `d`.
    fn tick(&mut self, d: Duration) {
        self.now += d;
        workriver_unit::seeded::set(self.now);
    }

    /// About `n` minutes of work, at the run's pace: between half and the whole of it.
    fn minutes(&mut self, n: u64) {
        let whole = n.max(1) as f64 * self.pace;
        let s = whole * (0.5 + self.r.f64() / 2.0);
        self.tick(Duration::from_secs_f64(s));
    }

    /// Turns in an output file: enough for the profile's rows a file.
    fn turns(&self) -> u32 {
        (self.p.output_rows / 12).max(1) as u32
    }

    // ---- the projects -----------------------------------------------------------------

    fn setup(&mut self, local: &[Detected]) -> anyhow::Result<()> {
        let names: Vec<(MachineId, &'static str)> = self.machines.iter().map(|x| (x.me.clone(), x.name)).collect();
        let a = &self.machines[0];
        m("local machine", projects::local_machine(a.b, &a.me, a.name))?;
        for (id, name) in &names[1..] {
            m("machine add", projects::add_machine(a.b, &self.user, id, name))?;
        }
        // Each machine's harnesses, as X13 finds them: what a teamlead starts a worker with
        // (T6a's blind reviewers below). A kind of its own (`seeded::kind`): its ids and time
        // are its stream's, so the rows of the run's stream do not move for it.
        let remote = ["claude", "codex"].map(|h| Detected {
            harness: h.into(), path: format!("/usr/local/bin/{h}"), version: Some("0.9.1".into()), models: None,
        });
        for mc in &self.machines {
            let found = if mc.me == a.me { local } else { &remote };
            workriver_unit::seeded::kind("harness", || m("harnesses", agents::record_harnesses(mc.b, &mc.me, found)))?;
        }
        for i in 0..self.p.projects {
            self.minutes(5);
            let a = &self.machines[0];
            let new = NewProject {
                title: words::PROJECTS[i % words::PROJECTS.len()].to_string(),
                manager: Model { harness: "claude".into(), model: None },
                lead: Model { harness: "codex".into(), model: Some("made-up-lead".into()) },
            };
            let project = m("project add", projects::add_project(a.b, a.here, &self.user, &agents::RoleRows(a.b), &new))?;
            // Its agents' places on the first machine, as the machine service makes them.
            crate::agents::sidecars::project_places(&a.data, &project).map_err(anyhow::Error::msg)?;
            let mut repos = Vec::new();
            for (k, repo) in ["app", "infra", "docs"].iter().enumerate().take(2 + i % 2) {
                let source = if k == 1 && self.machines.len() > 1 {
                    Source::Local { path: format!("/srv/{}/{repo}", new.title), machine: self.machines[1].me.clone() }
                } else {
                    Source::Remote { url: format!("https://example.org/{}/{repo}.git", new.title) }
                };
                repos.push(m("repo add", projects::add_repository(a.b, &self.user, &project, repo, &source))?);
            }
            // The manager's row the project was made with, started.
            let row = m("the manager's row", a.b.read(|v| agents::role(a.b, v, &project, None)))?.ok_or_else(|| anyhow!("project {project} has no manager's row"))?;
            let manager = self.put_new_agent(0, row.id, &project, RoleScope::Manager, "manager", "claude", AgentState::Idle, None)?;
            self.projects.push((project, repos, manager));
        }
        Ok(())
    }

    /// A new agent's row on machine `mi`, written by `agents` itself, and its caller.
    fn new_agent(&mut self, mi: usize, project: &ProjectId, scope: RoleScope, name: &str, state: AgentState, blind: Option<&TaskId>) -> anyhow::Result<Member> {
        let harness = if scope == RoleScope::Manager { "claude" } else { ["codex", "claude"][self.r.usize(..2)] };
        self.put_new_agent(mi, <AgentId as crate::ids::Fresh>::new(), project, scope, name, harness, state, blind)
    }

    /// The row of a new agent `id` on machine `mi` as the generator has every agent (started by
    /// workriver, a made-up model, version and session), written by `agents` itself whole
    /// (made, or put over the row a claim made), and its caller.
    #[allow(clippy::too_many_arguments)]
    fn put_new_agent(&mut self, mi: usize, id: AgentId, project: &ProjectId, scope: RoleScope, name: &str, harness: &str, state: AgentState, blind: Option<&TaskId>) -> anyhow::Result<Member> {
        let mc = &self.machines[mi];
        let dir = match scope {
            RoleScope::Manager => projects::manager_dir(&mc.root, project),
            RoleScope::Teamlead(_) | RoleScope::Worker(_) => projects::project_dir(&mc.root, project),
        };
        let a = Agent {
            id,
            machine: Some(mc.me.clone()),
            project: project.clone(),
            scope,
            name: name.to_string(),
            start: Some(Start { harness: harness.into(), model: None, dir: dir.display().to_string(), started_by: By::Workriver }),
            runs_model: Some("made-up-model-2".into()),
            runs_version: Some("0.9.1".into()),
            session: Some(format!("session-{}", self.r.u32(..))),
            generation: 1,
            turn: 0,
            ended_turn: None,
            state,
            state_since: self.now,
            unusable_reason: None,
            unusable_since: None,
            closed_generation: None,
            close_outcome: None,
            start_error: None,
            harness_error: None,
            launch_try: None,
            blind: blind.cloned(),
            up_since: None,
            short_runs: 0,
        };
        mc.put_agent(&a)?;
        let r = agents::reference(&a);
        let c = mc.caller(&r)?;
        Ok(Member { a: r, c })
    }

    /// An agent's end: its row `closed` by workriver at its generation, accounted for, its
    /// tokens ended with it (runtime.md 4.1), and the close's own row, carried out. With `turns`, its output file first: that
    /// many turns ended, then the close.
    fn close_agent(&mut self, id: &AgentId, turns: Option<u32>) -> anyhow::Result<()> {
        // The agent's own machine: its row is that machine's record (others hold copies).
        let mut mi = None;
        for (i, x) in self.machines.iter().enumerate() {
            let row = x.b.read(|v| agents::agent(x.b, v, id)).with_context(|| format!("agent {id} on {}", x.name))?;
            if row.is_some_and(|a| a.machine.as_ref() == Some(&x.me)) {
                mi = Some(i);
                break;
            }
        }
        let mi = mi.ok_or_else(|| anyhow!("agent {id} is on none of the machines"))?;
        let mc = &self.machines[mi];
        let a = mc.agent(id)?;
        // Workriver's close, written as a command writes it, and ended as its sidecar states it.
        let close = New { order: Order::Close, thing: ThingId::new(), origin: Origin::Local, by: Sender::System, agent: a.id.clone(), generation: a.generation };
        let id_text = delivery::close_id(&close.thing);
        mc.b.write(|u| -> anyhow::Result<()> {
            mc.deliveries.write(u, &close).map_err(|e| anyhow!("{e}"))?;
            let ended = Statement { id: id_text.clone(), state: DState::Effect, reason: None, generation: None, turn: None };
            mc.deliveries.stated(u, &a.id, &ended).map(drop).map_err(|e| anyhow!("{e}"))
        })?;
        if let Some(turns) = turns {
            self.lived(mi, id, turns, output::Last::Closed, Some(id_text))?;
        }
        let mc = &self.machines[mi];
        let mut a = mc.agent(id)?;
        a.state = AgentState::Closed;
        a.state_since = self.now;
        a.closed_generation = Some(a.generation);
        a.close_outcome = Some(serde_json::to_string(&workriver_sidecar::protocol::CloseOutcome::default())?);
        // The row closed and its tokens ended in one unit of its machine, as the consumer does.
        mc.b.write(|u| -> anyhow::Result<()> {
            agents::dev::put_agent(mc.b, u, &a)?;
            access::end(mc.b, u, &a.id, access::End::Closed).map_err(|e| anyhow!("{e}"))?;
            Ok(())
        })
    }

    /// An agent's generation lived: `ended` turns, then `last`. Its row's turn says so, and on
    /// the first machine its output file holds that history, from the same session and model.
    fn lived(&mut self, mi: usize, id: &AgentId, ended: u32, last: output::Last, close: Option<String>) -> anyhow::Result<()> {
        let mut a = self.machines[mi].agent(id)?;
        let session = a.session.clone().ok_or_else(|| anyhow!("agent {id} has no session"))?;
        let harness = a.start.as_ref().map(|s| s.harness.clone()).ok_or_else(|| anyhow!("agent {id} was never started"))?;
        let life = output::Life {
            generation: a.generation,
            harness: &harness,
            session: &session,
            runs_model: a.runs_model.as_deref().unwrap_or("made-up-model-2"),
            runs_version: a.runs_version.as_deref().unwrap_or("0.9.1"),
            ended,
            last,
            close,
        };
        a.turn = life.turn();
        a.ended_turn = (ended > 0).then_some(ended);
        if mi == 0 {
            let began = Instant::now();
            let dir = super::instance(&self.machines[0].data, id)?;
            let n = output::write(&dir, &mut self.r, self.now, &life)?;
            // B5 checks the previous launch's fence before a replacement starts.
            // No child runs from this historical file.
            let role = match a.scope {
                RoleScope::Manager => "manager", RoleScope::Teamlead(_) => "teamlead", RoleScope::Worker(_) => "worker",
            };
            let launch = workriver_sidecar::launch::Launch {
                protocol: workriver_sidecar::protocol::PROTOCOL, agent: id.to_string(), generation: a.generation,
                name: a.name.clone(), role: role.into(), harness: harness.clone(), harness_path: harness.into(),
                dir: a.start.as_ref().unwrap().dir.clone().into(), model: None, resume: None, guide: None,
                home: self.machines[0].data.clone(), marker: format!("{id}/{}/seed",a.generation),
                port: 0, daemon: String::new(), path: String::new(),
            };
            std::fs::write(dir.join(workriver_sidecar::launch::LAUNCH_FILE),serde_json::to_vec(&launch)?)?;
            // Leave the first history for the machine's initial walk.
            if !self.launches.is_empty() {
                crate::link::client::seed(&dir.join("output.sqlite"), id, a.generation, &self.output)?;
            }
            self.spent.output += began.elapsed();
            self.launches.push((id.clone(),a.generation));
            self.output_rows += n;
        }
        self.machines[mi].put_agent(&a)
    }

    /// The waiting messages of `id` carried out, all but the newest `keep` (begun, then
    /// waiting): what its sidecar stated of them, the model having answered each in its
    /// first turn.
    fn settle(&mut self, mi: usize, id: &AgentId, keep: usize) -> anyhow::Result<()> {
        let mc = &self.machines[mi];
        let generation = mc.agent(id)?.generation;
        // Each under the id its sidecar was given it by: a message's names its recipient.
        let waiting: Vec<String> = mc.b.read(|v| {
            delivery::dev::not_ended(mc.b, v, id)?
                .iter()
                .filter(|d| d.kind == delivery::Kind::Message && d.state == DState::Waiting)
                .map(|d| Ok(mc.deliveries.given_one(v, &d.thing).map_err(|e| anyhow!("{e}"))?.expect("a waiting delivery is given").id))
                .collect::<anyhow::Result<_>>()
        })?;
        let n = waiting.len();
        let stated: Vec<Statement> = waiting
            .into_iter()
            .enumerate()
            .filter_map(|(i, given)| {
                let left = n - i;
                let (state, turn) = if left > keep { (DState::Effect, Some(1)) } else if left == keep && keep > 0 { (DState::Begun, None) } else { return None };
                Some(Statement { id: given, state, reason: None, generation: Some(generation), turn })
            })
            .collect();
        // In units of a few hundred, as the consumer applies a connection's frames one by one.
        for batch in stated.chunks(BATCH) {
            mc.b.write(|u| batch.iter().try_for_each(|st| mc.deliveries.stated(u, id, st).map(drop)).map_err(|e| anyhow!("{e}")))?;
        }
        Ok(())
    }

    // ---- the intents ------------------------------------------------------------------

    fn plans(&mut self) -> Vec<Plan> {
        let p = self.p.clone();
        let n = p.intents;
        let ends: Vec<End> = (0..n)
            .map(|i| {
                if i >= n - p.live {
                    End::Live
                } else if i >= n - p.live - p.drafts {
                    End::Draft
                } else if i % 33 == 7 {
                    End::Abandoned
                } else {
                    End::Done
                }
            })
            .collect();
        let teams: Vec<usize> = (0..n).filter(|&i| ends[i] != End::Draft).collect();
        let large = p.large.unwrap_or((0, 0, 0));
        let rest = |total: usize, big: usize| split(total.saturating_sub(big), teams.len() - usize::from(p.large.is_some()));
        // The gates waiting for the user are tasks too.
        let (lines, tasks, findings) = (rest(p.lines, large.0), rest(p.tasks - p.needing_you, large.1), rest(p.findings, large.2));
        // The posts of `work` and `merges`, about four for each task: the chatter is the rest.
        let chatter_total = p.messages.saturating_sub(p.tasks * 4 + p.lines * 3 + p.findings);
        let long: usize = p.long_channels.iter().sum::<usize>() + p.long_threads.iter().sum::<usize>();
        let chatter = split(chatter_total.saturating_sub(long), teams.len());
        let mut plans = Vec::new();
        let mut t = 0;
        for (i, end) in ends.into_iter().enumerate() {
            let machine = i % p.machines.max(1);
            let mut plan = Plan { project: i % p.projects, machine, end, lines: 0, tasks: 0, findings: 0, workers: 0, chatter: 0, thread: 0, gate: false, size: SIZES[i % SIZES.len()] };
            if end != End::Draft {
                // The large intent is the first, the long channels and threads the first ones.
                let k = t - usize::from(p.large.is_some() && t > 0);
                if p.large.is_some() && t == 0 {
                    (plan.lines, plan.tasks, plan.findings) = large;
                } else {
                    (plan.lines, plan.tasks, plan.findings) = (lines[k], tasks[k], findings[k]);
                }
                plan.chatter = chatter[t] + p.long_channels.get(t).copied().unwrap_or(0);
                plan.thread = p.long_threads.get(t).copied().unwrap_or(0);
                t += 1;
            }
            plans.push(plan);
        }
        // Every agent ever started: the managers, a teamlead a team, a worker for each blind
        // review, and the rest the teams' workers.
        // The live intents' workers are what the live agent rows leave after the managers and
        // the live teamleads; the other teams share the rest.
        let live_workers = split(p.live_agents.saturating_sub(p.projects + p.live), p.live);
        for (plan, w) in plans.iter_mut().filter(|x| x.end == End::Live).zip(&live_workers) {
            plan.workers = (*w).max(1);
        }
        let blind: usize = plans.iter().filter(|x| x.end != End::Draft).map(Plan::blind).sum();
        let ended = teams.len() - p.live;
        let workers = split(p.agents.saturating_sub(p.projects + teams.len() + blind + live_workers.iter().sum::<usize>()), ended);
        for (plan, w) in plans.iter_mut().filter(|x| !matches!(x.end, End::Draft | End::Live)).zip(workers) {
            plan.workers = w.max(1);
        }
        // Gates waiting for the user in the first live intents.
        for plan in plans.iter_mut().filter(|x| x.end == End::Live).take(p.needing_you) {
            plan.gate = true;
        }
        plans
    }

    /// The intents, one after another over the profile's days: each starts at its share of
    /// them, and its work takes most of that share at most (the pace is set by its size).
    fn intents(&mut self) -> anyhow::Result<()> {
        let plans = self.plans();
        // A little of the days is left for what the managers say after the last intent.
        let slot = self.p.days as f64 * 86_400.0 * 0.97 / plans.len().max(1) as f64;
        let begin = self.now;
        for (i, plan) in plans.into_iter().enumerate() {
            let at = begin + Duration::from_secs_f64(slot * i as f64);
            if at > self.now {
                self.now = at;
                workriver_unit::seeded::set(at);
            }
            let (pairs, _) = plan.pairs();
            let weight = 30 + 50 * pairs + 25 * plan.lines + 10;
            self.pace = slot * 0.8 / weight as f64;
            self.intent(&plan).with_context(|| format!("intent {i} ({plan:?})"))?;
        }
        Ok(())
    }

    fn intent(&mut self, plan: &Plan) -> anyhow::Result<()> {
        let (project, repos) = (self.projects[plan.project].0.clone(), self.projects[plan.project].1.clone());
        let mc_c = self.projects[plan.project].2.c.clone();
        let title = words::title(&mut self.r);
        let goal = words::sentence(&mut self.r, 18);
        let a = &self.machines[0];
        let intent = m("intent add", a.work().add_intent(&mc_c, &project, &NewIntent { title, goal, lead: None, size: plan.size }))?;
        if plan.end == End::Draft {
            return Ok(());
        }
        self.minutes(30);
        let x = plan.machine;
        let xme = self.machines[x].me.clone();
        m("delegate", self.machines[x].work().delegate(&mc_c, &intent, &xme, None, Some(&words::sentence(&mut self.r, 14))))?;
        // The team, on its machine: X1 claims the teamlead (the row made with the intent), its
        // launch completes.
        let session = format!("session-{}", self.r.u32(..));
        let mx = &self.machines[x];
        ran("team start", mx.work().start_teams(&mx.me))?;
        let lead = m("teamlead", mx.b.read(|v| agents::role(mx.b, v, &project, Some(&intent))))?.ok_or_else(|| anyhow!("no teamlead row"))?.id;
        m("launched", mx.b.write(|u| work::launched(mx.b, u, &mx.me, &intent, Ok(()))))?;
        let mut la = mx.agent(&lead)?;
        la.state = AgentState::Idle;
        la.state_since = self.now;
        la.runs_model = Some("made-up-model-2".into());
        la.runs_version = Some("0.9.1".into());
        la.session = Some(session);
        mx.put_agent(&la)?;
        let lr = agents::reference(&la);
        let tl = Member { c: mx.caller(&lr)?, a: lr };
        let mut workers = Vec::new();
        for w in 0..plan.workers {
            workers.push(self.new_agent(x, &project, RoleScope::Worker(intent.clone()), &format!("worker-{}", w + 1), AgentState::Idle, None)?);
        }
        // Lines, one in each of the project's repositories and then a spike in its first; where a
        // repository is a local one of another machine, a spike too.
        // Each with its branch, if that is to be merged: a spike's never is.
        let mut lines: Vec<(LineId, Option<String>)> = Vec::new();
        for l in 0..plan.lines.max(1) {
            let repo = match repos.get(l % (repos.len() + 1)) {
                Some(r) if self.usable(r, x)? => Some(r),
                _ => None,
            };
            let branch = match repo {
                Some(_) => format!("feat/{}-{l}", self.r.u32(1000..9999)),
                None => format!("spike/{}-{l}", self.r.clone().u32(1000..9999)),
            };
            let new = NewLine { title: words::title(&mut self.r), purpose: Some(words::sentence(&mut self.r.clone(), 12)), repository: Some(repo.unwrap_or(&repos[0]).clone()), branch, base: "main".into(), worktree: None };
            lines.push((m("line add", self.machines[x].work().add_line(&tl.c, &intent, &new))?, repo.map(|_| new.branch.clone())));
        }
        self.tasks(plan, x, &intent, &tl, &workers, &lines)?;
        self.chatter(plan, x, &intent, &tl, &workers)?;
        match plan.end {
            End::Live => self.live(x, &tl, &workers),
            End::Abandoned => {
                self.end_team(x, &tl, &workers, &intent, &lines, false)?;
                m("abandon", self.machines[0].work().abandon(&mc_c, &intent, Some("superseded by a later plan")))?;
                Ok(())
            }
            _ => {
                self.end_team(x, &tl, &workers, &intent, &lines, true)?;
                m("intent done", self.machines[0].work().done(&mc_c, &intent, Some(&words::sentence(&mut self.r, 10))))?;
                self.read_all(&intent)
            }
        }
    }

    /// Whether repository `r` can be worked in on machine `x`.
    fn usable(&self, r: &RepositoryId, x: usize) -> anyhow::Result<bool> {
        let a = &self.machines[0];
        let repo = a.b.read(|v| projects::repository(a.b, v, r)).with_context(|| format!("repository {r}"))?.ok_or_else(|| anyhow!("repository {r} is not there"))?;
        Ok(match repo.source {
            Source::Remote { .. } => true,
            Source::Local { machine, .. } => machine == self.machines[x].me,
        })
    }

    /// The tasks of an intent: implements, each reviewed; the reviews find the findings,
    /// which are decided; a live intent leaves its last ones open.
    fn tasks(&mut self, plan: &Plan, x: usize, intent: &IntentId, tl: &Member, workers: &[Member], lines: &[(LineId, Option<String>)]) -> anyhow::Result<()> {
        let (pairs, open_from) = plan.pairs();
        let reviews = split(plan.findings, open_from.max(1));
        let project = self.machines[x].b.read(|v| work::intent_project(self.machines[x].b, v, intent))?.ok_or_else(|| anyhow!("no project"))?;
        // The user has findings put off done together, once, in a live intent: one of them by the
        // next implementation delivered.
        let mut causes: Option<Vec<FindingId>> = None;
        for k in 0..pairs {
            if causes.is_none() && plan.end == End::Live && k < open_from {
                causes = self.pick(x, intent)?;
            }
            self.minutes(20);
            let line = Some(lines[k % lines.len()].0.clone());
            let w = &workers[k % workers.len()];
            let reviewer = &workers[(k + 1) % workers.len()];
            let mx = &self.machines[x];
            let new = NewTask { kind: Kind::Implement, subkind: None, title: words::title(&mut self.r), text: words::sentence(&mut self.r, 30), line: line.clone(), blind: false, after: Vec::new(), reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: causes.as_mut().map(std::mem::take).unwrap_or_default(), options: Vec::new(), blocks: None, commit: None };
            let task = m("task add", mx.work().add_task(&tl.c, intent, &new))?;
            m("assign", mx.work().assign(&tl.c, &task, &w.a.id))?;
            if k >= open_from {
                // Still open: the first ones started, a follow-up waiting after each.
                if k < open_from + 2 {
                    m("task start", mx.work().start_task(&w.c, &task))?;
                }
                let next = NewTask { kind: Kind::Implement, subkind: None, title: words::title(&mut self.r), text: words::sentence(&mut self.r, 12), line, blind: false, after: vec![task], reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: None };
                m("follow-up add", self.machines[x].work().add_task(&tl.c, intent, &next))?;
                continue;
            }
            m("task start", mx.work().start_task(&w.c, &task))?;
            self.minutes(30);
            let mx = &self.machines[x];
            m("evidence", mx.work().add_evidence(&w.c, &task, "cargo test --workspace", &format!("{} passed", self.r.u32(10..900)), Some(work::Outcome::Passed)))?;
            let note = words::message(&mut self.r, 30);
            let _ = m("deliver", mx.work().deliver(&w.c, &task, &work::Delivery { outputs: vec![note.into()], findings: Vec::new(), reviewed_sha: None }))?;
            // Its review.
            let kinds = Kind::Review.subkinds();
            let blind = k % 10 == 0 && plan.end != End::Live;
            let new = NewTask { kind: Kind::Review, subkind: Some(kinds[k % kinds.len()].into()), title: format!("Review: {}", words::title(&mut self.r)), text: words::sentence(&mut self.r, 12), line, blind, after: vec![task.clone()], reviews: Some(task.clone()), inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: None };
            let review = m("review add", mx.work().add_task(&tl.c, intent, &new))?;
            let made_for;
            let reviewer = if blind {
                // T6a: the worker made for the review and given it in one unit; then its row as
                // the generator has every agent's, idle.
                let name = format!("reviewer-{}", k + 1);
                let harness = ["codex", "claude"][self.r.usize(..2)];
                let new = work::NewWorker { name: name.clone(), harness: harness.into(), model: None, dir: None };
                let id = m("review assign", self.machines[x].work().assign_new(&tl.c, &review, &new))?;
                made_for = self.put_new_agent(x, id, &project, RoleScope::Worker(intent.clone()), &name, harness, AgentState::Idle, Some(&review))?;
                &made_for
            } else {
                m("review assign", self.machines[x].work().assign(&tl.c, &review, &reviewer.a.id))?;
                reviewer
            };
            let mx = &self.machines[x];
            m("review start", mx.work().start_task(&reviewer.c, &review))?;
            // A stream of its own: the rest of the store stays as it was before findings had fields.
            let mut fields = Rng::with_seed(seeded::of(self.seed, &format!("finding fields {review}")));
            let findings: Vec<NewFinding> = (0..reviews[k.min(reviews.len() - 1)]).map(|_| ([Level::P1, Level::P2, Level::P3][self.r.usize(..3)], words::sentence(&mut self.r, 16))).map(|(level, text)| finding(&mut fields, level, text)).collect();
            let sha = words::sha(&mut self.r);
            let found = m("review deliver", mx.work().deliver(&reviewer.c, &review, &work::Delivery { outputs: vec![words::sentence(&mut self.r, 20).into()], findings, reviewed_sha: Some(sha) }))?;
            for f in found {
                let d = [FindingState::Accepted, FindingState::Rejected, FindingState::Deferred][self.r.usize(..3)];
                let d = if d == FindingState::Accepted && fields.u8(..4) == 0 { FindingState::Revised } else { d };
                m("decide", mx.work().decide(&tl.c, &f, d, Some("decided in the review round")))?;
            }
            if blind {
                // Its one review done, the worker made for it is closed.
                self.blind_done.push(reviewer.a.id.clone());
            }
        }
        // An odd task: a design, tests or research, in turn.
        if plan.tasks % 2 == 1 || plan.tasks == 1 {
            let new = NewTask { kind: [Kind::Design, Kind::Tests, Kind::Research][self.odd % 3], subkind: None, title: words::title(&mut self.r), text: words::sentence(&mut self.r, 20), line: Some(lines[0].0.clone()), blind: false, after: Vec::new(), reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: None };
            self.odd += 1;
            let mx = &self.machines[x];
            let research = m("research add", mx.work().add_task(&tl.c, intent, &new))?;
            if plan.end != End::Live {
                let w = &workers[0];
                m("research assign", mx.work().assign(&tl.c, &research, &w.a.id))?;
                m("research start", mx.work().start_task(&w.c, &research))?;
                let _ = m("research deliver", mx.work().deliver(&w.c, &research, &work::Delivery { outputs: vec![words::message(&mut self.r, 50).into()], findings: Vec::new(), reviewed_sha: None }))?;
            }
        }
        if plan.gate {
            let mx = &self.machines[x];
            let new = NewTask { kind: Kind::Gate, subkind: Some("test".into()), title: "Try the build on a real device".into(), text: "Run `/usr/local/bin/app --check` and say what it prints.".into(), line: Some(lines[0].0.clone()), blind: false, after: Vec::new(), reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: None };
            let gate = m("gate add", mx.work().add_task(&tl.c, intent, &new))?;
            ran("gate waits", mx.work().make_gates_wait(&mx.me))?;
            let _ = gate;
        }
        Ok(())
    }

    /// The agents' and the user's words in an intent's channel and its first task's thread.
    fn chatter(&mut self, plan: &Plan, x: usize, intent: &IntentId, tl: &Member, workers: &[Member]) -> anyhow::Result<()> {
        let thread_root = if plan.thread > 0 {
            let mx = &self.machines[x];
            let tasks = mx.b.read(|v| work::tasks(mx.b, v, &tl.c, intent)).map_err(|e| anyhow!("{e}"))?;
            tasks.first().map(|t| t.task.thread_root.clone())
        } else {
            None
        };
        let mut left = plan.chatter;
        let mut in_thread = plan.thread;
        while left + in_thread > 0 {
            let root = if in_thread > 0 { thread_root.clone() } else { None };
            let n = if root.is_some() { in_thread.min(BATCH) } else { left.min(BATCH) };
            // Whose batch: a worker or the teamlead on the team's machine; now and then the
            // user on the first machine.
            let pick = self.r.usize(..10);
            let place = Place { channel: Channel::Intent(intent.clone()), root: root.clone() };
            if pick == 0 {
                self.post_user(place, n, workers, tl)?;
            } else {
                let who = if pick < 4 { tl } else { &workers[self.r.usize(..workers.len())] };
                self.post_agent(who, place, n, tl, workers)?;
            }
            if root.is_some() {
                in_thread -= n;
            } else {
                left -= n;
            }
        }
        Ok(())
    }

    fn post_agent(&mut self, who: &Member, place: Place, n: usize, tl: &Member, workers: &[Member]) -> anyhow::Result<()> {
        let texts: Vec<String> = (0..n).map(|_| words::message(&mut self.r, self.p.long_messages)).collect();
        let to: Vec<Option<Recipient>> = (0..n)
            .map(|i| match i % 4 {
                0 => Some(Recipient::Agent(if who.a.id == tl.a.id { workers[self.r.usize(..workers.len())].a.id.clone() } else { tl.a.id.clone() })),
                1 if i % 8 == 1 => Some(Recipient::Human),
                _ => None,
            })
            .collect();
        self.tick(Duration::from_secs(5));
        // Written on the first machine, as all chat is (one writer).
        let a = &self.machines[0];
        a.b.write(|u| -> anyhow::Result<()> {
            let scope = access::chat::scope(&who.c.principal(<Sqlite as Backend>::view(u))?)?;
            for (text, to) in texts.iter().zip(&to) {
                let routed = match to {
                    None => Routed::Quiet(Quiet::Nobody),
                    Some(Recipient::Human) => Routed::Quiet(Quiet::Human),
                    Some(Recipient::Agent(id)) => Routed::To(Addressee::Agent(id.clone())),
                    Some(Recipient::Manager) => Routed::To(Addressee::Manager),
                    Some(Recipient::Teamlead) => Routed::To(Addressee::Teamlead),
                };
                a.post(u, &scope, place.clone(), text, routed)?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn post_user(&mut self, place: Place, n: usize, workers: &[Member], tl: &Member) -> anyhow::Result<()> {
        let texts: Vec<String> = (0..n).map(|_| words::message(&mut self.r, 1)).collect();
        let to: Vec<AgentId> = (0..n).map(|i| if i % 2 == 0 { tl.a.id.clone() } else { workers[self.r.usize(..workers.len())].a.id.clone() }).collect();
        self.tick(Duration::from_secs(5));
        let a = &self.machines[0];
        let user = &self.user;
        a.b.write(|u| -> anyhow::Result<()> {
            let scope = access::chat::scope(&user.principal(<Sqlite as Backend>::view(u))?)?;
            for (text, agent) in texts.iter().zip(&to) {
                a.post(u, &scope, place.clone(), text, Routed::To(Addressee::Agent(agent.clone())))?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// One message of the user's to `to`, on the first machine.
    fn post_user_to(&mut self, place: Place, text: &str, to: &Member) -> anyhow::Result<()> {
        self.tick(Duration::from_secs(5));
        let a = &self.machines[0];
        let user = &self.user;
        a.b.write(|u| -> anyhow::Result<()> {
            let scope = access::chat::scope(&user.principal(<Sqlite as Backend>::view(u))?)?;
            a.post(u, &scope, place.clone(), text, Routed::To(Addressee::Agent(to.a.id.clone())))
        })
    }

    /// The end of a team: lines closed and merged, workers closed, the team finished (or,
    /// abandoned, its team stopped), the teamlead closed.
    fn end_team(&mut self, x: usize, tl: &Member, workers: &[Member], intent: &IntentId, lines: &[(LineId, Option<String>)], merge: bool) -> anyhow::Result<()> {
        for w in workers {
            self.settle(x, &w.a.id, 0)?;
        }
        self.settle(x, &tl.a.id, 0)?;
        let blind = std::mem::take(&mut self.blind_done);
        for w in workers.iter().map(|w| &w.a.id).chain(&blind) {
            self.settle(x, w, 0)?;
            self.close_agent(w, None)?;
        }
        let mut requests = Vec::new();
        for (line, branch) in lines {
            self.minutes(10);
            let mx = &self.machines[x];
            let _ = m("line close", mx.work().close_line(&tl.c, line, &words::sentence(&mut self.r, 14)))?;
            if let Some(branch) = branch.as_ref().filter(|_| merge) {
                let sha = words::sha(&mut self.r);
                self.agree(x, &tl.c, intent, line, &sha)?;
                requests.push(m("merge request", self.machines[x].merges().request(&tl.c, line, branch, &sha))?);
            }
        }
        if !requests.is_empty() {
            for id in &requests {
                self.minutes(15);
                let sha = words::sha(&mut self.r);
                m("merge done", self.machines[x].merges().done(&tl.c, id, &sha, if self.r.bool() { Way::FastForward } else { Way::MergeCommit }))?;
            }
        }
        if merge {
            let _ = m("team finish", self.machines[x].work().finish_team(&tl.c, intent, &words::message(&mut self.r, 50)))?;
        }
        // What was sent to the teamlead up to here is taken in before it ends.
        self.settle(x, &tl.a.id, 0)?;
        let turns = self.turns().max(6);
        self.close_agent(&tl.a.id, Some(turns))?;
        Ok(())
    }

    /// A live intent: its agents stay, as the daemon that ran them left them when it stopped;
    /// some deliveries are still on their way. The workers' states go round [`LIVE`] across
    /// the run, so that a small profile has each. The first teamlead of the first machine is
    /// left one message, which its fake harness's script holds a turn open on once `serve`
    /// starts it again (page.md 21.5): an agent at work, made by the harness, not by a row.
    fn live(&mut self, x: usize, tl: &Member, workers: &[Member]) -> anyhow::Result<()> {
        let turns = self.turns();
        for (i, w) in workers.iter().enumerate() {
            self.settle(x, &w.a.id, i % 3)?;
            let state = LIVE[self.live_workers % LIVE.len()];
            self.live_workers += 1;
            let last = match state {
                AgentState::Working => output::Last::Working,
                AgentState::Stopped => output::Last::Stopped,
                _ => output::Last::Idle,
            };
            self.lived(x, &w.a.id, turns, last, None)?;
            let mut a = self.machines[x].agent(&w.a.id)?;
            a.state = state;
            a.state_since = self.now;
            self.machines[x].put_agent(&a)?;
        }
        let hold = x == 0 && self.held.is_none();
        self.settle(x, &tl.a.id, if hold { 0 } else { 1 })?;
        self.lived(x, &tl.a.id, turns.max(8), output::Last::Idle, None)?;
        if hold {
            let intent = tl.a.intent.clone().ok_or_else(|| anyhow!("a teamlead without an intent"))?;
            self.held = Some((tl.a.project.clone(), intent.clone()));
            let place = Place { channel: Channel::Intent(intent), root: None };
            self.post_user_to(place, HOLD, tl)?;
        }
        Ok(())
    }

    /// The user has read an ended intent's channel to its end.
    fn read_all(&mut self, intent: &IntentId) -> anyhow::Result<()> {
        let a = &self.machines[0];
        let user = &self.user;
        let place = Place { channel: Channel::Intent(intent.clone()), root: None };
        a.b.write(|u| -> anyhow::Result<()> {
            let view = <Sqlite as Backend>::view(u);
            let scope = access::chat::scope(&user.principal(view)?)?;
            let page = a.chat.read(view, &scope, place.clone(), None, 1).map_err(|e| anyhow!("read: {e}"))?;
            if let Some(msg) = page.messages.first() {
                a.chat.mark_read(u, &scope, place.clone(), msg.pos).map_err(|e| anyhow!("mark read: {e}"))?;
            }
            Ok(())
        })
    }

    /// The projects' to-dos (A6), a kind added after the others and written after them, on
    /// its own stream (`seeded::kind`): its ids, its time and its words (a generator seeded
    /// with the seed and the kind's name) are its own, so the rows of every kind before it are
    /// what they were without it. Their times are spread over the profile's days from its
    /// first; by turns of the projects, each added by the user or the manager, through
    /// `projects`' commands: the open ones (every fifth archived once and restored, to the
    /// end of the order; the last moved to the front of its project's order), the archived
    /// ones, then the started ones, each started by the user an hour after it was added: a
    /// draft and its record card (W18a), beside the profile's intents and messages.
    fn todos(&mut self) -> anyhow::Result<()> {
        let seed = self.seed;
        workriver_unit::seeded::kind("todo", || self.todos_on_their_stream(seed))
    }

    fn todos_on_their_stream(&mut self, seed: u64) -> anyhow::Result<()> {
        let mut r = Rng::with_seed(workriver_unit::seeded::of(seed, "todo"));
        let (open, archived, started) = (self.p.open_todos, self.p.archived_todos, self.p.started_todos);
        let total = open + archived + started;
        let step = Duration::from_secs(self.p.days * 86_400) / (total as u32 + 2);
        let begin = UNIX_EPOCH + Duration::from_secs(BEGIN);
        let at = |k: usize, r: &mut Rng| begin + step * (k as u32 + 1) + Duration::from_secs(r.u64(0..600));
        let mut last = None;
        for k in 0..total {
            let t0 = at(k, &mut r);
            workriver_unit::seeded::set(t0);
            let (project, mgr) = {
                let p = &self.projects[k % self.projects.len()];
                (p.0.clone(), p.2.c.clone())
            };
            let by = if k % 3 == 0 { self.user.clone() } else { mgr };
            let new = NewTodo { title: words::title(&mut r), text: words::sentence(&mut r, 12), size: SIZES[(k + 1) % SIZES.len()] };
            let a = &self.machines[0];
            let t = m("todo add", projects::add_todo(a.b, &by, &project, &new))?;
            if k >= open + archived {
                workriver_unit::seeded::set(t0 + Duration::from_secs(3600));
                m("todo start", projects::start_todo(a.b, &self.user, &t, &a.work()))?;
                continue;
            }
            workriver_unit::seeded::set(t0 + Duration::from_secs(600));
            if k >= open || k % 5 == 2 {
                m("todo archive", projects::archive_todo(a.b, &by, &t))?;
            }
            if k < open && k % 5 == 2 {
                m("todo restore", projects::restore_todo(a.b, &self.user, &t))?;
            }
            if k < open {
                last = Some((t, by, t0));
            }
        }
        if let Some((t, by, t0)) = last {
            workriver_unit::seeded::set(t0 + Duration::from_secs(1200));
            let a = &self.machines[0];
            m("todo rank", projects::rank_todo(a.b, &by, &t, 0))?;
        }
        Ok(())
    }

    /// The ends of a delivery the kinds before never reach (page.md section 9), a kind
    /// added after the to-dos, on its own stream (`seeded::kind`). On the profile's last day
    /// the user sends each project's manager one message for each of [`RECEIPTS`], and its
    /// sidecar states that end (a take-back asked first); and three workers of its own cannot
    /// use their harness (runtime.md 6), written by `agents::dev` as every agent's state is.
    fn receipts(&mut self) -> anyhow::Result<()> {
        let seed = self.seed;
        workriver_unit::seeded::kind("receipt", || self.receipts_on_their_stream(seed))
    }

    fn receipts_on_their_stream(&mut self, seed: u64) -> anyhow::Result<()> {
        let mut r = Rng::with_seed(workriver_unit::seeded::of(seed, "receipt"));
        let day = UNIX_EPOCH + Duration::from_secs(BEGIN + (self.p.days - 1) * 86_400);
        let managers: Vec<(ProjectId, AgentId)> = self.projects.iter().map(|p| (p.0.clone(), p.2.a.id.clone())).collect();
        let a = &self.machines[0];
        let user = &self.user;
        let scope = |u: &mut crate::store::Unit<'_>| -> anyhow::Result<workriver_chat::Scope> { Ok(access::chat::scope(&user.principal(<Sqlite as Backend>::view(u))?)?) };
        let mut k = 0;
        for (project, manager) in &managers {
            let generation = a.agent(manager)?.generation;
            for (state, reason) in RECEIPTS {
                workriver_unit::seeded::set(day + Duration::from_secs(600 * k + r.u64(0..300)));
                k += 1;
                let place = Place { channel: Channel::Project(project.clone()), root: None };
                let text = words::message(&mut r, 1);
                a.b.write(|u| {
                    let scope = scope(u)?;
                    a.post(u, &scope, place.clone(), &text, Routed::To(Addressee::Agent(manager.clone())))
                })?;
                // The message just written: its manager's newest waiting row.
                let thing = a.b.read(|v| -> anyhow::Result<ThingId> {
                    let rows = delivery::dev::not_ended(a.b, v, manager)?;
                    let newest = rows.into_iter().filter(|d| d.kind == delivery::Kind::Message && d.state == DState::Waiting).max_by_key(|d| d.no);
                    newest.map(|d| d.thing).ok_or_else(|| anyhow!("the message to {manager} has no row waiting"))
                })?;
                if state == DState::TakenBack {
                    let message = MessageId::parse(thing.as_str()).map_err(|_| anyhow!("thing {thing} is no message id"))?;
                    a.b.write(|u| {
                        let scope = scope(u)?;
                        a.chat.request_void(u, &scope, message.clone()).map_err(|e| anyhow!("{e}"))
                    })?;
                }
                let given = a.b.read(|v| a.deliveries.given_one(v, &thing).map_err(|e| anyhow!("{e}")))?.ok_or_else(|| anyhow!("the message {thing} is not given"))?.id;
                let st = Statement { id: given, state, reason: reason.map(str::to_string), generation: Some(generation), turn: None };
                a.b.write(|u| a.deliveries.stated(u, manager, &st).map_err(|e| anyhow!("{e}")))?;
            }
        }
        // Any live intent on the first machine will do for these three workers.
        // Reuse the one given HOLD so the choice repeats with the seed.
        // The first two cannot use their harness because its
        // sign-in expired, the third because of its quota (runtime.md 6). Rows of their own:
        // no earlier agent's row moves. The third is on its second start: its first was lost
        // and never closed (the inputs' kind closes it, the user's close of a start that is
        // over).
        let (project, intent) = self.held.as_ref().ok_or_else(|| anyhow!("no live intent on the first machine"))?;
        let dir = projects::project_dir(&a.root, project).display().to_string();
        for (i, reason) in [agents::SIGN_IN, agents::SIGN_IN, "quota"].into_iter().enumerate() {
            let since = day + Duration::from_secs(3600 * (i as u64 + 1));
            workriver_unit::seeded::set(since);
            let w = Agent {
                id: <AgentId as crate::ids::Fresh>::new(),
                machine: Some(a.me.clone()),
                project: project.clone(),
                scope: RoleScope::Worker(intent.clone()),
                name: format!("worker-out-{}", i + 1),
                start: Some(Start { harness: "codex".into(), model: None, dir: dir.clone(), started_by: By::Workriver }),
                runs_model: Some("made-up-model-2".into()),
                runs_version: Some("0.9.1".into()),
                session: Some(format!("session-out-{}", r.u32(..))),
                generation: if i == 2 { 2 } else { 1 },
                turn: 0,
                ended_turn: None,
                state: AgentState::Idle,
                state_since: since,
                unusable_reason: Some(reason.to_string()),
                unusable_since: Some(since),
                closed_generation: None,
                close_outcome: None,
                start_error: None,
                harness_error: None,
                launch_try: None,
                blind: None,
                up_since: None,
                short_runs: 0,
            };
            a.put_agent(&w)?;
        }
        Ok(())
    }

    /// The managers' words in their project channels, up to the profile's messages.
    fn top_up(&mut self) -> anyhow::Result<()> {
        let have = crate::store::seed::messages(self.page().b)? as usize;
        let mut left = self.p.messages.saturating_sub(have);
        let mut k = 0;
        while left > 0 {
            let n = left.min(BATCH);
            let (project, mgr) = { let p = &self.projects[k % self.projects.len()]; (p.0.clone(), p.2.c.clone()) };
            let texts: Vec<String> = (0..n).map(|_| words::message(&mut self.r, self.p.long_messages)).collect();
            let a = &self.machines[0];
            self.now += Duration::from_secs(60);
            workriver_unit::seeded::set(self.now);
            a.b.write(|u| -> anyhow::Result<()> {
                let view = <Sqlite as Backend>::view(u);
                let scope = access::chat::scope(&mgr.principal(view)?)?;
                for text in &texts {
                    a.post(u, &scope, Place { channel: Channel::Project(project.clone()), root: None }, text, Routed::Quiet(Quiet::Nobody))?;
                }
                Ok(())
            })?;
            left -= n;
            k += 1;
        }
        Ok(())
    }
}
