//! Names (page.md 3.4, decision 133): the page draws a full id as its name, and turns a
//! typed name into the full id. Both are lookups here; nothing of the data service's rules,
//! of chat or of what an agent is given changes.
//!
//! - [`of_texts`]: every full id found in a page of messages' texts (references and bare
//!   ids, inside code too) to what it names, through the reader's rows (R4, R7, R12), or
//!   "not here"; a fixed number of batched reads per kind (the rows; for intents and tasks
//!   also what follows their intents), never a read per id. A blind worker gets no map (R8).
//! - [`typed`]: the names typed in the input box (`i14`, `i14#5`) to what they name now in a
//!   project.

use std::collections::{BTreeMap, BTreeSet};

use crate::store::Sqlite;
use workriver_unit::Backend;

use crate::access::{Caller, Error};
use crate::agents;
use crate::ids::{AgentId, IntentId, ProjectId, TaskId};
use crate::work;

type View<'v> = <Sqlite as Backend>::View<'v>;

/// What an id names, as the page draws it; an intent and a task with their project, which may
/// be another than the text's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Named {
    /// `i14` and its title; `earlier` when a later attempt supersedes it (decision 81).
    Intent { name: String, title: String, project: ProjectId, earlier: bool },
    /// `i14#5` and its title; `earlier` when its intent is an earlier attempt.
    Task { name: String, title: String, project: ProjectId, intent: IntentId, earlier: bool },
    /// An agent by its name.
    Agent { name: String },
    /// Nothing recorded, or nothing the reader may read: "不在这里".
    NotHere,
}

/// An intent's page name (README 5.1).
pub fn intent_name(no: i64) -> String {
    format!("i{no}")
}

/// A task's page name: its intent's number, `#`, its own number in that intent.
pub fn task_name(intent_no: i64, task_no: i64) -> String {
    format!("i{intent_no}#{task_no}")
}

/// Every full id in `text` (data.md 3: a UUID as lower-case text, 8-4-4-4-12): those of the
/// reference forms (`<#task:ID>`, `<@agent:ID>`) and bare ones alike, inside code too. A run
/// of letters, digits and hyphens longer than one id names none.
pub fn ids_in(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let joined = |c: u8| c.is_ascii_alphanumeric() || c == b'-';
    let mut out = Vec::new();
    let mut i = 0;
    while i + 36 <= b.len() {
        if (i == 0 || !joined(b[i - 1])) && shaped(&b[i..i + 36]) && b.get(i + 36).is_none_or(|&c| !joined(c)) {
            // Every byte of the shape is ASCII, so `i` and `i + 36` are on characters' bounds.
            out.push(&text[i..i + 36]);
            i += 36;
        } else {
            i += 1;
        }
    }
    out
}

/// Whether 36 bytes are an id's shape: lower-case hex in groups of 8, 4, 4, 4 and 12.
fn shaped(s: &[u8]) -> bool {
    s.iter().enumerate().all(|(n, &c)| if matches!(n, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_digit() || (b'a'..=b'f').contains(&c) })
}

