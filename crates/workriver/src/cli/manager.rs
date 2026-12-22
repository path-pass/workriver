//! Project to-dos and intents. The service checks the caller on each request.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{brief, client::{self, Failure}, output_error, quoted, request};
use crate::ids::{ProjectId, TodoId};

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
    // Leave the route to refuse an oversized body. Never send a truncated field that fits.
    let mut bytes = Vec::new();
    input.take(crate::http::answer::BODY_MOST as u64 + 1).read_to_end(&mut bytes).map_err(failed)?;
    String::from_utf8(bytes).map_err(|e| failed(io::Error::new(io::ErrorKind::InvalidData, e)))
}

fn post(path: &str, body: Value) -> Result<Value, Failure> {
    let mut answer = request(path, Some(body.to_string().as_bytes()))?;
    Ok(answer["recorded"].take())
}

fn edit(mut body: Value, size: Option<String>) -> Value {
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
                (todo, "edit", edit(json!({"title":title,"text":body.read()?}), size), "edited".into()),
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
        let Self::List { project, ended } = self;
        let state = if ended { "ended" } else { "under_way" };
        list(&format!("/api/projects/{project}/intents?state={state}"), out)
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
        if let Err(e) = writeln!(out, "{}", row.line(quoted)) { return output_error(e) }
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
