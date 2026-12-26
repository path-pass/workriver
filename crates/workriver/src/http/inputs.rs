//! The user's inputs (page.md 14.2 and 21.3's A2 row): a gate answered (W26), an approval
//! read (R10), its whole request read (R11) and answered (W27), a sweep (W30), and one input with its state (R24). Each write calls `inputs`' one function and answers the row as the caller reads it
//! after the commit ([`receipt`]).

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Receipt, Refusal, Written, blocking, receipt};
use super::chat::{sent, stored};
use super::projects::body;
use super::wire::id;
use super::wire::inputs::{Approval, GateAnswer, Input, Sweep};
use super::wire::work::TaskDetail;
use crate::delivery;
use crate::agents::{Listed, ListedForm};
use crate::ids::{ApprovalId, InputId, MachineId, TaskId};
use crate::work::Verdict;
use crate::{inputs, views};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        // The guard bounds its body, as a post's: it may carry files (`answer::carries_files`).
        .route("/api/tasks/{id}/answer", post(answer_gate).layer(DefaultBodyLimit::disable()))
        .route("/api/approvals/{id}", get(approval))
        .route("/api/approvals/{id}/request", get(request))
        .route("/api/approvals/{id}/answer", post(answer))
        .route("/api/machines/{id}/sweep", post(sweep))
        .route("/api/inputs/{id}", get(input))
}

/// W30's body: the entries the page listed, each whole.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct SweepIn {
    #[ts(as = "Vec<ListedForm>")]
    processes: Vec<Value>,
}

/// A sweep written.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct SweepNow {
    sweep: Sweep,
}

/// An input (R24).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct InputOne {
    input: Input,
}

/// `POST /api/machines/{id}/sweep` (W30): the sweep written `accepted`; its machine's service
/// carries it out.
async fn sweep(State(e): State<Arc<Entry>>, called: Called, Path(machine): Path<String>, b: Bytes) -> Answer<SweepNow> {
    let machine = id(&machine, MachineId::parse, "machine id")?;
    let processes = body::<SweepIn>(&b)?
        .processes
        .into_iter()
        .map(Listed::of_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|why| Refusal::invalid("http.bad_entry", format!("an entry is not as the list gave it: {why}")))?;
    blocking(move || {
        let row = inputs::sweep(e.parts.b, &called.caller, &machine, processes)?;
        Ok(axum::Json(SweepNow { sweep: Sweep::of(&row, false) }))
    })
    .await
}

/// `GET /api/inputs/{id}` (R24).
async fn input(State(e): State<Arc<Entry>>, called: Called, Path(input): Path<String>) -> Answer<InputOne> {
    let input = id(&input, InputId::parse, "input id")?;
    blocking(move || {
        let b = e.parts.b;
        let v = b.read(|v| inputs::show_input(b, v, &called.caller, &input))?;
        Ok(axum::Json(InputOne { input: (&v).into() }))
    })
    .await
}

/// W26's body: `done`, with a note or none, `problem` with what it is, or `answered` with the option; with files, the part
/// `answer` of a `multipart/form-data` (W32).
#[derive(Deserialize, TS)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) enum GateIn {
    Done {
        #[ts(optional = nullable)]
        text: Option<String>,
    },
    Problem {
        text: String,
    },
    /// A pick at a gate that offers options.
    Answered {
        option: String,
        #[ts(optional = nullable)]
        text: Option<String>,
    },
}

/// `POST /api/tasks/{id}/answer` (W26): the answer with its receipt, accepted or not (a
/// receipt is not a refusal: inputs.md 1.2), and the task as the caller reads it now.
/// A gate's answer with its receipt, and its task as the caller reads it now.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct GateAnswered {
    answer: GateAnswer,
    task: TaskDetail,
}

