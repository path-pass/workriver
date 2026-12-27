//! What tasks hand in, as documents with a number and a version: each delivery and each answer the
//! user gave to a gate, numbered in its intent by the unit that writes its message.

use super::*;

/// A delivery, or an answer a gate accepted, has its number since the unit that wrote it.
fn unnumbered(message: &MessageId) -> Fault {
    Fault::new(FaultKind::Broken, format!("message {message} handed something in and has no number"))
}

/// The number of `message`, a delivery or an accepted answer, as an agent it is given to is told it.
pub(super) fn numbered<B: WorkStore>(b: &B, view: &B::View<'_>, message: &MessageId) -> Result<String, Fault> {
    let o = b.output(O, view, message)?.ok_or_else(|| unnumbered(message))?;
    Ok(format!("Output d{} v{}.", o.doc, o.version))
}

/// The most outputs one task is given: every read of the task names each.
const MOST_INPUTS: usize = 100;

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

/// What the gate `id` asks the user about: what it was given.
pub(super) fn asked<B: WorkStore>(b: &B, view: &B::View<'_>, id: &TaskId) -> Result<Vec<Given>, Fault> {
    Ok(given(b, view, std::slice::from_ref(id), false)?.remove(id).unwrap_or_default())
}

/// What the message of a gate's answer says: what was answered, by numbers and by the option's id,
/// never by a title or an option's words, which an agent wrote.
pub(super) fn answered(gate: &Task, asked: &[Given], verdict: &Verdict) -> String {
    let id = &gate.id;
    let which = asked.iter().filter_map(|g| g.output.as_ref()).map(|o| format!("d{} v{}", o.doc, o.version)).collect::<Vec<_>>().join(", ");
    let about = if which.is_empty() { String::new() } else { format!(", which asked about {which}") };
    let its = if which.is_empty() { format!("gate {id}") } else { format!("{which} in gate {id}") };
    let comma = if which.is_empty() { "" } else { "," };
    let done = verdict.result() == GateResult::Done;
    match verdict.picked() {
        Some(options::OTHER) => format!("The user answered gate {id}{about}{comma} with none of its options: Other (`other`), with a note saying what to do instead."),
        Some(option) => format!("The user answered gate {id}{about}{comma} with option `{option}`; its words: `workriver task show {id}`."),
        None if gate.subkind.as_deref() != Some(kinds::DECIDE) => format!("The user answered the gate{about}: {}.", if done { "done" } else { "problem" }),
        None if done => format!("The user confirmed {its}."),
        None => format!("The user did not confirm {its}."),
    }
}

/// What the teamlead is told with the answer `message` of the gate `id`: its number, and the
/// command that adds a task working from it and from what the gate asked about.
pub fn answered_with<B: WorkStore>(b: &B, view: &B::View<'_>, id: &TaskId, message: &MessageId) -> Result<String, Fault> {
    let intent = b.task(O, view, id)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {message} answers the gate {id}, which is not here")))?.intent;
    let asked = asked(b, view, id)?;
    let inputs: String = asked.iter().map(|g| &g.id).chain([message]).map(|o| format!(" --input {o}")).collect();
    Ok(format!(
        "{} Next, if you decide that work follows: `workriver task add {intent} --kind KIND --after {id}{inputs} --title OUTCOME --file JOB`. Nothing follows from the answer by itself.",
        numbered(b, view, message)?
    ))
}

/// Whether a gate that is not answered asks about something `agent` handed in: until it is, the
/// user may discuss it with the agent.
pub fn awaited<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    b.asked_about(O, view, agent)
}

impl<B: WorkStore> Work<'_, B> {
    /// T5: only what was handed in within the task's own intent is given to it, [`MOST_INPUTS`] at the most.
    pub(super) fn may_give(&self, view: &B::View<'_>, row: &Row, intent: &IntentId, outputs: &[MessageId]) -> Result<(), Error> {
        let different = outputs.iter().collect::<HashSet<_>>().len();
        if different > MOST_INPUTS {
            return Err(Error::Invalid(format!("{row}: a task is given at most {MOST_INPUTS} outputs, not {different}").into()));
        }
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
