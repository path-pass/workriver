//! The profiles' sizes (perf.md section 1): `year` is the large set over 364 days, `small` the
//! control (today's two weeks), `demo` a small set over a week with every state of an agent
//! the page draws, for the page; `year/N` is `year` scaled down N times, for a suite that
//! cannot afford the year (the same generator and the same shape checks). A profile the
//! generator cannot meet is refused: before anything is written when its shape plainly cannot
//! be kept ([`Profile::check`]), and at the end when a count it declares was not met.
//!
//! # After `serve`
//!
//! A seeded directory is used where it was made: its records name the agents' places under
//! it, as the product's records name places by their whole path. `seed` writes the directory
//! it made into it (`seeded`), and `serve` on a seeded directory that is no longer there
//! refuses to start, in one line, before it changes or starts anything: seed again where it
//! is, or move it back.
//!
//! A seeded directory is a daemon's directory after it stopped: the agents of the live
//! intents and the managers are as their daemon left them, and none of their processes runs.
//! `serve` on it does what the product does at a start (runtime.md 12.7): it observes each
//! agent of this machine (the first machine) whose close is not accounted for, finds it dead,
//! and starts again, as a new generation on the fake harness, each manager of an open project
//! and each teamlead of a working team; a worker of a dead generation is stopped, and left
//! to its teamlead. The agents of the other machines are that machine's stream: this daemon
//! does not observe them, and the page draws them as their rows say. A generation started
//! again first takes what waited for it (a turn a message, which the fake harness ends at
//! once), then rests. One message is left for the first live teamlead of the first machine
//! whose last word is the fake harness's script `hold` (page.md 21.5): that teamlead's new
//! generation holds a turn open on it, so the page has an agent at work, made by the harness.
//! Within a few seconds nothing changes any more.
//!
//! What the page sees then, on `demo` (seed 1; the suite checks it, with the file mode mask
//! 022 and 077):
//!
//! | Machine | Agents | State |
//! |---|---|---|
//! | desk (the first machine) | 2 managers | `idle`, generation 2 |
//! | desk | 2 live teamleads | one `working` (the held turn), one `idle`, generation 2 |
//! | desk | 5 live workers (3 of them whose harness cannot be used) | `stopped`, generation 1 (the one out of quota: 2) |
//! | lab-1 | 2 live teamleads | `idle`, generation 1 |
//! | lab-1 | 2 live workers | one `working`, one `lost`, generation 1 |
//! | both | 20 | `closed` |
//!
//! `starting` is seen only in the moment of each start. `blocked` is not seeded: it is the
//! state a sidecar states while a request holds its harness, and the requests the generator
//! seeds (`seed::inputs`) wait beside their agents' rows as the generator left them. A harness
//! that cannot be used now (`unusable_reason`) is the receipts' kind's three workers' (two
//! sign-ins expired, one quota, on its second start), which keep it.
//!
//! On `year` (seed 1), measured: the same, larger; a daemon with 21 sidecars and their
//! harnesses, settled within ten seconds.
//!
//! | Machine | Agents | State |
//! |---|---|---|
//! | desk | 6 managers | `idle`, generation 2 |
//! | desk | 15 live teamleads | one `working`, 14 `idle`, generation 2 |
//! | desk | 37 live workers (3 of them whose harness cannot be used) | `stopped`, generation 1 (the one out of quota: 2) |
//! | lab-1, lab-2, studio | 45 live teamleads | `idle`, generation 1 |
//! | lab-1, lab-2, studio | 100 live workers | 39 `idle`, 19 `working`, 21 `lost`, 21 `stopped` |
//! | all | 11,800 | `closed` |

/// How much a profile holds, as targets the generator meets exactly where it says so.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub name: String,
    pub projects: usize,
    /// The first machine and the others.
    pub machines: usize,
    pub intents: usize,
    /// Intents under way at the end (delegated, their teams working), spread over the
    /// machines; every other intent is done, abandoned or a draft.
    pub live: usize,
    /// Of the live intents, those with a gate waiting for the user.
    pub needing_you: usize,
    pub drafts: usize,
    pub lines: usize,
    pub tasks: usize,
    pub findings: usize,
    /// Every message, the posts of `work` and `merges` among them.
    pub messages: usize,
    /// Agents ever started (managers, teamleads, workers).
    pub agents: usize,
    /// Agent rows not closed at the end.
    pub live_agents: usize,
    /// One intent's channel each, at least this many messages (the first intents).
    pub long_channels: Vec<usize>,
    /// One task's thread each, at least this many replies.
    pub long_threads: Vec<usize>,
    /// The share of messages that are long (2 to 20 KB), in hundredths.
    pub long_messages: usize,
    /// The large intent: lines, tasks and findings, or none.
    pub large: Option<(usize, usize, usize)>,
    /// Rows in each output file of an agent of the first machine.
    pub output_rows: usize,
    /// A project's to-dos at the end, across the projects (perf.md names none: the numbers
    /// are this file's): open (every fifth of them archived once and restored, and one moved
    /// to the front of its project's order), archived, and started (each became a draft, with
    /// its record card: beside the `intents`, `drafts` and `messages` above, which are the
    /// kinds the generator wrote before the to-dos).
    pub open_todos: usize,
    pub archived_todos: usize,
    pub started_todos: usize,
    /// Posts with files (the attachments' kind, beside the `messages` above): on `year` about
    /// one post in 120 (the manager, 2026-12-10: about 50 MiB of files in all); on `small` and
    /// `demo` a few dozen, each kind the page is to show among them.
    pub file_posts: usize,
    /// The days the records are spread over, from the first to the last.
    pub days: u64,
}

