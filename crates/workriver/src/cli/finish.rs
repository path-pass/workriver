//! Record a decision or a merge result. The teamlead does the merge itself.
use serde_json::json;
use super::{client::Failure, records::*};

#[derive(clap::Subcommand)]
pub enum Finding {
    Decide {
        finding: Id,
        #[arg(value_parser=["accept","reject","defer","revise"],help="with your reason; revise: to be fixed in the way your text gives")] decision: String,
        #[command(flatten)] body: Text,
    },
    /// Add to a finding, whatever was decided of it: its reviewer or the teamlead.
    Note { finding: Id, #[command(flatten)] body: Text, #[arg(long,value_name="PATH",help=super::task::ATTACH_HELP)] attach: Vec<std::path::PathBuf> },
}

impl Finding {
    pub(super) fn run(self) -> Result<String,Failure> {
        let (finding,decision,body) = match self {
            Self::Decide { finding,decision,body } => (finding,decision,body),
            Self::Note { finding,body,attach } => {
                let route = format!("/api/findings/{finding}/notes");
                let id = post_with(&route,json!({"text":body.any_to(&route)?}),&attach)?;
                return Ok(format!("finding {finding} note {}",string(&id)?));
            }
        };
        let state = match decision.as_str() {
            "accept" => "accepted",
            "reject" => "rejected",
            "defer" => "deferred",
            "revise" => "revised",
            _ => unreachable!("clap checks the decision"),
        };
        post(&format!("/api/findings/{finding}/decide"),json!({"decision":state,"note":body.optional()?}))?;
        Ok(format!("finding {finding} {state}"))
    }
}

#[derive(clap::Subcommand)]
pub enum Commit {
    /// A commit of the task's line whose message names no task, or another, is this task's: the last link stands.
    Link { #[arg(help="Its full id, or, once its code has arrived, its first 4 digits or more")] commit: String, task: Id },
    /// The link made by hand is taken back; what its message names counts again.
    Unlink { #[arg(help="Its id, or the beginning of it")] commit: String },
}

impl Commit {
    pub(super) fn run(self) -> Result<String,Failure> {
        match self {
            Self::Link { commit,task } => {
                let linked = post(&format!("/api/tasks/{task}/commits"),json!({"commit":commit}))?;
                let full = string(&linked["commit"])?;
                Ok(match linked["checked"].as_bool() {
                    Some(true) => format!("commit {full} linked to task {task}"),
                    _ => format!("commit {full} recorded for task {task}, not checked: its code has not arrived yet. When it has, the task shows it if it is one of its line's"),
                })
            }
            Self::Unlink { commit } => {
                let full = post("/api/commits/unlink",json!({"commit":commit}))?;
                Ok(format!("commit {} linked to no task by hand any more",string(&full)?))
            }
        }
    }
}

#[derive(clap::Subcommand)]
pub enum Merge {
    Request { line: Id, #[arg(long)] branch: String, #[arg(long)] sha: String },
    Withdraw { request: Id },
    Done {
        request: Id, #[arg(long)] sha: String,
        #[arg(long,value_parser=["fast_forward","merge_commit","other"])] how: String,
    },
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Failed { request: Id, #[command(flatten)] body: Text },
}

impl Merge {
    pub(super) fn run(self) -> Result<String,Failure> {
        match self {
            Self::Request { line,branch,sha } => {
                let id = post(&format!("/api/lines/{line}/merge-requests"),json!({"branch":branch,"head_sha":sha}))?;
                Ok(format!("merge request {} requested",string(&id)?))
            }
            Self::Withdraw { request } => {
                post(&format!("/api/merge-requests/{request}/withdraw"),json!({}))?;
                Ok(format!("merge request {request} withdrawn"))
            }
            Self::Done { request,sha,how } => {
                post(&format!("/api/merge-requests/{request}/done"),json!({"sha":sha,"how":how}))?;
                Ok(format!("merge request {request} merged {}",short(sha)))
            }
            Self::Failed { request,body } => {
                post(&format!("/api/merge-requests/{request}/failed"),json!({"text":body.read()?}))?;
                Ok(format!("merge request {request} failed"))
            }
        }
    }
}

#[derive(clap::Subcommand)]
pub enum Team {
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Finish { intent: Id, #[command(flatten)] body: Text },
}

impl Team {
    pub(super) fn run(self) -> Result<String,Failure> {
        let Self::Finish { intent,body } = self;
        let handoff = post(&format!("/api/intents/{intent}/finish"),json!({"handoff":body.read()?}))?;
        Ok(format!("team of intent {intent} finished; handoff {}",string(&handoff)?))
    }
}
