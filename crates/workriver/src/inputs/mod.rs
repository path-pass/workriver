//! `inputs` (code.md 4.3): what the user does on the page that acts on a task or an agent,
//! and the requests an agent's harness asks the user (inputs.md).
//!
//! It owns `approval`, `approval_answer`, `gate_answer`, `sweep` and [`question`]. What is sent to an agent
//! (a message, an answer, a stop, a close) is a delivery, `delivery`'s row, written in the
//! input's own unit; a gate answer and a sweep carry their receipt in their own row
//! (inputs.md 1.1).
//!
//! A request is opened, settled and marked gone by the reactions X19 and X16, which `agents`
//! runs in the unit that applies its sidecar's notice or moves its start (permissions.md 7.1,
//! 7.3): one module writes `approval` (code.md 4.1 rule 5). Its card, the message that shows
//! it to the user, is posted in that unit by whoever calls [`raise`] (X9).

pub mod question;
pub(crate) mod store;

pub use question::{Asked, Question};
pub use store::{Answered, Approval, ApprovalState, Choice, GateAnswer, Offer, Settled, Sweep, Waiting};

use serde_json::Value;
use store::{Own, Port};
use workriver_unit::{Fault, FaultKind};

use workriver_chat::{Chat, ChatStore};

use crate::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient};
use crate::access::{Action, Caller, Error, Target, Why, authorize};
use crate::agents::{self, ActionId, AgentsStore, CloseOutcome, Entry, Listed};
use crate::delivery::{self, Answer, Delivery, DeliveryStore, New, Order, Origin, Sender};
use crate::files::{self, FilesStore, Owner};
use crate::ids::{AgentId, ApprovalId, DraftId, InputId, MachineId, MessageId, TaskId, ThingId};
use crate::merges::MergesStore;
use crate::projects::{self, ProjectsStore};
use crate::work::{self, GateRefusal, Verdict, Work, WorkStore};

/// `inputs`' storage port, as a bound: every backend that implements the port, inside
/// `inputs`, has it. Its methods are not reachable through it (code.md 4.5 item 2): each
/// takes a witness whose constructor is visible only inside `inputs`.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::inputs::InputsStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|| {}));
/// }
/// ```
pub trait InputsStore: Port {}

impl<B: Port> InputsStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// A request as the sidecar states it (S3).
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub request: u64,
    pub turn: u32,
    pub source: Option<String>,
    pub kind: String,
    pub summary: String,
    pub cwd: Option<String>,
    pub why: Option<String>,
    pub why_kind: Option<String>,
    pub offer: Offer,
}

/// X19, a request stated (S3, live or in the replay of what a connection missed), in the
/// caller's unit: a request of `agent`'s start `generation` that has no row gets one,
/// `pending`, with its card, which `card` posts in that unit (X9) and which shows the new
/// request's id. One that has a row is left as it is, settled or not: stating it again adds
/// nothing.
pub fn raise<B: InputsStore, E: From<Fault>>(
    b: &B,
    unit: &mut B::Unit<'_>,
    agent: &AgentId,
    generation: u32,
    r: Request,
    card: impl FnOnce(&mut B::Unit<'_>, &ApprovalId, &str) -> Result<MessageId, E>,
) -> Result<(), E> {
    if b.approval_of(O, B::view(unit), agent, generation, r.request)?.is_some() {
        return Ok(());
    }
    let id = ApprovalId::new();
    let card = card(unit, &id, "An approval is waiting for you.")?;
    let a = Approval {
        id,
        agent: agent.clone(),
        generation,
        request: r.request,
        turn: r.turn,
        source: r.source,
        kind: r.kind,
        summary: r.summary,
        cwd: r.cwd,
        why: r.why,
        why_kind: r.why_kind,
        offer: r.offer,
        state: ApprovalState::Pending,
        card,
    };
    Ok(b.insert_approval(O, unit, &a)?)
}

/// X19, a request settled (S4), in the caller's unit: a pending request takes how it ended;
/// a settled one does not change (the notice repeated, in a replay). A request the sidecar
/// never stated is a fault of the build: it states every request it settles first.
pub fn settle<B: InputsStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, request: u64, how: Settled) -> Result<(), Fault> {
    let a = b
        .approval_of(O, B::view(unit), agent, generation, request)?
        .ok_or_else(|| Fault::new(FaultKind::Broken, format!("request {request} of agent {agent} generation {generation} is settled and was never stated")))?;
    b.settle(O, unit, &a.id, how)?;
    Ok(())
}

