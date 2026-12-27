//! The user's inputs as the API answers them (inputs.md): a gate's answer, a sweep of a
//! machine's processes, an input by its id (R24), an agent's request with its answers (R10).

use serde::Serialize;
use ts_rs::TS;

use super::chat::{Attachment, Said};
use crate::agents::{CloseOutcome, Listed, ListedForm};
use crate::delivery::{self, Kind as DeliveryKind, State as DeliveryState};
use crate::ids::{ApprovalId, InputId, TaskId};
use crate::inputs::{self, ApprovalState, Offer, Settled as SettledHow};
use crate::views::{self, said};
use crate::work::{GateRefusal, GateResult};

/// Whether the service accepted an input it was given: `confirmed`, or `not_accepted` with why.
#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum GateProgress {
    Confirmed,
    NotAccepted,
}

/// A gate's answer with its receipt.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct GateAnswer {
    pub id: InputId,
    pub task: TaskId,
    pub result: GateResult,
    /// The option picked, of an `answered` one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub option: Option<String>,
    /// What the user wrote with it: always with a problem.
    pub text: Option<String>,
    pub at: String,
    pub progress: GateProgress,
    pub reason: Option<GateRefusal>,
    pub word: said::Word,
    /// The files given with it, and what became of the message that tells the teamlead: in the
    /// task's own read, of an answer that was accepted.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub files: Option<Vec<Attachment>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub said: Option<Said>,
    /// That message as the teamlead was given it, whole, in the same read.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub told: Option<String>,
}

impl From<&inputs::GateAnswer> for GateAnswer {
    fn from(a: &inputs::GateAnswer) -> GateAnswer {
        let (progress, reason) = match &a.receipt {
            Ok(_) => (GateProgress::Confirmed, None),
            Err(r) => (GateProgress::NotAccepted, Some(*r)),
        };
        GateAnswer {
            id: a.id.clone(),
            task: a.task.clone(),
            result: a.verdict.result(),
            option: a.verdict.picked().map(str::to_string),
            text: a.verdict.note().map(str::to_string),
            at: a.at.clone(),
            progress,
            reason,
            word: said::gate_answer(a),
            files: None,
            said: None,
            told: None,
        }
    }
}

/// Whether a sweep's report is in: `accepted` until the machine reports, then `confirmed`.
#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum SweepProgress {
    Accepted,
    Confirmed,
}

/// A user's sweep with its receipt (inputs.md 2.4): the entries as ordered, and the machine's
/// report once `confirmed`.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Sweep {
    pub id: InputId,
    pub machine: String,
    pub processes: Vec<ListedForm>,
    pub progress: SweepProgress,
    pub report: Option<CloseOutcome>,
    pub word: said::Word,
}

impl Sweep {
    /// `removed`: its machine was.
    pub fn of(s: &inputs::Sweep, removed: bool) -> Sweep {
        let progress = if s.report.is_some() { SweepProgress::Confirmed } else { SweepProgress::Accepted };
        Sweep { id: s.id.clone(), machine: s.machine.to_string(), processes: s.processes.iter().map(Listed::form).collect(), progress, report: s.report.clone(), word: said::sweep(s, removed) }
    }
}

/// One input as R24 gives it: its kind and its state, a delivery's or a receipt's.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Input {
    Message(Delivered),
    Answer(Delivered),
    Stop(Delivered),
    Close(Delivered),
    GateAnswer { gate_answer: GateAnswer },
    Sweep { sweep: Sweep },
}

/// A delivered input: its thing's id and its delivery's state.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Delivered {
    pub id: String,
    pub state: DeliveryState,
    pub reason: Option<String>,
}

