//! One post, sent with the credential of this start.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::http::answer::{MOST_FILES, MOST_NAME, POST_BUDGET, POST_ROUTE};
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
        #[arg(long, value_name = "PATH")]
        attach: Vec<PathBuf>,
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

fn filename(path: &Path) -> Result<&str,client::Failure> {
    let name = path.file_name().unwrap_or_default();
    let rename = || (2,format!("rename this file before sending it: {}",super::quoted(name.to_string_lossy().into_owned())));
    let name = name.to_str().ok_or_else(rename)?;
    if name.trim().is_empty() || name.contains(|c: char| c.is_control() || matches!(c,'"'|'\\'|'\u{2028}'|'\u{2029}')) {
        return Err(rename())
    }
    if name.len() > MOST_NAME { return Err((2,format!("a file's name has at most {MOST_NAME} bytes"))) }
    Ok(name)
}

// Leave room for the delimiters while reading. Choose them only after
// seeing the bytes, so even a collision never needs a second file read.
fn multipart(post: &str, files: &[PathBuf]) -> Result<(String,Vec<u8>),client::Failure> {
    if files.len() > MOST_FILES { return Err((2,format!("a post has at most {MOST_FILES} files"))) }
    let mut body = Vec::new();
    let mut offsets = Vec::new();
    let mut random = [0;16];
    let mut delimiter = |body: &mut Vec<u8>| {
        body.extend_from_slice(b"--");
        offsets.push(body.len());
        body.resize(body.len() + 2 * random.len(), 0);
    };
    delimiter(&mut body);
    write!(body,"\r\nContent-Disposition: form-data; name=\"post\"\r\nContent-Type: application/json\r\n\r\n{post}\r\n").unwrap();
    for path in files {
        let name = filename(path)?;
        delimiter(&mut body);
        write!(body,"\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").unwrap();
        let remaining = POST_BUDGET.0.checked_sub(body.len()).ok_or_else(too_large)?;
        let failed = |e: io::Error| (2,format!("cannot read {}: {e}",path.display()));
        if !path.metadata().map_err(failed)?.is_file() {
            return Err((2,format!("only regular files can be attached: {}",path.display())))
        }
        std::fs::File::open(path).map_err(failed)?.take(remaining as u64)
            .read_to_end(&mut body).map_err(failed)?;
        body.extend_from_slice(b"\r\n");
        if body.len() > POST_BUDGET.0 { return Err(too_large()) }
    }
    delimiter(&mut body);
    body.extend_from_slice(b"--\r\n");
    if body.len() > POST_BUDGET.0 { return Err(too_large()) }
    let boundary = loop {
        crate::ids::random(&mut random);
        let candidate = crate::ids::hex(&random);
        let line = format!("--{candidate}");
        if !body.split(|b| *b == b'\n').any(|s| s.starts_with(line.as_bytes())) { break candidate }
    };
    for start in offsets {
        body[start..start+boundary.len()].copy_from_slice(boundary.as_bytes());
    }
    Ok((format!("multipart/form-data; boundary={boundary}"),body))
}

impl Command {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(),client::Failure> {
        let Self::Post { project, intent, thread, to, text, file, attach } = self;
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
        let answer = if attach.is_empty() {
            request(POST_ROUTE,Some(body.as_bytes()))?
        } else {
            let (media,bytes) = multipart(&body,&attach)?;
            super::request_with_type(POST_ROUTE,&media,Some(&bytes))?
        };
        let id = answer["recorded"].as_str().ok_or_else(client::failed)?;
        let who = recipient.unwrap_or("nobody: nobody is prompted");
        writeln!(out,"message {id} to {who}").or_else(output_error)
    }
}
