//! Each order names its target start and, for a stop, the turn to stop.
use serde::Deserialize;
use serde_json::{Value, json};
use super::{brief, client::{self,Failure}, quoted, records::*};

#[derive(clap::Subcommand)]
pub enum Command {
    Show { agent: Id },
    List { #[arg(long)] project: Id, #[arg(long)] intent: Option<Id>, #[arg(long)] closed: bool },
    Start { intent: Id, name: String, #[arg(long,help=super::HARNESS_HELP)] harness: String, #[arg(long)] model: Option<String>, #[arg(long)] dir: Option<String> },
    Stop { agent: Id, #[arg(long)] generation: u32, #[arg(long)] turn: u32 },
    Close { agent: Id, #[arg(long)] generation: u32 },
    Resume { agent: Id },
    Read { agent: Id, #[arg(long,default_value_t=20,value_parser=clap::value_parser!(u32).range(1..=200))] limit: u32 },
}

#[derive(Deserialize)]
struct One { agent: Row }
#[derive(Deserialize)]
struct Row {
    id: String, role: String, state: String, generation: u32, turn: u32,
    intent: Option<String>, machine: Option<String>, name: String, harness: Option<String>,
    model: Option<String>, runs_model: Option<String>, blind: Option<String>, start_error: Option<crate::work::Cause>,
    close_outcome: Option<crate::agents::CloseOutcome>, leftovers: Option<usize>,
}

impl Row {
    fn format(self, detail: bool) -> String {
        let mut out = format!("agent {} {} {} generation {} turn {}",self.id,self.role,self.state,self.generation,self.turn);
        if let Some(i) = self.intent { out += &format!(" intent {i}"); }
        if let Some(m) = self.machine { out += &format!(" machine {m}"); }
        if let Some(t) = self.blind { out += &format!(" blind task {t}"); }
        let field = if detail { quoted } else { short };
        out += &format!(" {}",field(self.name));
        if let Some(h) = self.harness { out += &format!(" {}",field(h)); }
        if let Some(m) = self.model { out += &format!(" {}",field(m)); }
        if !detail { return out }
        if let Some(m) = self.runs_model { out += &format!("\nRan model: {}",quoted(m)); }
        if let Some(error) = self.start_error {
            out += "\nStart error:";
            brief::body(&mut out,&error.to_string());
        }
        if let Some(n) = self.leftovers { out += &format!("\nLeftovers: {n}"); }
        if let Some(c) = self.close_outcome {
            for (state,processes) in [("ended",c.ended),("alive",c.alive),("unverifiable",c.unverifiable)] {
                out += &format!("\n{state}:");
                for p in processes { out += &format!(" {}",p.pid); }
            }
            for why in c.incomplete { out += &format!("\nincomplete: {}",quoted(why)); }
        }
        out
    }
}

impl Command {
    pub(super) fn run(self) -> Result<String,Failure> {
        match self {
            Self::Show { agent } => Ok(get::<One>(&format!("/api/agents/{agent}"))?.agent.format(true)),
            Self::List { project,intent,closed } => {
                let state = if closed { "closed" } else { "live" };
                let mut path = format!("/api/agents?project={project}&state={state}");
                if let Some(i) = intent { path += &format!("&intent={i}"); }
                let rows: Items<Row> = get(&path)?;
                Ok(rows.items.into_iter().map(|r|r.format(false)).collect::<Vec<_>>().join("\n"))
            }
            Self::Start { intent,name,harness,model,dir } => {
                let id = post(&format!("/api/intents/{intent}/agents"),json!({"name":name,"harness":harness,"model":model,"dir":dir}))?;
                Ok(format!("agent {} starting",string(&id)?))
            }
            Self::Stop { agent,generation,turn } => {
                let id = post(&format!("/api/agents/{agent}/stop"),json!({"generation":generation,"turn":turn}))?;
                Ok(format!("agent {agent} stop requested {}",string(&id)?))
            }
            Self::Close { agent,generation } => {
                let state = post(&format!("/api/agents/{agent}/close"),json!({"generation":generation}))?;
                Ok(format!("agent {agent} close {}",string(&state)?))
            }
            Self::Resume { agent } => {
                let generation = post(&format!("/api/agents/{agent}/resume"),json!({}))?.as_u64().ok_or_else(client::failed)?;
                Ok(format!("agent {agent} generation {generation} starting"))
            }
            Self::Read { agent,limit } => {
                let page: Page = get(&format!("/api/agents/{agent}/output?limit={limit}"))?;
                page.format()
            }
        }
    }
}

#[derive(Deserialize)]
struct Page { items: Vec<Value>, stopped: Option<String> }

impl Page {
    fn format(self) -> Result<String,Failure> {
        let mut lines = Vec::new();
        for item in self.items {
            let seq = item["seq"].as_u64().ok_or_else(client::failed)?;
            if item["unreadable"] == true {
                lines.push(format!("{seq} unreadable"));
                continue
            }
            let time = humantime::parse_rfc3339(string(&item["at"])?).map_err(|_|client::failed())?;
            let at = humantime::format_rfc3339_seconds(time).to_string();
            let generation = item["generation"].as_u64().ok_or_else(client::failed)?;
            let turn = item["turn"].as_u64().ok_or_else(client::failed)?;
            let kind = string(&item["kind"])?;
            let mut row = format!("{seq} {}Z generation {generation} turn {turn} {kind}",&at[..16]);
            if let Some(bytes) = item["large"]["body"].as_u64() {
                row += &format!(" large: {bytes} bytes");
            } else {
                let body = item.get("body").ok_or_else(client::failed)?;
                for key in ["phase","how","state","tool","level"] {
                    if let Some(s) = body[key].as_str() { row += &format!(" {key} {}",short(s.into())); }
                }
                if let Some(n) = body["request"].as_u64() { row += &format!(" request {n}"); }
                let text = ["text","title","output","summary","why","reason"].into_iter()
                    .filter_map(|key|body[key].as_str()).collect::<Vec<_>>().join("\n");
                preview(&mut row,&text,false,None);
            }
            lines.push(row);
        }
        if let Some(reason) = self.stopped {
            lines.push(format!("output stopped: {reason}"));
        }
        Ok(lines.join("\n"))
    }
}
