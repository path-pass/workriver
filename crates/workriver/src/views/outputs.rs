//! One output whole (R27): a delivery's text, or the user's answer to a gate in its parts, and its
//! files. A blind worker is given that alone, its files without the names someone gave them.

use std::collections::BTreeMap;

use workriver_chat::{Chat, Message};

use super::names::{self, Named};
use crate::access::chat as access_chat;
use crate::access::{Caller, Error, Why};
use crate::files::{self, Attachment};
use crate::ids::MessageId;
use crate::store::{Sqlite, View};
use crate::work::{self, GateResult, Output, Task};
use workriver_unit::{Fault, FaultKind};
use crate::inputs;

pub struct Whole {
    pub output: Option<Output>,
    /// Of an answer: its result, the option picked and that option's words, which the teamlead
    /// wrote (none of `other`). The teamlead made the option's id too: a blind worker is given
    /// the words alone, and `other` as that.
    pub answer: Option<(GateResult, Option<String>, Option<String>)>,
    /// The delivery's text; of an answer the user's words alone, never the message that tells the
    /// teamlead what to do next.
    pub text: Option<String>,
    pub files: Vec<Attachment>,
    pub names: Option<BTreeMap<String, Named>>,
}

/// The output `id` and its message, when the caller may read both.
fn read(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &MessageId) -> Result<(Output, Task, Message), Error> {
    let (output, task) = work::output(b, view, c, id)?;
    let p = c.principal(view)?;
    let mut scope = access_chat::scope(&p)?;
    if p.blind().is_some() {
        // `work` found it among what its task was given; the scope is for this message alone.
        scope.read = access_chat::Places::Thread { intent: task.intent.clone(), root: task.thread_root.clone() };
    }
    let message = chat.full(view, &scope, id.clone())?;
    Ok((output, task, message))
}

/// Its file at place `n`, from 1, checked as the output is each time. A place it does not have
/// is not here, whatever was written for it.
pub fn file(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &MessageId, n: &str) -> Result<Attachment, Error> {
    read(b, view, chat, c, id)?;
    let files = files::of_messages(b, view, std::slice::from_ref(id))?.remove(id).unwrap_or_default();
    n.parse::<usize>().ok().and_then(|n| files.into_iter().nth(n.checked_sub(1)?))
        .ok_or_else(|| Error::Missing(Why::new("files.not_here", format!("output {id} has no such file")).with("output", id)))
}

pub fn one(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &MessageId) -> Result<Whole, Error> {
    let (output, task, message) = read(b, view, chat, c, id)?;
    let p = c.principal(view)?;
    let blind = p.blind().is_some();
    let (answer, text) = if output.gate {
        let v = inputs::accepted(b, view, &task, id)?.verdict;
        let words = v.picked().filter(|p| *p != work::OTHER).map(|p| {
            let picked = task.options.iter().find(|o| o.id == p).map(|o| o.label.clone());
            picked.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the answer to gate {} picked {p:?}, none of its options", task.id)))
        }).transpose()?;
        let picked = v.picked().filter(|p| !blind || *p == work::OTHER).map(str::to_string);
        (Some((v.result(), picked, words)), v.note().map(str::to_string))
    } else {
        (None, Some(message.text))
    };
    let mut files = files::of_messages(b, view, std::slice::from_ref(id))?.remove(id).unwrap_or_default();
    // The page's alone: an agent reads the text, and the names of many ids may be far longer than it.
    let names = if p.agent().is_some() { None } else { names::of_texts(b, view, c, text.as_deref())? };
    if blind {
        // A name may tell a version, a finding or who wrote it.
        for (n, f) in (1..).zip(&mut files) { f.name = format!("attachment {n}"); }
    }
    Ok(Whole { output: (!blind).then_some(output), answer, text, files, names })
}
