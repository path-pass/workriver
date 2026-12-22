//! Conversation reads and posts with the credential of this start.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::http::answer::{POST_BUDGET, POST_ROUTE};
use super::{client, output_error, request};

#[derive(clap::Subcommand)]
pub enum Command {
    #[command(group(clap::ArgGroup::new("place").required(true).args(["project","intent"])))]
    Read {
        #[arg(long, value_parser = id)]
        project: Option<String>,
        #[arg(long, value_parser = id)]
        intent: Option<String>,
        #[arg(long, value_parser = id)]
        thread: Option<String>,
        #[arg(long, value_parser = id)]
        before: Option<String>,
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=i64::from(workriver_chat::MOST_PER_PAGE)))]
        limit: u32,
    },
    Show {
        #[arg(value_parser = id)]
        message: String,
    },
    #[command(group(clap::ArgGroup::new("place").required(true).args(["project","intent"])))]
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Post {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        intent: Option<String>,
        #[arg(long)]
        thread: Option<String>,
        #[arg(long, value_parser = recipient)]
        to: String,
        #[arg(long, allow_hyphen_values = true)]
        text: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

fn recipient(s: &str) -> Result<String,&'static str> {
    if s == "nobody" || workriver_chat::Recipient::from_code(s).is_some() {
        Ok(s.to_owned())
    } else {
        Err("use human, manager, teamlead, agent:ID or nobody")
    }
}

fn too_large() -> client::Failure {
    (2,format!("the whole post must fit in {} MiB", POST_BUDGET.0 >> 20))
}

fn read(path: &Path) -> Result<String,client::Failure> {
    let failed = |e: io::Error| (2,format!("cannot read {}: {e}",path.display()));
    let input: Box<dyn Read> = if path == Path::new("-") {
        Box::new(io::stdin().lock())
    } else {
        Box::new(std::fs::File::open(path).map_err(failed)?)
    };
    let mut bytes = Vec::new();
    input.take(POST_BUDGET.0 as u64 + 1).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() > POST_BUDGET.0 { return Err(too_large()) }
    String::from_utf8(bytes).map_err(|e| failed(io::Error::new(io::ErrorKind::InvalidData,e)))
}

impl Command {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(),client::Failure> {
        let (project,intent,thread,to,text,file) = match self {
            Self::Read { project,intent,thread,before,limit } => {
                let (kind,channel) = match project {
                    Some(p) => ("project",p),
                    None => ("intent",intent.expect("clap requires a place")),
                };
                let mut query = format!("/api/chat?place={kind}:{channel}&limit={limit}");
                let mut place = format!("--{kind} {channel}");
                if let Some(root) = thread {
                    query += &format!("&root={root}");
                    place += &format!(" --thread {root}");
                }
                if let Some(at) = before { query += &format!("&older_than={at}"); }
                let page: Page = serde_json::from_value(request(&query,None)?).map_err(|_| client::failed())?;
                let mut text = String::new();
                for m in &page.messages { m.write(&mut text,false)?; }
                if page.older.is_some() {
                    let first = page.messages.first().ok_or_else(client::failed)?;
                    text += &format!("older: workriver chat read {place} --before {}\n",first.id);
                }
                return out.write_all(text.as_bytes()).or_else(output_error)
            }
            Self::Show { message } => {
                let one: One = serde_json::from_value(request(&format!("/api/messages/{message}"),None)?).map_err(|_|client::failed())?;
                let mut text = String::new();
                one.message.write(&mut text,true)?;
                return out.write_all(text.as_bytes()).or_else(output_error)
            }
            Self::Post { project,intent,thread,to,text,file } => (project,intent,thread,to,text,file),
        };
        let place = match project {
            Some(p) => format!("project:{p}"),
            None => format!("intent:{}",intent.expect("clap requires a place")),
        };
        let text = match text {
            Some(text) => text,
            None => read(&file.expect("clap requires text or a file"))?,
        };
        // A post by an agent with no recipient prompts nobody.
        let recipient = (to != "nobody").then_some(to.as_str());
        let mut body = serde_json::json!({"place":place,"root":thread,"to":recipient});
        body["text"] = serde_json::Value::String(text);
        let body = body.to_string();
        if body.len() > POST_BUDGET.0 { return Err(too_large()) }
        let answer = request(POST_ROUTE,Some(body.as_bytes()))?;
        let id = answer["recorded"].as_str().ok_or_else(client::failed)?;
        let who = recipient.unwrap_or("nobody: nobody is prompted");
        writeln!(out,"message {id} to {who}").or_else(output_error)
    }
}

fn id(s: &str) -> Result<String, &'static str> {
    crate::ids::canonical_id("id",s).map(str::to_owned).map_err(|_|"use a full id")
}

#[derive(serde::Deserialize)]
struct Page { messages: Vec<Message>, older: Option<String> }
#[derive(serde::Deserialize)]
struct One { message: Message }
#[derive(serde::Deserialize)]
struct Message {
    id: String, head: String, text: String, long: bool, created_at: String, attachments: Vec<File>,
}
#[derive(serde::Deserialize)]
struct File { size: u64, mime: String, name: String }

impl Message {
    fn write(&self, text: &mut String, full: bool) -> Result<(),client::Failure> {
        let time = self.created_at.get(..16).ok_or_else(client::failed)?;
        *text += &format!("{}\n{time}Z",self.head);
        let end = if full { None } else {
            self.text.match_indices(super::brief::BREAKS).nth(11).map(|(at,_)| at)
        };
        super::brief::body(text,&self.text[..end.unwrap_or(self.text.len())]);
        if !full && (self.long || end.is_some()) {
            *text += &format!("\n[cut: workriver chat show {}]",self.id);
        }
        if full && !self.attachments.is_empty() {
            *text += "\nFiles:";
            for f in &self.attachments {
                *text += &format!("\n  {} bytes {} {}", f.size, f.mime, super::quoted(f.name.clone()));
            }
        }
        text.push('\n');
        Ok(())
    }
}
