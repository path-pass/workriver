//! What a manager reads. Decode the whole reply before printing anything.
use std::{io::Write, time::{Duration, UNIX_EPOCH}};
use serde::Deserialize;
use super::{client, output_error, quoted};

#[derive(Deserialize)]
struct Brief {
    agent: Agent, project: Project,
    repositories: Rows<Repository>, intents: Rows<Intent>, merges: Rows<Merge>,
    todos: Rows<Todo>, gates: Rows<Gate>, approvals: Rows<Approval>,
    machines: Rows<Machine>, harnesses: Rows<Harness>,
    waiting: Rows<Message>, recent: Vec<Message>,
}

#[derive(Deserialize)]
struct Agent { id: String, name: String, generation: u32, turn: u32 }
#[derive(Deserialize)]
struct Project { id: String, title: String, manager: Model, lead: Model }
#[derive(Deserialize)]
struct Model { harness: String, model: Option<String> }
#[derive(Deserialize)]
struct Repository { id: String, name: String, state: String, source: Source }
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Source { Remote { url: String }, Local { path: String, machine: String } }
#[derive(Deserialize)]
struct Intent { id: String, state: String, title: String, machine: Option<String>, cut_off: Option<bool> }
#[derive(Deserialize)]
pub(super) struct Merge {
    id: String, intent: String, repository: String, line: String, branch: String,
    state: String, head_sha: String, result: Option<Decision>,
}
#[derive(Deserialize)]
struct Decision { request_sha: String, outcome: Outcome }
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Outcome { Merged { sha: String, how: String }, Failed { note: String } }
#[derive(Deserialize)]
struct Todo { id: String, title: String }
#[derive(Deserialize)]
struct Gate { id: String, intent: String, title: String }
#[derive(Deserialize)]
struct Approval { id: String, agent: String }
#[derive(Deserialize)]
struct Machine { id: String, name: String, state: String, cut_off: bool }
#[derive(Deserialize)]
struct Harness { machine: String, harness: String, installed: bool, version: Option<String>, quota_seen_at_ms: Option<u64> }
#[derive(Deserialize)]
struct Message { head: String, text: String }
#[derive(Deserialize)]
struct Rows<T> { items: Vec<T>, more: usize }

impl<T> Rows<T> {
    fn lines(self, show: impl Fn(T) -> String) -> impl Iterator<Item = String> {
        self.items.into_iter().map(show).chain((self.more > 0).then(|| format!("{} more",self.more)))
    }
}

fn optional(value: Option<String>) -> String {
    value.map(|s| format!(" {}", quoted(s))).unwrap_or_default()
}

fn model(m: Model) -> String { format!("{}{}", quoted(m.harness), optional(m.model)) }
fn cut(off: bool) -> &'static str { if off { " cut off" } else { "" } }

fn message(m: Message) -> String {
    let mut text = m.head;
    body(&mut text, &m.text);
    text
}

pub(super) fn body(text: &mut String, raw: &str) {
    for line in raw.split(['\n','\r','\u{85}','\u{2028}','\u{2029}']) {
        text.push_str("\n  | ");
        text.extend(line.chars().filter(|c| !c.is_control() || *c == '\t'));
    }
}

pub(super) fn merge(m: Merge, list: bool) -> String {
    let field = if list { super::records::short } else { quoted };
    let mut row = format!("{} intent {} repository {} line {} {} sha {} {}", m.id, m.intent,
        m.repository, m.line, field(m.branch), field(m.head_sha), m.state);
    if let Some(d) = m.result {
        row += &format!(" result for {}", field(d.request_sha));
        match d.outcome {
            Outcome::Merged { sha, how } => row += &format!(" merged {} {how}", field(sha)),
            Outcome::Failed { note } => {
                row += " failed";
                if list { row += &format!(" {}",field(note)); } else { body(&mut row, &note); }
            }
        }
    }
    row
}

fn harness(h: Harness) -> String {
    let installed = if h.installed { "installed" } else { "not installed" };
    let mut row = format!("{} {} {installed}{}", h.machine, quoted(h.harness), optional(h.version));
    if let Some(ms) = h.quota_seen_at_ms {
        let at = humantime::format_rfc3339_seconds(UNIX_EPOCH + Duration::from_millis(ms)).to_string();
        row += &format!(" Quota {}Z", &at[..16]);
    }
    row
}

pub(super) fn print(value: serde_json::Value, out: &mut impl Write) -> Result<(),client::Failure> {
    let b: Brief = serde_json::from_value(value).map_err(|_|client::failed())?;
    let (a,p) = (b.agent,b.project);
    let mut text = format!("You are agent {} {}, the manager of project {} {}.\ngeneration {} turn {}. Your start guide: workriver guide manager\n",
        a.id, quoted(a.name), p.id, quoted(p.title), a.generation, a.turn);
    let mut section = |label: &str, rows: Vec<String>| {
        text.push_str(label);
        text.push(':');
        for (i,row) in rows.into_iter().enumerate() {
            text.push_str(if i == 0 { " " } else { "\n  " });
            text.push_str(&row);
        }
        text.push('\n');
    };
    section("Model settings", vec![format!("manager {}  teamlead {}",model(p.manager),model(p.lead))]);
    section("Repositories", b.repositories.lines(|r| {
        let source = match r.source {
            Source::Remote { url } => format!("remote {}", quoted(url)),
            Source::Local { path, machine } => format!("local {} machine {machine}", quoted(path)),
        };
        format!("{} {} {} {source}",r.id,quoted(r.name),r.state)
    }).collect());
    section("Intents under way", b.intents.lines(|i| {
        let machine = i.machine.map(|m| format!(" machine {m}{}",cut(i.cut_off == Some(true)))).unwrap_or_default();
        format!("{} {} {}{machine}",i.id,i.state,quoted(i.title))
    }).collect());
    section("Merge requests", b.merges.lines(|m| merge(m,false)).collect());
    section("Open to-dos", b.todos.lines(|t| format!("{} {}",t.id,quoted(t.title))).collect());
    section("Waiting on the user", b.gates.lines(|g| format!("gate {} intent {} {}",g.id,g.intent,quoted(g.title)))
        .chain(b.approvals.lines(|a| format!("approval {} of agent {}",a.id,a.agent))).collect());
    section("Machines", b.machines.lines(|m| format!("{} {} {}{}",m.id,quoted(m.name),m.state,cut(m.cut_off))).collect());
    section("Harnesses", b.harnesses.lines(harness).collect());
    section("Waiting for you", b.waiting.lines(message).collect());
    section("Channel (last 10)", b.recent.into_iter().map(message).collect());
    out.write_all(text.as_bytes()).or_else(output_error)
}
