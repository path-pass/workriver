//! `workriver-next seed --data <dir> --profile small|year|demo --seed N` (page.md 21.3, A0;
//! perf.md 5): a new data directory holding a profile of made-up records, written through
//! the owners' functions, each row on the stream the writer matrix gives it (data.md 2).
//!
//! **How.** Every machine of the profile has a store of its own: the page machine's is the
//! one in `<dir>`, the others' are in a temporary directory. A record is written on the
//! machine that writes it, by the principal that writes it (the user and the managers on the
//! page machine, a team on its machine), through the module's command; what one machine
//! wrote reaches the other as the exchange would carry it, packet by packet (N5 builds the
//! exchange; here the project stream goes to every machine and each machine's stream to the
//! page machine). What only the consumer writes (an agent's state, a delivery's state past
//! its arrival) is written by `agents::dev` and `delivery::dev`, the owners' own writers of
//! those rows. The agents' output files are written by the sidecar crate's writer, for the
//! agents of the page machine.
//!
//! **The same seed, the same rows.** The ids and every time come from the seed
//! (`workriver_unit::seeded`, `dev::clock`); the content from a generator seeded with it;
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

mod output;
pub mod profile;
mod words;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, anyhow, bail};
use fastrand::Rng;
use workriver_chat::{AuthorTurn, Channel, Chat, Place, Recipient, Routing};
use workriver_store::{Sqlite, Stream};
use workriver_unit::{Backend, Side};

use super::stand::Stand;
use crate::access::{self, AgentRef, Bound, Caller, Connection, Principal, Role, Standing};
use crate::agents::{self, Agent, AgentObjects, AgentState, By};
use crate::delivery::{self, ChatNotices, Deliveries, Kind as DKind, Origin, Sender, State as DState};
use crate::ids::{AgentId, IntentId, LineId, MachineId, ProjectId, RepositoryId, TaskId, ThingId};
use crate::inputs::Counter;
use crate::merges::{self, Merges, Way};
use crate::projects::{self, Approvals, Here, How, Model, NewProject, NewTodo, PageMachine, Size, Source};
use crate::work::{self, FindingState, Kind, Level, NewFinding, NewIntent, NewLine, NewTask, Work};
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
    /// Rows per table of the page machine's store.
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
    stand: &'static Stand,
    here: &'static Here<Sqlite>,
    posts: &'static work::ChatPosts<'static, Sqlite>,
    merge_posts: &'static merges::ChatPosts<'static, Sqlite>,
    deliveries: &'static Deliveries<'static, Sqlite>,
}

fn leak<T>(t: T) -> &'static T {
    // The generator runs once per process, and the modules borrow for that long.
    Box::leak(Box::new(t))
}

impl Mach {
    fn open(data: &Path, me: MachineId, name: &'static str, page: &std::sync::Arc<std::sync::Mutex<Option<PageMachine>>>, serving: bool) -> anyhow::Result<Mach> {
        let shared = std::sync::Arc::new(Sqlite::open(&data.join("workriver.sqlite"), &me, &super::schema()).context("the store cannot be opened")?);
        let b: &'static Sqlite = leak::<std::sync::Arc<Sqlite>>(std::sync::Arc::clone(&shared));
        let chat: &'static Chat<Sqlite> = leak(Chat::new(shared, |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| work::team_of(b, v, i)));
        // The page machine's agents' places are under its data directory, where `serve` starts
        // them; another machine's are under a made-up one, the same in every run and nobody's
        // path (nothing starts them here).
        let root = if serving { data.to_path_buf() } else { Path::new("/srv/workriver").join(name) };
        let stand: &'static Stand = leak(Stand::new(b, chat, root.clone()));
        let p = std::sync::Arc::clone(page);
        let here: &'static Here<Sqlite> = leak(Here { me: me.clone(), service_runs: serving, remembered: Box::new(move |_| Ok(p.lock().unwrap().clone())) });
        let posts = leak(work::ChatPosts { b, chat, counter: stand });
        let merge_posts = leak(merges::ChatPosts { b, chat, counter: stand });
        let me_s: &'static MachineId = leak(me.clone());
        let objects = leak(AgentObjects { b, me: me_s, others: stand });
        let notices = leak(ChatNotices { b, chat, counter: stand, facts: stand });
        let deliveries = leak(Deliveries { b, chat, objects, notices, facts: stand });
        // The seeded clock on this store's one write connection.
        b.write(&Side::Machine(me.clone()), |u| super::clock::install(u.conn()).map_err(workriver_store::fault))?;
        Ok(Mach { me, name, data: data.to_path_buf(), root, b, chat, stand, here, posts, merge_posts, deliveries })
    }

    fn side(&self) -> Side {
        Side::Machine(self.me.clone())
    }

    fn work(&self) -> Work<'_, Sqlite> {
        Work { b: self.b, here: self.here, others: self.stand, posts: self.posts }
    }

    fn merges(&self) -> Merges<'_, Sqlite> {
        Merges { b: self.b, here: self.here, posts: self.merge_posts }
    }

    /// An agent's caller, from a token of its generation issued on its machine.
    fn caller(&self, a: &AgentRef) -> anyhow::Result<Calling> {
        let bound = Bound::Agent { agent: a.id.clone(), generation: a.generation };
        let secret = self.b.write(&self.side(), |u| access::issue(self.b, u, &bound)).map_err(|e| anyhow!("a token for {}: {e}", a.id))?;
        let cred = access::authenticate(self.b, secret.expose()).map_err(|e| anyhow!("{e}"))?;
        Ok(Caller::new(cred, Connection::default(), self.stand))
    }

    fn agent(&self, id: &AgentId) -> anyhow::Result<Agent> {
        self.b.read(|v| agents::agent(self.b, v, id))?.ok_or_else(|| anyhow!("agent {id} is not here"))
    }

    fn put_agent(&self, a: &Agent) -> anyhow::Result<()> {
        Ok(self.b.write(&Side::Machine(a.machine.clone()), |u| agents::dev::put_agent(self.b, u, a))?)
    }
}