/// W27: the user's answer to request `id`, in one unit: the answer's row and its delivery,
/// `waiting`, to the request's agent and start. Refused when it is written, with nothing
/// written, when it is not an option the request offers or does not fit its recorded form
/// (inputs.md 2.3: the one place that is checked). The request's state is not looked at: an
/// answer to a request that ended is `not_done`, `request_ended`, as the sidecar states it.
/// Returns the answer's id, its delivery's thing.
pub fn answer_approval<B: InputsStore + AgentsStore + DeliveryStore>(b: &B, c: &Caller<'_, B>, id: &ApprovalId, answer: Answer) -> Result<ThingId, Error> {
    b.write(|unit| {
        let view = B::view(unit);
        let p = c.principal(view)?;
        let a = b.approval(O, view, id)?.ok_or_else(|| Error::Missing(Why::new("inputs.no_approval", format!("approval {id} is not here")).with("approval", id)))?;
        let agent = agents::agent(b, view, &a.agent)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the agent of approval {id} is not here")))?;
        authorize(&p, Action::ApprovalAnswer, &Target::agent(agents::reference(&agent)))?;
        fits(&a, &answer)?;
        let thing = ThingId::new();
        b.insert_answer(O, unit, &Answered { id: thing.clone(), approval: a.id.clone(), answer: answer.clone() })?;
        delivery::write(b, unit, &New { order: Order::Answer { request: a.request }, thing: thing.clone(), origin: Origin::Row, by: Sender::User, agent: a.agent.clone(), generation: a.generation })?;
        Ok(thing)
    })
}

/// A post (W22, W23, T18, T19; inputs.md 2.1): its place, at most one recipient (none: the
/// user's goes to the channel's owner), its text, from the page its draft id, and its files
/// (W32, T20), their bytes stored before the post's unit (page.md 21.2, "Writes"). With `ask` it
/// is a question to the user (W23a, T18a), and the text its background.
#[derive(Clone, Debug)]
pub struct Post {
    pub place: Place,
    pub to: Option<Recipient>,
    pub text: String,
    pub draft: Option<DraftId>,
    pub files: Vec<files::Posted>,
    pub ask: Option<Question>,
}

/// The one post function, whoever posts (page.md 21.3's A2 row): in one unit, the place
/// authorized for the caller (its row's scope) before anything is routed, and its files as
/// their row's part of it (W32, T20); then routed by `access` and written by chat with its
/// delivery, and the files' rows after the message. The same draft again is the message it
/// posted, its files once (page.md P5, 21.2): nothing is routed or written; but for the user's
/// answer to a question, which [`question::answered_by`] compares. Returns the message's id.
pub fn post<B: InputsStore + WorkStore + AgentsStore + ProjectsStore + ChatStore + FilesStore>(b: &B, chat: &Chat<B>, c: &Caller<'_, B>, p: &Post) -> Result<MessageId, Error> {
    c.write(b, |unit| {
        let view = B::view(unit);
        let pr = c.principal(view)?;
        let project = match &p.place.channel {
            Channel::Project(id) => id.clone(),
            Channel::Intent(i) => work::intent(b, view, i)?.ok_or_else(|| Error::Missing(Why::new("not_found", format!("intent {i}")).with("what", &"intent").with("id", i)))?.project,
        };
        let target = Target::place(&project, p.place.clone());
        authorize(&pr, if p.ask.is_some() { Action::QuestionAsk } else { Action::ChatPost }, &target)?;
        if !p.files.is_empty() {
            authorize(&pr, Action::AttachmentAdd, &target)?;
        }
        let scope = access_chat::scope(&pr)?;
        let agent = pr.agent().cloned();
        let answers = if agent.is_none() { question::answered_by(b, chat, view, &scope, p)? } else { None };
        if let Some(d) = &p.draft
            && let Some(m) = chat.drafted(view, &scope, d.as_str())?
        {
            return Ok(m);
        }
        let team = match &p.place.channel {
            Channel::Intent(i) => work::team_of(b, view, i)?,
            Channel::Project(_) => None,
        };
        let named = match p.to.as_ref().and_then(Recipient::agent) {
            Some(id) => agents::agent(b, view, id)?.map(|a| agents::reference(&a)),
            None => None,
        };
        let routed = access_chat::routing(&scope, &p.place, p.to.as_ref(), &PlaceFacts { team }, named.as_ref())?;
        let m = match (&agent, &p.ask) {
            (Some(agent), Some(ask)) => question::ask(b, chat, unit, &scope, agent, p, ask)?,
            (agent, _) => {
                if let Some(agent) = agent && p.to == Some(Recipient::Human) {
                    question::beside(b, chat, view, agent, &p.place)?;
                }
                routed.post(chat, unit, &scope, p.place.clone(), &p.text, None, p.draft.as_ref().map(DraftId::as_str))?
            }
        };
        if let Some(card) = answers {
            b.answer_question(O, unit, &card, &m)?;
        }
        files::attach(b, unit, &Owner::Message(m.clone()), &p.files)?;
        Ok(m)
    })
}

