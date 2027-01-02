//! Project to-dos, intents, suggested rules and suggested schedules. The service checks the caller on each request.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{brief, client::{self, Failure}, output_error, quoted, request};
use crate::ids::{IntentId, MachineId, ProjectId, ScheduleId, TodoId};

#[derive(clap::Subcommand)]
pub enum Todo {
    List {
        #[arg(value_parser = ProjectId::parse)]
        project: ProjectId,
        #[arg(long)]
        archived: bool,
    },
    Show {
        #[arg(value_parser = TodoId::parse)]
        todo: TodoId,
        #[arg(long)]
        full: bool,
    },
    Add {
        #[arg(value_parser = ProjectId::parse)]
        project: ProjectId,
        #[arg(long)]
        title: String,
        #[command(flatten)]
        body: Text,
        #[arg(long, value_parser = ["S", "M", "L"])]
        size: Option<String>,
    },
    Edit {
        #[arg(value_parser = TodoId::parse)]
        todo: TodoId,
        #[arg(long)]
        title: Option<String>,
        #[command(flatten)]
        body: Text,
        #[arg(long, value_parser = ["S", "M", "L"])]
        size: Option<String>,
    },
    Rank {
        #[arg(value_parser = TodoId::parse)]
        todo: TodoId,
        #[arg(allow_negative_numbers = true)]
        n: i64,
    },
    Archive { #[arg(value_parser = TodoId::parse)] todo: TodoId },
    Restore { #[arg(value_parser = TodoId::parse)] todo: TodoId },
    /// Make the to-do's intent; add no intent for it
    Start { #[arg(value_parser = TodoId::parse)] todo: TodoId },
}

#[derive(clap::Subcommand)]
pub enum Intent {
    List {
        #[arg(value_parser = ProjectId::parse)]
        project: ProjectId,
        #[arg(long)]
        ended: bool,
    },
    /// Add an intent for work that is on no to-do
    Add {
        #[arg(value_parser = ProjectId::parse)]
        project: ProjectId,
        #[command(flatten)]
        goal: Goal,
        #[arg(long, value_parser = ["S", "M", "L"])]
        size: Option<String>,
    },
    Edit {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        goal_file: Option<PathBuf>,
        #[arg(long)]
        brief_file: Option<PathBuf>,
        #[arg(long, value_parser = ["S", "M", "L"])]
        size: Option<String>,
    },
    /// Set the teamlead's harness and model: for a draft, a stopped teamlead or a finished team
    ///
    /// Only the user can close a running teamlead. What the user closed before its team finished
    /// is the user's to change and start again, in the intent's menu. It starts nothing. The next
    /// start takes them: the same harness goes on with its conversation if that is still there,
    /// another begins a new one. The tasks and messages stay.
    Lead {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[arg(long, help = super::HARNESS_HELP)]
        harness: String,
        /// Without it, the model it last used, or the harness's default
        #[arg(long)]
        model: Option<String>,
    },
    Rank {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[arg(allow_negative_numbers = true)]
        n: i64,
    },
    Delegate {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[arg(long, value_parser = MachineId::parse)]
        machine: MachineId,
        #[arg(long)]
        brief_file: Option<PathBuf>,
    },
    StartAgain {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        /// Open an intent whose team has finished, or that is done, for more work.
        #[arg(long)]
        reopen: bool,
        /// Run it on another machine, in a new conversation.
        #[arg(long, value_parser = MachineId::parse, requires = "reopen")]
        machine: Option<MachineId>,
    },
    Abandon {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[command(flatten)]
        body: Text,
    },
    Supersede {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[command(flatten)]
        goal: Goal,
        #[arg(long)]
        note_file: Option<PathBuf>,
    },
    Split {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[command(flatten)]
        goal: Goal,
    },
    Done {
        #[arg(value_parser = IntentId::parse)]
        intent: IntentId,
        #[command(flatten)]
        body: Text,
    },
}

#[derive(clap::Subcommand)]
pub enum Rules {
    /// Suggest a whole new text of one of the project's rules: the user accepts or declines it
    Propose {
        #[arg(value_parser = ProjectId::parse)]
        project: ProjectId,
        /// Which text: for everyone, for running the work, or the manager's own
        #[arg(long = "for", value_name = "AUDIENCE", value_parser = ["everyone", "leads", "manager"])]
        audience: String,
        /// The number `workriver brief` gives for that text
        // Its id is not `after`, which names a task in the other commands (the guides' test).
        #[arg(long = "after", value_name = "NUMBER", value_parser = clap::value_parser!(i64).range(0..))]
        number: i64,
        /// The whole new text; an empty one takes the rules away
        #[arg(long)]
        file: PathBuf,
        /// What the user reads with it
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        why: String,
    },
}

impl Rules {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(), Failure> {
        let Self::Propose { project, audience, number, file, why } = self;
        let body = json!({"audience":audience,"after":number,"text":read(&file)?,"why":why});
        let r = post(&format!("/api/projects/{project}/rules/propose"), body)?;
        let text = |key: &str| r[key].as_str().ok_or_else(client::failed);
        let no = r["no"].as_i64().ok_or_else(client::failed)?;
        writeln!(out, "rules {} number {no} proposed; message {}", text("id")?, text("message")?).or_else(output_error)
    }
}

#[derive(clap::Subcommand)]
pub enum Schedule {
    /// Suggest an instruction that workriver sends you by time: the user accepts or declines it
    ///
    /// Nothing runs before the user has accepted it, and its time counts from then. From then on
    /// it is the user's alone.
    Propose {
        #[arg(value_parser = ProjectId::parse)]
        project: ProjectId,
        /// Each day at this time in --zone
        #[arg(long, value_name = "HH:MM", requires = "zone", required_unless_present = "every", conflicts_with = "every")]
        daily: Option<String>,
        /// The user's time zone, as `Asia/Tokyo`
        #[arg(long, value_name = "ZONE", requires = "daily", conflicts_with = "every")]
        zone: Option<String>,
        /// Every so many hours, in half hours from 0.5 to 24
        #[arg(long, value_name = "HOURS", value_parser = minutes)]
        every: Option<i64>,
        /// The whole instruction, at most 2048 bytes
        #[arg(long)]
        file: PathBuf,
        /// What the user reads with it
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        why: String,
        /// The suggestion it takes the place of, which still waits for the user
        #[arg(long, value_name = "SUGGESTION", value_parser = ScheduleId::parse)]
        replaces: Option<ScheduleId>,
    },
}

/// Hours as whole minutes. Which of them make a rule is the service's to say.
fn minutes(hours: &str) -> Result<i64, String> {
    let minutes = hours.parse::<f64>().map_err(|e| e.to_string())? * 60.0;
    if minutes.fract() == 0.0 { Ok(minutes as i64) } else { Err("give half hours, from 0.5 to 24".into()) }
}

impl Schedule {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(), Failure> {
        let Self::Propose { project, daily, zone, every, file, why, replaces } = self;
        let rule = match every {
            Some(minutes) => json!({"kind":"every","minutes":minutes}),
            None => json!({"kind":"daily","at":daily,"zone":zone}),
        };
        let body = json!({"text":read(&file)?,"rule":rule,"why":why,"replaces":replaces});
        let r = post(&format!("/api/projects/{project}/schedules/propose"), body)?;
        let text = |key: &str| r[key].as_str().ok_or_else(client::failed);
        writeln!(out, "schedule {} proposed; message {}", text("id")?, text("message")?).or_else(output_error)
    }
}

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("source").required(true).args(["text", "file"])))]
pub struct Goal {
    #[arg(long)]
    title: String,
    #[command(flatten)]
    body: Text,
}

