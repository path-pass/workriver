//! The records as the API answers them, and paging on the wire (page.md 21.2 rule 4, code.md
//! 4.6): a list is `{ items, next }`, `next` a position the next request gives back as it is
//! and absent at the end; a limit is clamped to the read's bound.
//!
//! **A position names its list, its place and what it was read under** (rule 4): the list
//! (`tasks`, `sidebar`, …), the place the list is of (an intent, a project, a conversation
//! and the page machine it was read under), and the key of the last row, whole (never an id
//! the service looks up again, which a removed row would turn into a restart). **It is only
//! one this service gave**: it carries a tag ([`tag`]) the service made with a key of this
//! process, so a position a client wrote, however well formed and whatever row it names, is
//! refused without any state kept per position. Given to another list or place, not one this
//! service gave, or with its anchor gone (the module that reads the list checks that, in the
//! read's view: `work::anchor_gone`), it is the invalid-position refusal (`position.invalid`,
//! 422): never a restart and never a panic.

use std::sync::OnceLock;

use hmac::{KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use super::answer::Refusal;
use crate::agents::{Agent, By};
use crate::ids::{self, EvidenceId, FindingId, IntentId, MergeRequestId, NoteId, ProjectId, TaskId, TodoId};
use crate::merges::{MergeResult, MergeView, Outcome, ProjectAt, RequestState, Shows, Showing, Way};
use crate::agents::Harness;
use crate::projects::{AddedBy, ArchivedAt, Model, ProjectView, Repository, Size, Source, Todo, TodoAt, TodoState};
use crate::views::{AgentParts, MachineParts, MessageParts};
use crate::work::{Evidence, Finding, FindingAt, Intent, IntentAt, Line, Note, Page, TaskDetail, Team};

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

/// The refusal of a position this service did not give for this list and place.
pub fn bad_position() -> Refusal {
    Refusal::invalid("position.invalid", "not a position this service gave for this list")
}

/// How many bytes of a position's tag it carries: 128 bits of HMAC-SHA-256.
const TAG: usize = 16;

/// The key positions are tagged with: 32 random bytes this process makes at its first
/// position and never writes anywhere. A position of an earlier process is then not one this
/// service gave; its sessions ended with it too (rule 2), and the page reads its lists again.
fn position_key() -> &'static [u8; 32] {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    KEY.get_or_init(|| {
        let mut k = [0u8; 32];
        ids::random(&mut k);
        k
    })
}

/// The tag of a position's `text`.
fn tag(text: &[u8]) -> Hmac {
    let mut mac = Hmac::new_from_slice(position_key()).expect("HMAC takes a key of any length");
    mac.update(text);
    mac
}

type Hmac = hmac::Hmac<Sha256>;

/// A position written as text: its list, its place and the key of its last row as a JSON
/// array, then its tag, hex-encoded, so that the reader passes it back as it is and works
/// nothing out of it.
pub fn position(list: &str, place: &str, key: Value) -> String {
    let text = json!([list, place, key]).to_string();
    let t = tag(text.as_bytes()).finalize().into_bytes();
    format!("{}{}", ids::hex(text.as_bytes()), ids::hex(&t[..TAG]))
}

/// The longest position read: no list's key comes near it.
const MOST_POSITION: usize = 4096;

/// The key of a position given back for `list` and `place`, or the invalid-position refusal:
/// for one of another list or place, and for one this service did not give (its tag does not
/// hold, compared in constant time, before its text is read).
pub fn key(text: &str, list: &str, place: &str) -> Result<Value, Refusal> {
    if text.len() > MOST_POSITION || text.len() <= 2 * TAG {
        return Err(bad_position());
    }
    let raw = ids::unhex(text).ok_or_else(bad_position)?;
    let (body, t) = raw.split_at(raw.len() - TAG);
    tag(body).verify_truncated_left(t).map_err(|_| bad_position())?;
    match serde_json::from_slice::<Value>(body).map_err(|_| bad_position())? {
        Value::Array(mut a) if a.len() == 3 && a[0] == list && a[1] == place => Ok(a.remove(2)),
        _ => Err(bad_position()),
    }
}

