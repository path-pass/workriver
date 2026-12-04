//! The profiles' sizes (perf.md section 1): `year` is the large set, `small` the control
//! (today's two weeks), `demo` a small set with every state in it, for the page; `year/N` is
//! `year` scaled down N times, for a suite that cannot afford the year (the same generator
//! and the same shape checks).

/// How much a profile holds, as targets the generator meets exactly where it says so.
#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub projects: usize,
    /// The page machine and the others.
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
    /// Rows in each output file of an agent of the page machine.
    pub output_rows: usize,
}

pub fn named(name: &str) -> Option<Profile> {
    if let Some(n) = name.strip_prefix("year/") {
        return n.parse().ok().filter(|n| *n > 0).map(|n| named("year").expect("year is a profile").scaled(n));
    }
    Some(match name {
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
        },
        _ => return None,
    })
}

impl Profile {
    /// This profile divided by `n`: every count and every shape's size, but the projects, the
    /// machines, the share of long messages and an output file's rows, which stay.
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
        }
    }
}