impl Goal {
    fn read(self) -> Result<Value, Failure> {
        Ok(json!({"title":self.title, "goal":self.body.read()?}))
    }
}

fn check_stdin(a: &Option<PathBuf>, b: &Option<PathBuf>) -> Result<(), Failure> {
    if [a, b].iter().all(|f| f.as_deref() == Some(Path::new("-"))) {
        return Err((2, "use standard input only once".into()))
    }
    Ok(())
}

#[derive(clap::Args)]
#[group(multiple = false)]
pub struct Text {
    #[arg(long, allow_hyphen_values = true)]
    text: Option<String>,
    #[arg(long)]
    file: Option<PathBuf>,
}

impl Text {
    fn read(self) -> Result<Option<String>, Failure> {
        Ok(self.text.or(self.file.as_deref().map(read).transpose()?))
    }
}

fn read(path: &Path) -> Result<String, Failure> {
    let failed = |e: io::Error| (2, format!("cannot read {}: {e}", path.display()));
    let input: Box<dyn Read> = if path == Path::new("-") {
        Box::new(io::stdin().lock())
    } else {
        Box::new(std::fs::File::open(path).map_err(failed)?)
    };
    // Never send a truncated field: a text over the body's budget is refused here.
    let most = crate::http::answer::BODY_MOST;
    let mut bytes = Vec::new();
    input.take(most as u64 + 1).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() > most {
        return Err((2, format!("{} is larger than {} MiB, the most one request takes", path.display(), most >> 20)))
    }
    String::from_utf8(bytes).map_err(|e| failed(io::Error::new(io::ErrorKind::InvalidData, e)))
}

