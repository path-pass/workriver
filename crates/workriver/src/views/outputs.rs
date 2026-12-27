//! One output whole (R27): a delivery's text, or the user's answer to a gate in its parts.

use std::collections::BTreeMap;

use workriver_chat::Chat;

use super::names::{self, Named};
use crate::access::chat as access_chat;
use crate::access::{Caller, Error};
use crate::files::{self, Attachment};
use crate::ids::MessageId;
use crate::store::{Sqlite, View};
use crate::work::{self, GateResult, Output};
use crate::inputs;

pub struct Whole {
    pub output: Output,
    /// Of an answer: its result, the option picked and that option's words, which the teamlead
    /// wrote (none of `other`).
    pub answer: Option<(GateResult, Option<String>, Option<String>)>,
    /// The delivery's text; of an answer the user's words alone, never the message that tells the
    /// teamlead what to do next.
    pub text: Option<String>,
    pub files: Vec<Attachment>,
    pub names: Option<BTreeMap<String, Named>>,
}

pub fn one(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &MessageId) -> Result<Whole, Error> {
    let (output, task) = work::output(b, view, c, id)?;
    let message = chat.full(view, &access_chat::scope(&c.principal(view)?)?, id.clone())?;
    let (answer, text) = if output.gate {
        let v = inputs::accepted(b, view, &task, id)?.verdict;
        let words = v.picked().and_then(|p| task.options.iter().find(|o| o.id == p)).map(|o| o.label.clone());
        (Some((v.result(), v.picked().map(str::to_string), words)), v.note().map(str::to_string))
    } else {
        (None, Some(message.text))
    };
    let files = files::of_messages(b, view, std::slice::from_ref(id))?.remove(id).unwrap_or_default();
    let names = names::of_texts(b, view, c, text.as_deref())?;
    Ok(Whole { output, answer, text, files, names })
}
