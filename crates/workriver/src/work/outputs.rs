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

/// A version the teamlead gave a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub id: MessageId,
    pub used: Use,
    /// Which it is, and the newest version of its document when that is another; a blind worker
    /// is told neither.
    pub output: Option<Output>,
    pub newer: Option<Output>,
}

/// What each of `tasks` was given.
pub(super) fn given<B: WorkStore>(b: &B, view: &B::View<'_>, tasks: &[TaskId], blind: bool) -> Result<HashMap<TaskId, Vec<Given>>, Fault> {
    let mut out: HashMap<TaskId, Vec<Given>> = HashMap::new();
    let rows = b.given_to(O, view, tasks)?;
    if rows.is_empty() {
        return Ok(out);
    }
    let versions = if blind { Vec::new() } else { b.versions_of(O, view, &rows.iter().map(|(_, id, _)| id.clone()).collect::<Vec<_>>())? };
    for (task, id, used) in rows {
        let output = versions.iter().find(|o| o.id == id).cloned();
        if output.is_none() && !blind {
            return Err(unnumbered(&id));
        }
        let newer = output.as_ref().and_then(|o| versions.iter().rfind(|n| (&n.intent, n.doc) == (&o.intent, o.doc) && n.version > o.version)).cloned();
        out.entry(task).or_default().push(Given { id, used, output, newer });
    }
    for all in out.values_mut() {
        all.sort_by_key(|g| g.output.as_ref().map(|o| (o.doc, o.version)));
    }
    Ok(out)
}

impl<B: WorkStore> Work<'_, B> {
    /// T5: only what was handed in within the task's own intent is given to it.
    pub(super) fn may_give(&self, view: &B::View<'_>, row: &Row, intent: &IntentId, outputs: &[MessageId]) -> Result<(), Error> {
        for id in outputs {
            if found("output", id, self.b.output(O, view, id)?)?.intent != *intent {
                return Err(Error::Invalid(format!("{row}: output {id} is of another intent").into()));
            }
        }
        Ok(())
    }
}

/// R26: an intent's outputs, or those of one of its tasks, by document, then version.
pub fn outputs<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId, task: Option<&TaskId>) -> Result<Vec<Output>, Error> {
    let p = c.principal(view)?;
    if p.blind().is_some() {
        // Refused before anything is looked up: the refusal does not tell what is there.
        authorize(&p, Action::ListOutputs, &Target::none())?;
    }
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    authorize(&p, Action::ListOutputs, &Target::place(&i.project, channel(&i)))?;
    let Some(task) = task else { return Ok(b.outputs(O, view, intent)?) };
    if found("task", task, b.task(O, view, task)?)?.intent != *intent {
        return Err(Error::Invalid(format!("R26: task {task} is of another intent").into()));
    }
    Ok(b.outputs_of(O, view, std::slice::from_ref(task))?)
}

/// R27: the output `id` and the task it is of, for a reader of its message; for a blind worker,
/// one its task was given, once that is started. Any other is not there for it, whatever is.
pub fn output<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &MessageId) -> Result<(Output, Task), Error> {
    let p = c.principal(view)?;
    if let Some(blind) = p.blind() {
        let its = found("task", &blind.task, b.task(O, view, &blind.task)?)?;
        let intent = found("intent", &its.intent, b.intent(O, view, &its.intent)?)?;
        authorize(&p, Action::ShowOutput, &task_target(&intent, &its))?;
        let given = its.times.started.is_some() && b.given_to(O, view, std::slice::from_ref(&its.id))?.iter().any(|(_, given, _)| given == id);
        found("output", id, given.then_some(()))?;
    }
    let o = found("output", id, b.output(O, view, id)?)?;
    let task = found("task", &o.task, b.task(O, view, &o.task)?)?;
    if p.blind().is_some() {
        return Ok((o, task));
    }
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    authorize(&p, Action::ShowOutput, &Target { message: Some(id.clone()), ..Target::place(&intent.project, thread(&intent, &task)) })?;
    Ok((o, task))
}
