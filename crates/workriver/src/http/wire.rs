//! The records as the API answers them, and paging on the wire (page.md 21.2 rule 4, code.md
//! 4.6): a list is `{ items }`, whole; a paged read (a conversation, a line's diff) is
//! `{ items, next }`, `next` a position the next request gives back as it is and absent at
//! the end; a limit is clamped to the read's bound.
//!
//! **A position names its list and its place** (rule 4): the list
//! (`diff`, `unread`, …), the place the list is of (a line, a conversation), and the key of
//! the last row, whole (never an id the service looks up again, which a removed row would turn
//! into a restart). **It is only one this service gave**: it carries a tag ([`tag`]) the
//! service made with a key of this process, so a position a client wrote, however well formed
//! and whatever row it names, is refused without any state kept per position. Given to another
//! list or place, not one this service gave, or past its list's end, it is the
//! invalid-position refusal (`position.invalid`, 422): never a restart and never a panic.

use std::sync::OnceLock;

use hmac::{KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use super::answer::Refusal;
use crate::agents::{Agent, By};
use crate::ids;
use crate::merges::{MergeResult, MergeView, Outcome, Ran, RequestState, Shows, Way};
use crate::agents::Harness;
use crate::projects::{AddedBy, Model, ProjectView, Repository, Size, Source, Todo, TodoState};
use crate::delivery::{Answer, Delivery};
use crate::files::Attachment;
use crate::inputs::{Approval, ApprovalState, Offer};
use crate::views::names::{Named, Resolved};
use crate::views::said::{self, Beside, Said};
use crate::views::agent::Situation;
use crate::views::{self, AgentParts, MachineParts, MessageParts, Messages, TaskParts};
use crate::work::{Evidence, Finding, Intent, Line, Note, TaskDetail, TaskState, Team, Verdict};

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

/// An id parsed from a path or a query.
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
    json!({"id": p.id.as_str(), "title": p.title, "state": word(&p.state), "manager": model(&p.manager), "lead": model(&p.lead)})
}

pub fn repository(r: &Repository) -> Value {
    let source = match &r.source {
        Source::Remote { url } => json!({"kind": "remote", "url": url}),
        Source::Local { path, machine } => json!({"kind": "local", "path": path, "machine": machine.as_str()}),
    };
    json!({"id": r.id.as_str(), "project": r.project.as_str(), "name": r.name, "source": source, "state": word(&r.state)})
}

