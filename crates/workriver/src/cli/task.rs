//! The task and the parts its reader may see.
use std::path::{Path, PathBuf};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use crate::http::answer::BODY_MOST;
use crate::work::{External, GateOption, OTHER, Suggestion};
use super::{chat::{files, File}, client, output::Output, quoted};
use super::{client::Failure, records::*};

pub(super) const ATTACH_HELP: &str = "Attach a file: the user opens it on the page; an agent sees only its name, type and size, so say in words what it shows";
const DELIVER_HELP: &str = "Attach a file to the text: the user opens it on the page, an agent by `workriver output show`";

const FINDINGS_HELP: &str = r#"A review's or tests' findings, a JSON file (-: standard input): [{"severity": "P1|P2|P3", "problem": "...", "impact": "what happens if it is left", "where": ["path/to/file:12"], "suggestion": {"decision": "accept|reject|defer", "reason": "..."}, "external": {"system": "jira", "key": "ABC-12", "url": "..."}, "attachments": ["PATH"]}]. The last three may be left out"#;

/// One entry of `--findings`. What one needs is the service's rule, which names the entry.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Found {
    severity: String,
    #[serde(default)] problem: String,
    #[serde(default)] impact: String,
    #[serde(default)] r#where: Vec<String>,
    suggestion: Option<Suggestion>,
    external: Option<External>,
    #[serde(default)] attachments: Vec<PathBuf>,
}

const OUTPUTS_HELP: &str = r#"Several texts in one delivery, a JSON file (-: standard input), in the order they are numbered: [{"file": "design.md", "of": "ID1", "title": "..."}, {"file": "steps.md", "new": "TITLE", "attachments": ["PATH"]}]. of: the output it is the next version of, one the task was given to change; title may then be left out. new: a new document, and its title"#;

/// One entry of `--outputs`: the next version of `of`, or a new document titled `new`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    file: PathBuf,
    of: Option<String>,
    new: Option<String>,
    title: Option<String>,
    #[serde(default)] attachments: Vec<PathBuf>,
}

/// What is wrong with entry `n` of `--outputs`.
fn of_entry(n: usize, (code,why): Failure) -> Failure { (code,format!("output {n} of the list: {why}")) }

/// The entries of `--outputs`; standard input is read once, by it or by one of its files.
fn entries(path: &Path, findings: Option<&PathBuf>) -> Result<Vec<Entry>,Failure> {
    let raw = read_list(path)?;
    let list: Vec<&RawValue> = serde_json::from_str(&raw).map_err(|e| (2,format!("--outputs is a JSON list: {e}")))?;
    let list = list.into_iter().zip(1..).map(|(one,n)| {
        let bad = |why: String| of_entry(n,(2,why));
        let e: Entry = serde_json::from_str(one.get()).map_err(|e| bad(e.to_string()))?;
        if e.of.is_some() == e.new.is_some() { return Err(bad("it says of, the output it is the next version of, or new, the title of a new document".into())) }
        if e.new.is_some() && e.title.is_some() { return Err(bad("the title of a new document is what new says".into())) }
        Ok(e)
    }).collect::<Result<Vec<_>,_>>()?;
    if list.is_empty() { return Err((2,"--outputs names at least one text".into())) }
    once(list.iter().map(|e| e.file.as_path()).chain(findings.map(PathBuf::as_path)).chain([path]))?;
    Ok(list)
}

/// What a task that is not delivered will do to a document, as a fact: nothing is refused for it.
fn changes(given: &[GivenOutput]) -> String {
    let named: Vec<String> = given.iter().filter(|g| g.used == "revise").map(|g| g.output.as_ref().map_or(format!("output {}",g.id),Output::named)).collect();
    if named.is_empty() { "No document to change is named: what it delivers will be a new document.".into() } else { format!("Will change {}.",named.join(", ")) }
}