/// W25: the user asks to take back their message (inputs.md 1.5), in one unit: chat sets
/// `void_at` and tells its delivery; what becomes of it is the delivery's.
pub fn take_back<B: InputsStore + ChatStore>(b: &B, chat: &Chat<B>, c: &Caller<'_, B>, message: &MessageId) -> Result<(), Error> {
    b.write(|unit| {
        let pr = c.principal(B::view(unit))?;
        authorize(&pr, Action::InputVoid, &Target::none())?;
        let scope = access_chat::scope(&pr)?;
        Ok(chat.request_void(unit, &scope, message.clone())?)
    })
}

/// What the user says at the gate `task`, as its message has it: without what chat removes
/// (chat.md 3.2). A problem with nothing left of it is refused.
fn said(task: &TaskId, verdict: Verdict) -> Result<Verdict, Error> {
    let verdict = match verdict {
        Verdict::Done(note) => Verdict::Done(note.map(|n| workriver_chat::clean(&n))),
        Verdict::Problem(note) => Verdict::Problem(workriver_chat::clean(&note)),
        Verdict::Answered { option, note } => Verdict::Answered { option, note: note.map(|n| workriver_chat::clean(&n)) },
    };
    let blank = verdict.note().is_some_and(workriver_chat::shows_nothing);
    match verdict {
        Verdict::Problem(_) if blank => Err(Error::Invalid(Why::new("inputs.problem_without_text", format!("a problem at the gate {task} says what it is")).with("task", task))),
        Verdict::Done(_) if blank => Ok(Verdict::Done(None)),
        Verdict::Answered { option, .. } if blank => Ok(Verdict::Answered { option, note: None }),
        given => Ok(given),
    }
}

/// W26's rule asked alone, before a route reads or stores anything of the answer's: whoever may
/// not answer leaves no byte here. [`answer_gate`] asks it again in its unit.
pub fn may_answer_gate<B: InputsStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, task: &TaskId) -> Result<(), Error> {
    authorize(&c.principal(view)?, Action::GateAnswer, &work::gate_target(b, view, task)?)?;
    Ok(())
}

/// Whether the gate `task` takes `verdict` now, by what [`answer_gate`] asks again: asked alone
/// before a route stores any file of it. A refusal is what its receipt will say.
pub fn gate_takes<B: InputsStore + WorkStore + ProjectsStore + MergesStore>(view: &B::View<'_>, work: &Work<'_, B>, task: &TaskId, verdict: &Verdict) -> Result<Result<(), GateRefusal>, Error> {
    let verdict = said(task, verdict.clone())?;
    Ok(work.takes(view, task, &verdict)?.map(|_| ()))
}

/// W26: the user's answer to the gate `task`, with its receipt, in one unit (inputs.md 2.2):
/// accepted, the gate answered and its message to the teamlead (`work`'s part) and the row
/// `confirmed`, `files` the message's (W32); else the row `not_accepted` with the reason `work`
/// found, and nothing else. The note is kept as its message has it, without what chat removes
/// (chat.md 3.2); a problem with nothing left of it is refused and nothing is written. Returns
/// the row. `files` refused: what [`gate_takes`] found, so none was stored; the row says that,
/// whatever became of the gate since.
pub fn answer_gate<B: InputsStore + WorkStore + ProjectsStore + MergesStore + FilesStore>(b: &B, work: &Work<'_, B>, c: &Caller<'_, B>, task: &TaskId, verdict: Verdict, files: Result<&[files::Posted], GateRefusal>) -> Result<GateAnswer, Error> {
    let verdict = said(task, verdict)?;
    let id = InputId::new();
    b.write(|unit| {
        let view = B::view(unit);
        let p = c.principal(view)?;
        let target = work::gate_target(b, view, task)?;
        authorize(&p, Action::GateAnswer, &target)?;
        if files.is_ok_and(|f| !f.is_empty()) {
            authorize(&p, Action::AttachmentAdd, &target)?;
        }
        let receipt = match files {
            Ok(files) => {
                let receipt = work.answer_gate(unit, task, &verdict, &id)?;
                if let Ok(message) = &receipt {
                    files::attach(b, unit, &Owner::Message(message.clone()), files)?;
                }
                receipt
            }
            Err(found) => {
                // Its list may have changed since.
                let _ = work.takes(view, task, &verdict)?;
                Err(found)
            }
        };
        Ok(b.insert_gate_answer(O, unit, id.clone(), task.clone(), verdict.clone(), receipt)?)
    })
}

