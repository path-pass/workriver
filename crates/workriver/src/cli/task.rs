//! The task and the parts its reader may see.
use std::path::PathBuf;
use serde::Deserialize;
use serde_json::json;
use super::{chat::{files, File}, client, quoted};
use super::{client::Failure, records::*};

const ATTACH_HELP: &str = "Attach a file: the user opens it on the page; an agent sees only its name, type and size, so say in words what it shows";

fn numbered(s: &str) -> Result<(usize,PathBuf),&'static str> {
    s.split_once('=').and_then(|(n,path)| Some((n.parse().ok()?,PathBuf::from(path)))).ok_or("write N=PATH")
}

#[derive(clap::Subcommand)]
pub enum Command {
    List {
        intent: Id,
        #[arg(long, value_parser = ["todo","doing","delivered","dropped","waiting","answered"])]
        state: Option<String>,
    },
    Show { task: Id, #[arg(long)] full: bool },
    Start { task: Id },
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Deliver {
        task: Id,
        #[command(flatten)] body: Text,
        #[arg(long)] reviewed: Option<String>,
        #[arg(long)] finding: Vec<String>,
        #[arg(long)] finding_file: Vec<PathBuf>,
        #[arg(long,value_name="PATH",help=ATTACH_HELP)] attach: Vec<PathBuf>,
        #[arg(long,value_name="N=PATH",value_parser=numbered,help="Attach a file to finding N: 1 is the first --finding, the --finding-file ones follow")]
        finding_attach: Vec<(usize,PathBuf)>,
    },
    #[command(group(clap::ArgGroup::new("outcome").required(true).args(["passed","failed"])))]
    Evidence { task: Id, #[arg(long)] command: String, #[arg(long)] result: String, #[arg(long)] passed: bool, #[arg(long)] failed: bool,
        #[arg(long,value_name="PATH",help=ATTACH_HELP)] attach: Vec<PathBuf> },
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Note { task: Id, #[command(flatten)] body: Text },
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Add {
        intent: Id,
        #[arg(long, value_parser=["implement","design","research","tests","review","gate"])] kind: String,
        #[arg(long,value_parser=["code-review","security-review","architecture-review"])] reviewer: Option<String>,
        #[arg(long,value_parser=["deploy","test","decide"])] gate: Option<String>,
        #[arg(long)] title: String,
        #[command(flatten)] body: Text,
        #[arg(long)] line: Option<String>,
        #[arg(long)] after: Vec<String>,
        #[arg(long)] blind: bool,
        #[arg(long)] reviews: Option<String>,
        #[arg(long,help="The design a new design is a new version of")] revises: Option<String>,
        #[arg(long)] cause: Option<String>,
    },
    Edit { task: Id, #[arg(long)] title: Option<String>, #[command(flatten)] body: Text },
    Assign {
        task: Id,
        #[arg(required_unless_present="new",conflicts_with="new")] agent: Option<Id>,
        #[arg(long,requires="harness")] new: Option<String>,
        #[arg(long,requires="new",help=super::HARNESS_HELP)] harness: Option<String>,
        #[arg(long,requires="new")] model: Option<String>,
        #[arg(long,requires="new")] dir: Option<String>,
    },
    Drop { task: Id },
}

#[derive(Deserialize)]
struct Row {
    id: String, state: String, kind: String, subkind: Option<String>, title: String,
    agent: Option<String>, line: Option<String>, blind: bool,
}

impl Row {
    fn line(self, result: Option<String>, detail: bool) -> String {
        let result = result.map(|r| format!(" {r}")).unwrap_or_default();
        let mut row = format!("task {} {}{result} {}",self.id,self.state,self.kind);
        if let Some(s) = self.subkind { row += &format!(" {s}"); }
        if self.blind { row += " blind"; }
        if let Some(l) = self.line { row += &format!(" line {l}"); }
        if let Some(a) = self.agent { row += &format!(" agent {a}"); }
        format!("{row} {}",if detail { quoted(self.title) } else { short(self.title) })
    }
}

impl Command {
    pub(super) fn run(self) -> Result<String,Failure> {
        match self {
            Self::List { intent, state } => {
                let rows: Items<Row> = get(&format!("/api/intents/{intent}/tasks"))?;
                Ok(rows.items.into_iter().filter(|r| state.as_ref().is_none_or(|s| *s == r.state))
                    .map(|r|r.line(None,false)).collect::<Vec<_>>().join("\n"))
            }
            Self::Edit { task,title,body } => {
                post(&format!("/api/tasks/{task}/edit"),json!({"title":title,"text":body.optional()?}))?;
                Ok(format!("task {task} edited"))
            }
            Self::Assign { task,agent,new,harness,model,dir } => {
                let id = if let Some(a) = agent {
                    post(&format!("/api/tasks/{task}/assign"),json!({"agent":a.to_string()}))?;
                    a.to_string()
                } else {
                    let id = post(&format!("/api/tasks/{task}/assign-new"),
                        json!({"name":new,"harness":harness,"model":model,"dir":dir}))?;
                    string(&id)?.to_owned()
                };
                Ok(format!("task {task} assigned to agent {id}"))
            }
            Self::Drop { task } => {
                post(&format!("/api/tasks/{task}/drop"),json!({}))?;
                Ok(format!("task {task} dropped"))
            }
            Self::Show { task, full } => {
                #[derive(Deserialize)]
                struct One { task: Detail }
                Ok(get::<One>(&format!("/api/tasks/{task}"))?.task.show(full))
            }
            Self::Start { task } => {
                post(&format!("/api/tasks/{task}/start"),json!({}))?;
                Ok(format!("task {task} doing"))
            }
            Self::Deliver { task, body, reviewed, finding, finding_file, mut attach, finding_attach } => {
                body.check_stdin(&finding_file)?;
                let route = format!("/api/tasks/{task}/deliver");
                let mut findings = Vec::new();
                for raw in finding.into_iter().map(Ok).chain(finding_file.iter().map(|f| read_for(&route,f))) {
                    let raw = raw?;
                    let (level,text) = raw.trim_start().split_once(char::is_whitespace).unwrap_or_default();
                    if !matches!(level,"P1"|"P2"|"P3") || text.trim().is_empty() {
                        return Err((2,"a finding starts with P1, P2 or P3 and needs text".into()))
                    }
                    findings.push(json!({"level":level.to_ascii_lowercase(),"text":text.trim_start()}));
                }
                let mut request = json!({"note":body.read_to(&route)?,"reviewed_sha":reviewed});
                if !attach.is_empty() { request["files"] = json!((0..attach.len()).collect::<Vec<_>>()); }
                // The files after the note's, each named by its finding.
                for (n,path) in finding_attach {
                    let count = findings.len();
                    let finding = n.checked_sub(1).and_then(|n| findings.get_mut(n))
                        .ok_or_else(|| (2,format!("--finding-attach {n}: this delivery has {count} findings, numbered from 1")))?;
                    match finding["files"].as_array_mut() {
                        Some(files) => files.push(json!(attach.len())),
                        None => finding["files"] = json!([attach.len()]),
                    }
                    attach.push(path);
                }
                request["findings"] = json!(findings);
                let ids = post_with(&route,request,&attach)?;
                let ids: Vec<_> = ids.as_array().ok_or_else(client::failed)?.iter().map(string).collect::<Result<_,_>>()?;
                let mut line = format!("task {task} delivered");
                if !ids.is_empty() { line += &format!("; findings {}",ids.join(" ")); }
                Ok(line)
            }
            Self::Evidence { task, command, result, passed, failed: _, attach } => {
                let id = post_with(&format!("/api/tasks/{task}/evidence"),json!({"command":command,"result":result,"outcome":if passed {"passed"} else {"failed"}}),&attach)?;
                Ok(format!("task {task} evidence {}",string(&id)?))
            }
            Self::Note { task, body } => {
                let id = post(&format!("/api/tasks/{task}/notes"),json!({"text":body.read()?}))?;
                Ok(format!("task {task} note {}",string(&id)?))
            }
            Self::Add { intent, kind, reviewer, gate, title, body, line, after, blind, reviews, revises, cause } => {
                for (name,given,of) in [("--reviewer",&reviewer,"review"),("--gate",&gate,"gate")] {
                    if given.is_some() && kind != of { return Err((2,format!("{name} is for --kind {of}"))) }
                }
                let id = post(&format!("/api/intents/{intent}/tasks"),json!({"kind":kind,"subkind":reviewer.or(gate),"title":title,"text":body.read()?,
                    "line":line,"after":after,"blind":blind,"reviews":reviews,"revises":revises,"cause":cause}))?;
                Ok(format!("task {} todo",string(&id)?))
            }
        }
    }
}

#[derive(Deserialize)]
struct Detail {
    #[serde(flatten)] row: Row,
    text: String, thread_root: String, made_by: Option<String>, made_at: String,
    started_at: Option<String>, delivered_at: Option<String>, after: Vec<String>, predecessor_dropped: bool,
    cause: Option<String>, reviews: Option<String>, revises: Option<String>, reviewed_sha: Option<String>,
    delivery: Option<String>, delivery_note: Option<String>, #[serde(default)] delivery_files: Vec<File>, #[serde(default)] delivery_long: bool, result: Option<String>,
    asked: Option<Model>, ran_model: Option<String>,
    evidence: Vec<Evidence>, findings: Vec<Finding>, notes: Vec<Note>, #[serde(default)] earlier: Vec<Earlier>, asks: Option<Vec<Earlier>>,
}
#[derive(Deserialize)]
struct Model { harness: String, model: Option<String> }
#[derive(Deserialize)]
struct Evidence { id: String, by: String, command: String, result: String, outcome: Option<String>, #[serde(default)] files: Vec<File> }
#[derive(Deserialize)]
struct Finding {
    id: String, level: String, state: String, text: String,
    decided_note: Option<String>, fix_task: Option<String>, #[serde(default)] files: Vec<File>,
}
#[derive(Deserialize)]
struct Earlier {
    task: String, kind: String, title: String, by: Option<String>, delivery: Option<String>,
    note: Option<String>, note_long: bool, files: Vec<EarlierFile>, gate: Option<String>, confirmed: Option<bool>,
    under_review: bool, revises: bool, revised_in: Option<String>, in_place_of: Option<String>,
}
#[derive(Deserialize)]
struct EarlierFile { id: String, name: String }

impl Earlier {
    /// One line of whose it is and where its gate stands, its note and its files.
    fn show(self, out: &mut String) {
        *out += &format!("\n{} {} {}",self.kind,self.task,quoted(self.title));
        if self.under_review { *out += ", the design under review"; } else if self.revises { *out += ", the design you revise"; }
        if let Some(t) = self.in_place_of { *out += &format!(", revises {t}"); }
        if let Some(a) = self.by { *out += &format!(", {} by {a}",if self.kind == "research" { "found" } else { "designed" }); }
        if let Some(g) = self.gate {
            *out += &match self.confirmed {
                Some(true) => format!(", confirmed by the user in {g}"),
                Some(false) => format!(", not confirmed by the user in {g}"),
                None => format!(", not confirmed yet (gate {g})"),
            };
        }
        if let Some(t) = self.revised_in { *out += &format!(", being revised in {t}"); }
        match self.note.filter(|n| !n.is_empty()) {
            Some(n) => preview(out,&n,self.note_long,self.delivery.map(|m| format!("chat show {m}")).as_deref()),
            None => *out += "\n(no note)",
        }
        for f in self.files { *out += &format!("\nFile: {} {}",f.id,quoted(f.name)); }
    }
}

#[derive(Deserialize)]
struct Note { id: String, by: String, text: String }

impl Detail {
    fn show(self, full: bool) -> String {
        let cmd = format!("task show {}",self.row.id);
        let tests = self.row.kind == "tests";
        let mut out = self.row.line(self.result,true);
        out += &format!("\nThread: {}\nMade: {}",self.thread_root,self.made_at);
        if let Some(by) = self.made_by { out += &format!(" by {by}"); }
        if let Some(at) = self.started_at { out += &format!("\nStarted: {at}"); }
        if let Some(at) = self.delivered_at { out += &format!("\nDelivered: {at}"); }
        for t in self.after { out += &format!("\nAfter task {t}"); }
        if self.predecessor_dropped { out += "\nPredecessor dropped"; }
        if let Some(t) = self.reviews { out += &format!("\nReviews task {t}"); }
        if let Some(t) = self.revises { out += &format!("\nRevises task {t}"); }
        if let Some(f) = self.cause { out += &format!("\nCause: finding {f}"); }
        if let Some(s) = self.reviewed_sha { out += &format!("\n{}: {}",if tests { "Tests ran on commit" } else { "Reviewed commit" },quoted(s)); }
        if let Some(m) = self.asked {
            out += &format!("\nModel settings: {}",quoted(m.harness));
            if let Some(s) = m.model { out += &format!(" {}",quoted(s)); }
        }
        if let Some(s) = self.ran_model { out += &format!("\nRan model: {}",quoted(s)); }
        let mut budget = Budget::new(full);
        budget.body(&mut out,&self.text);
        if let Some(m) = self.delivery {
            out += &format!("\nDelivery: {m}");
            if let Some(note) = self.delivery_note { preview(&mut out,&note,self.delivery_long,Some(&format!("chat show {m}"))); }
            files(&mut out,&self.delivery_files);
        }
        for e in self.evidence {
            out += &format!("\nEvidence: {} by {}",e.id,e.by);
            if let Some(o) = e.outcome { out += &format!(" {o}"); }
            budget.body(&mut out,&e.command);
            budget.body(&mut out,&e.result);
            files(&mut out,&e.files);
        }
        for n in self.notes {
            out += &format!("\nNotes: {} by {}",n.id,n.by);
            budget.body(&mut out,&n.text);
        }
        for f in self.findings {
            out += &format!("\nFindings: {} {} {}",f.id,f.level.to_uppercase(),f.state);
            if let Some(t) = f.fix_task { out += &format!(" fix task {t}"); }
            budget.body(&mut out,&f.text);
            files(&mut out,&f.files);
            if let Some(note) = f.decided_note {
                out += "\nDecision:";
                budget.body(&mut out,&note);
            }
        }
        let gate = self.asks.is_some();
        if let Some(asks) = self.asks {
            out += if asks.is_empty() { "\nThis gate asks about no delivered design." } else { "\nWhat this gate asks the user about:" };
            for e in asks { e.show(&mut out); }
        }
        if !self.earlier.is_empty() {
            out += if gate { "\nDesigned and found before this task, not what this gate asks about:" }
                else { "\nDesigned and found before this task (each design says whether the user confirmed it):" };
            for e in self.earlier { e.show(&mut out); }
        }
        budget.finish(&mut out,&cmd);
        out
    }
}