fn post(path: &str, body: Value) -> Result<Value, Failure> {
    let mut answer = request(path, Some(body.to_string().as_bytes()))?;
    Ok(answer["recorded"].take())
}

fn with_size(mut body: Value, size: Option<String>) -> Value {
    // A null size removes it, so leave it out when the caller gave none.
    if let Some(size) = size { body["size"] = Value::String(size); }
    body
}

impl Todo {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(), Failure> {
        let (todo, verb, body, result) = match self {
            Self::List { project, archived } => {
                let state = if archived { "archived" } else { "open" };
                return list(&format!("/api/projects/{project}/todos?state={state}"), out);
            }
            Self::Show { todo, full } => {
                let mut reply = request(&format!("/api/todos/{todo}"), None)?;
                let item: TodoDetail = serde_json::from_value(reply["todo"].take()).map_err(|_| client::failed())?;
                return writeln!(out, "{}", item.show(full)).or_else(output_error);
            }
            Self::Add { project, title, body, size } => {
                let data = json!({"title":title,"text":body.read()?.unwrap_or_default(),"size":size});
                let id = post(&format!("/api/projects/{project}/todos"), data)?;
                return writeln!(out, "todo {} open", id.as_str().ok_or_else(client::failed)?).or_else(output_error);
            }
            Self::Edit { todo, title, body, size } =>
                (todo, "edit", with_size(json!({"title":title,"text":body.read()?}), size), "edited".into()),
            Self::Rank { todo, n } => (todo, "rank", json!({"rank":n}), format!("rank {n}")),
            Self::Archive { todo } => (todo, "archive", json!({}), "archived".into()),
            Self::Restore { todo } => (todo, "restore", json!({}), "open".into()),
            Self::Start { todo } => {
                let r = post(&format!("/api/todos/{todo}/start"), json!({}))?;
                let i = r["intent"].as_str().ok_or_else(client::failed)?;
                let n = r["no"].as_i64().ok_or_else(client::failed)?;
                let m = r["card"].as_str().ok_or_else(client::failed)?;
                return writeln!(out, "todo {todo} started; intent {i} number {n}; message {m}").or_else(output_error);
            }
        };
        post(&format!("/api/todos/{todo}/{verb}"), body)?;
        writeln!(out, "todo {todo} {result}").or_else(output_error)
    }
}