/// The findings of `raw` as the service takes them, their files after those of `attach`.
fn found(raw: &str, attach: &mut Vec<PathBuf>) -> Result<Vec<Value>,Failure> {
    let bad = |n: usize, why: String| (2,format!("finding {n} of the list: {why}"));
    let list: Vec<Value> = serde_json::from_str(raw).map_err(|e| (2,format!("--findings is a JSON list: {e}")))?;
    list.into_iter().zip(1..).map(|(one,n)| {
        let f: Found = serde_json::from_value(one).map_err(|e| bad(n,e.to_string()))?;
        if !matches!(f.severity.as_str(),"P1"|"P2"|"P3") { return Err(bad(n,"its severity is P1, P2 or P3".into())) }
        let files: Vec<_> = (attach.len()..attach.len()+f.attachments.len()).collect();
        attach.extend(f.attachments);
        Ok(json!({"level":f.severity.to_ascii_lowercase(),"text":f.problem,"impact":f.impact,"places":f.r#where,"suggestion":f.suggestion,"external":f.external,"files":files}))
    }).collect()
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
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file","outputs"])))]
    Deliver {
        task: Id,
        #[command(flatten)] body: Text,
        #[arg(long,value_name="OUTPUT",conflicts_with="outputs",help="The output it is the next version of, one the task was given to change; without it, a new document")] of: Option<Id>,
        #[arg(long,conflicts_with="outputs",help="Its title; else that of --of, or the task's")] title: Option<String>,
        #[arg(long,value_name="PATH",conflicts_with="attach",help=OUTPUTS_HELP)] outputs: Option<PathBuf>,
        #[arg(long)] reviewed: Option<String>,
        #[arg(long,value_name="PATH",help=FINDINGS_HELP)] findings: Option<PathBuf>,
        #[arg(long,value_name="PATH",help=DELIVER_HELP)] attach: Vec<PathBuf>,
    },
    #[command(group(clap::ArgGroup::new("outcome").required(true).args(["passed","failed"])))]
    Evidence { task: Id, #[arg(long)] command: String, #[arg(long)] result: String, #[arg(long)] passed: bool, #[arg(long)] failed: bool,
        #[arg(long,value_name="PATH",help=ATTACH_HELP)] attach: Vec<PathBuf> },
    Note { task: Id, #[command(flatten)] body: Text, #[arg(long,value_name="PATH",help=ATTACH_HELP)] attach: Vec<PathBuf> },
    #[command(group(clap::ArgGroup::new("body").required(true).args(["text","file"])))]
    Add {
        intent: Id,
        #[arg(long, value_parser=["implement","design","research","tests","review","gate"])] kind: String,
        #[arg(long,value_parser=["code-review","security-review","architecture-review"])] reviewer: Option<String>,
        #[arg(long,value_parser=["deploy","test","decide","merge"],help="What a gate is for. In a merge gate's text say what changes for the user, what was checked, what could go wrong, the pull request's link if there is one, and what you recommend")] gate: Option<String>,
        #[arg(long,value_name="SHA",help="With --gate merge: the commit it asks about, by its full id")] commit: Option<String>,
        #[arg(long)] title: String,
        #[command(flatten)] body: Text,
        #[arg(long)] line: Option<String>,
        #[arg(long)] after: Vec<String>,
        #[arg(long)] blind: bool,
        #[arg(long,value_name="ID",help="What a review looks at: a task, for its code, or an output, for that version of a document")] reviews: Option<String>,
        #[arg(long,value_name="OUTPUT",help="An output it works from; of a gate, what it asks the user about; repeat for several (`output list`)")] input: Vec<String>,
        #[arg(long,value_name="OUTPUT",help="An output it is to make the next version of, and reads as an input; repeat for several documents")] revises: Vec<String>,
        #[arg(long,help="A finding it answers; repeat for several")] cause: Vec<String>,
        /// A gate only the user can answer, put before a task to do or under way that cannot go on without it:
        /// by the agent on that task or the teamlead. The user is asked at once; the answer is sent to that agent.
        /// With --gate decide you can ask which with --option and --require-note.
        #[arg(long,value_name="TASK",conflicts_with_all=["line","after","blind","reviews","input","revises","cause"])] blocks: Option<Id>,
        #[command(flatten)] choice: Choice,
    },
    Edit { task: Id, #[arg(long)] title: Option<String>, #[command(flatten)] body: Text, #[command(flatten)] choice: Choice,
        #[arg(long,conflicts_with="option",help="The gate offers no options any more")] no_options: bool,
        #[arg(long,value_name="OUTPUT",help="The outputs it works from, in place of all it had; repeat for several")] input: Vec<String>,
        #[arg(long,conflicts_with="input",help="It works from no output any more")] no_input: bool,
        #[arg(long,value_name="OUTPUT",help="The outputs it is to make the next version of, in place of all it had; repeat for several documents")] revises: Vec<String>,
        #[arg(long,conflicts_with="revises",help="It changes no document any more")] no_revises: bool },
    Assign {
        task: Id,
        #[arg(required_unless_present="new",conflicts_with="new")] agent: Option<Id>,
        #[arg(long,requires="harness")] new: Option<String>,
        #[arg(long,requires="new",help=super::HARNESS_HELP)] harness: Option<String>,
        #[arg(long,requires="new")] model: Option<String>,
        #[arg(long,requires="new")] dir: Option<String>,
    },
    #[command(group(clap::ArgGroup::new("why").required(true).args(["reason","text","file"])))]
    /// It is no longer needed: say why. Whoever works on it is told.
    Drop { task: Id, #[arg(long,allow_hyphen_values=true)] reason: Option<String>, #[command(flatten)] body: Text },
}

/// What a decide gate offers.
#[derive(clap::Args)]
pub struct Choice {
    #[arg(long,value_name="ID=LABEL",help="For --gate decide: an option the user picks from (ID: 1 to 32 of a-z, 0-9, -); 2 to 8, in the order shown. workriver adds \"None of these\". A pick starts no new work")] option: Vec<String>,
    #[arg(long,value_name="ID",help="An option whose answer needs the user's note (why)")] require_note: Vec<String>,
}

impl Choice {
    /// `without`: what to give in place of a single option.
    fn read(self, without: &str) -> Result<Vec<GateOption>,Failure> {
        if self.option.is_empty() && !self.require_note.is_empty() {
            return Err((2,"--require-note goes with --option: it names an option whose answer needs a note".into()));
        }
        let mut options = self.option.iter().map(|o| match o.split_once('=') {
            Some((id,label)) => Ok(GateOption { id:id.trim().into(),label:label.trim().into(),needs_note:false }),
            None => Err((2,format!("--option takes ID=LABEL (e.g. --option 'review=Review again'): {o}"))),
        }).collect::<Result<Vec<_>,_>>()?;
        if options.len() == 1 {
            return Err((2,format!("a decide gate that asks which takes at least 2 --option, not 1; {without}")));
        }
        for id in self.require_note {
            options.iter_mut().find(|o| o.id == id.trim()).ok_or_else(|| (2,format!("--require-note {id} names no option")))?.needs_note = true;
        }
        Ok(options)
    }
}

#[derive(Deserialize)]
struct Row {
    id: String, state: String, kind: String, subkind: Option<String>, title: String,
    agent: Option<String>, line: String, blind: bool, #[serde(default)] intent: Option<String>,
}

impl Row {
    fn line(self, result: Option<String>, detail: bool) -> String {
        let result = result.map(|r| format!(" {r}")).unwrap_or_default();
        let mut row = format!("task {} {}{result} {}",self.id,self.state,self.kind);
        if let Some(s) = self.subkind { row += &format!(" {s}"); }
        if self.blind { row += " blind"; }
        row += &format!(" line {}",self.line);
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
            Self::Edit { task,title,body,choice,no_options,input,no_input,revises,no_revises } => {
                let options = choice.read("--no-options takes the options away, and with neither they stay as they are")?;
                let mut request = json!({"title":title,"text":body.optional()?});
                if no_options || !options.is_empty() { request["options"] = json!(options); }
                if no_input || !input.is_empty() { request["inputs"] = json!(input); }
                if no_revises || !revises.is_empty() { request["revises"] = json!(revises); }
                post(&format!("/api/tasks/{task}/edit"),request)?;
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
            Self::Drop { task, reason, body } => {
                let route = format!("/api/tasks/{task}/drop");
                let left = post(&route,json!({"reason":match reason { Some(why) => why, None => body.read_to(&route)? }}))?;
                let mut line = format!("task {task} dropped");
                for g in left.as_array().into_iter().flatten() {
                    let g = string(g)?;
                    line += &format!("\nGate {g}, put before it, still asks the user. If it is not needed any more: workriver task drop {g} --reason WHY");
                }
                Ok(line)
            }
            Self::Show { task, full } => {
                let one = get::<One>(&format!("/api/tasks/{task}"))?;
                Ok(one.task.show(full,one.name,one.no_gate_after))
            }
            Self::Start { task } => {
                post(&format!("/api/tasks/{task}/start"),json!({}))?;
                Ok(format!("task {task} doing"))
            }
            Self::Deliver { task, body, of, title, outputs, reviewed, findings, mut attach } => {
                body.check_stdin(findings.as_slice())?;
                let route = format!("/api/tasks/{task}/deliver");
                let mut request = json!({"reviewed_sha":reviewed});
                if let Some(path) = outputs {
                    let mut read = 0;
                    let mut all = entries(&path,findings.as_ref())?.into_iter().zip(1..).map(|(e,n)| {
                        let text = read_for(&route,&e.file).map_err(|why| of_entry(n,why))?;
                        // The next is not read once these are more than one command sends.
                        read += text.len();
                        if read > BODY_MOST { return Err(of_entry(n,over(&route)())) }
                        let files: Vec<_> = (attach.len()..attach.len()+e.attachments.len()).collect();
                        attach.extend(e.attachments);
                        Ok(json!({"text":text,"of":e.of,"title":e.new.or(e.title),"files":files}))
                    }).collect::<Result<Vec<_>,Failure>>()?.into_iter();
                    // The first is sent as a delivery of one text is.
                    let mut first = all.next().expect("an entry at least");
                    for (to,from) in [("note","text"),("of","of"),("title","title"),("files","files")] { request[to] = first[from].take(); }
                    if all.len() > 0 { request["more"] = json!(all.collect::<Vec<_>>()); }
                } else {
                    request["note"] = json!(body.read_to(&route)?);
                    if let Some(of) = of { request["of"] = json!(of.to_string()); }
                    if let Some(title) = title { request["title"] = json!(title); }
                    if !attach.is_empty() { request["files"] = json!((0..attach.len()).collect::<Vec<_>>()); }
                }
                if let Some(path) = findings { request["findings"] = json!(found(&read_list(&path)?,&mut attach)?); }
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
            Self::Note { task, body, attach } => {
                let route = format!("/api/tasks/{task}/notes");
                let id = post_with(&route,json!({"text":body.any_to(&route)?}),&attach)?;
                Ok(format!("task {task} note {}",string(&id)?))
            }
            Self::Add { intent, kind, reviewer, gate, commit, title, body, line, after, blind, reviews, input, revises, cause, blocks, choice } => {
                for (name,given,of) in [("--reviewer",&reviewer,"review"),("--gate",&gate,"gate")] {
                    if given.is_some() && kind != of { return Err((2,format!("{name} is for --kind {of}"))) }
                }
                let (name,given) = caused_by(&cause);
                let options = choice.read("to ask may I, give no --option")?;
                let mut request = json!({"kind":kind,"subkind":reviewer.or(gate),"title":title,"text":body.read()?,
                    "line":line,"after":after,"blind":blind,"reviews":reviews,name:given});
                if !options.is_empty() { request["options"] = json!(options); }
                if let Some(commit) = commit { request["commit"] = json!(commit); }
                if let Some(held) = blocks { request["blocks"] = json!(held.to_string()); }
                if !input.is_empty() { request["inputs"] = json!(input); }
                if !revises.is_empty() { request["revises"] = json!(revises); }
                let (gate,merge) = (request["kind"] == "gate",request["subkind"] == "merge");
                let id = post(&format!("/api/intents/{intent}/tasks"),request)?;
                let made = format!("task {} todo",string(&id)?);
                if gate {
                    // The gate is made whether or not this can be read now.
                    let not_needed = merge && get::<One>(&format!("/api/tasks/{}",string(&id)?)).is_ok_and(|o| o.yes_not_needed);
                    return Ok(if not_needed { format!("{made}\n{NOT_NEEDED}") } else { made })
                }
                // The numbers are the service's; the task is made whether or not they can be read now.
                let given = if revises.is_empty() { Vec::new() } else {
                    get::<One>(&format!("/api/tasks/{}",string(&id)?)).map_or_else(|_| revises.into_iter().map(|id| GivenOutput { id,used:"revise".into(),output:None,newer:None }).collect(),|o| o.task.given)
                };
                Ok(format!("{made}\n{}",changes(&given)))
            }
        }
    }
}

/// Of a merge gate just made where the service says so: for a team whose brief does not say it.
const NOT_NEEDED: &str = "This project needs no yes of the user's. If the user did not ask to be asked, drop this gate and request the merge.";

/// The findings a new task answers, as asked for: one under its earlier name, which a service of
/// an earlier build knows; several, which that one refuses.
fn caused_by(all: &[String]) -> (&'static str, Value) {
    if all.len() > 1 { ("causes",json!(all)) } else { ("cause",json!(all.first())) }
}

/// The several a service says, or the one a service of an earlier build does.
fn or_one<T>(all: Vec<T>, one: Option<T>) -> Vec<T> {
    if all.is_empty() { one.into_iter().collect() } else { all }
}

#[derive(Deserialize)]
struct One { task: Detail, name: Option<String>, #[serde(default)] no_gate_after: bool, #[serde(default)] yes_not_needed: bool }

#[derive(Deserialize)]
struct Detail {
    #[serde(flatten)] row: Row, dropped: Option<Dropped>, output: Option<Output>, #[serde(default)] more: Vec<Handed>,
    #[serde(default)] given: Vec<GivenOutput>,
    text: String, thread_root: String, made_by: Option<String>, made_at: String,
    started_at: Option<String>, delivered_at: Option<String>, after: Vec<String>, blocks: Option<String>, #[serde(default)] waits_for: Vec<String>, predecessor_dropped: bool,
    // `cause`, `cause_finding` and a finding's `fix_task`: what a service of an earlier build says instead.
    #[serde(default)] causes: Vec<String>, cause: Option<String>, cause_finding: Option<Finding>, reviews: Option<String>, reviewed_sha: Option<String>,
    delivery: Option<String>, delivery_note: Option<String>, #[serde(default)] delivery_files: Vec<File>, #[serde(default)] delivery_long: bool, result: Option<String>,
    #[serde(default)] options: Vec<GateOption>, picked: Option<String>,
    asked: Option<Model>, ran_model: Option<String>,
    evidence: Vec<Evidence>, findings: Vec<Finding>, #[serde(default)] cause_findings: Vec<Finding>, notes: Vec<Note>,
}
/// What it handed in beside its first text.
#[derive(Deserialize)]
struct Handed { output: Output, text: Option<String>, long: bool, files: Vec<File> }
/// A version the teamlead gave it; the id and what for alone, for a blind worker.
#[derive(Deserialize)]
struct GivenOutput { id: String, used: String, output: Option<Output>, newer: Option<Output> }

impl GivenOutput {
    fn line(self) -> String {
        let what = if self.used == "review" { "Reviews" } else { "Input" };
        let which = self.output.map_or(format!("output {}",self.id),|o| o.line(quoted));
        let newer = self.newer.map(|n| format!(" (v{} exists)",n.version)).unwrap_or_default();
        format!("\n{what}: {which}{newer}")
    }
}

#[derive(Deserialize)]
struct Dropped { by: String, at: String, why: String }
#[derive(Deserialize)]
struct Model { harness: String, model: Option<String> }
#[derive(Deserialize)]
struct Evidence { id: String, by: String, command: String, result: String, outcome: Option<String>, #[serde(default)] files: Vec<File> }
#[derive(Deserialize)]
struct Finding {
    id: String, name: Option<String>, level: String, state: String, text: String,
    #[serde(default)] impact: String, #[serde(default)] places: Vec<String>, suggestion: Option<Suggestion>, external: Option<External>,
    decided_note: Option<String>, #[serde(default)] leads_to: Vec<String>, fix_task: Option<String>, #[serde(default)] files: Vec<File>, #[serde(default)] notes: Vec<Note>,
}
#[derive(Deserialize)]
struct Note { id: String, by: String, #[serde(default)] at: Option<String>, text: String, #[serde(default)] files: Vec<File> }

impl Note {
    /// Whose it is, and when when the service says.
    fn head(&self, what: &str) -> String {
        format!("\n{what}: {} by {}{}",self.id,self.by,self.at.as_ref().map(|t| format!(" at {t}")).unwrap_or_default())
    }
}

impl Finding {
    fn show(self, out: &mut String, budget: &mut Budget, head: &str) {
        *out += &format!("\n{head}: {} {} {}",self.id,self.name.unwrap_or_else(|| self.level.to_uppercase()),self.state);
        for t in or_one(self.leads_to,self.fix_task) { *out += &format!(" leads to task {t}"); }
        if let Some(e) = self.external { *out += &format!(" {}",quoted(format!("{}:{}",e.system,e.key))); }
        budget.body(out,&self.text);
        *out += "\nIf left:";
        budget.body(out,&self.impact);
        *out += "\nWhere:";
        budget.body(out,&self.places.join("\n"));
        if let Some(s) = self.suggestion {
            *out += &format!("\nSuggests {}:",json!(s.decision).as_str().unwrap_or_default());
            budget.body(out,&s.reason);
        }
        files(out,&self.files);
        for n in self.notes {
            *out += &n.head("Added");
            budget.body(out,&n.text);
            files(out,&n.files);
        }
        if let Some(note) = self.decided_note {
            *out += "\nDecision:";
            budget.body(out,&note);
        }
    }
}

impl Detail {
    /// `name`: what its commits' messages may name, when it is said. `no_gate_after`: a delivered review's
    /// teamlead is told so, with the command that makes one.
    fn show(self, full: bool, name: Option<String>, no_gate_after: bool) -> String {
        let cmd = format!("task show {}",self.row.id);
        let of_commit = match self.row.kind.as_str() { "tests" => "Tests ran on commit", "gate" => "Asks about commit", _ => "Reviewed commit" };
        // A blind worker is not told who made it, nor of any list.
        let (doing, id) = (self.row.state == "doing", self.row.id.clone());
        let (review, document) = (self.row.kind == "review", self.given.iter().any(|g| g.used == "review"));
        let change = (matches!(self.row.state.as_str(),"todo"|"doing") && self.row.kind != "gate").then(|| changes(&self.given));
        let list = self.made_by.as_ref().and(self.row.intent.clone());
        let gate = self.row.intent.as_ref().filter(|_| no_gate_after).map(|i| {
            // Of a document the gate asks about the version reviewed.
            let of = self.given.iter().find(|g| g.used == "review").map_or("test".into(),|g| format!("decide --input {}",g.id));
            format!("\nNo gate comes after this review. If the user is to check the change, make one: `workriver task add {i} --line {} --kind gate --gate {of} --title TITLE --after {id} --text CHECK`",self.row.line)
        });
        let mut out = self.row.line(self.result,true);
        out += &format!("\nThread: {}\nMade: {}",self.thread_root,self.made_at);
        if let Some(by) = self.made_by { out += &format!(" by {by}"); }
        if let Some(at) = self.started_at { out += &format!("\nStarted: {at}"); }
        if let Some(at) = self.delivered_at { out += &format!("\nDelivered: {at}"); }
        for t in self.after { out += &format!("\nAfter task {t}"); }
        if let Some(t) = self.blocks { out += &format!("\nPut before task {t}"); }
        for g in self.waits_for { out += &format!("\nWaits for the user: gate {g}"); }
        if self.predecessor_dropped { out += "\nPredecessor dropped"; }
        if let Some(t) = self.reviews { out += &format!("\nReviews task {t}"); }
        if let Some(c) = change { out += &format!("\n{c}"); }
        if self.given.is_empty() { out += "\nInput: the text alone"; }
        let revises: Vec<String> = self.given.iter().filter(|g| g.used == "revise").map(|g| g.id.clone()).collect();
        for g in self.given { out += &g.line(); }
        for f in or_one(self.causes,self.cause) { out += &format!("\nCause: finding {f}"); }
        if let Some(s) = self.reviewed_sha { out += &format!("\n{of_commit}: {}",quoted(s)); }
        if let Some(m) = self.asked {
            out += &format!("\nModel settings: {}",quoted(m.harness));
            if let Some(s) = m.model { out += &format!(" {}",quoted(s)); }
        }
        if let Some(s) = self.ran_model { out += &format!("\nRan model: {}",quoted(s)); }
        let mut budget = Budget::new(full);
        if let Some(d) = self.dropped {
            out += &format!("\nNo longer needed: dropped by {} at {}",d.by,d.at);
            budget.body(&mut out,&d.why);
        }
        budget.body(&mut out,&self.text);
        if !self.options.is_empty() {
            out += "\nChoices (the user picks one):";
            for o in &self.options { out += &format!("\n  {} {}{}",o.id,quoted(o.label.clone()),if o.needs_note { " (a note required)" } else { "" }); }
            out += &format!("\n  {OTHER} None of these: what the note says instead (added by workriver; a note required)");
        }
        if let Some(p) = self.picked {
            let label = self.options.iter().find(|o| o.id == p).map_or("(the note says what to do)".into(),|o| quoted(o.label.clone()));
            out += &format!("\nChose: {p} {label}");
        }
        for f in or_one(self.cause_findings,self.cause_finding) { f.show(&mut out,&mut budget,"A finding that caused it"); }
        if let Some(o) = self.output { out += &o.handed_in(); }
        if let Some(m) = self.delivery {
            out += &format!("\nDelivery: {m}");
            if let Some(note) = self.delivery_note { preview(&mut out,&note,self.delivery_long,Some(&format!("chat show {m}"))); }
            files(&mut out,&self.delivery_files);
        }
        for h in self.more {
            out += &h.output.handed_in();
            if let Some(text) = h.text { preview(&mut out,&text,h.long,Some(&format!("output show {}",h.output.id))); }
            files(&mut out,&h.files);
        }
        for e in self.evidence {
            out += &format!("\nEvidence: {} by {}",e.id,e.by);
            if let Some(o) = e.outcome { out += &format!(" {o}"); }
            budget.body(&mut out,&e.command);
            budget.body(&mut out,&e.result);
            files(&mut out,&e.files);
        }
        for n in self.notes {
            out += &n.head("Notes");
            budget.body(&mut out,&n.text);
            files(&mut out,&n.files);
        }
        for f in self.findings { f.show(&mut out,&mut budget,"Findings"); }
        if doing {
            if let Some(n) = name { out += &format!("\nCommits: optional; the page shows a commit under this task when this line is among its message's trailers: Task: {n}"); }
            let code = review && !document;
            let texts = match &revises[..] { [] => "--file SUMMARY".into(), [one] => format!("--file DOCUMENT --of {one}"), _ => "--outputs LIST".to_string() };
            out += &format!("\nDeliver: workriver task deliver {id} {texts}{}{}",if code { " --reviewed SHA" } else { "" },if review { " --findings FILE" } else { "" });
            if revises.len() > 1 { out += "\nLIST is a JSON file; its form: workriver task deliver --help"; }
        }
        if let Some(i) = list { out += &format!("\nEvery output of the intent: workriver output list {i}"); }
        budget.finish(&mut out,&cmd);
        out + &gate.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_cause_is_asked_for_as_an_earlier_service_takes_it() {
        let ask = |all: &[&str]| caused_by(&all.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!([ask(&[]),ask(&["f1"]),ask(&["f1","f2"])],[("cause",Value::Null),("cause",json!("f1")),("causes",json!(["f1","f2"]))]);
    }

    /// A task as a service of the build before a task had several causes says it.
    #[test]
    fn an_earlier_services_one_cause_is_shown_whole() {
        let finding = |id: &str| json!({"id":id,"name":"P2-1","level":"p2","state":"accepted","text":"it is slow","impact":"a wait","places":["a.rs"],"decided_note":"real","fix_task":"t2"});
        let earlier = json!({"id":"t1","state":"todo","kind":"implement","title":"fix","agent":null,"line":"l1","blind":false,
            "text":"fix it","thread_root":"m1","made_at":"2026-01-01T00:00:00Z","after":[],"predecessor_dropped":false,
            "cause":"f1","cause_finding":finding("f1"),"reviews":null,"reviewed_sha":null,"delivery":null,"delivery_note":null,"result":null,
            "asked":null,"ran_model":null,"evidence":[],"findings":[finding("f2")],"notes":[]});
        let text = serde_json::from_value::<Detail>(earlier).unwrap().show(true,None,false);
        for part in ["
Cause: finding f1
","
A finding that caused it: f1 P2-1 accepted leads to task t2","
Findings: f2 P2-1 accepted leads to task t2","it is slow"] {
            assert!(text.contains(part),"{part}: {text}");
        }
    }
}