pub fn ms(t: &std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A harness row of a machine (R3): what was found, its version, the behaviour test's result
/// and when its quota was last seen used up.
fn harness(h: &Harness) -> Value {
    json!({
        "harness": h.harness, "installed": h.installed(), "path": h.path, "version": h.version, "models": h.models,
        "seen_at_ms": ms(&h.seen_at), "passed_version": h.passed_version, "check_result": h.check_result,
        "check_summary": h.check_summary, "checked_at_ms": h.checked_at.as_ref().map(ms),
        "quota_seen_at_ms": h.quota_seen_at.as_ref().map(ms),
    })
}

/// A machine (R3) with its harness rows (R3); in the user's answer, its harnesses' expired
/// sign-ins too.
pub fn machine(m: &MachineParts) -> Value {
    let x = &m.machine;
    let mut v = json!({"id": x.id.as_str(), "name": x.name, "state": word(&x.state), "harnesses": m.harnesses.iter().map(harness).collect::<Vec<_>>()});
    if let Some(s) = &m.sign_in {
        v["sign_in"] = s.iter().map(|r| json!({"harness": r.harness, "since_ms": ms(&r.since), "agents": r.agents})).collect();
    }
    v
}

pub fn intent(i: &Intent) -> Value {
    json!({
        "id": i.id.as_str(), "project": i.project.as_str(), "no": i.no, "title": i.title, "goal": i.goal,
        "state": word(&i.state), "rank": i.rank, "size": i.size.map(Size::letter), "machine": opt(&i.machine), "brief": i.brief, "lead": model(&i.lead),
        "supersedes": opt(&i.supersedes), "split_from": opt(&i.split_from), "close_note": i.close_note,
    })
}

/// A team, with `lead`, its intent's teamlead: the role's row, read by its role ([`super::team::lead_of`]).
pub fn team(t: &Team, lead: &ids::AgentId) -> Value {
    json!({"id": t.id.as_str(), "intent": t.intent.as_str(), "machine": t.machine.as_str(), "state": word(&t.state), "lead": lead.as_str(), "tried": t.tried, "fail_reason": t.fail_reason, "handoff": opt(&t.handoff)})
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

/// A task as R7 returns it (R8 for a blind worker: what `work` left of it is what is here).
/// A task, and a gate's answers when they are its part (R24): each with its receipt.
pub fn task_parts(t: &TaskParts) -> Value {
    let mut out = task(&t.detail);
    if let Some(answers) = &t.answers {
        out["answers"] = answers.iter().map(gate_answer).collect();
    }
    out
}

pub fn gate_answer(a: &crate::inputs::GateAnswer) -> Value {
    let (result, text) = match &a.verdict {
        Verdict::Pass => ("pass", None),
        Verdict::Fail(t) => ("fail", Some(t.as_str())),
    };
    let (progress, reason) = match a.receipt {
        Ok(()) => ("confirmed", None),
        Err(r) => ("not_accepted", Some(r.code())),
    };
    json!({"id": a.id.as_str(), "task": a.task.as_str(), "result": result, "text": text, "progress": progress, "reason": reason, "word": said::gate_answer(a).code()})
}

/// A user's sweep with its receipt (inputs.md 2.4): the entries as ordered, and the
/// machine's report once `confirmed`.
pub fn sweep(s: &crate::inputs::Sweep) -> Value {
    let processes: Vec<Value> = s.processes.iter().map(crate::agents::Listed::value).collect();
    let (progress, report) = match &s.report {
        None => ("accepted", Value::Null),
        Some(r) => ("confirmed", r.value()),
    };
    json!({"id": s.id.as_str(), "machine": s.machine.as_str(), "processes": processes, "progress": progress, "report": report, "word": said::sweep(s).code()})
}

/// One input as R24 gives it: its kind and its state, a delivery's or a receipt's, as codes.
pub fn input(v: &crate::inputs::InputView) -> Value {
    match v {
        crate::inputs::InputView::Delivery(d) => json!({"kind": d.kind.code(), "id": d.thing.as_str(), "state": d.state.code(), "reason": d.reason}),
        crate::inputs::InputView::Gate(g) => json!({"kind": "gate_answer", "gate_answer": gate_answer(g)}),
        crate::inputs::InputView::Sweep(s) => json!({"kind": "sweep", "sweep": sweep(s)}),
    }
}

pub fn task(d: &TaskDetail) -> Value {
    let t = &d.task;
    json!({
        "id": t.id.as_str(), "intent": t.intent.as_str(), "no": t.no, "line": opt(&t.line), "kind": word(&t.kind),
        "title": t.title, "text": t.text, "state": word(&t.state), "agent": opt(&t.agent), "blind": t.blind,
        "thread_root": t.thread_root.as_str(), "reviews": opt(&t.reviews), "reviewed_sha": t.reviewed_sha, "cause": opt(&t.cause),
        "asked": t.asked.as_ref().map(model), "ran_model": t.ran_model, "delivery": opt(&t.delivery), "result": t.result.as_ref().map(word),
        "after": d.after.iter().map(|a| a.as_str()).collect::<Vec<_>>(), "delivery_note": d.delivery_note,
        "evidence": d.evidence.iter().map(evidence).collect::<Vec<_>>(), "findings": d.findings.iter().map(finding).collect::<Vec<_>>(), "notes": d.notes.iter().map(note).collect::<Vec<_>>(),
        "predecessor_dropped": d.predecessor_dropped,
    })
}

fn result(r: &MergeResult) -> Value {
    let outcome = match &r.outcome {
        Outcome::Merged { sha, how } => json!({"merged": {"sha": sha, "how": match how { Way::FastForward => "fast_forward", Way::MergeCommit => "merge_commit", Way::Other => "other" }}}),
        Outcome::Failed { note } => json!({"failed": {"note": note}}),
    };
    json!({"machine": r.machine.as_str(), "repository": r.repository.as_str(), "request_sha": r.request_sha, "outcome": outcome})
}

fn shows(s: &Shows) -> Value {
    let f = &s.findings;
    let ran = |r: &Ran| json!({"task": r.task.as_str(), "no": r.no, "asked": r.asked.as_ref().map(model), "ran_model": r.ran_model});
    json!({
        "implementations": s.implementations.iter().map(ran).collect::<Vec<_>>(),
        "reviews": s.reviews.iter().map(ran).collect::<Vec<_>>(),
        "findings": {"open": f.open, "accepted": f.accepted, "rejected": f.rejected, "deferred": f.deferred, "unhandled": f.unhandled},
    })
}

/// A merge request as the page reads it.
pub fn merge_request(v: &MergeView) -> Value {
    let r = &v.request;
    json!({
        "id": r.id.as_str(), "line": r.line.as_str(), "intent": r.intent.as_str(), "repository": r.repository.as_str(),
        "branch": r.branch, "head_sha": r.head_sha, "machine": r.machine.as_str(),
        "state": match r.state { RequestState::Requested => "requested", RequestState::Withdrawn => "withdrawn" },
        "result": v.result.as_ref().map(result),
        "shows": shows(&v.shows),
    })
}

/// Who started or closed an agent.
fn by(b: &By) -> Value {
    match b {
        By::Human => json!({"kind": "user"}),
        By::Agent(id) => json!({"kind": "agent", "agent": id.as_str()}),
        By::Workriver => json!({"kind": "workriver"}),
    }
}

/// An agent's line by page.md 5.3's table: its row, and what the row does not say (who
/// closed it; how many processes its close left running).
fn situation(s: &Situation) -> Value {
    let row = s.row();
    match s {
        Situation::ClosedRunning(n) => json!({"row": row, "running": n}),
        Situation::Closed(b) => json!({"row": row, "by": b.as_ref().map(by)}),
        Situation::CloseUnanswered
        | Situation::CloseHarnessRuns
        | Situation::CloseNotUp
        | Situation::Closing
        | Situation::Starting
        | Situation::Unanswered
        | Situation::HarnessRuns
        | Situation::Lost
        | Situation::Stopped
        | Situation::Blocked
        | Situation::Working
        | Situation::Idle => json!({"row": row}),
    }
}

/// R12's base of an agent: its row, and section 5.3's situation as far as the row gives it.
/// Never what its close found: the processes it ended, left alive or could not tell are
/// R19's part ([`agent_parts`]), present only for a principal R19 allows.
pub fn agent(a: &Agent) -> Value {
    // A role's row never started has no starter (data.md 6.1).
    let by = a.start.as_ref().map(|s| by(&s.started_by));
    let since = a.state_since.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    json!({
        "id": a.id.as_str(), "machine": opt(&a.machine), "project": a.project.as_str(), "intent": opt(&a.intent().cloned()),
        "role": word(&a.role()), "name": a.name, "harness": a.start.as_ref().map(|s| &s.harness), "model": a.start.as_ref().and_then(|s| s.model.as_ref()), "runs_model": a.runs_model,
        "runs_version": a.runs_version, "generation": a.generation, "turn": a.turn, "state": word(&a.state),
        "state_since_ms": since, "unusable_reason": a.unusable_reason,
        "unusable_since_ms": a.unusable_since.as_ref().map(ms), "started_by": by, "closed_generation": a.closed_generation,
        "start_error": a.start_error, "blind": opt(&a.blind),
    })
}

/// An agent as `agents` and `agents/{id}` answer it (rule 1): R12's base, and R19's part,
/// what its last close found (its three lists; null when no close was accounted for), present
/// only when R19 allows the caller. A record that cannot be read never got here: `views` read
/// it as a broken store.
pub fn agent_parts(a: &AgentParts) -> Value {
    let mut out = agent(&a.agent);
    out["situation"] = situation(&a.situation);
    if let Some(outcome) = &a.close_outcome {
        out["close_outcome"] = outcome.as_ref().map_or(Value::Null, |o| o.value());
    }
    if let Some(n) = a.leftovers {
        out["leftovers"] = json!(n);
    }
    if let Some(w) = &a.waits {
        out["waits"] = json!({
            "held": w.held.as_ref().map(|t| json!({"message": t.row.thing.as_str(), "since": t.begun_at})),
            "waiting": w.waiting,
        });
    }
    if let Some(orders) = &a.orders {
        out["orders"] = orders
            .iter()
            .map(|d| json!({"id": d.thing.as_str(), "kind": d.kind.code(), "generation": d.generation, "turn": d.turn, "state": d.state.code(), "reason": d.reason, "word": said::word(d).code()}))
            .collect();
    }
    out
}

/// A message as `chat`, `messages/{id}` and `messages?ids=` answer it (rule 1): what it holds
/// (R14), and for a card of a task, the task by its own row (R7) under `record.task`; for a
/// card of a started to-do, the to-do by its own row (R21) under `record.todo`; each present
/// only when that row allows the caller.
pub fn message(m: &MessageParts) -> Value {
    let mut out = super::chat::message(&m.message);
    out["attachments"] = m.attachments.iter().map(attachment).collect();
    if let Some(t) = &m.task {
        out["record"]["task"] = task_parts(t);
    }
    if let Some(f) = &m.finding {
        out["record"]["finding"] = finding(f);
    }
    if let Some(t) = &m.todo {
        out["record"]["todo"] = todo(t);
    }
    if let Some(f) = &m.failed {
        out["record"]["failed"] = json!({"said": said(&f.said), "card": f.card.as_ref().map(|c| c.as_str())});
    }
    if let Some(a) = &m.approval {
        out["record"]["approval"] = approval(a);
    }
    if let Some(d) = &m.delivery {
        out["delivery"] = said(d);
    }
    out
}

/// A file of a message, its row (R16 by its message's): what the page shows and asks
/// `attachments/{id}` for.
pub fn attachment(a: &Attachment) -> Value {
    json!({"id": a.id.as_str(), "name": a.name, "mime": a.mime, "size": a.size})
}

/// A delivery's state as its codes (inputs.md 1.2): the page's words are `views`' (A3b).
pub fn delivery(d: &Delivery) -> Value {
    json!({"state": d.state.code(), "reason": d.reason})
}

/// A request as R10 gives it: its options or its form, its state, its card, and its answers,
/// each with its delivery's state. No `expires`: the sidecar's frame does not carry it
/// (page.md 14.1).
pub fn approval(parts: &views::ApprovalParts) -> Value {
    let v = &parts.request;
    let mut out = request(&v.approval);
    out["answers"] = Value::Array(
        v.answers
            .iter()
            .enumerate()
            .map(|(i, (x, d))| {
                let mut one = json!({"id": x.id.as_str(), "delivery": delivery(d)});
                // R24's part (the user's): the answer's words; absent for anyone else.
                if let Some(words) = &parts.said {
                    one["said"] = said(&words[i]);
                }
                match &x.answer {
                    Answer::Option(o) => one["option"] = json!(o),
                    Answer::Form(f) => one["answer"] = f.clone(),
                }
                one
            })
            .collect(),
    );
    out
}

/// A request alone, without its answers: its options or its form, its state, its card ("needs
/// you"'s row, which draws no answer; `approval` adds them).
pub fn request(a: &Approval) -> Value {
    let (state, settled_how) = match a.state {
        ApprovalState::Pending => ("pending", None),
        ApprovalState::Settled(how) => ("settled", Some(word(&how))),
    };
    let mut out = json!({
        "id": a.id.as_str(), "agent": a.agent.as_str(), "generation": a.generation, "request": a.request, "turn": a.turn,
        "source": a.source, "kind": a.kind, "summary": a.summary, "cwd": a.cwd, "why": a.why, "why_kind": a.why_kind,
        "state": state, "settled_how": settled_how, "card": a.card.as_str(),
    });
    match &a.offer {
        Offer::Options(cs) => out["options"] = Value::Array(cs.iter().map(|c| json!({"id": c.id, "label": c.label})).collect()),
        Offer::Form(f) => out["form"] = f.clone(),
    }
    out
}

/// What a delivery says (page.md section 9), as codes: the dictionaries hold the words.
fn said(s: &Said) -> Value {
    let beside = s.beside.as_ref().map(|b| match b {
        Beside::Agent { state, started } => json!({"kind": "agent", "state": word(state), "started": started}),
        Beside::Unusable { reason, since } => json!({"kind": "unusable", "reason": reason, "since_ms": ms(since)}),
        Beside::Place(n) => json!({"kind": "place", "place": n}),
    });
    json!({"kind": s.kind.code(), "agent": s.agent.as_str(), "word": s.word.code(), "reason": s.reason, "beside": beside, "since": s.since, "take_back": s.take_back.map(|t| word(&t))})
}

/// An intent's tasks counted by state (R7): each state it has, by its word.
pub fn task_counts(counts: &[(TaskState, i64)]) -> Value {
    Value::Object(counts.iter().map(|(state, n)| (word(state), json!(n))).collect())
}

/// What an id names (page.md 3.4): its kind, its page name, its title and whether it is an
/// earlier attempt; or that it is not here.
fn name_of(n: &Named) -> Value {
    match n {
        Named::Intent { name, title, earlier } => json!({"kind": "intent", "name": name, "title": title, "earlier": earlier}),
        Named::Task { name, title, intent, earlier } => json!({"kind": "task", "name": name, "title": title, "intent": intent.as_str(), "earlier": earlier}),
        Named::Agent { name } => json!({"kind": "agent", "name": name}),
        Named::NotHere => json!({"kind": "not_here"}),
    }
}

/// Puts the names map of a list of messages into its answer, under `names`, by id; nothing
/// for a reader who gets none (rule 1: absent, not empty).
pub fn names_into(out: &mut Value, m: &Messages) {
    if let Some(names) = &m.names {
        out["names"] = Value::Object(names.iter().map(|(id, n)| (id.clone(), name_of(n))).collect());
    }
}

/// A typed name as it resolved (page.md 3.4 (b)): what it names, or that it names nothing
/// here.
pub fn resolved(name: &str, r: Option<&Resolved>) -> Value {
    match r {
        Some(Resolved::Intent { id, title }) => json!({"name": name, "kind": "intent", "id": id.as_str(), "title": title}),
        Some(Resolved::Task { id, title }) => json!({"name": name, "kind": "task", "id": id.as_str(), "title": title}),
        None => json!({"name": name, "kind": "not_here"}),
    }
}

/// A changed file of a line's diff with git's patch of it, or `omitted` with none (R17).
pub fn file_patch(f: &workriver_scan::FilePatch) -> Value {
    let mut v = json!({"path": f.path, "status": f.status, "add": f.add, "del": f.del, "omitted": f.omitted});
    if let Some(p) = &f.patch {
        v["patch"] = json!(p);
    }
    v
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

    /// A time beside a delivery's words that is a number is named `_ms`, as everywhere on the
    /// wire; the row's own `since` is its text.
    #[test]
    fn a_harness_that_cannot_be_used_says_since_when_in_milliseconds() {
        use crate::views::said::Word;
        let since = std::time::UNIX_EPOCH + std::time::Duration::from_secs(7);
        let s = Said { kind: crate::delivery::Kind::Message, agent: ids::AgentId::parse("0193a000-0000-7000-8000-00000000000a").unwrap(), word: Word::NotDelivered, reason: None, beside: Some(Beside::Unusable { reason: "quota".into(), since }), since: Some("t".into()), take_back: None };
        let got = said(&s);
        assert_eq!((got["beside"].clone(), got["since"].clone()), (json!({"kind": "unusable", "reason": "quota", "since_ms": 7000}), json!("t")));
    }
}
