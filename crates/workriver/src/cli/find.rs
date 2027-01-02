//! `chat find`: what it asks, and how the answer is printed (chat.md 10).
use std::io::Write;

use super::{brief::body, chat::{has_files, id}, client, output_error, records::{get, short}};
use crate::views::find::{Found, Hit, Of};

/// Find messages and gates by words that stand in them: a manager in its project, a teamlead in its
/// intent
///
/// All phrases must stand in the same message or gate, as written. Upper and lower case, full and half
/// width of Latin letters, digits and signs, marks as in **bold** and one line end make no difference;
/// other words of the same meaning are not found, nor traditional characters for simplified ones. Try a
/// short word first.
#[derive(clap::Args)]
pub struct Find {
    /// 1 to 5 phrases of at most 100 characters; quote one that holds a space
    #[arg(required = true)]
    words: Vec<String>,
    /// Only the project's own channel, without its intents
    #[arg(long, value_parser = id, conflicts_with = "intent")]
    project: Option<String>,
    /// Only this intent's channel
    #[arg(long, value_parser = id)]
    intent: Option<String>,
    /// user: what the user posted, and the notices that may hold their words. agent:ID: what it posted
    /// and asked the user, and with --all its deliveries, findings and handoffs too
    #[arg(long)]
    by: Option<String>,
    /// From this day or minute on, in UTC: 2027-01-02 or 2027-01-02T14:32Z
    #[arg(long)]
    since: Option<String>,
    /// Up to this day or minute, the whole of it
    #[arg(long)]
    until: Option<String>,
    /// Search deliveries, findings, handoffs, notes and notices too
    #[arg(long)]
    all: bool,
    /// Go on from where an answer ended: it says the message
    #[arg(long, value_parser = id)]
    before: Option<String>,
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=50))]
    limit: u32,
}

impl Find {
    pub(super) fn run(self, out: &mut impl Write) -> Result<(),client::Failure> {
        // `--by user` says all there is of the user's.
        let left_out = !self.all && self.by.as_deref() != Some("user");
        let place = self.project.map(|p| format!("project:{p}")).or(self.intent.map(|i| format!("intent:{i}")));
        let asked = [("place",place),("by",self.by),("since",self.since),("until",self.until),("before",self.before),("all",self.all.then(String::new)),("limit",Some(self.limit.to_string()))];
        let asked: Vec<_> = self.words.into_iter().map(|w| ("words",w)).chain(asked.into_iter().filter_map(|(k,v)| Some((k,v?)))).collect();
        let found: Found = get(&format!("/api/chat/find?{}",serde_urlencoded::to_string(asked).expect("pairs of text")))?;
        out.write_all(answer(&found,left_out).as_bytes()).or_else(output_error)
    }
}

/// A time as every command prints it.
fn time(at: &str) -> String {
    format!("{}Z",at.get(..16).unwrap_or(at))
}

fn answer(f: &Found, left_out: bool) -> String {
    let mut text: String = f.hits.iter().map(hit).collect();
    let back = f.back_to.as_deref().map_or("to the beginning".into(),|at| format!("to {}",time(at)));
    if f.found == 0 {
        text += &format!("Nothing found. Read: {} texts, back {back}.\nThe words are looked for as written: try a shorter one, or one instead of several.\n",f.read);
    } else {
        let shown = if f.found == f.hits.len() { "all".into() } else { f.hits.len().to_string() };
        text += &format!("{} found, {shown} shown, read back {back}.\nOne whole: workriver chat show MESSAGE. A gate and its answer: workriver task show GATE.\n",f.found);
    }
    if left_out { text += "Not searched: deliveries, findings, handoffs, notes and notices. --all searches them too.\n"; }
    if let Some(id) = &f.before { text += &format!("Older: the same command with --before {id}\n"); }
    text
}

/// What others wrote is behind the prefix or in quotes, as everywhere.
fn hit(h: &Hit) -> String {
    let time = time(&h.created_at);
    let intent = h.intent.iter().map(|title| format!("intent {}",short(title.clone())));
    let (mut text,files) = match &h.of {
        Of::Message { head,marks,about,files } => {
            let about = about.iter().map(|(what,name)| format!("{what} {}",short(name.clone())));
            let said: Vec<_> = marks.iter().cloned().chain(intent).chain(about).collect();
            let space = if said.is_empty() { "" } else { " " };
            (format!("{head}\n{time}{space}{}",said.join(" · ")),*files)
        }
        Of::Gate { id,title,stands,picked } => {
            let said: Vec<_> = [format!("gate {id} {time} {}",short(title.clone()))].into_iter().chain(intent).chain([format!("message {}",h.message)]).collect();
            let picked = picked.iter().map(|label| format!(" {}",short(label.clone()))).collect::<String>();
            (format!("{}\n{stands}{picked}",said.join(" · ")),0)
        }
    };
    body(&mut text,&h.excerpt);
    has_files(&mut text,files,&h.message);
    text + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When the time for reading was over, the answer says how far it came and how to go on, also
    /// with nothing found.
    #[test]
    fn an_answer_says_where_its_reading_ended() {
        let over = Found { hits: vec![], found: 0, read: 7, back_to: Some("2026-12-31T23:59:59.999Z".into()), before: Some("ID".into()) };
        assert_eq!(answer(&over,false),"Nothing found. Read: 7 texts, back to 2026-12-31T23:59Z.\n\
            The words are looked for as written: try a shorter one, or one instead of several.\n\
            Older: the same command with --before ID\n");
        let gate = Of::Gate { id: "G".into(), title: "t".into(), stands: "not answered".into(), picked: None };
        let one = Hit { message: "M".into(), created_at: "2027-01-01T00:00:00.000Z".into(), intent: None, excerpt: "x".into(), of: gate };
        assert_eq!(answer(&Found { hits: vec![one], found: 3, ..over },true),"gate G 2027-01-01T00:00Z \"t\" · message M\nnot answered\n  | x\n\
            3 found, 1 shown, read back to 2026-12-31T23:59Z.\nOne whole: workriver chat show MESSAGE. A gate and its answer: workriver task show GATE.\n\
            Not searched: deliveries, findings, handoffs, notes and notices. --all searches them too.\nOlder: the same command with --before ID\n");
    }
}