impl From<&inputs::InputView> for Input {
    fn from(v: &inputs::InputView) -> Input {
        match v {
            inputs::InputView::Delivery(d) => {
                let one = Delivered { id: d.thing.to_string(), state: d.state, reason: d.reason.clone() };
                match d.kind {
                    DeliveryKind::Message => Input::Message(one),
                    DeliveryKind::Answer => Input::Answer(one),
                    DeliveryKind::Stop => Input::Stop(one),
                    DeliveryKind::Close => Input::Close(one),
                }
            }
            inputs::InputView::Gate(g) => Input::GateAnswer { gate_answer: g.into() },
            inputs::InputView::Sweep(s, removed) => Input::Sweep { sweep: Sweep::of(s, *removed) },
        }
    }
}

/// An option a request offers.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Choice {
    pub id: String,
    pub label: Option<String>,
}

/// Whether a request still waits for its answer.
#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum RequestState {
    Pending,
    Settled,
}

/// A request alone, without its answers: its options or its form, its state, its card ("needs
/// you"'s row, which draws no answer; [`Approval`] adds them). No `expires`: the sidecar's
/// frame does not carry it (page.md 14.1).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Request {
    pub id: ApprovalId,
    pub agent: String,
    pub generation: u32,
    pub request: u64,
    pub turn: u32,
    pub source: Option<String>,
    /// As the harness named it: shown as itself (wire.md 3).
    pub kind: String,
    pub summary: String,
    pub cwd: Option<String>,
    pub why: Option<String>,
    pub why_kind: Option<String>,
    pub state: RequestState,
    pub settled_how: Option<SettledHow>,
    pub card: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub options: Option<Vec<Choice>>,
    /// A form as the harness gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub form: Option<serde_json::Value>,
}

impl From<&inputs::Approval> for Request {
    fn from(a: &inputs::Approval) -> Request {
        let (state, settled_how) = match a.state {
            ApprovalState::Pending => (RequestState::Pending, None),
            ApprovalState::Settled(how) => (RequestState::Settled, Some(how)),
        };
        let (options, form) = match &a.offer {
            Offer::Options(cs) => (Some(cs.iter().map(|c| Choice { id: c.id.clone(), label: c.label.clone() }).collect()), None),
            Offer::Form(f) => (None, Some(f.clone())),
        };
        Request {
            id: a.id.clone(),
            agent: a.agent.to_string(),
            generation: a.generation,
            request: a.request,
            turn: a.turn,
            source: a.source.clone(),
            kind: a.kind.clone(),
            summary: a.summary.clone(),
            cwd: a.cwd.clone(),
            why: a.why.clone(),
            why_kind: a.why_kind.clone(),
            state,
            settled_how,
            card: a.card.to_string(),
            options,
            form,
        }
    }
}

/// A delivery's state as its codes (inputs.md 1.2): the page's words are `views`' (A3b).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct DeliveryOf {
    pub state: DeliveryState,
    pub reason: Option<String>,
}

impl From<&delivery::Delivery> for DeliveryOf {
    fn from(d: &delivery::Delivery) -> DeliveryOf {
        DeliveryOf { state: d.state, reason: d.reason.clone() }
    }
}

/// An answer to a request, with its delivery's state; R24's part (the user's) adds its words.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Answered {
    pub id: String,
    pub delivery: DeliveryOf,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub said: Option<Said>,
    /// The option picked.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub option: Option<String>,
    /// A form's answer, as the user gave it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub answer: Option<serde_json::Value>,
}

/// A request as R10 gives it: [`Request`] and its answers.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Approval {
    #[serde(flatten)]
    pub request: Request,
    pub answers: Vec<Answered>,
}

impl From<&views::ApprovalParts> for Approval {
    fn from(parts: &views::ApprovalParts) -> Approval {
        let v = &parts.request;
        let answers = v
            .answers
            .iter()
            .enumerate()
            .map(|(i, (x, d))| {
                let (option, answer) = match &x.answer {
                    delivery::Answer::Option(o) => (Some(o.clone()), None),
                    delivery::Answer::Form(f) => (None, Some(f.clone())),
                };
                Answered { id: x.id.to_string(), delivery: d.into(), said: parts.said.as_ref().map(|words| Said::from(&words[i])), option, answer }
            })
            .collect();
        Approval { request: (&v.approval).into(), answers }
    }
}
