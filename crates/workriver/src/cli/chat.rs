//! Conversation reads and posts with the credential of this start.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::http::answer::{files_part, MOST_FILES, MOST_NAME, POST_BUDGET, POST_ROUTE};
use super::{client, output_error, records::{get, print}, request};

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
    Find(super::find::Find),
    #[command(group(clap::ArgGroup::new("place").required(true).args(["project","intent"])))]
    #[command(group(clap::ArgGroup::new("whom").required(true).args(["to","ask"])))]
    Post {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        intent: Option<String>,
        #[arg(long, conflicts_with = "ask")]
        thread: Option<String>,
        #[arg(long, value_parser = recipient)]
        to: Option<String>,
        #[arg(long, value_name = "QUESTION")]
        ask: Option<String>,
        #[arg(long, value_name = "LABEL", conflicts_with = "to")]
        option: Vec<String>,
        #[arg(long, allow_hyphen_values = true, conflicts_with = "file", required_unless_present_any = ["file","ask"])]
        text: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long, value_name = "PATH")]
        attach: Vec<PathBuf>,
    },
    Settle {
        #[arg(value_parser = id)]
        question: String,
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

/// `json` as the part `of` (`answer::files_part`), then the files.
fn multipart(of: &str, json: &str, files: &[PathBuf]) -> Result<(String,Vec<u8>),client::Failure> {
    if files.len() > MOST_FILES { return Err((2,format!("a post has at most {MOST_FILES} files"))) }
    let mut random = [0;16];
    crate::ids::random(&mut random);
    // 128 random bits: content is not scanned for them.
    let boundary = crate::ids::hex(&random);
    let mut body = Vec::new();
    write!(body,"--{boundary}\r\nContent-Disposition: form-data; name=\"{of}\"\r\nContent-Type: application/json\r\n\r\n{json}\r\n").unwrap();
    for path in files {
        let name = filename(path)?;
        write!(body,"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").unwrap();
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
    write!(body,"--{boundary}--\r\n").unwrap();
    if body.len() > POST_BUDGET.0 { return Err(too_large()) }
    Ok((format!("multipart/form-data; boundary={boundary}"),body))
}

/// A write that may carry files, with those of `attach`.
pub(super) fn send(route: &str, json: &str, attach: &[PathBuf]) -> Result<serde_json::Value,client::Failure> {
    if attach.is_empty() { return request(route,Some(json.as_bytes())) }
    let (media,bytes) = multipart(files_part(route).expect("a route that carries files"),json,attach)?;
    super::request_with_type(route,&media,Some(&bytes))
}

impl Command {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(),client::Failure> {
        let (project,intent,thread,to,ask,option,text,file,attach) = match self {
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
                out.write_all(text.as_bytes()).or_else(output_error)?;
                return copies(one.message.attachments.iter().map(|a| (&a.file,format!("/api/attachments/{}",a.id))),out)
            }
            Self::Find(find) => return find.run(out),
            Self::Settle { question } => {
                request(&format!("/api/questions/{question}/settle"),Some(b"{}"))?;
                return writeln!(out,"question {question} settled").or_else(output_error)
            }
            Self::Post { project,intent,thread,to,ask,option,text,file,attach } => (project,intent,thread,to,ask,option,text,file,attach),
        };
        let place = match project {
            Some(p) => format!("project:{p}"),
            None => format!("intent:{}",intent.expect("clap requires a place")),
        };
        let text = match (text,file) {
            (Some(text),_) => text,
            (_,Some(file)) => read(&file, POST_BUDGET.0, too_large)?,
            _ => String::new(),
        };
        // A post by an agent with no recipient prompts nobody.
        let recipient = to.as_deref().filter(|to| *to != "nobody");
        let mut body = serde_json::json!({"place":place,"root":thread,"to":recipient});
        if let Some(title) = &ask { body["ask"] = serde_json::json!({"title":title,"options":option}); }
        body["text"] = serde_json::Value::String(text);
        let body = body.to_string();
        if body.len() > POST_BUDGET.0 { return Err(too_large()) }
        let answer = send(POST_ROUTE,&body,&attach)?;
        let id = answer["recorded"].as_str().ok_or_else(client::failed)?;
        let who = match recipient {
            _ if ask.is_some() => return writeln!(out,"question {id} to human, open: it waits until answered").or_else(output_error),
            Some("human") => "human, to read; only --ask waits for an answer",
            other => other.unwrap_or("nobody: nobody is prompted"),
        };
        writeln!(out,"message {id} to {who}").or_else(output_error)
    }
}

pub(super) fn id(s: &str) -> Result<String, &'static str> {
    crate::ids::canonical_id("id",s).map(str::to_owned).map_err(|_|"use a full id")
}