/// The answers to the gate `task` with their receipts, in the order written: the user's
/// alone (R24).
pub fn gate_answers<B: InputsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, task: &TaskId) -> Result<Vec<GateAnswer>, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadReceipt, &Target::none())?;
    Ok(b.gate_answers_of(O, view, task)?)
}

/// The answer the gate `task` accepted, told by `message`, for a reader of that message (R27).
pub fn accepted<B: InputsStore>(b: &B, view: &B::View<'_>, task: &work::Task, message: &MessageId) -> Result<GateAnswer, Fault> {
    let answer = task.answer.as_ref().map(|a| b.gate_answer(O, view, a)).transpose()?.flatten();
    answer.filter(|a| a.task == task.id && a.receipt.as_ref() == Ok(message)).ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {message} is not of the answer gate {} accepted", task.id)))
}

/// W30: the user's sweep of `processes`, each entry whole as the page listed it, on
/// `machine`, written `accepted` in one unit (inputs.md 2.4). One that names no process is
/// refused before anything is written: there is no "all". The pass of `machine`'s service
/// asks for it while it is owed ([`owed`]); its report confirms it ([`swept`]).
pub fn sweep<B: InputsStore + ProjectsStore>(b: &B, c: &Caller<'_, B>, machine: &MachineId, processes: Vec<Listed>) -> Result<Sweep, Error> {
    if processes.is_empty() {
        return Err(Error::Invalid(Why::new("inputs.sweep_names_none", "a sweep names its processes; there is no \"all\"")));
    }
    let row = Sweep { id: InputId::new(), machine: machine.clone(), processes, report: None };
    b.write(|unit| {
        let view = B::view(unit);
        let p = c.principal(view)?;
        authorize(&p, Action::ProcessOrderSweep, &Target::none())?;
        let m = projects::machine(b, view, machine)?.ok_or_else(|| Error::Missing(Why::new("not_found", format!("machine {machine}")).with("what", &"machine").with("id", machine)))?;
        if m.state == projects::MachineState::Removed {
            return Err(projects::removed(machine));
        }
        if row.processes.iter().any(|l| &l.machine != machine) {
            return Err(Error::Invalid(Why::new("inputs.wrong_machine", "The processes must be listed on this machine.")))
        }
        b.insert_sweep(O, unit, &row)?;
        Ok(row.clone())
    })
}

/// The order a sweep is to its machine: the id it acts on once (sidecar.md 3.4, `order:<id>`).
pub fn order(id: &InputId) -> ActionId {
    ActionId(format!("order:{id}"))
}

/// R24: `machine`'s sweeps that are not final (`accepted`), in the order written.
pub fn open_sweeps<B: InputsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, machine: &MachineId) -> Result<Vec<Sweep>, Error> {
    authorize(&c.principal(view)?, Action::ReadReceipt, &Target::none())?;
    Ok(b.owed(O, view, machine)?)
}

/// `machine`'s sweeps still `accepted`, each as its order and the entries it names.
pub fn owed<B: InputsStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<Vec<(ActionId, Vec<Entry>)>, Fault> {
    Ok(b.owed(O, view, machine)?.into_iter().map(|s| (order(&s.id), s.processes.into_iter().map(|l| l.entry).collect())).collect())
}

/// A user's sweep came back with `report` (a `Swept` that names no agent), in the caller's
/// unit: the sweep its order names is `confirmed` with it. One already confirmed stays as it
/// is: the order was asked again by a pass that did not know of the first end, and its machine
/// acts on an order once and answers it again from its record (sidecar.md 6.0, B4).
pub fn swept<B: InputsStore>(b: &B, unit: &mut B::Unit<'_>, machine: &MachineId, order: &ActionId, report: &CloseOutcome) -> Result<(), Fault> {
    let broken = || Fault::new(FaultKind::Broken, format!("a user's sweep came back as {order}, which is no sweep's order"));
    let id = order.as_str().strip_prefix("order:").and_then(|t| InputId::parse(t).ok()).ok_or_else(broken)?;
    b.sweep(O, B::view(unit), &id)?.filter(|s| &s.machine == machine).ok_or_else(broken)?;
    // The port confirms only an accepted sweep. A repeat keeps its first report.
    b.confirm(O, unit, &id, report)?;
    Ok(())
}