/// An error of a module as this run's.
fn m<T, E: std::fmt::Display>(what: &str, r: Result<T, E>) -> anyhow::Result<T> {
    r.map_err(|e| anyhow!("{what}: {e}"))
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

/// Where a run's time went, beside the owners' commands: carrying packets between the
/// machines' stores, chat placing what arrived, delivery arriving messages, writing the
/// output files.
#[derive(Debug, Default, Clone, Copy)]
pub struct Spent {
    pub forward: Duration,
    pub order: Duration,
    pub arrive: Duration,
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
    output_files: usize,
    output_rows: usize,
    /// Where the run's time went, beside the owners' commands.
    spent: Spent,
    /// The machine of the team at work: the side that orders its channel.
    focus: usize,
    /// The workers made for a blind review whose review is delivered.
    blind_done: Vec<AgentId>,
    /// Seconds of the clock for one minute of [`Gen::minutes`]: what fits an intent's work
    /// into its share of the profile's days.
    pace: f64,
    /// The live intents' workers so far: their states go round the cycle across the run.
    live_workers: usize,
    /// Whether a teamlead of the page machine has been left the message that holds its turn.
    held: bool,
}

/// Writes profile `p` with `seed` into the new data directory `data`.
pub fn run(data: &Path, p: Profile, seed: u64) -> anyhow::Result<Report> {
    let began = Instant::now();
    p.check().map_err(|e| anyhow!("{e}"))?;
    // The records name the directory (an agent's place is under it): named whole.
    let data = &std::path::absolute(data).with_context(|| format!("{} cannot be made absolute", data.display()))?;
    if data.join("workriver.sqlite").exists() {
        bail!("{} holds a store already: seed writes a new data directory", data.display());
    }
    let at = UNIX_EPOCH + Duration::from_secs(BEGIN);
    workriver_unit::seeded::start(seed, at);
    // The directory and its machine (the seed's first id), held until the run ends: no daemon
    // opens it meanwhile.
    let result = super::claim(data).and_then(|claim| {
        claim.seeded(data)?;
        generate(data, claim.me.clone(), p, seed, at)
    });
    workriver_unit::seeded::stop();
    let (p, files, rows, counted, spent) = result?;
    let bytes = ["workriver.sqlite", "workriver.sqlite-wal"].iter().filter_map(|f| std::fs::metadata(data.join(f)).ok()).map(|m| m.len()).sum();
    Ok(Report { profile: p.name, seed, seconds: began.elapsed().as_secs_f64(), rows: counted, bytes, output_files: files, output_rows: rows, spent })
}

/// Rows per synced and local table of a store, by name.
fn count(b: &Sqlite) -> anyhow::Result<Vec<(String, i64)>> {
    Ok(b.read(|v| -> Result<Vec<(String, i64)>, workriver_unit::Fault> {
        let names: Vec<String> = {
            let mut st = v.conn().prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name").map_err(workriver_store::fault)?;
            st.query_map([], |r| r.get(0)).map_err(workriver_store::fault)?.collect::<Result<_, _>>().map_err(workriver_store::fault)?
        };
        names.into_iter().map(|n| Ok((n.clone(), v.conn().query_row(&format!("SELECT COUNT(*) FROM \"{n}\""), [], |r| r.get(0)).map_err(workriver_store::fault)?))).collect()
    })?)
}

fn generate(data: &Path, me: MachineId, p: Profile, seed: u64, at: SystemTime) -> anyhow::Result<(Profile, usize, usize, Vec<(String, i64)>, Spent)> {
    let others_dir = tempfile::tempdir().context("a temporary directory for the other machines")?;
    let page_machine = std::sync::Arc::new(std::sync::Mutex::new(None));
    let mut machines = Vec::new();
    for i in 0..p.machines {
        let (dir, me) = if i == 0 {
            (data.to_path_buf(), me.clone())
        } else {
            let d = others_dir.path().join(format!("m{i}"));
            workriver_sidecar::dir::private(&d, workriver_sidecar::dir::Policy::Check).map_err(|e| anyhow!("{e}"))?;
            (d, MachineId::parse(&workriver_unit::new_id()).expect("a UUIDv7 is a machine id"))
        };
        machines.push(Mach::open(&dir, me, words::MACHINES[i], &page_machine, i == 0)?);
    }
    let a = &machines[0];
    let secret = m("the user's standing", access::standing(a.b, &a.me, Standing::User))?;
    let user = Caller::new(m("the user", access::authenticate(a.b, secret.expose()))?, Connection::default(), a.stand);
    let not_serving = Here { me: a.me.clone(), service_runs: false, remembered: Box::new(|_| Ok(None)) };
    let n = m("take the page machine's role", projects::take_page_machine(a.b, &not_serving, &user, How::First))?;
    *page_machine.lock().unwrap() = Some(PageMachine { n, machine: a.me.clone() });
    let mut g = Gen { seed, r: Rng::with_seed(seed), machines, user, projects: Vec::new(), now: at, output_files: 0, output_rows: 0, blind_done: Vec::new(), focus: 0, spent: Spent::default(), p, pace: 60.0, live_workers: 0, held: false };
    g.setup()?;
    g.intents()?;
    g.top_up()?;
    g.finish()?;
    // The managers have taken in all but their newest message.
    let managers: Vec<AgentId> = g.projects.iter().map(|p| p.2.a.id.clone()).collect();
    for id in &managers {
        g.settle(0, id, 1)?;
        let turns = g.turns();
        g.lived(0, id, turns, output::Last::Idle, None)?;
    }
    // The kinds added later, each on its own stream, after every kind before them.
    g.todos()?;
    met(g.page().b, &g.p)?;
    let counted = count(g.page().b)?;
    Ok((g.p, g.output_files, g.output_rows, counted, g.spent))
}

/// What the run wrote against what the profile declares exactly: a run that missed a count is
/// refused, never reported as the profile.
fn met(b: &Sqlite, p: &Profile) -> anyhow::Result<()> {
    let want = [
        // The profile's intents and messages are those of the kinds before the to-dos: a
        // started to-do's draft and record card come beside them.
        ("intents", "SELECT COUNT(*) FROM intent WHERE id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)", p.intents),
        ("drafts", "SELECT COUNT(*) FROM intent WHERE state = 'draft' AND id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)", p.drafts),
        ("live intents", "SELECT COUNT(*) FROM intent WHERE state = 'delegated'", p.live),
        ("intents needing the user", "SELECT COUNT(DISTINCT intent_id) FROM task WHERE kind = 'gate' AND state = 'waiting'", p.needing_you),
        ("lines", "SELECT COUNT(*) FROM line", p.lines),
        ("tasks", "SELECT COUNT(*) FROM task", p.tasks),
        ("findings", "SELECT COUNT(*) FROM finding", p.findings),
        ("messages", "SELECT COUNT(*) FROM message WHERE record_kind IS NOT 'todo'", p.messages),
        ("agents", "SELECT COUNT(*) FROM agent", p.agents),
        ("live agents", "SELECT COUNT(*) FROM agent WHERE state <> 'closed'", p.live_agents),
        ("open to-dos", "SELECT COUNT(*) FROM todo WHERE state = 'open'", p.open_todos),
        ("archived to-dos", "SELECT COUNT(*) FROM todo WHERE state = 'archived'", p.archived_todos),
        ("started to-dos", "SELECT COUNT(*) FROM todo WHERE state = 'started'", p.started_todos),
        ("started to-dos' drafts", "SELECT COUNT(*) FROM todo t JOIN intent i ON i.id = t.intent_id AND i.state = 'draft' WHERE t.state = 'started'", p.started_todos),
        ("started to-dos' cards", "SELECT COUNT(*) FROM message WHERE record_kind = 'todo'", p.started_todos),
    ];
    let mut missed = Vec::new();
    for (what, sql, n) in want {
        let have: i64 = b.read(|v| v.conn().query_row(sql, [], |r| r.get(0)).map_err(workriver_store::fault))?;
        if have != n as i64 {
            missed.push(format!("{what} {have}, not {n}"));
        }
    }
    if missed.is_empty() { Ok(()) } else { bail!("profile {} cannot be met: {}", p.name, missed.join(", ")) }
}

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

    // ---- the exchange, as far as the generator needs it -------------------------------

    /// Sends what `from` wrote of `stream` and `to` has not, packet by packet.
    fn forward(from: &Mach, to: &Mach, stream: &Stream) -> anyhow::Result<()> {
        let have = to.b.read_handle().progress(stream)?.map_or(0, |p| p.mark.seq);
        let Some(packets) = from.b.read_handle().packets_after(stream, have)? else { bail!("{} trimmed its packets", from.name) };
        for packet in &packets {
            to.b.apply(packet).with_context(|| format!("{}'s packet on {}", from.name, to.name))?;
        }
        Ok(())
    }

    /// The project stream to every machine, each machine's stream to the page machine; then
    /// each side arrives the messages addressed to it, and the sides that order the channels
    /// now written in (P, and the machine of the team at work) place what arrived in them
    /// (chat's and delivery's reactions, as the daemon runs them). Placing walks every channel
    /// a side orders, so it runs only where something can wait to be placed; [`Gen::finish`]
    /// runs it on every side at the end.
    fn sync(&mut self) -> anyhow::Result<()> {
        self.exchange(Some(self.focus))
    }

    /// [`Gen::sync`] with no placing: what only needs the records to be across.
    fn pass(&mut self) -> anyhow::Result<()> {
        self.exchange(None)
    }

    /// Every side places what arrived.
    fn finish(&mut self) -> anyhow::Result<()> {
        for x in 1..self.machines.len() {
            self.exchange(Some(x))?;
        }
        self.exchange(Some(0))
    }

    fn exchange(&mut self, order: Option<usize>) -> anyhow::Result<()> {
        for _ in 0..2 {
            let began = Instant::now();
            let (page, rest) = self.machines.split_first().expect("a page machine");
            for o in rest {
                Self::forward(page, o, &Stream::PROJECT)?;
                Self::forward(o, page, &Stream::machine(&o.me))?;
            }
            self.spent.forward += began.elapsed();
            for i in 0..self.machines.len() {
                let mc = &self.machines[i];
                let mut sides = vec![mc.side()];
                if mc.here.service_runs {
                    sides.push(Side::Project);
                }
                for side in sides {
                    let s = side.clone();
                    if order == Some(i) || (order.is_some() && side == Side::Project) {
                        let began = Instant::now();
                        mc.b.write(&side, |u| mc.chat.order_arrived(u, &s, u32::MAX).map_err(|e| anyhow!("{e}")))?;
                        self.spent.order += began.elapsed();
                    }
                    let began = Instant::now();
                    mc.b.write(&side, |u| mc.deliveries.arrive_messages(u, true, 1_000_000).map_err(|e| anyhow!("{e}")))?;
                    self.spent.arrive += began.elapsed();
                }
            }
        }
        Ok(())
    }

    // ---- the projects -----------------------------------------------------------------

    fn setup(&mut self) -> anyhow::Result<()> {
        let names: Vec<(MachineId, &'static str)> = self.machines.iter().map(|x| (x.me.clone(), x.name)).collect();
        let a = &self.machines[0];
        for (id, name) in &names {
            m("machine add", projects::add_machine(a.b, a.here, &self.user, id, name))?;
        }
        // Each machine's harnesses, as X13 finds them: what a teamlead starts a worker with
        // (T6a's blind reviewers below). A kind of its own (`seeded::kind`): its ids and time
        // are its stream's, so the rows of the run's stream do not move for it.
        for mc in &self.machines {
            workriver_unit::seeded::kind("harness", || {
                for h in ["claude", "codex"] {
                    let row = agents::Harness {
                        machine: mc.me.clone(),
                        harness: h.into(),
                        path: Some(format!("/usr/local/bin/{h}")),
                        version: Some("0.9.1".into()),
                        models: None,
                        seen_at: crate::ids::now(),
                        passed_version: None,
                        check_result: None,
                        check_summary: None,
                        checked_at: None,
                        quota: agents::Quota::Ok,
                        quota_until: None,
                        quota_seen_at: None,
                    };
                    mc.b.write(&mc.side(), |u| agents::dev::put_harness(mc.b, u, &row))?;
                }
                Ok::<_, workriver_unit::Fault>(())
            })?;
        }
        for i in 0..self.p.projects {
            self.minutes(5);
            let a = &self.machines[0];
            let new = NewProject {
                title: words::PROJECTS[i % words::PROJECTS.len()].to_string(),
                manager: Model { harness: "claude".into(), model: None },
                lead: Model { harness: "codex".into(), model: Some("made-up-lead".into()) },
                approvals: if i % 2 == 0 { Approvals::Ask } else { Approvals::Auto },
            };
            let project = m("project add", projects::add_project(a.b, a.here, &self.user, &new))?;
            // Its agents' places on the page machine, as `serve` makes them.
            super::places(&a.data, &project)?;
            let mut repos = Vec::new();
            for (k, repo) in ["app", "infra", "docs"].iter().enumerate().take(2 + i % 2) {
                let source = if k == 1 && self.machines.len() > 1 {
                    Source::Local { path: format!("/srv/{}/{repo}", new.title), machine: self.machines[1].me.clone() }
                } else {
                    Source::Remote { url: format!("https://example.org/{}/{repo}.git", new.title) }
                };
                repos.push(m("repo add", projects::add_repository(a.b, a.here, &self.user, &project, repo, &source))?);
            }
            let manager = self.new_agent(0, &project, None, Role::Manager, "manager", AgentState::Idle, None)?;
            self.projects.push((project, repos, manager));
        }
        self.sync()
    }

    /// A new agent's row on machine `mi`, written by `agents` itself, and its caller.
    fn new_agent(&mut self, mi: usize, project: &ProjectId, intent: Option<&IntentId>, role: Role, name: &str, state: AgentState, blind: Option<&TaskId>) -> anyhow::Result<Member> {
        let harness = if role == Role::Manager { "claude" } else { ["codex", "claude"][self.r.usize(..2)] };
        self.put_new_agent(mi, <AgentId as crate::ids::Fresh>::new(), project, intent, role, name, harness, state, blind)
    }

    /// The row of a new agent `id` on machine `mi` as the generator has every agent (started by
    /// workriver, a made-up model, version and session), written by `agents` itself whole
    /// (made, or put over the row a claim made), and its caller.
    #[allow(clippy::too_many_arguments)]
    fn put_new_agent(&mut self, mi: usize, id: AgentId, project: &ProjectId, intent: Option<&IntentId>, role: Role, name: &str, harness: &str, state: AgentState, blind: Option<&TaskId>) -> anyhow::Result<Member> {
        let mc = &self.machines[mi];
        let dir = match role {
            Role::Manager => projects::manager_dir(&mc.root, project),
            _ => projects::project_dir(&mc.root, project),
        };
        let a = Agent {
            id,
            machine: mc.me.clone(),
            project: project.clone(),
            intent: intent.cloned(),
            role,
            name: name.to_string(),
            harness: harness.into(),
            model: None,
            dir: dir.display().to_string(),
            runs_model: Some("made-up-model-2".into()),
            runs_version: Some("0.9.1".into()),
            session: Some(format!("session-{}", self.r.u32(..))),
            generation: 1,
            turn: 0,
            ended_turn: None,
            state,
            state_since: self.now,
            quota_until: None,
            started_by: By::Workriver,
            closed_generation: None,
            close_outcome: None,
            start_error: None,
            launch_try: None,
            blind: blind.cloned(),
        };
        mc.put_agent(&a)?;
        let r = agents::reference(&a);
        let c = mc.caller(&r)?;
        Ok(Member { a: r, c })
    }

    /// An agent's end: its row `closed` by workriver at its generation, accounted for, its
    /// tokens ended with it (runtime.md 4.1), and the close's own row on the side that keeps
    /// its deliveries (agents::keeper), carried out. With `turns`, its output file first: that
    /// many turns ended, then the close.
    fn close_agent(&mut self, id: &AgentId, by_user: bool, closed_try: Option<i64>, turns: Option<u32>) -> anyhow::Result<()> {
        // The agent's own machine: its row is that machine's record (others hold copies).
        let mut mi = None;
        for (i, x) in self.machines.iter().enumerate() {
            let row = x.b.read(|v| agents::agent(x.b, v, id)).with_context(|| format!("agent {id} on {}", x.name))?;
            if row.is_some_and(|a| a.machine == x.me) {
                mi = Some(i);
                break;
            }
        }
        let mi = mi.ok_or_else(|| anyhow!("agent {id} is on none of the machines"))?;
        let mc = &self.machines[mi];
        let a = mc.agent(id)?;
        let keeper = agents::keeper(&a);
        let d = delivery::Delivery {
            kind: DKind::Close,
            thing: ThingId::new(),
            side: keeper.clone(),
            origin: Origin::Local,
            by: if by_user { Sender::User } else { Sender::System },
            recipient: None,
            project: a.project.clone(),
            intent: a.intent.clone(),
            agent: Some(a.id.clone()),
            generation: Some(a.generation),
            turn: None,
            request: None,
            at: None,
            order_no: 0,
            arrival_no: 0,
            state: DState::Effect,
            reason: None,
            handed_to: Some(a.generation),
            not_made: 0,
            reply: None,
            taken_in: None,
            closed_try,
        };
        // A manager's deliveries are kept on the page machine's side, of the page machine.
        let km = if keeper == Side::Project { &self.machines[0] } else { mc };
        km.b.write(&keeper, |u| delivery::dev::put_delivery(km.b, u, &d))?;
        if let Some(turns) = turns {
            self.lived(mi, id, turns, output::Last::Closed, Some(d.action()))?;
        }
        let mc = &self.machines[mi];
        let mut a = mc.agent(id)?;
        a.state = AgentState::Closed;
        a.state_since = self.now;
        a.closed_generation = Some(a.generation);
        a.close_outcome = Some(serde_json::to_string(&workriver_sidecar::protocol::CloseOutcome::default())?);
        // The row closed and its tokens ended in one unit of its machine, as the consumer does.
        mc.b.write(&mc.side(), |u| -> anyhow::Result<()> {
            agents::dev::put_agent(mc.b, u, &a)?;
            access::end(mc.b, u, &a.id, access::End::Closed).map_err(|e| anyhow!("{e}"))?;
            Ok(())
        })
    }

    /// An agent's generation lived: `ended` turns, then `last`. Its row's turn says so, and on
    /// the page machine its output file holds that history, from the same session and model.
    fn lived(&mut self, mi: usize, id: &AgentId, ended: u32, last: output::Last, close: Option<String>) -> anyhow::Result<()> {
        let mut a = self.machines[mi].agent(id)?;
        let session = a.session.clone().ok_or_else(|| anyhow!("agent {id} has no session"))?;
        let life = output::Life {
            generation: a.generation,
            harness: &a.harness,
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
            self.spent.output += began.elapsed();
            self.output_files += 1;
            self.output_rows += n;
        }
        self.machines[mi].put_agent(&a)
    }

    /// The waiting deliveries of `id` carried out, all but the newest `keep` (handed, then
    /// waiting): what its sidecar took and the harness confirmed.
    fn settle(&mut self, mi: usize, id: &AgentId, keep: usize) -> anyhow::Result<()> {
        let mc = &self.machines[mi];
        let a = mc.agent(id)?;
        let keeper = agents::keeper(&a);
        let km = if keeper == Side::Project { &self.machines[0] } else { mc };
        let waiting = km.b.read(|v| delivery::dev::waiting(km.b, v, &keeper, id))?;
        let n = waiting.len();
        let done: Vec<delivery::Delivery> = waiting
            .into_iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let left = n - i;
                let state = if left > keep { DState::Effect } else if left == keep && keep > 0 { DState::Handed } else { return None };
                Some(delivery::Delivery { state, handed_to: Some(a.generation), taken_in: (state == DState::Effect).then_some(1), ..d })
            })
            .collect();
        // In units of a few hundred, as the consumer settles them a batch at a time.
        for batch in done.chunks(BATCH) {
            km.b.write(&keeper, |u| batch.iter().try_for_each(|d| delivery::dev::put_delivery(km.b, u, d)))?;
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
        self.focus = x;
        let xme = self.machines[x].me.clone();
        m("delegate", self.machines[0].work().delegate(&mc_c, &intent, &xme, None, Some(&words::sentence(&mut self.r, 14))))?;
        // Its channel's posts so far are placed on its machine when its team ends (or the run).
        self.pass()?;
        // The team, on its machine: X1 claims the teamlead, its launch completes.
        let session = format!("session-{}", self.r.u32(..));
        let mx = &self.machines[x];
        let lead = m("team start", mx.work().start_team(&Caller::workriver(), &intent))?.ok_or_else(|| anyhow!("no teamlead claimed"))?;
        m("launched", mx.b.write(&mx.side(), |u| work::launched(mx.b, u, &Principal::workriver(), &mx.me, &intent, Ok(()))))?;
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
            workers.push(self.new_agent(x, &project, Some(&intent), Role::Worker, &format!("worker-{}", w + 1), AgentState::Idle, None)?);
        }
        // Lines, in the project's repositories (a local one only on its machine).
        let mut lines: Vec<(LineId, Option<RepositoryId>)> = Vec::new();
        for l in 0..plan.lines {
            let repo = match repos.get(l % (repos.len() + 1)) {
                Some(r) if self.usable(r, x)? => Some(r.clone()),
                _ => None,
            };
            let branch = repo.as_ref().map(|_| format!("feat/{}-{l}", self.r.u32(1000..9999)));
            let new = NewLine { title: words::title(&mut self.r), repository: repo.clone(), branch, base: None, worktree: None };
            lines.push((m("line add", self.machines[x].work().add_line(&tl.c, &intent, &new))?, repo));
        }
        self.tasks(plan, x, &intent, &tl, &workers, &lines)?;
        self.chatter(plan, x, &intent, &tl, &workers)?;
        match plan.end {
            End::Live => self.live(x, &tl, &workers),
            End::Abandoned => {
                self.end_team(x, &tl, &workers, &intent, &lines, false)?;
                self.pass()?;
                m("abandon", self.machines[0].work().abandon(&mc_c, &intent, Some("superseded by a later plan")))?;
                Ok(())
            }
            _ => {
                self.end_team(x, &tl, &workers, &intent, &lines, true)?;
                self.pass()?;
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
    fn tasks(&mut self, plan: &Plan, x: usize, intent: &IntentId, tl: &Member, workers: &[Member], lines: &[(LineId, Option<RepositoryId>)]) -> anyhow::Result<()> {
        let (pairs, open_from) = plan.pairs();
        let reviews = split(plan.findings, open_from.max(1));
        let project = self.machines[x].b.read(|v| work::intent_project(self.machines[x].b, v, intent))?.ok_or_else(|| anyhow!("no project"))?;
        for k in 0..pairs {
            self.minutes(20);
            let line = lines.get(k % lines.len().max(1)).map(|l| l.0.clone());
            let w = &workers[k % workers.len()];
            let reviewer = &workers[(k + 1) % workers.len()];
            let mx = &self.machines[x];
            let new = NewTask { kind: Kind::Implement, title: words::title(&mut self.r), text: words::sentence(&mut self.r, 30), line: line.clone(), blind: false, after: Vec::new(), reviews: None, cause: None };
            let task = m("task add", mx.work().add_task(&tl.c, intent, &new))?;
            m("assign", mx.work().assign(&tl.c, &task, &w.a.id))?;
            if k >= open_from {
                // Still open: the first ones started, a follow-up waiting after each.
                if k < open_from + 2 {
                    m("task start", mx.work().start_task(&w.c, &task))?;
                }
                let next = NewTask { kind: Kind::Implement, title: words::title(&mut self.r), text: words::sentence(&mut self.r, 12), line, blind: false, after: vec![task], reviews: None, cause: None };
                m("follow-up add", self.machines[x].work().add_task(&tl.c, intent, &next))?;
                continue;
            }
            m("task start", mx.work().start_task(&w.c, &task))?;
            self.minutes(30);
            let mx = &self.machines[x];
            m("evidence", mx.work().add_evidence(&w.c, &task, "cargo test --workspace", &format!("{} passed", self.r.u32(10..900))))?;
            let note = words::message(&mut self.r, 30);
            m("deliver", mx.work().deliver(&w.c, &task, &work::Delivery { note, findings: Vec::new(), reviewed_sha: None }))?;
            // Its review.
            let blind = k % 10 == 0 && plan.end != End::Live;
            let new = NewTask { kind: Kind::Review, title: format!("Review: {}", words::title(&mut self.r)), text: words::sentence(&mut self.r, 12), line, blind, after: vec![task.clone()], reviews: Some(task.clone()), cause: None };
            let review = m("review add", mx.work().add_task(&tl.c, intent, &new))?;
            let made_for;
            let reviewer = if blind {
                // T6a: the worker made for the review and given it in one unit; then its row as
                // the generator has every agent's, idle.
                let name = format!("reviewer-{}", k + 1);
                let harness = ["codex", "claude"][self.r.usize(..2)];
                let new = work::NewWorker { name: name.clone(), harness: harness.into(), model: None, dir: None };
                let id = m("review assign", self.machines[x].work().assign_new(&tl.c, &review, &new))?;
                made_for = self.put_new_agent(x, id, &project, Some(intent), Role::Worker, &name, harness, AgentState::Idle, Some(&review))?;
                &made_for
            } else {
                m("review assign", self.machines[x].work().assign(&tl.c, &review, &reviewer.a.id))?;
                reviewer
            };
            let mx = &self.machines[x];
            m("review start", mx.work().start_task(&reviewer.c, &review))?;
            let findings: Vec<NewFinding> = (0..reviews[k.min(reviews.len() - 1)]).map(|_| NewFinding { level: [Level::P1, Level::P2, Level::P3][self.r.usize(..3)], text: words::sentence(&mut self.r, 16) }).collect();
            let sha = words::sha(&mut self.r);
            let found = m("review deliver", mx.work().deliver(&reviewer.c, &review, &work::Delivery { note: words::sentence(&mut self.r, 20), findings, reviewed_sha: Some(sha) }))?;
            for f in found {
                let d = [FindingState::Accepted, FindingState::Rejected, FindingState::Deferred][self.r.usize(..3)];
                m("decide", mx.work().decide(&tl.c, &f, d, Some("decided in the review round")))?;
            }
            if blind {
                // Its one review done, the worker made for it is closed.
                self.blind_done.push(reviewer.a.id.clone());
            }
        }
        // An odd task: research.
        if plan.tasks % 2 == 1 || plan.tasks == 1 {
            let new = NewTask { kind: Kind::Research, title: words::title(&mut self.r), text: words::sentence(&mut self.r, 20), line: None, blind: false, after: Vec::new(), reviews: None, cause: None };
            let mx = &self.machines[x];
            let research = m("research add", mx.work().add_task(&tl.c, intent, &new))?;
            if plan.end != End::Live {
                let w = &workers[0];
                m("research assign", mx.work().assign(&tl.c, &research, &w.a.id))?;
                m("research start", mx.work().start_task(&w.c, &research))?;
                m("research deliver", mx.work().deliver(&w.c, &research, &work::Delivery { note: words::message(&mut self.r, 50), findings: Vec::new(), reviewed_sha: None }))?;
            }
        }
        if plan.gate {
            let mx = &self.machines[x];
            let new = NewTask { kind: Kind::Gate, title: "Try the build on a real device".into(), text: "Run `/usr/local/bin/app --check` and say what it prints.".into(), line: None, blind: false, after: Vec::new(), reviews: None, cause: None };
            let gate = m("gate add", mx.work().add_task(&tl.c, intent, &new))?;
            m("gate waits", mx.work().make_gate_wait(&Caller::workriver(), &gate))?;
        }
        Ok(())
    }

    /// The agents' and the user's words in an intent's channel and its first task's thread.
    fn chatter(&mut self, plan: &Plan, x: usize, intent: &IntentId, tl: &Member, workers: &[Member]) -> anyhow::Result<()> {
        // The user writes on the page machine: what the team wrote is there first.
        self.pass()?;
        let thread_root = if plan.thread > 0 {
            let mx = &self.machines[x];
            let first = mx.b.read(|v| work::tasks(mx.b, v, mx.stand, &tl.c, intent, None, 1)).map_err(|e| anyhow!("{e}"))?;
            first.items.first().map(|t| t.task.thread_root.clone())
        } else {
            None
        };
        let mut left = plan.chatter;
        let mut in_thread = plan.thread;
        while left + in_thread > 0 {
            let root = if in_thread > 0 { thread_root.clone() } else { None };
            let n = if root.is_some() { in_thread.min(BATCH) } else { left.min(BATCH) };
            // Whose batch: a worker or the teamlead on the team's machine; now and then the
            // user on the page machine.
            let pick = self.r.usize(..10);
            let place = Place { channel: Channel::Intent(intent.clone()), root: root.clone() };
            if pick == 0 {
                self.post_user(place, n, workers, tl)?;
            } else {
                let who = if pick < 4 { tl } else { &workers[self.r.usize(..workers.len())] };
                self.post_agent(x, who, place, n, tl, workers)?;
            }
            if root.is_some() {
                in_thread -= n;
            } else {
                left -= n;
            }
        }
        Ok(())
    }

    fn post_agent(&mut self, x: usize, who: &Member, place: Place, n: usize, tl: &Member, workers: &[Member]) -> anyhow::Result<()> {
        let texts: Vec<String> = (0..n).map(|_| words::message(&mut self.r, self.p.long_messages)).collect();
        let to: Vec<Option<Recipient>> = (0..n)
            .map(|i| match i % 4 {
                0 => Some(Recipient::Agent(if who.a.id == tl.a.id { workers[self.r.usize(..workers.len())].a.id.clone() } else { tl.a.id.clone() })),
                1 if i % 8 == 1 => Some(Recipient::Human),
                _ => None,
            })
            .collect();
        self.tick(Duration::from_secs(5));
        let mx = &self.machines[x];
        let side = mx.side();
        mx.b.write(&side, |u| -> anyhow::Result<()> {
            let scope = access::chat::scope(mx.b, <Sqlite as Backend>::view(u), &who.c.principal(<Sqlite as Backend>::view(u))?)?;
            for (text, to) in texts.iter().zip(&to) {
                let routing = Routing { side: to.as_ref().filter(|r| **r != Recipient::Human).map(|_| side.clone()), recipient: to.clone(), ord: None };
                mx.chat.post(u, &scope, place.clone(), text, routing, AuthorTurn(None), None).map_err(|e| anyhow!("post: {e}"))?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn post_user(&mut self, place: Place, n: usize, workers: &[Member], tl: &Member) -> anyhow::Result<()> {
        let texts: Vec<String> = (0..n).map(|_| words::message(&mut self.r, 1)).collect();
        let to: Vec<(AgentId, MachineId)> = (0..n).map(|i| if i % 2 == 0 { (tl.a.id.clone(), tl.a.machine.clone()) } else { let w = &workers[self.r.usize(..workers.len())]; (w.a.id.clone(), w.a.machine.clone()) }).collect();
        self.tick(Duration::from_secs(5));
        let a = &self.machines[0];
        let user = &self.user;
        a.b.write(&Side::Project, |u| -> anyhow::Result<()> {
            let scope = access::chat::scope(a.b, <Sqlite as Backend>::view(u), &user.principal(<Sqlite as Backend>::view(u))?)?;
            for (text, (agent, machine)) in texts.iter().zip(&to) {
                let ord = a.stand.next_ord(u)?;
                let routing = Routing { side: Some(Side::Machine(machine.clone())), recipient: Some(Recipient::Agent(agent.clone())), ord: Some(ord) };
                a.chat.post(u, &scope, place.clone(), text, routing, AuthorTurn(None), None).map_err(|e| anyhow!("post: {e}"))?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// One message of the user's to `to`, on the page machine.
    fn post_user_to(&mut self, place: Place, text: &str, to: &Member) -> anyhow::Result<()> {
        self.tick(Duration::from_secs(5));
        let a = &self.machines[0];
        let user = &self.user;
        a.b.write(&Side::Project, |u| -> anyhow::Result<()> {
            let scope = access::chat::scope(a.b, <Sqlite as Backend>::view(u), &user.principal(<Sqlite as Backend>::view(u))?)?;
            let ord = a.stand.next_ord(u)?;
            let routing = Routing { side: Some(Side::Machine(to.a.machine.clone())), recipient: Some(Recipient::Agent(to.a.id.clone())), ord: Some(ord) };
            a.chat.post(u, &scope, place.clone(), text, routing, AuthorTurn(None), None).map_err(|e| anyhow!("post: {e}"))?;
            Ok(())
        })
    }

    /// The end of a team: lines closed and merged, workers closed, the team finished (or,
    /// abandoned, its team stopped), the teamlead closed.
    fn end_team(&mut self, x: usize, tl: &Member, workers: &[Member], intent: &IntentId, lines: &[(LineId, Option<RepositoryId>)], merge: bool) -> anyhow::Result<()> {
        self.sync()?;
        for w in workers {
            self.settle(x, &w.a.id, 0)?;
        }
        self.settle(x, &tl.a.id, 0)?;
        let a = &self.machines[0];
        let start_try = Some(a.b.read(|v| work::intent(a.b, v, intent)).with_context(|| format!("intent {intent}"))?.ok_or_else(|| anyhow!("intent {intent} is not there"))?.start_try);
        let blind = std::mem::take(&mut self.blind_done);
        for w in workers.iter().map(|w| &w.a.id).chain(&blind) {
            self.settle(x, w, 0)?;
            self.close_agent(w, false, start_try, None)?;
        }
        let mut requests = Vec::new();
        for (line, repo) in lines {
            self.minutes(10);
            let mx = &self.machines[x];
            m("line close", mx.work().close_line(&tl.c, line, &words::sentence(&mut self.r, 14)))?;
            if merge && repo.is_some() {
                let sha = words::sha(&mut self.r);
                let branch = format!("feat/{}", line.as_str().get(30..).unwrap_or("x"));
                requests.push(m("merge request", self.machines[x].merges().request(&tl.c, line, &branch, &sha))?);
            }
        }
        if !requests.is_empty() {
            self.pass()?;
            let project = self.machines[0].b.read(|v| work::intent_project(self.machines[0].b, v, intent))?.ok_or_else(|| anyhow!("no project"))?;
            let mc = self.projects.iter().find(|p| p.0 == project).map(|p| p.2.c.clone()).expect("its manager");
            for id in &requests {
                self.minutes(15);
                m("merge queue", self.machines[0].merges().queue(&mc, id))?;
                m("merge turn", self.machines[0].merges().turn(&mc, id))?;
                self.pass()?;
                let sha = words::sha(&mut self.r);
                m("merge done", self.machines[x].merges().done(&tl.c, id, &sha, if self.r.bool() { Way::FastForward } else { Way::MergeCommit }))?;
                self.pass()?;
            }
        }
        if merge {
            m("team finish", self.machines[x].work().finish_team(&tl.c, intent, &words::message(&mut self.r, 50)))?;
        }
        // What was sent to the teamlead up to here is placed, arrived and taken in before it ends.
        self.sync()?;
        self.settle(x, &tl.a.id, 0)?;
        let turns = self.turns().max(6);
        self.close_agent(&tl.a.id, false, start_try, Some(turns))?;
        Ok(())
    }

    /// A live intent: its agents stay, as the daemon that ran them left them when it stopped;
    /// some deliveries are still on their way. The workers' states go round [`LIVE`] across
    /// the run, so that a small profile has each. The first teamlead of the page machine is
    /// left one message, which its fake harness's script holds a turn open on once `serve`
    /// starts it again (page.md 21.5): an agent at work, made by the harness, not by a row.
    fn live(&mut self, x: usize, tl: &Member, workers: &[Member]) -> anyhow::Result<()> {
        self.sync()?;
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
        let hold = x == 0 && !self.held;
        self.settle(x, &tl.a.id, if hold { 0 } else { 1 })?;
        self.lived(x, &tl.a.id, turns.max(8), output::Last::Idle, None)?;
        if hold {
            self.held = true;
            let place = Place { channel: Channel::Intent(tl.a.intent.clone().ok_or_else(|| anyhow!("a teamlead without an intent"))?), root: None };
            self.post_user_to(place, HOLD, tl)?;
            self.sync()?;
        }
        Ok(())
    }

    /// The user has read an ended intent's channel to its end.
    fn read_all(&mut self, intent: &IntentId) -> anyhow::Result<()> {
        let a = &self.machines[0];
        let user = &self.user;
        let place = Place { channel: Channel::Intent(intent.clone()), root: None };
        a.b.write(&Side::Project, |u| -> anyhow::Result<()> {
            let view = <Sqlite as Backend>::view(u);
            let scope = access::chat::scope(a.b, view, &user.principal(view)?)?;
            let page = a.chat.read(view, &scope, place.clone(), None, 1, scope.hub.clone()).map_err(|e| anyhow!("read: {e}"))?;
            if let Some(pos) = page.messages.first().and_then(|msg| msg.pos) {
                a.chat.mark_read(u, &scope, place.clone(), pos, page.hub.clone()).map_err(|e| anyhow!("mark read: {e}"))?;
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
            let t = m("todo add", projects::add_todo(a.b, a.here, &by, &project, &new))?;
            if k >= open + archived {
                workriver_unit::seeded::set(t0 + Duration::from_secs(3600));
                m("todo start", projects::start_todo(a.b, a.here, &self.user, &t, &a.work()))?;
                continue;
            }
            workriver_unit::seeded::set(t0 + Duration::from_secs(600));
            if k >= open || k % 5 == 2 {
                m("todo archive", projects::archive_todo(a.b, a.here, &by, &t))?;
            }
            if k < open && k % 5 == 2 {
                m("todo restore", projects::restore_todo(a.b, a.here, &self.user, &t))?;
            }
            if k < open {
                last = Some((t, by, t0));
            }
        }
        if let Some((t, by, t0)) = last {
            workriver_unit::seeded::set(t0 + Duration::from_secs(1200));
            let a = &self.machines[0];
            m("todo rank", projects::rank_todo(a.b, a.here, &by, &t, 0))?;
        }
        Ok(())
    }

    /// The managers' words in their project channels, up to the profile's messages.
    fn top_up(&mut self) -> anyhow::Result<()> {
        self.sync()?;
        let have = self.page().b.read(|v| -> Result<i64, workriver_unit::Fault> { v.conn().query_row("SELECT COUNT(*) FROM message", [], |r| r.get(0)).map_err(workriver_store::fault) })? as usize;
        let mut left = self.p.messages.saturating_sub(have);
        let mut k = 0;
        while left > 0 {
            let n = left.min(BATCH);
            let (project, mgr) = { let p = &self.projects[k % self.projects.len()]; (p.0.clone(), p.2.c.clone()) };
            let texts: Vec<String> = (0..n).map(|_| words::message(&mut self.r, self.p.long_messages)).collect();
            let a = &self.machines[0];
            self.now += Duration::from_secs(60);
            workriver_unit::seeded::set(self.now);
            a.b.write(&Side::Project, |u| -> anyhow::Result<()> {
                let view = <Sqlite as Backend>::view(u);
                let scope = access::chat::scope(a.b, view, &mgr.principal(view)?)?;
                for text in &texts {
                    let ord = a.stand.next_ord(u)?;
                    let routing = Routing { side: None, recipient: None, ord: Some(ord) };
                    a.chat.post(u, &scope, Place { channel: Channel::Project(project.clone()), root: None }, text, routing, AuthorTurn(None), None).map_err(|e| anyhow!("post: {e}"))?;
                }
                Ok(())
            })?;
            left -= n;
            k += 1;
        }
        Ok(())
    }
}
