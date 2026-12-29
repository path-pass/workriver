//! The intent as its reader may see it, and the lines the teamlead manages.
use serde::Deserialize;
use serde_json::json;
use super::{brief, client::Failure, quoted, records::*};

#[derive(clap::Subcommand)]
pub enum Intent {
    Show { intent: Id, #[arg(long)] full: bool },
}

#[derive(Deserialize)]
struct Detail {
    intent: Record, team: Option<Team>, lines: Option<Vec<Row>>, merge_requests: Option<Vec<brief::Merge>>,
}
#[derive(Deserialize)]
struct Record {
    id: String, state: String, title: String, project: String, goal: String, brief: Option<String>,
    machine: Option<String>, supersedes: Option<String>, split_from: Option<String>, close_note: Option<String>,
    #[serde(default)] findings: String,
}
#[derive(Deserialize)]
struct Team {
    id: String, state: String, lead: String, handoff: Option<String>, fail_reason: Option<crate::work::Cause>,
}
#[derive(Deserialize)]
struct Row {
    id: String, state: String, title: String, repository: Option<String>, handoff: Option<String>,
    branch: Option<String>, base: Option<String>, worktree: Option<String>, purpose: Option<String>,
}

impl Intent {
    pub(super) fn run(self) -> Result<String,Failure> {
        let Self::Show { intent, full } = self;
        let d: Detail = get(&format!("/api/intents/{intent}"))?;
        let i = d.intent;
        let mut out = format!("{} {} {}",i.id,i.state,quoted(i.title));
        if let Some(m) = i.machine { out += &format!(" machine {m}"); }
        out += &format!(" project {}",i.project);
        if let Some(id) = i.supersedes { out += &format!("\nSupersedes intent {id}"); }
        if let Some(id) = i.split_from { out += &format!("\nSplit from intent {id}"); }
        // The default is not said: the teamlead decides them (the user may always).
        if i.findings == "user" { out += "\nFindings: the user decides them, not the teamlead"; }
        let mut budget = Budget::new(full);
        out += "\nGoal:";
        budget.body(&mut out,&i.goal);
        if let Some(text) = i.brief {
            out += "\nProject rules:";
            budget.body(&mut out,&text);
        }
        if let Some(note) = i.close_note {
            out += "\nNotes:";
            budget.body(&mut out,&note);
        }
        if let Some(t) = d.team {
            out += &format!("\nteam {} {} lead {}",t.id,t.state,t.lead);
            if let Some(m) = t.handoff { out += &format!(" handoff {m}"); }
            if let Some(reason) = t.fail_reason { budget.body(&mut out,&reason.to_string()); }
        }
        budget.finish(&mut out,&format!("intent show {intent}"));
        for l in d.lines.into_iter().flatten() {
            out += &format!("\nline {} {}",l.id,l.state);
            if let Some(r) = l.repository { out += &format!(" repository {r}"); }
            if let Some(m) = l.handoff { out += &format!(" handoff {m}"); }
            out += &format!(" {}",short(l.title));
            for (field,value) in [("branch",l.branch),("base",l.base),("worktree",l.worktree),("purpose",l.purpose)] {
                if let Some(s) = value { out += &format!(" {field} {}",short(s)); }
            }
        }
        for m in d.merge_requests.into_iter().flatten() {
            out += &format!("\n{}",brief::merge(m,true));
        }
        Ok(out)
    }
}

#[derive(clap::Subcommand)]
pub enum Line {
    Add {
        intent: Id, #[arg(long)] title: String, #[arg(long)] purpose: Option<String>, #[arg(long)] repository: Option<String>,
        #[arg(long)] branch: Option<String>, #[arg(long)] base: Option<String>, #[arg(long)] worktree: Option<String>,
    },
    Edit {
        line: Id, #[arg(long)] title: Option<String>, #[arg(long)] purpose: Option<String>,
        #[arg(long)] branch: Option<String>, #[arg(long)] base: Option<String>, #[arg(long)] worktree: Option<String>,
    },
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Close { line: Id, #[command(flatten)] body: Text },
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Drop { line: Id, #[command(flatten)] body: Text },
    Reopen { line: Id },
}

impl Line {
    pub(super) fn run(self) -> Result<String,Failure> {
        match self {
            Self::Add { intent,title,purpose,repository,branch,base,worktree } => {
                let id = post(&format!("/api/intents/{intent}/lines"),json!({"title":title,"purpose":purpose,"repository":repository,
                    "branch":branch,"base":base,"worktree":worktree}))?;
                Ok(format!("line {} open",string(&id)?))
            }
            Self::Edit { line,title,purpose,branch,base,worktree } => {
                post(&format!("/api/lines/{line}/edit"),json!({"title":title,"purpose":purpose,"branch":branch,"base":base,"worktree":worktree}))?;
                Ok(format!("line {line} edited"))
            }
            Self::Close { line,body } => {
                let id = post(&format!("/api/lines/{line}/close"),json!({"handoff":body.read()?}))?;
                Ok(format!("line {line} closed; handoff {}",string(&id)?))
            }
            Self::Drop { line,body } => {
                post(&format!("/api/lines/{line}/drop"),json!({"reason":body.read()?}))?;
                Ok(format!("line {line} dropped"))
            }
            Self::Reopen { line } => {
                post(&format!("/api/lines/{line}/reopen"),json!({}))?;
                Ok(format!("line {line} open"))
            }
        }
    }
}