/// One input as R24 gives it (page.md 14.1, `inputs/{id}`).
#[derive(Clone, Debug)]
pub enum InputView {
    /// A message, an approval's answer, a stop or a close: its delivery, by its thing.
    Delivery(Delivery),
    Gate(GateAnswer),
    /// A sweep, and whether its machine was removed.
    Sweep(Sweep, bool),
}

/// R24: the input `id` with its state, its delivery's or its receipt's: the user's alone.
pub fn show_input<B: InputsStore + DeliveryStore + ProjectsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &InputId) -> Result<InputView, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadReceipt, &Target::none())?;
    let thing = ThingId::parse(id.as_str()).map_err(|_| Fault::new(FaultKind::Broken, format!("input id {id} is no thing id")))?;
    if let Some(d) = delivery::of_thing(b, view, &thing)? {
        return Ok(InputView::Delivery(d));
    }
    if let Some(g) = b.gate_answer(O, view, id)? {
        return Ok(InputView::Gate(g));
    }
    if let Some(s) = b.sweep(O, view, id)? {
        let removed = projects::removed_name(b, view, &s.machine)?.is_some();
        return Ok(InputView::Sweep(s, removed));
    }
    Err(Error::Missing(Why::new("inputs.no_input", format!("input {id} is not here")).with("input", id)))
}

/// Whether `answer` is one the request takes: an option it offers, or a form's answer that
/// fits its recorded form (sidecar.md 5.5, a model's question): an object that answers each
/// question by its id and nothing else, each with one text, or more where the question takes
/// several (`multi`), each of them one of the question's choices unless another answer may be
/// typed.
fn fits(a: &Approval, answer: &Answer) -> Result<(), Error> {
    let not = |code: &'static str, why: String| Err(Error::Invalid(Why::new(code, why).with("approval", &a.id)));
    match (&a.offer, answer) {
        (Offer::Options(choices), Answer::Option(o)) => match choices.iter().any(|c| c.id == *o) {
            true => Ok(()),
            false => not("inputs.option_not_offered", format!("approval {}: {o:?} is not one of its options", a.id)),
        },
        (Offer::Form(form), Answer::Form(given)) => {
            let broken = || Error::Fault(Fault::new(FaultKind::Broken, format!("approval {}: its recorded form is not a list of questions", a.id)));
            let questions = form["questions"].as_array().ok_or_else(broken)?;
            let Some(given) = given.as_object() else { return not("inputs.answer_does_not_fit", format!("approval {}: the answer is not an object of answers", a.id)) };
            let mut answered = 0;
            for q in questions {
                let qid = q["id"].as_str().ok_or_else(broken)?;
                let Some(texts) = given.get(qid) else { return not("inputs.answer_does_not_fit", format!("approval {}: question {qid} is not answered", a.id)) };
                let texts: Option<Vec<&str>> = texts.as_array().and_then(|l| l.iter().map(Value::as_str).collect());
                let Some(texts) = texts.filter(|t| !t.is_empty()) else {
                    return not("inputs.answer_does_not_fit", format!("approval {}: question {qid}'s answer is not a list of texts", a.id));
                };
                if q["multi"] != Value::Bool(true) && texts.len() != 1 {
                    return not("inputs.answer_does_not_fit", format!("approval {}: question {qid} takes one answer, and {} came", a.id, texts.len()));
                }
                if q["other"] != Value::Bool(true) {
                    let labels: Vec<&str> = q["options"].as_array().ok_or_else(broken)?.iter().map(|o| o["label"].as_str().ok_or_else(broken)).collect::<Result<_, _>>()?;
                    if let Some(t) = texts.iter().find(|t| !labels.contains(t)) {
                        return not("inputs.answer_does_not_fit", format!("approval {}: {t:?} is not one of question {qid}'s choices", a.id));
                    }
                }
                answered += 1;
            }
            match answered == given.len() {
                true => Ok(()),
                false => not("inputs.answer_does_not_fit", format!("approval {}: the answer names a question the form does not ask", a.id)),
            }
        }
        (Offer::Options(_), Answer::Form(_)) => not("inputs.answer_does_not_fit", format!("approval {} offers options, and the answer is a form's", a.id)),
        (Offer::Form(_), Answer::Option(_)) => not("inputs.answer_does_not_fit", format!("approval {} asks a form, and the answer is an option", a.id)),
    }
}

