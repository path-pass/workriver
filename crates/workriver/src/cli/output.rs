//! What an intent's tasks and gates handed in.
use serde::Deserialize;
use super::{brief::body, chat::{files, File}, client::Failure, quoted, records::*};
use crate::work::OTHER;

#[derive(clap::Subcommand)]
pub enum Command {
    /// What an intent's tasks delivered and the user answered, each with its number and its id.
    List { intent: Id, #[arg(long)] task: Option<Id> },
    /// One of them whole.
    Show { output: Id },
}

#[derive(Deserialize)]
pub(super) struct Output { id: String, doc: i64, pub(super) version: i64, title: String, task: String, gate: bool }

#[derive(Deserialize)]
struct Answer { result: String, picked: Option<String>, option: Option<String> }

#[derive(Deserialize)]
struct Whole { output: Option<Output>, answer: Option<Answer>, text: Option<String>, files: Vec<File>, withheld: Option<usize> }

impl Output {
    pub(super) fn line(self, quote: fn(String) -> String) -> String {
        let title = quote(self.title);
        let of = if self.gate { format!("the user's answer to gate {} {title}",self.task) } else { format!("{title} from task {}",self.task) };
        format!("d{} v{} {of}: output {}",self.doc,self.version,self.id)
    }
}

impl Command {
    pub(super) fn run(self) -> Result<String,Failure> {
        match self {
            Self::List { intent, task } => {
                let of = task.map(|t| format!("?task={t}")).unwrap_or_default();
                let all: Items<Output> = get(&format!("/api/intents/{intent}/outputs{of}"))?;
                Ok(all.items.into_iter().map(|o| o.line(short)).collect::<Vec<_>>().join("\n"))
            }
            Self::Show { output } => {
                let o: Whole = get(&format!("/api/outputs/{output}"))?;
                let mut out = o.output.map_or(format!("output {output}"),|o| o.line(quoted));
                files(&mut out,&o.files);
                if let Some(n) = o.withheld { out += &format!("\nFiles: {n}, not given to you"); }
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
                Ok(out)
            }
        }
    }
}
