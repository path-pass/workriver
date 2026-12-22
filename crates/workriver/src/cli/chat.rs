//! One post, sent with the credential of this start.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::http::answer::{POST_BUDGET, POST_ROUTE};
use super::{client, output_error, request};

#[derive(clap::Subcommand)]
pub enum Command {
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

pub(super) fn read(path: &Path, limit: usize, too_large: fn() -> client::Failure) -> Result<String,client::Failure> {
    let failed = |e: io::Error| (2,format!("cannot read {}: {e}",path.display()));
    let input: Box<dyn Read> = if path == Path::new("-") {
        Box::new(io::stdin().lock())
    } else {
        Box::new(std::fs::File::open(path).map_err(failed)?)
    };
    let mut bytes = Vec::new();
    input.take(limit as u64 + 1).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() > limit { return Err(too_large()) }
    String::from_utf8(bytes).map_err(|e| failed(io::Error::new(io::ErrorKind::InvalidData,e)))
}

impl Command {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(),client::Failure> {
        let Self::Post { project, intent, thread, to, text, file } = self;
        let place = match project {
            Some(p) => format!("project:{p}"),
            None => format!("intent:{}",intent.expect("clap requires a place")),
        };
        let text = match text {
            Some(text) => text,
            None => read(&file.expect("clap requires text or a file"), POST_BUDGET.0, too_large)?,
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