pub fn named(name: &str) -> Option<Profile> {
    if let Some(n) = name.strip_prefix("year/") {
        return n.parse().ok().filter(|n| *n > 0).map(|n| named("year").expect("year is a profile").scaled(n));
    }
    Some(match name {
        "empty" => Profile { name: name.into(), machines: 1, ..Profile::default() },
        "year" => Profile {
            name: "year".into(),
            projects: 6,
            machines: 4,
            intents: 1500,
            live: 60,
            needing_you: 30,
            drafts: 40,
            lines: 3500,
            tasks: 30_000,
            findings: 45_000,
            messages: 500_000,
            agents: 12_000,
            live_agents: 200,
            long_channels: vec![60_000, 10_500, 10_500, 10_500, 10_500, 10_500],
            long_threads: vec![800, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320, 320],
            long_messages: 5,
            large: Some((120, 1500, 4000)),
            output_rows: 24,
            open_todos: 120,
            archived_todos: 60,
            started_todos: 20,
            file_posts: 4_000,
            // 26 times today's two weeks (perf.md 1).
            days: 364,
        },
        "small" => Profile {
            name: "small".into(),
            projects: 2,
            machines: 2,
            intents: 30,
            live: 6,
            needing_you: 2,
            drafts: 3,
            lines: 60,
            tasks: 400,
            findings: 500,
            messages: 3000,
            agents: 150,
            live_agents: 20,
            long_channels: vec![400],
            long_threads: vec![60],
            long_messages: 5,
            large: None,
            output_rows: 40,
            open_todos: 6,
            archived_todos: 2,
            started_todos: 2,
            file_posts: 30,
            // Today's two weeks (perf.md 1).
            days: 14,
        },
        "demo" => Profile {
            name: "demo".into(),
            projects: 2,
            machines: 2,
            intents: 8,
            live: 4,
            needing_you: 2,
            drafts: 2,
            lines: 14,
            tasks: 60,
            findings: 50,
            messages: 400,
            agents: 30,
            live_agents: 10,
            long_channels: vec![120],
            long_threads: vec![30],
            long_messages: 5,
            large: None,
            output_rows: 60,
            open_todos: 5,
            archived_todos: 2,
            started_todos: 2,
            file_posts: 24,
            days: 7,
        },
        _ => return None,
    })
}

impl Profile {
    /// This profile divided by `n`: every count and every shape's size, but the projects, the
    /// machines, the share of long messages, an output file's rows and the days, which stay.
    /// Whether the result can be generated is [`Profile::check`]'s.
    pub fn scaled(&self, n: usize) -> Profile {
        let d = |x: usize| (x / n).max(1);
        Profile {
            name: format!("{}/{n}", self.name),
            projects: self.projects,
            machines: self.machines,
            intents: d(self.intents),
            live: d(self.live),
            needing_you: d(self.needing_you),
            drafts: d(self.drafts),
            lines: d(self.lines),
            tasks: d(self.tasks),
            findings: d(self.findings),
            messages: d(self.messages),
            agents: d(self.agents),
            live_agents: d(self.live_agents),
            long_channels: self.long_channels.iter().map(|&x| d(x)).collect(),
            long_threads: self.long_threads.iter().map(|&x| d(x)).collect(),
            long_messages: self.long_messages,
            large: self.large.map(|(l, t, f)| (d(l), d(t), d(f))),
            output_rows: self.output_rows,
            open_todos: d(self.open_todos),
            archived_todos: d(self.archived_todos),
            started_todos: d(self.started_todos),
            file_posts: d(self.file_posts),
            days: self.days,
        }
    }

    /// Why the generator cannot meet this profile's shapes, if it plainly cannot: what each
    /// live intent, each team and each shape needs at least. The counts it is to meet exactly
    /// are checked again on what it wrote, at the run's end (`seed::run`).
    pub fn check(&self) -> Result<(), String> {
        if self.name == "empty" { return Ok(()) }
        let teams = self.intents.saturating_sub(self.drafts);
        let need = |ok: bool, why: String| if ok { Ok(()) } else { Err(format!("profile {}: {why}", self.name)) };
        need(self.projects >= 1 && self.machines >= 1 && self.machines <= 4, format!("{} projects on {} machines", self.projects, self.machines))?;
        need(self.live >= 1 && self.live < teams, format!("{} live intents need fewer than the {teams} intents with a team, and one", self.live))?;
        need(self.needing_you <= self.live, format!("{} intents needing the user, of {} live", self.needing_you, self.live))?;
        need(self.drafts >= 1, "at least one draft".into())?;
        // Each live intent's teamlead and at least one worker, beside the managers.
        need(self.live_agents >= self.projects + 2 * self.live, format!("{} live agents for {} managers and {} live teams of two", self.live_agents, self.projects, self.live))?;
        // Every team at least a teamlead and a worker.
        need(self.agents >= self.projects + 2 * teams + self.tasks / 20, format!("{} agents for {} managers, {teams} teams of two and the blind reviewers", self.agents, self.projects))?;
        let (large_l, large_t, large_f) = self.large.unwrap_or((0, 0, 0));
        let rest = teams - usize::from(self.large.is_some());
        // Each team a line, a pair of tasks (a thread needs a task), and a review to find in.
        need(self.lines >= large_l + rest, format!("{} lines for {teams} teams", self.lines))?;
        need(self.tasks >= self.needing_you + large_t + 4 * rest, format!("{} tasks for {teams} teams of two pairs and the gates", self.tasks))?;
        need(self.findings >= large_f, format!("{} findings, the large intent alone {large_f}", self.findings))?;
        need(self.long_channels.len() + self.long_threads.len() <= 2 * teams && self.long_channels.len() <= teams && self.long_threads.len() <= teams, "more long channels or threads than teams".into())?;
        need(self.days >= 1, "at least a day".into())
    }
}