/// A request with its answers, each with its delivery: R10's part (inputs.md 2.3).
#[derive(Debug)]
pub struct ApprovalView {
    pub approval: Approval,
    pub answers: Vec<(Answered, Delivery)>,
}

/// R10: request `id` with its answers and their deliveries, as the caller may read it.
pub fn show_approval<B: InputsStore + AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &ApprovalId) -> Result<ApprovalView, Error> {
    let p = c.principal(view)?;
    let approval = b.approval(O, view, id)?.ok_or_else(|| Error::Missing(Why::new("inputs.no_approval", format!("approval {id} is not here")).with("approval", id)))?;
    let agent = agents::agent(b, view, &approval.agent)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the agent of approval {id} is not here")))?;
    authorize(&p, Action::ReadApproval, &Target::agent(agents::reference(&agent)))?;
    Ok(with_answers(b, view, approval)?)
}

/// A request with its answers and their deliveries, without a caller: what `views` reads for
/// a caller it authorized (R10; "needs you" is the user's).
pub fn with_answers<B: InputsStore + DeliveryStore>(b: &B, view: &B::View<'_>, approval: Approval) -> Result<ApprovalView, Fault> {
    let answers = b
        .answers_of(O, view, &approval.id)?
        .into_iter()
        .map(|a| {
            let d = delivery::of_thing(b, view, &a.id)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("answer {} has no delivery", a.id)))?;
            Ok((a, d))
        })
        .collect::<Result<_, Fault>>()?;
    Ok(ApprovalView { approval, answers })
}

/// Every request pending, oldest first, without a caller: what `views` reads for the user it
/// authorized, and keeps those that wait for the user by their agents' and intents' rows
/// (page.md 7.2).
pub fn waiting<B: InputsStore>(b: &B, view: &B::View<'_>) -> Result<Vec<Waiting>, Fault> {
    b.waiting(O, view)
}

/// What an answer's delivery gives (delivery's `Things`): the answer its row holds. Its row is
/// written in the unit of its delivery, so a delivery of an answer has it.
pub fn answer_of<B: InputsStore>(b: &B, view: &B::View<'_>, thing: &ThingId) -> Result<Answer, Fault> {
    Ok(answered(b, view, thing)?.answer)
}

/// The card of the request an answer answers: where its failure notice is posted (delivery.md
/// section 9).
pub fn card_of<B: InputsStore>(b: &B, view: &B::View<'_>, thing: &ThingId) -> Result<MessageId, Fault> {
    let a = answered(b, view, thing)?;
    Ok(b.approval(O, view, &a.approval)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("answer {thing} answers approval {}, which is not here", a.approval)))?.card)
}

fn answered<B: InputsStore>(b: &B, view: &B::View<'_>, thing: &ThingId) -> Result<Answered, Fault> {
    b.answered(O, view, thing)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the answer delivery {thing} has no answer row")))
}

/// X16, in the caller's unit: `agent`'s requests of its starts up to `through` that are still
/// pending are `gone`. Called in the unit that moves the agent to a new start, in the one that
/// accounts for a start's close, and in the one that records that a manager or a teamlead ended
/// by itself.
pub fn gone<B: InputsStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, through: u32) -> Result<(), Fault> {
    for a in b.pending_of(O, B::view(unit), agent)?.into_iter().filter(|a| a.generation <= through) {
        b.settle(O, unit, &a.id, Settled::Gone)?;
    }
    Ok(())
}

/// A request still open at the sidecar, including one whose answer is on its way.
pub fn pending_of<B: InputsStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    Ok(!b.pending_of(O, view, agent)?.is_empty())
}

/// Does any open request still need the user's decision? W27 records the answer before
/// the harness can run the command. A failed answer leaves the user to answer again.
pub(crate) fn unanswered_of<B: InputsStore + DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    use delivery::State;
    for request in b.pending_of(O, view, agent)? {
        let answers = with_answers(b, view, request)?.answers;
        if !answers.iter().any(|(_, d)| matches!(d.state, State::Waiting | State::Begun | State::Effect)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Calls `f` after every committed change to `inputs`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: InputsStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}
