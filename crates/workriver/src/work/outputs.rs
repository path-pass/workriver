//! What tasks hand in, as documents with a number and a version: each delivery and each answer the
//! user gave to a gate, numbered in its intent by the unit that writes its message.

use super::*;

/// A delivery, or an answer a gate accepted, has its number since the unit that wrote it.
pub(super) fn unnumbered(message: &MessageId) -> Fault {
    Fault::new(FaultKind::Broken, format!("message {message} handed something in and has no number"))
}

/// The number of `message`, a delivery or an accepted answer, as an agent it is given to is told it.
pub fn numbered<B: WorkStore>(b: &B, view: &B::View<'_>, message: &MessageId) -> Result<String, Fault> {
    let o = b.output(O, view, message)?.ok_or_else(|| unnumbered(message))?;
    Ok(format!("Output d{} v{}.", o.doc, o.version))
}

/// No row lets a blind worker read these: refused before anything is looked up, so that no
/// refusal tells what is there.
fn not_blind(p: &Principal<'_>, action: Action) -> Result<(), Error> {
    if p.blind().is_some() {
        authorize(p, action, &Target::none())?;
    }
    Ok(())
}

/// R26: an intent's outputs, or those of one of its tasks, by document, then version.
pub fn outputs<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId, task: Option<&TaskId>) -> Result<Vec<Output>, Error> {
    let p = c.principal(view)?;
    not_blind(&p, Action::ListOutputs)?;
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    authorize(&p, Action::ListOutputs, &Target::place(&i.project, channel(&i)))?;
    let Some(task) = task else { return Ok(b.outputs(O, view, intent)?) };
    if found("task", task, b.task(O, view, task)?)?.intent != *intent {
        return Err(Error::Invalid(format!("R26: task {task} is of another intent").into()));
    }
    Ok(b.outputs_of(O, view, std::slice::from_ref(task))?)
}

/// R27: the output `id` and the task it is of, for a reader of its message.
pub fn output<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &MessageId) -> Result<(Output, Task), Error> {
    let p = c.principal(view)?;
    not_blind(&p, Action::ShowOutput)?;
    let o = found("output", id, b.output(O, view, id)?)?;
    let task = found("task", &o.task, b.task(O, view, &o.task)?)?;
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    authorize(&p, Action::ShowOutput, &Target { message: Some(id.clone()), ..Target::place(&intent.project, thread(&intent, &task)) })?;
    Ok((o, task))
}