#[derive(serde::Deserialize)]
struct Page { messages: Vec<Message>, older: Option<String> }
#[derive(serde::Deserialize)]
struct One { message: Message }
#[derive(serde::Deserialize)]
struct Message {
    id: String, head: String, text: String, long: bool, created_at: String, attachments: Vec<Attached>, record: Option<Record>,
}
#[derive(serde::Deserialize)]
struct Record { question: Option<Card> }
/// A question to the user as it stands. A data service from before questions had a state says none.
#[derive(serde::Deserialize)]
struct Card { questions: Vec<crate::inputs::Question>, state: Option<String>, answer: Option<Id> }
#[derive(serde::Deserialize)]
struct Id { id: String }

impl Card {
    /// What it asks, `field` making one field of a text of its asker's, and how it stands.
    fn write(&self, text: &mut String, field: fn(String) -> String) {
        for q in &self.questions {
            *text += &format!("\nasks the user: {}",field(q.title.clone()));
            if !q.options.is_empty() { *text += " options:"; }
            for o in &q.options { *text += &format!(" {}",field(o.clone())); }
        }
        if let Some(state) = &self.state {
            let stands = match (state.as_str(),&self.answer) {
                ("answered",Some(m)) => format!("answered by the user: message {}",m.id),
                ("settled",_) => "settled by its asker".into(),
                _ => state.clone(),
            };
            *text += &format!("\nstate: {stands}");
        }
    }
}
#[derive(serde::Deserialize)]
struct Attached { id: String, #[serde(flatten)] file: File }
#[derive(serde::Deserialize)]
pub(super) struct File { size: u64, pub(super) mime: String, name: String }

/// A record's files, each by its size, its type and its quoted name; nothing when it has none.
pub(super) fn files(text: &mut String, files: &[File]) {
    if !files.is_empty() { *text += "\nFiles:"; }
    for f in files { *text += &format!("\n  {}", f.line()); }
}

/// Beside a message printed in part: how many files it has, and how to get them.
pub(super) fn has_files(text: &mut String, n: usize, message: &str) {
    if n > 0 { *text += &format!("\n[files: {n}, workriver chat show {message}]"); }
}

#[derive(serde::Deserialize)]
struct Copy { path: String }

/// Each file and where to ask for it, printed as it comes as the reader's own copy on this
/// machine. What failed is said last, and fails the command: the same command is the retry.
pub(super) fn copies<'a>(files: impl Iterator<Item = (&'a File,String)>, to: &mut impl Write) -> Result<(),client::Failure> {
    let (mut title, mut lost, mut code) = ("Files, your own copies:\n", String::new(), 0);
    for (n,(f,at)) in (1..).zip(files) {
        match copy(&at) {
            Ok(path) => {
                let how = if f.mime.starts_with("image/") { "\n     A picture: open this path with your own image tool, such as view_image." } else { "" };
                print(format!("{title}  {n}. {}\n     {path}{how}",f.line()),to)?;
                title = "";
            }
            Err((c,why)) => { lost += &format!("\n  {n}. {}: {why}",f.line()); code = code.max(c); }
        }
    }
    if lost.is_empty() { Ok(()) } else { Err((code,format!("Files not fetched; run the same command to try again:{lost}"))) }
}

/// The path of the copy, once it opens for this command too.
fn copy(at: &str) -> Result<String,client::Failure> {
    let Copy { path } = get(at)?;
    std::fs::File::open(&path).map_err(|e| (5,format!("cannot read {path}: {e}")))?;
    Ok(path)
}

impl File {
    pub(super) fn line(&self) -> String {
        format!("{} bytes {} {}", self.size, self.mime, super::quoted(self.name.clone()))
    }
}

impl Message {
    fn write(&self, text: &mut String, full: bool) -> Result<(),client::Failure> {
        let time = self.created_at.get(..16).ok_or_else(client::failed)?;
        *text += &format!("{}\n{time}Z",self.head);
        if let Some(q) = self.record.as_ref().and_then(|r| r.question.as_ref()) { q.write(text,if full { super::quoted } else { super::records::short }); }
        let end = if full { None } else {
            self.text.match_indices(super::brief::BREAKS).nth(11).map(|(at,_)| at)
        };
        super::brief::body(text,&self.text[..end.unwrap_or(self.text.len())]);
        if !full && (self.long || end.is_some()) {
            *text += &format!("\n[cut: workriver chat show {}]",self.id);
        }
        if !full { has_files(text,self.attachments.len(),&self.id); }
        text.push('\n');
        Ok(())
    }
}
