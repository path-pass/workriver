//! The account command and the commands for an agent started on this machine.
mod account;
pub use account::{Account, parse};
mod brief;
mod chat;
mod find;
pub(crate) mod client;
mod guide;
mod manager;
mod output;
mod records;
mod task;
mod plan;
mod agent;
mod finish;
use std::io::{self, Write};
use serde_json::Value;
use crate::access::Secret;

const HARNESS_HELP: &str = "Harness name from `workriver brief`";

#[derive(serde::Deserialize)]
struct Receipt {
    operation: String,
    generation: u32,
    size: i64,
    filenames: Vec<String>,
    outcome: Value,
    blocked: Option<String>,
}

/// `intent`: one group for the manager's commands and the team's read.
#[derive(clap::Subcommand)]
pub enum Intent {
    #[command(flatten)]
    Manager(manager::Intent),
    #[command(flatten)]
    Team(plan::Intent),
}

#[derive(clap::Subcommand)]
pub enum Command {
    Brief { #[arg(long)] handoff: bool },
    Guide { name: Option<guide::Name> },
    #[command(subcommand)]
    Chat(chat::Command),
    #[command(subcommand)]
    Todo(manager::Todo),
    #[command(subcommand)]
    Intent(Intent),
    #[command(subcommand)]
    Rules(manager::Rules),
    #[command(subcommand)]
    Schedule(manager::Schedule),
    #[command(subcommand)]
    Task(task::Command),
    #[command(subcommand)]
    Output(output::Command),
    #[command(subcommand)]
    Line(plan::Line),
    #[command(subcommand)]
    Agent(agent::Command),
    #[command(subcommand)]
    Finding(finish::Finding),
    #[command(subcommand)]
    Commit(finish::Commit),
    #[command(subcommand)]
    Merge(finish::Merge),
    #[command(subcommand)]
    Team(finish::Team),
    /// Show your commands kept on this machine.
    Kept {
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        n: Option<i64>,
    },
}

impl Command {
    pub fn run(self) -> Result<(),client::Failure> {
        let mut out = io::stdout().lock();
        match self {
            Self::Guide { name } => out.write_all(guide::text(name).as_bytes()).or_else(output_error),
            Self::Brief { handoff } => brief::print(request(if handoff { "/api/brief?handoff=true" } else { "/api/brief" }, None)?, &mut out),
            Self::Chat(command) => command.run(&mut out),
            Self::Todo(command) => command.run(&mut out),
            Self::Intent(Intent::Manager(command)) => command.run(&mut out),
            Self::Intent(Intent::Team(command)) => records::print(command.run()?, &mut out),
            Self::Rules(command) => command.run(&mut out),
            Self::Schedule(command) => command.run(&mut out),
            Self::Task(command) => records::print(command.run()?, &mut out),
            Self::Output(command) => command.run(&mut out),
            Self::Line(command) => records::print(command.run()?, &mut out),
            Self::Agent(command) => records::print(command.run()?, &mut out),
            Self::Finding(command) => records::print(command.run()?, &mut out),
            Self::Commit(command) => records::print(command.run()?, &mut out),
            Self::Merge(command) => records::print(command.run()?, &mut out),
            Self::Team(command) => records::print(command.run()?, &mut out),
            Self::Kept { n } => kept(n, &mut out),
        }
    }
}

fn request(path: &str, body: Option<&[u8]>) -> Result<Value,client::Failure> {
    request_with_type(path, "application/json", body)
}

fn request_with_type(path: &str, media: &str, body: Option<&[u8]>) -> Result<Value,client::Failure> {
    let missing = || (2, "this command is for an agent workriver started; the user acts on the page".to_string());
    let token = std::env::var("WORKRIVER_TOKEN").ok().filter(|t| !t.is_empty()).ok_or_else(missing)?;
    let token = Secret::read(token).ok_or_else(client::ended)?;
    let port = std::env::var("WORKRIVER_PORT").ok().and_then(|s| s.parse().ok()).ok_or_else(missing)?;
    client::request(port, &token, path, media, body)
}

fn kept(n: Option<i64>, out: &mut impl Write) -> Result<(),client::Failure> {
    if let Some(n) = n {
        let row: Receipt = serde_json::from_value(request(&format!("/api/kept/{n}"), None)?).map_err(|_|client::failed())?;
        return row.write(out,n).or_else(output_error)
    }
    let rows: Vec<(i64,String)> = serde_json::from_value(request("/api/kept", None)?).map_err(|_|client::failed())?;
    for (seq,operation) in rows {
        if let Err(e) = writeln!(out,"{seq} {operation}") { return output_error(e) }
    }
    Ok(())
}

fn output_error(e: io::Error) -> Result<(),client::Failure> {
    if e.kind() == io::ErrorKind::BrokenPipe { return Ok(()) }
    Err((5,format!("cannot write to standard output: {e}")))
}

fn quoted(mut name: String) -> String {
    name.retain(|c| !c.is_control() && !matches!(c,'\u{2028}'|'\u{2029}'));
    format!("{name:?}")
}

impl Receipt {
    fn write(self, out: &mut impl Write, n: i64) -> io::Result<()> {
        write!(out,"{n} {} start {} {} bytes",self.operation,self.generation,self.size)?;
        for name in self.filenames {
            write!(out," {}", quoted(name))?;
        }
        let result = &self.outcome;
        if let Some(reason) = result["refused"].as_str() {
            writeln!(out," refused: {reason}")?;
        } else if let Some(value) = result.get("recorded") {
            write!(out," recorded")?;
            fields(out,value)?;
            writeln!(out)?;
        } else {
            writeln!(out," no answer yet. It may already be recorded.")?;
            if let Some(reason) = self.blocked { writeln!(out,"{reason}")?; }
        }
        Ok(())
    }
}

// The saved result is an id, a list of ids, a state or the fields of a receipt.
fn fields(out: &mut impl Write, value: &Value) -> io::Result<()> {
    match value {
        Value::Null => {}
        Value::String(text) => write!(out," {text}")?,
        Value::Array(items) => for item in items { fields(out,item)?; },
        Value::Object(items) => for (key,v) in items { write!(out," {key}")?; fields(out,v)?; },
        other => write!(out," {other}")?,
    }
    Ok(())
}
