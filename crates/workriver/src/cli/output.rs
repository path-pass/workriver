//! What an intent's tasks and gates handed in.
use serde::Deserialize;
use std::io::Write;
use super::{brief::body, chat::File, client::Failure, quoted, records::*};
use crate::work::OTHER;

#[derive(clap::Subcommand)]
pub enum Command {
    /// What an intent's tasks delivered and the user answered, each with its number and its id.
    List { intent: Id, #[arg(long)] task: Option<Id> },
    /// One of them whole, each of its files as a copy on this machine.
    Show { output: Id },
}

#[derive(Deserialize)]
pub(super) struct Output { pub(super) id: String, doc: i64, pub(super) version: i64, title: String, task: String, gate: bool, base: Option<Base> }

/// The version of the same document it was made from.
#[derive(Deserialize)]
struct Base { version: i64 }

#[derive(Deserialize)]
struct Answer { result: String, picked: Option<String>, option: Option<String> }

#[derive(Deserialize)]
struct Whole { output: Option<Output>, answer: Option<Answer>, text: Option<String>, files: Vec<File> }

#[derive(Deserialize)]
struct Copy { path: String }

impl Output {
    pub(super) fn line(self, quote: fn(String) -> String) -> String {
        let (base, title) = (self.based_on(), quote(self.title));
        let of = if self.gate { format!("the user's answer to gate {} {title}",self.task) } else { format!("{title} from task {}",self.task) };
        format!("d{} v{} {of}{base}: output {}",self.doc,self.version,self.id)
    }

    /// Its number and its id, as one may be named to change.
    pub(super) fn named(&self) -> String { format!("d{} v{} ({})",self.doc,self.version,self.id) }

    /// What a task hands in, and how to read it whole.
    pub(super) fn handed_in(&self) -> String {
        format!("\nOutput: d{} v{}{}, workriver output show {}",self.doc,self.version,self.based_on(),self.id)
    }

    fn based_on(&self) -> String {
        self.base.as_ref().map(|b| format!(", based on d{} v{}",self.doc,b.version)).unwrap_or_default()
    }
}

impl Command {
    pub(super) fn run(self, to: &mut impl Write) -> Result<(),Failure> {
        match self {
            Self::List { intent, task } => {
                let of = task.map(|t| format!("?task={t}")).unwrap_or_default();
                let all: Items<Output> = get(&format!("/api/intents/{intent}/outputs{of}"))?;
                print(all.items.into_iter().map(|o| o.line(short)).collect::<Vec<_>>().join("\n"),to)
            }
            Self::Show { output } => {
                let o: Whole = get(&format!("/api/outputs/{output}"))?;
                let mut out = o.output.map_or(format!("output {output}"),|o| o.line(quoted));
                if let Some(a) = o.answer {
                    out += &format!("\nThe user answered: {}",a.result);
                    if a.picked.as_deref() == Some(OTHER) { out += "\nOption: Other, none of those offered"; }
                    if let Some(words) = a.option {
                        out += "\nOption (the teamlead's words):";
                        body(&mut out,&words);
                    }
                    out += if o.text.is_some() { "\nThe user's words:" } else { "\nThe user wrote nothing with it." };
                }
                if let Some(t) = o.text { body(&mut out,&t); }
                let (mut copies, mut lost, mut code) = (String::new(), String::new(), 0);
                for (n,f) in (1..).zip(&o.files) {
                    match copy(&output,n) {
                        Ok(path) => {
                            copies += &format!("\n  {n}. {}\n     {path}",f.line());
                            if f.mime.starts_with("image/") { copies += "\n     A picture: open this path with your own image tool, such as view_image."; }
                        }
                        Err((c,why)) => { lost += &format!("\n  {n}. {}: {why}",f.line()); code = code.max(c); }
                    }
                }
                if !copies.is_empty() { out += &format!("\nFiles, your own copies:{copies}"); }
                print(out,to)?;
                if lost.is_empty() { Ok(()) } else { Err((code,format!("Files not fetched; run the same command to try again:{lost}"))) }
            }
        }
    }
}

/// The path of file `n` here, once it opens for this command too.
fn copy(output: &Id, n: usize) -> Result<String,Failure> {
    let Copy { path } = get(&format!("/api/outputs/{output}/files/{n}"))?;
    std::fs::File::open(&path).map_err(|e| (5,format!("cannot read {path}: {e}")))?;
    Ok(path)
}
