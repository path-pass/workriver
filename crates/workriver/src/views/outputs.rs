//! One output whole (R27): a delivery's text, or the user's answer to a gate in its parts. A
//! blind worker is given that alone, and how many files it has.

use std::collections::BTreeMap;

use workriver_chat::Chat;

use super::names::{self, Named};
use crate::access::chat as access_chat;
use crate::access::{Caller, Error};
use crate::files::{self, Attachment};
use crate::ids::MessageId;
use crate::store::{Sqlite, View};
use crate::work::{self, GateResult, Output};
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
    /// How many files a blind worker is not given.
    pub withheld: usize,
    pub names: Option<BTreeMap<String, Named>>,
}

pub fn one(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &MessageId) -> Result<Whole, Error> {
    let (output, task) = work::output(b, view, c, id)?;
    let p = c.principal(view)?;
    let blind = p.blind().is_some();
    let mut scope = access_chat::scope(&p)?;
    if blind {
        // `work` found it among what its task was given; the scope is for this message alone.
        scope.read = access_chat::Places::Thread { intent: task.intent.clone(), root: task.thread_root.clone() };
    }
    let message = chat.full(view, &scope, id.clone())?;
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
    let withheld = if blind { std::mem::take(&mut files).len() } else { 0 };
    Ok(Whole { output: (!blind).then_some(output), answer, text, files, withheld, names })
}