async fn answer_gate(State(e): State<Arc<Entry>>, called: Called, Path(task): Path<String>, request: Request) -> Answer<Receipt<GateAnswered>> {
    let id = id(&task, TaskId::parse, "task id")?;
    // First, whether the caller may: its files are stored before the write that asks it again.
    let called = {
        let (e, id) = (Arc::clone(&e), id.clone());
        blocking(move || {
            e.parts.b.read(|v| inputs::may_answer_gate(e.parts.b, v, &called.caller, &id))?;
            Ok(called)
        })
        .await?
    };
    let (given, sent) = sent::<GateIn>(request, "answer").await?;
    let verdict = match given {
        GateIn::Done { text } => Verdict::Done(text),
        GateIn::Problem { text } => Verdict::Problem(text),
        GateIn::Answered { option, text } => Verdict::Answered { option, note: text },
    };
    blocking(move || {
        let b = e.parts.b;
        let takes = if sent.is_empty() { Ok(()) } else { b.read(|v| inputs::gate_takes(v, e.parts.work, &id, &verdict))? };
        let files = match takes {
            Ok(()) => Ok(stored(&e, &sent)?),
            Err(refusal) => Err(refusal),
        };
        let row = inputs::answer_gate(b, e.parts.work, &called.caller, &id, verdict, files.as_deref().map_err(|r| *r))?;
        let read = b.read(|v| views::task(b, v, e.parts.work.others, &called.caller, &id)).map_err(Refusal::from).map(|t| GateAnswered { answer: (&row).into(), task: (&t).into() });
        receipt(Written::of("answer", GateAnswer::from(&row)), read)
    })
    .await
}

fn approval_id(s: &str) -> Result<ApprovalId, Refusal> {
    id(s, ApprovalId::parse, "approval id")
}

/// `GET /api/approvals/{id}` (R10).
/// A request (R10).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ApprovalOne {
    approval: Approval,
}

async fn approval(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<ApprovalOne> {
    let id = approval_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let a = b.read(|v| views::approval(b, v, &called.caller, &id))?;
        Ok(axum::Json(ApprovalOne { approval: (&a).into() }))
    })
    .await
}

/// `GET /api/approvals/{id}/request` (R11): the request whole at the data service; a file request's `item` too (R13), null while not recorded.
/// A row of an agent's file: its place and its body as the file holds it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct FileRow {
    seq: u64,
    generation: u32,
    turn: u32,
    at: String,
    #[ts(type = "unknown")]
    body: Value,
}

impl From<&workriver_sidecar::file::Row> for FileRow {
    fn from(r: &workriver_sidecar::file::Row) -> FileRow {
        FileRow { seq: r.seq, generation: r.generation, turn: r.turn, at: r.at.clone(), body: r.body.clone() }
    }
}

/// The request's row, with the request it is.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct RequestRow {
    #[serde(flatten)]
    row: FileRow,
    approval: ApprovalId,
}

/// R11: the request whole; a file request's item too (R13), null while not recorded.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct RequestWhole {
    request: RequestRow,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    item: Option<Option<FileRow>>,
}

async fn request(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<RequestWhole> {
    let id = approval_id(&id)?;
    blocking(move || {
        let p = views::approval_request(e.parts.b, &called.caller, e.parts.output, &id)?;
        let request = RequestRow { row: (&p.request).into(), approval: p.approval };
        Ok(axum::Json(RequestWhole { request, item: p.item.as_ref().map(|i| i.as_ref().map(FileRow::from)) }))
    })
    .await
}

/// W27's body: the option picked, or the form's answer; exactly one.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct AnswerIn {
    option: Option<String>,
    #[ts(optional = nullable, type = "unknown")]
    answer: Option<Value>,
}

/// An answer written, and its request as the caller reads it now.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ApprovalAnswered {
    answer: String,
    approval: Approval,
}

/// `POST /api/approvals/{id}/answer` (W27): answers the request as the caller reads it now,
/// with the answer written and its delivery's state.
async fn answer(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<ApprovalAnswered>> {
    let id = approval_id(&id)?;
    let given = match body::<AnswerIn>(&b)? {
        AnswerIn { option: Some(o), answer: None } => delivery::Answer::Option(o),
        AnswerIn { option: None, answer: Some(a) } => delivery::Answer::Form(a),
        _ => return Err(Refusal::invalid("http.bad_body", "give the option picked (`option`) or the form's answer (`answer`), one of them")),
    };
    blocking(move || {
        let b = e.parts.b;
        let thing = inputs::answer_approval(b, &called.caller, &id, given)?;
        let read = b.read(|v| views::approval(b, v, &called.caller, &id)).map_err(Refusal::from).map(|a| ApprovalAnswered { answer: thing.to_string(), approval: (&a).into() });
        receipt(Written::of("answer", thing.as_str()), read)
    })
    .await
}