/// The names of every id in `texts`, as `c` may read them; `None` for a blind worker, which
/// gets the ids as written and no entry (page.md 21.2 rule 1, R8).
pub fn of_texts<'t>(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, texts: impl IntoIterator<Item = &'t str>) -> Result<Option<BTreeMap<String, Named>>, Error> {
    if c.principal(view)?.blind().is_some() {
        return Ok(None);
    }
    let found: BTreeSet<&str> = texts.into_iter().flat_map(ids_in).collect();
    let mut names: BTreeMap<String, Named> = found.iter().map(|id| (id.to_string(), Named::NotHere)).collect();
    if found.is_empty() {
        return Ok(Some(names));
    }
    // Each kind's ids are the same texts: what one kind does not hold, the next is asked for.
    let tasks: Vec<TaskId> = found.iter().filter_map(|s| TaskId::parse(s).ok()).collect();
    for (t, i, earlier) in work::named_tasks(b, view, c, &tasks)? {
        names.insert(t.id.to_string(), Named::Task { name: task_name(i.no, t.no), title: t.title, project: i.project, intent: i.id, earlier });
    }
    let intents: Vec<IntentId> = names.iter().filter(|(_, n)| **n == Named::NotHere).filter_map(|(s, _)| IntentId::parse(s).ok()).collect();
    for (i, earlier) in work::named_intents(b, view, c, &intents)? {
        names.insert(i.id.to_string(), Named::Intent { name: intent_name(i.no), title: i.title, project: i.project, earlier });
    }
    let agents: Vec<AgentId> = names.iter().filter(|(_, n)| **n == Named::NotHere).filter_map(|(s, _)| AgentId::parse(s).ok()).collect();
    for a in agents::named_agents(b, view, c, &agents)? {
        names.insert(a.id.to_string(), Named::Agent { name: a.name });
    }
    Ok(Some(names))
}

/// A name typed in the input box: `i14` or `i14#5`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    Intent(i64),
    Task(i64, i64),
}

impl Typed {
    /// `i<n>` or `i<n>#<m>`, numbers from 1 without a leading zero; anything else is no name.
    pub fn parse(s: &str) -> Option<Typed> {
        let number = |d: &str| (!d.is_empty() && !d.starts_with('0') && d.bytes().all(|c| c.is_ascii_digit())).then(|| d.parse::<i64>().ok()).flatten();
        let rest = s.strip_prefix('i')?;
        match rest.split_once('#') {
            Some((i, t)) => Some(Typed::Task(number(i)?, number(t)?)),
            None => Some(Typed::Intent(number(rest)?)),
        }
    }
}

/// What a typed name names now in the project: its id, kind and title; `None` when nothing,
/// or nothing the reader may read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    Intent { id: IntentId, title: String },
    Task { id: TaskId, title: String },
}

/// The names typed, each resolved in `project` (page.md 3.4 (b)).
pub fn typed(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, project: &ProjectId, names: &[Typed]) -> Result<Vec<Option<Resolved>>, Error> {
    names
        .iter()
        .map(|n| {
            let (i, t) = match *n {
                Typed::Intent(i) => (i, None),
                Typed::Task(i, t) => (i, Some(t)),
            };
            let Some(intent) = work::intent_by_no(b, view, c, project, i)? else { return Ok(None) };
            Ok(match t {
                None => Some(Resolved::Intent { id: intent.id, title: intent.title }),
                Some(t) => work::task_by_no(b, view, c, &intent, t)?.map(|t| Resolved::Task { id: t.id, title: t.title }),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0193a000-0000-7000-8000-00000000000a";

    #[test]
    fn an_id_is_found_bare_in_a_reference_and_in_code_and_nowhere_else() {
        assert_eq!(ids_in(A), [A]);
        assert_eq!(ids_in(&format!("see <#task:{A}> and `{A}`, then {A}.")), [A, A, A]);
        assert_eq!(ids_in(&format!("中文{A}中文")), [A], "a character that is not ASCII bounds it");
        assert!(ids_in(&format!("x{A}")).is_empty(), "part of a longer word");
        assert!(ids_in(&format!("{A}-1")).is_empty());
        assert!(ids_in(&A.to_uppercase()).is_empty(), "the one spelling is lower case");
        assert!(ids_in(&A[..35]).is_empty());
        assert!(ids_in("0193a000-0000-7000-8000_00000000000a").is_empty());
    }

    #[test]
    fn a_typed_name_is_an_intent_or_a_task_by_number() {
        assert_eq!(Typed::parse("i14"), Some(Typed::Intent(14)));
        assert_eq!(Typed::parse("i14#5"), Some(Typed::Task(14, 5)));
        for no in ["i", "i0", "i014", "14", "i14#", "i14#0", "i14#5#1", "I14", "i-1", "i1 4"] {
            assert_eq!(Typed::parse(no), None, "{no}");
        }
    }
}