/// The key of a position as `N` parts, for `list` and `place`.
pub fn parts<const N: usize>(text: &str, list: &str, place: &str) -> Result<[Value; N], Refusal> {
    match key(text, list, place)? {
        Value::Array(a) => a.try_into().map_err(|_| bad_position()),
        _ => Err(bad_position()),
    }
}

/// A part of a key: a number, or the refusal.
pub fn int(v: &Value) -> Result<i64, Refusal> {
    v.as_i64().ok_or_else(bad_position)
}

/// A part of a key: text, or the refusal.
pub fn text(v: &Value) -> Result<&str, Refusal> {
    v.as_str().ok_or_else(bad_position)
}

/// An id that is a part of a key: one of the kind, or the invalid-position refusal.
pub fn key_id<T, E>(v: &Value, parse: impl Fn(&str) -> Result<T, E>) -> Result<T, Refusal> {
    parse(text(v)?).map_err(|_| bad_position())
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

/// A position in a project's intents: `list` is `sidebar` (under way) or `ended`.
pub fn intent_at(list: &str, project: &ProjectId, a: &IntentAt) -> String {
    position(list, project.as_str(), json!([a.rank, a.no, a.id.as_str(), a.epoch]))
}

pub fn intent_at_of(text: &str, list: &str, project: &ProjectId) -> Result<IntentAt, Refusal> {
    let [rank, no, id_, epoch] = parts(text, list, project.as_str())?;
    Ok(IntentAt { rank: int(&rank)?, no: int(&no)?, id: key_id(&id_, IntentId::parse)?, epoch: int(&epoch)? })
}

/// A position in an intent's tasks.
pub fn task_at(intent: &IntentId, a: &(i64, TaskId)) -> String {
    position("tasks", intent.as_str(), json!([a.0, a.1.as_str()]))
}

pub fn task_at_of(text: &str, intent: &IntentId) -> Result<(i64, TaskId), Refusal> {
    let [no, id_] = parts(text, "tasks", intent.as_str())?;
    Ok((int(&no)?, key_id(&id_, TaskId::parse)?))
}

/// A position in a task's findings.
pub fn finding_at(task: &TaskId, a: &FindingAt) -> String {
    position("findings", task.as_str(), json!([a.0, a.1.as_str()]))
}

pub fn finding_at_of(text: &str, task: &TaskId) -> Result<FindingAt, Refusal> {
    let [no, id_] = parts(text, "findings", task.as_str())?;
    Ok((int(&no)?, key_id(&id_, FindingId::parse)?))
}

/// A position in a task's evidence.
pub fn evidence_at(task: &TaskId, a: &EvidenceId) -> String {
    position("evidence", task.as_str(), json!([a.as_str()]))
}

pub fn evidence_at_of(text: &str, task: &TaskId) -> Result<EvidenceId, Refusal> {
    let [id_] = parts(text, "evidence", task.as_str())?;
    key_id(&id_, EvidenceId::parse)
}

/// A position in a task's notes.
pub fn note_at(task: &TaskId, a: &NoteId) -> String {
    position("notes", task.as_str(), json!([a.as_str()]))
}

pub fn note_at_of(text: &str, task: &TaskId) -> Result<NoteId, Refusal> {
    let [id_] = parts(text, "notes", task.as_str())?;
    key_id(&id_, NoteId::parse)
}

/// A position in a project's open to-dos: rank, id and the reading's epoch.
pub fn todo_at(project: &ProjectId, a: &TodoAt) -> String {
    position("todos", project.as_str(), json!([a.rank, a.id.as_str(), a.epoch]))
}

pub fn todo_at_of(text: &str, project: &ProjectId) -> Result<TodoAt, Refusal> {
    let [rank, id_, epoch] = parts(text, "todos", project.as_str())?;
    Ok(TodoAt { rank: int(&rank)?, id: key_id(&id_, TodoId::parse)?, epoch: int(&epoch)? })
}

/// A position in a project's archived to-dos: when the last was written, and its id.
pub fn archived_at(project: &ProjectId, a: &ArchivedAt) -> String {
    position("archived_todos", project.as_str(), json!([a.at, a.id.as_str()]))
}

pub fn archived_at_of(given: &str, project: &ProjectId) -> Result<ArchivedAt, Refusal> {
    let [at, id_] = parts(given, "archived_todos", project.as_str())?;
    Ok(ArchivedAt { at: text(&at)?.to_string(), id: key_id(&id_, TodoId::parse)? })
}

/// A to-do as R21 returns it: who added it (the user, or an agent: the manager), when it was
/// made and last written (an archived one's `updated_at` is when it was archived).
pub fn todo(t: &Todo) -> Value {
    let added_by = match &t.added_by {
        AddedBy::Human => json!({"kind": "user"}),
        AddedBy::Agent(id) => json!({"kind": "agent", "agent": id.as_str()}),
    };
    let state = match t.state {
        TodoState::Open => "open",
        TodoState::Started => "started",
        TodoState::Archived => "archived",
    };
    json!({
        "id": t.id.as_str(), "project": t.project.as_str(), "title": t.title, "text": t.text, "size": t.size.map(Size::letter),
        "rank": t.rank, "added_by": added_by, "state": state, "intent": opt(&t.intent), "created_at": t.created_at, "updated_at": t.updated_at,
    })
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

fn ms(t: &std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A harness row of a machine (R3): what was found, its version, the behaviour test's result
/// and the quota as last seen.
fn harness(h: &Harness) -> Value {
    json!({
        "harness": h.harness, "installed": h.installed(), "path": h.path, "version": h.version, "models": h.models,
        "seen_at_ms": ms(&h.seen_at), "passed_version": h.passed_version, "check_result": h.check_result,
        "check_summary": h.check_summary, "checked_at_ms": h.checked_at.as_ref().map(ms), "quota": word(&h.quota),
        "quota_until": h.quota_until, "quota_seen_at_ms": h.quota_seen_at.as_ref().map(ms),
    })
}

/// A machine (R3) with its harness rows (R3).
pub fn machine(m: &MachineParts) -> Value {
    let x = &m.machine;
    json!({"id": x.id.as_str(), "name": x.name, "state": word(&x.state), "harnesses": m.harnesses.iter().map(harness).collect::<Vec<_>>()})
}

pub fn intent(i: &Intent) -> Value {
    json!({
        "id": i.id.as_str(), "project": i.project.as_str(), "no": i.no, "title": i.title, "goal": i.goal,
        "state": word(&i.state), "rank": i.rank, "size": i.size.map(Size::letter), "machine": opt(&i.machine), "brief": i.brief, "lead": model(&i.lead),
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

pub fn finding(f: &Finding) -> Value {
    json!({"id": f.id.as_str(), "task": f.task.as_str(), "no": f.no, "level": word(&f.level), "text": f.text, "state": word(&f.state), "decided_note": f.decided_note, "fix_task": opt(&f.fix_task)})
}

fn note(n: &Note) -> Value {
    json!({"id": n.id.as_str(), "intent": n.intent.as_str(), "task": opt(&n.task), "by": n.by.as_str(), "text": n.text})
}

/// A list inside a record: its first page, that it goes on, and where (rule 4: every list
/// that says "more" has its continuation on the wire, the position its own route takes).
fn first<T, K>(p: &Page<T, K>, f: impl Fn(&T) -> Value, at: impl Fn(&K) -> String) -> Value {
    let mut out = json!({"items": p.items.iter().map(f).collect::<Vec<_>>(), "more": p.next.is_some()});
    if let Some(next) = &p.next {
        out["next"] = json!(at(next));
    }
    out
}

/// A page of a task's evidence, findings or notes, by its own route.
pub fn evidence_page(task: &TaskId, p: &Page<Evidence, EvidenceId>) -> Value {
    page(p.items.iter().map(evidence).collect(), p.next.as_ref().map(|a| evidence_at(task, a)))
}

pub fn findings_page(task: &TaskId, p: &Page<Finding, FindingAt>) -> Value {
    page(p.items.iter().map(finding).collect(), p.next.as_ref().map(|a| finding_at(task, a)))
}

pub fn notes_page(task: &TaskId, p: &Page<Note, NoteId>) -> Value {
    page(p.items.iter().map(note).collect(), p.next.as_ref().map(|a| note_at(task, a)))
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
        "evidence": first(&d.evidence, evidence, |a| evidence_at(&t.id, a)), "findings": first(&d.findings, finding, |a| finding_at(&t.id, a)), "notes": first(&d.notes, note, |a| note_at(&t.id, a)),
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

/// A position in a project's merge requests: its intent's rank, the request, and the reading's
/// epoch.
pub fn merge_at(project: &ProjectId, a: &ProjectAt) -> String {
    position("merges", project.as_str(), json!([a.rank, a.request.as_str(), a.epoch]))
}

pub fn merge_at_of(text: &str, project: &ProjectId) -> Result<ProjectAt, Refusal> {
    let [rank, request, epoch] = parts(text, "merges", project.as_str())?;
    Ok(ProjectAt { rank: int(&rank)?, request: key_id(&request, MergeRequestId::parse)?, epoch: int(&epoch)? })
}

/// R12's base of an agent: its row, and section 5.3's situation as far as the row gives it.
/// Never what its close found: the processes it ended, left alive or could not tell are
/// R19's part ([`agent_parts`]), present only for a principal R19 allows.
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
        "start_error": a.start_error, "blind": opt(&a.blind),
    })
}

/// An agent as `agents` and `agents/{id}` answer it (rule 1): R12's base, and R19's part,
/// what its last close found (its three lists; null when no close was accounted for), present
/// only when R19 allows the caller. A record that cannot be read never got here: `views` read
/// it as a broken store.
pub fn agent_parts(a: &AgentParts) -> Value {
    let mut out = agent(&a.agent);
    if let Some(outcome) = &a.close_outcome {
        out["close_outcome"] = outcome.as_ref().map_or(Value::Null, |o| o.value());
    }
    out
}

/// A message as `chat`, `messages/{id}` and `messages?ids=` answer it (rule 1): what it holds
/// (R14), and for a card of a task, the task by its own row (R7) under `record.task`; for a
/// card of a started to-do, the to-do by its own row (R21) under `record.todo`; each present
/// only when that row allows the caller.
pub fn message(m: &MessageParts) -> Value {
    let mut out = super::chat::message(&m.message);
    if let Some(t) = &m.task {
        out["record"]["task"] = task(t);
    }
    if let Some(t) = &m.todo {
        out["record"]["todo"] = todo(t);
    }
    out
}

/// A changed file of a diff with its texts: a side that does not exist or is binary has none;
/// a change with a side over the size limit of a text is `omitted`, with no texts or counts.
pub fn file_change(f: &workriver_scan::FileChange) -> Value {
    json!({"path": f.path, "status": f.status, "add": f.add, "del": f.del, "before": f.before, "after": f.after, "before_binary": f.before_binary, "after_binary": f.after_binary, "omitted": f.uncounted})
}

/// A commit as it is named, without its content.
pub fn named(n: &workriver_scan::Named) -> Value {
    json!({"hash": n.hash, "subject": n.subject, "author": n.author, "date": n.date, "task": n.task})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A position reads back as it was given, for its list and place only; one changed in any
    /// byte, cut short, or made by hand without the tag is not a position.
    #[test]
    fn only_a_position_given_here_reads_back() {
        let p = position("tasks", "i1", json!([3, "t"]));
        assert_eq!(key(&p, "tasks", "i1").unwrap(), json!([3, "t"]));
        assert!(key(&p, "tasks", "i2").is_err() && key(&p, "notes", "i1").is_err());
        let flip = |at: usize| {
            let mut b = p.clone().into_bytes();
            b[at] = if b[at] == b'0' { b'1' } else { b'0' };
            String::from_utf8(b).unwrap()
        };
        for changed in [flip(0), flip(p.len() / 2), flip(p.len() - 1), p[..p.len() - 2].to_string(), p[2..].to_string()] {
            assert_eq!(key(&changed, "tasks", "i1").unwrap_err().status(), axum::http::StatusCode::UNPROCESSABLE_ENTITY);
        }
        let by_hand = ids::hex(json!(["tasks", "i1", [3, "t"]]).to_string().as_bytes());
        assert!(key(&by_hand, "tasks", "i1").is_err());
        assert!(key(&format!("{by_hand}{}", "00".repeat(TAG)), "tasks", "i1").is_err());
        // Bytes that are not hex text, of any kind: refused, never a panic.
        for junk in ["", "zz", "ä", "€€", &"ab".repeat(3000)] {
            assert!(key(junk, "tasks", "i1").is_err(), "{junk}");
        }
    }
}
