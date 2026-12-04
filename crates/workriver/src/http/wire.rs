//! The records as the API answers them, and paging on the wire (page.md 21.2 rule 4, code.md
//! 4.6): a list is `{ items, next }`, `next` a position the next request gives back as it is
//! (opaque: the key of the last row, written as text) and absent at the end; a limit is
//! clamped to the read's bound.

use serde_json::{Value, json};

use super::answer::Refusal;
use crate::agents::{Agent, By};
use crate::ids::{IntentId, MergeRequestId, TaskId};
use crate::merges::{MergeResult, MergeView, Outcome, RequestState, Shows, Showing, Way};
use crate::projects::{Machine, Model, ProjectView, Repository, Source};
use crate::work::{Evidence, Finding, Intent, IntentAt, Line, Note, Page, TaskDetail, Team};

/// A unit-like enum's name as the wire spells it: its variant in snake case.
pub fn word<T: std::fmt::Debug>(t: &T) -> String {
    let name = format!("{t:?}");
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A limit as asked, clamped to `1..=most`; `most` when none was asked.
pub fn limit(asked: Option<u32>, most: u32) -> u32 {
    asked.unwrap_or(most).clamp(1, most)
}

/// A position written as text: its parts as a JSON array, hex-encoded, so that the reader
/// passes it back as it is and works nothing out of it.
pub fn position(parts: Value) -> String {
    parts.to_string().bytes().map(|b| format!("{b:02x}")).collect()
}

/// A position given back: its parts, or a refusal of a position this service did not make.
pub fn parts(text: &str) -> Result<Vec<Value>, Refusal> {
    let bad = || Refusal::invalid("http.bad_position", "not a position this service gave");
    if !text.len().is_multiple_of(2) || text.len() > 4096 {
        return Err(bad());
    }
    let bytes: Option<Vec<u8>> = (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect();
    let json: Value = bytes.and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(bad)?;
    match json {
        Value::Array(a) => Ok(a),
        _ => Err(bad()),
    }
}

/// The parts of a position as `n` values of the expected kinds, or the refusal.
pub fn int(v: &Value) -> Result<i64, Refusal> {
    v.as_i64().ok_or_else(|| Refusal::invalid("http.bad_position", "not a position this service gave"))
}

pub fn text(v: &Value) -> Result<&str, Refusal> {
    v.as_str().ok_or_else(|| Refusal::invalid("http.bad_position", "not a position this service gave"))
}

/// An id parsed from a path, a query or a position.
pub fn id<T, E>(s: &str, parse: impl Fn(&str) -> Result<T, E>, what: &str) -> Result<T, Refusal> {
    parse(s).map_err(|_| Refusal::invalid("http.bad_id", format!("{s:?} is not a {what}")))
}

/// A page on the wire.
pub fn page(items: Vec<Value>, next: Option<String>) -> Value {
    match next {
        Some(n) => json!({"items": items, "next": n}),
        None => json!({"items": items}),
    }
}

pub fn intent_at(a: &IntentAt) -> String {
    position(json!([a.rank, a.no, a.id.as_str(), a.epoch]))
}

pub fn intent_at_of(text: &str) -> Result<IntentAt, Refusal> {
    let p = parts(text)?;
    let [rank, no, id_, epoch] = p.as_slice() else { return Err(Refusal::invalid("http.bad_position", "not a position this service gave")) };
    Ok(IntentAt { rank: int(rank)?, no: int(no)?, id: id(self::text(id_)?, IntentId::parse, "intent id")?, epoch: int(epoch)? })
}

pub fn task_at(a: &(i64, TaskId)) -> String {
    position(json!([a.0, a.1.as_str()]))
}

pub fn task_at_of(text: &str) -> Result<(i64, TaskId), Refusal> {
    let p = parts(text)?;
    let [no, id_] = p.as_slice() else { return Err(Refusal::invalid("http.bad_position", "not a position this service gave")) };
    Ok((int(no)?, id(self::text(id_)?, TaskId::parse, "task id")?))
}

fn model(m: &Model) -> Value {
    json!({"harness": m.harness, "model": m.model})
}

fn opt<T: ToString>(t: &Option<T>) -> Value {
    t.as_ref().map_or(Value::Null, |t| Value::String(t.to_string()))
}

pub fn project(p: &ProjectView) -> Value {
    json!({"id": p.id.as_str(), "title": p.title, "state": word(&p.state), "approvals": word(&p.approvals), "manager": model(&p.manager), "lead": model(&p.lead)})
}

pub fn repository(r: &Repository) -> Value {
    let source = match &r.source {
        Source::Remote { url } => json!({"kind": "remote", "url": url}),
        Source::Local { path, machine } => json!({"kind": "local", "path": path, "machine": machine.as_str()}),
    };
    json!({"id": r.id.as_str(), "project": r.project.as_str(), "name": r.name, "source": source, "state": word(&r.state)})
}

pub fn machine(m: &Machine) -> Value {
    json!({"id": m.id.as_str(), "name": m.name, "state": word(&m.state)})
}

pub fn intent(i: &Intent) -> Value {
    json!({
        "id": i.id.as_str(), "project": i.project.as_str(), "no": i.no, "title": i.title, "goal": i.goal,
        "state": word(&i.state), "rank": i.rank, "machine": opt(&i.machine), "brief": i.brief, "lead": model(&i.lead),
        "supersedes": opt(&i.supersedes), "split_from": opt(&i.split_from), "close_note": i.close_note,
    })
}

pub fn team(t: &Team) -> Value {
    json!({"id": t.id.as_str(), "intent": t.intent.as_str(), "machine": t.machine.as_str(), "state": word(&t.state), "lead": opt(&t.lead), "tried": t.tried, "fail_reason": t.fail_reason, "handoff": opt(&t.handoff)})
}

pub fn line(l: &Line) -> Value {
    json!({"id": l.id.as_str(), "intent": l.intent.as_str(), "no": l.no, "title": l.title, "repository": opt(&l.repository), "branch": l.branch, "base": l.base, "worktree": l.worktree, "state": word(&l.state), "handoff": opt(&l.handoff)})
}

fn evidence(e: &Evidence) -> Value {
    json!({"id": e.id.as_str(), "task": e.task.as_str(), "by": e.by.as_str(), "command": e.command, "result": e.result})
}

fn finding(f: &Finding) -> Value {
    json!({"id": f.id.as_str(), "task": f.task.as_str(), "no": f.no, "level": word(&f.level), "text": f.text, "state": word(&f.state), "decided_note": f.decided_note, "fix_task": opt(&f.fix_task)})
}

fn note(n: &Note) -> Value {
    json!({"id": n.id.as_str(), "intent": n.intent.as_str(), "task": opt(&n.task), "by": n.by.as_str(), "text": n.text})
}

/// A list inside a record: its first page, and that it goes on (the record's own reads
/// give the rest).
fn first<T, K>(p: &Page<T, K>, f: impl Fn(&T) -> Value) -> Value {
    json!({"items": p.items.iter().map(f).collect::<Vec<_>>(), "more": p.next.is_some()})
}

/// A task as R7 returns it (R8 for a blind worker: what `work` left of it is what is here).
pub fn task(d: &TaskDetail) -> Value {
    let t = &d.task;
    json!({
        "id": t.id.as_str(), "intent": t.intent.as_str(), "no": t.no, "line": opt(&t.line), "kind": word(&t.kind),
        "title": t.title, "text": t.text, "state": word(&t.state), "agent": opt(&t.agent), "blind": t.blind,
        "thread_root": t.thread_root.as_str(), "reviews": opt(&t.reviews), "reviewed_sha": t.reviewed_sha, "cause": opt(&t.cause),
        "asked": t.asked.as_ref().map(model), "ran_model": t.ran_model, "delivery": opt(&t.delivery), "result": t.result.as_ref().map(word),
        "after": d.after.iter().map(|a| a.as_str()).collect::<Vec<_>>(), "delivery_note": d.delivery_note,
        "evidence": first(&d.evidence, evidence), "findings": first(&d.findings, finding), "notes": first(&d.notes, note),
        "predecessor_dropped": d.predecessor_dropped,
    })
}

fn result(r: &MergeResult) -> Value {
    // Never `with_turn` (page.md 6.1, decision 74).
    let outcome = match &r.outcome {
        Outcome::Merged { sha, how } => json!({"merged": {"sha": sha, "how": match how { Way::FastForward => "fast_forward", Way::MergeCommit => "merge_commit", Way::Other => "other" }}}),
        Outcome::Failed { note } => json!({"failed": {"note": note}}),
    };
    json!({"machine": r.machine.as_str(), "repository": r.repository.as_str(), "request_sha": r.request_sha, "outcome": outcome})
}

fn shows(s: &Shows) -> Value {
    let f = &s.findings;
    json!({
        "reviews": s.reviews.iter().map(|r| json!({"task": r.task.as_str(), "asked": r.asked.as_ref().map(model), "ran_model": r.ran_model})).collect::<Vec<_>>(),
        "findings": {"open": f.open, "accepted": f.accepted, "rejected": f.rejected, "deferred": f.deferred, "unhandled": f.unhandled},
    })
}

/// A merge request as the page reads it: never `queue_no`, the `merge` row's state or
/// `with_turn` (page.md 6.1, decision 74).
pub fn merge_request(v: &MergeView) -> Value {
    let r = &v.request;
    json!({
        "id": r.id.as_str(), "line": r.line.as_str(), "intent": r.intent.as_str(), "repository": r.repository.as_str(),
        "branch": r.branch, "head_sha": r.head_sha, "machine": r.machine.as_str(),
        "state": match r.state { RequestState::Requested => "requested", RequestState::Withdrawn => "withdrawn" },
        "result": v.result.as_ref().map(result),
        "shows": match &v.shows { Showing::Available(s) => shows(s), Showing::NotAvailable => Value::Null },
    })
}

pub fn merge_at(a: &(i64, i64, IntentId, MergeRequestId, i64)) -> String {
    position(json!([a.0, a.1, a.2.as_str(), a.3.as_str(), a.4]))
}

pub fn agent(a: &Agent) -> Value {
    let by = match &a.started_by {
        By::Human => json!({"kind": "user"}),
        By::Agent(id) => json!({"kind": "agent", "agent": id.as_str()}),
        By::Workriver => json!({"kind": "workriver"}),
    };
    let since = a.state_since.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    json!({
        "id": a.id.as_str(), "machine": a.machine.as_str(), "project": a.project.as_str(), "intent": opt(&a.intent),
        "role": word(&a.role), "name": a.name, "harness": a.harness, "model": a.model, "runs_model": a.runs_model,
        "runs_version": a.runs_version, "generation": a.generation, "turn": a.turn, "state": word(&a.state),
        "state_since_ms": since, "quota_until": a.quota_until, "started_by": by, "closed_generation": a.closed_generation,
        "close_outcome": a.close_outcome, "start_error": a.start_error, "blind": opt(&a.blind),
    })
}