impl Intent {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(), Failure> {
        let (intent, verb, body, result) = match self {
            Self::List { project, ended } => {
                let state = if ended { "ended" } else { "under_way" };
                return list(&format!("/api/projects/{project}/intents?state={state}"), out);
            }
            Self::Add { project, goal, size } => {
                let id = post(&format!("/api/projects/{project}/intents"), with_size(goal.read()?, size))?;
                return writeln!(out, "intent {} draft", id.as_str().ok_or_else(client::failed)?).or_else(output_error);
            }
            Self::Edit { intent, title, goal_file, brief_file, size } => {
                check_stdin(&goal_file, &brief_file)?;
                let goal = goal_file.as_deref().map(read).transpose()?;
                let brief = brief_file.as_deref().map(read).transpose()?;
                (intent, "edit", with_size(json!({"title":title,"goal":goal,"brief":brief}), size), "edited".into())
            }
            Self::Lead { intent, harness, model } =>
                (intent, "lead", json!({"harness":harness,"model":model}), "lead set".into()),
            Self::Rank { intent, n } => (intent, "rank", json!({"rank":n}), format!("rank {n}")),
            Self::Delegate { intent, machine, brief_file } => {
                let brief = brief_file.as_deref().map(read).transpose()?;
                (intent, "delegate", json!({"machine":machine.as_str(),"brief":brief}), "delegated".into())
            }
            Self::StartAgain { intent, reopen, machine } => {
                let body = if reopen { json!({"reopen":{"machine":machine.as_ref().map(MachineId::as_str)}}) } else { json!({}) };
                let r = post(&format!("/api/intents/{intent}/start-again"), body)?;
                let n = r.as_i64().ok_or_else(client::failed)?;
                return writeln!(out, "intent {intent} start requested {n}").or_else(output_error);
            }
            Self::Abandon { intent, body } =>
                (intent, "abandon", json!({"note":body.read()?}), "abandoned".into()),
            Self::Supersede { intent, goal, note_file } => {
                check_stdin(&goal.body.file, &note_file)?;
                let mut data = goal.read()?;
                if let Some(path) = note_file { data["note"] = Value::String(read(&path)?); }
                let id = post(&format!("/api/intents/{intent}/supersede"), data)?;
                return writeln!(out, "intent {} draft; supersedes {intent}", id.as_str().ok_or_else(client::failed)?).or_else(output_error);
            }
            Self::Split { intent, goal } => {
                let id = post(&format!("/api/intents/{intent}/split"), goal.read()?)?;
                return writeln!(out, "intent {} draft; split from {intent}", id.as_str().ok_or_else(client::failed)?).or_else(output_error);
            }
            Self::Done { intent, body } => (intent, "done", json!({"note":body.read()?}), "done".into()),
        };
        post(&format!("/api/intents/{intent}/{verb}"), body)?;
        writeln!(out, "intent {intent} {result}").or_else(output_error)
    }
}

#[derive(Deserialize)]
struct Items { items: Vec<Row> }

#[derive(Deserialize)]
struct Row {
    id: String, title: String, state: String, rank: i64, size: Option<String>,
    no: Option<i64>, machine: Option<String>, intent: Option<String>,
}

impl Row {
    fn line(self, quote: fn(String) -> String) -> String {
        let Self { id, title, state, rank, size, no, machine, intent } = self;
        let title = quote(title);
        let mut line = if let Some(n) = no {
            let machine = machine.map(|m| format!(" machine {m}")).unwrap_or_default();
            format!("{id} {state} {title}{machine} number {n} rank {rank}")
        } else {
            format!("{id} {title} {state} rank {rank}")
        };
        if let Some(s) = size { line += &format!(" size {s}"); }
        if let Some(i) = intent { line += &format!(" intent {i}"); }
        line
    }
}

fn list(path: &str, out: &mut impl Write) -> Result<(), Failure> {
    let rows: Items = serde_json::from_value(request(path, None)?).map_err(|_| client::failed())?;
    for row in rows.items {
        if let Err(e) = writeln!(out, "{}", row.line(super::records::short)) { return output_error(e) }
    }
    Ok(())
}

#[derive(Deserialize)]
struct TodoDetail {
    #[serde(flatten)]
    row: Row,
    text: String,
}

impl TodoDetail {
    fn show(mut self, full: bool) -> String {
        let limit = if full { usize::MAX } else { 16 * 1024 };
        let title = &mut self.row.title;
        let cut = title.len() + self.text.len() > limit;
        let id = self.row.id.clone();
        let left = limit.saturating_sub(title.len());
        title.truncate(title.floor_char_boundary(limit));
        self.text.truncate(self.text.floor_char_boundary(left));
        let mut line = self.row.line(quoted);
        if !self.text.is_empty() { brief::body(&mut line, &self.text); }
        if cut { line += &format!("\n[cut: workriver todo show {id} --full]"); }
        line
    }
}
