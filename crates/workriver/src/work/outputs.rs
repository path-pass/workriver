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

/// The most outputs one task is given, and the most it hands in: every read of the task names each.
const MOST: usize = 100;

/// What a task handed in beside the text the teamlead was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handed {
    pub output: Output,
    /// Its beginning, when the message is here; `long`: there is more of it.
    pub text: Option<String>,
    pub long: bool,
}

/// What the teamlead is told of all that `task` handed in, sent with `message`, its first text: by
/// numbers and ids, never by a title, which an agent wrote.
pub(super) fn handed_in<B: WorkStore>(b: &B, view: &B::View<'_>, task: &TaskId, message: &MessageId) -> Result<String, Fault> {
    let all = b.outputs_of(O, view, std::slice::from_ref(task))?;
    let which = |o: &Output| match &o.base {
        Some(base) => format!("d{} v{} (based on d{} v{})", o.doc, o.version, o.doc, base.version),
        None => format!("d{} v{} (new document)", o.doc, o.version),
    };
    let first = all.iter().find(|o| o.id == *message).ok_or_else(|| unnumbered(message))?;
    let mut said = format!("Output {}.", which(first));
    let more: Vec<String> = all.iter().filter(|o| o.id != *message).map(|o| format!("{}: output {}", which(o), o.id)).collect();
    if !more.is_empty() {
        said += &format!(" Handed in with it: {}.", more.join("; "));
    }
    for g in given(b, view, std::slice::from_ref(task), false)?.remove(task).unwrap_or_default() {
        if let Some(o) = g.output.filter(|_| g.used == Use::Revise && all.iter().all(|o| o.base.as_ref().is_none_or(|b| b.id != g.id))) {
            said += &format!(" The task was to change d{} v{}; no new version of it was handed in.", o.doc, o.version);
        }
    }
    Ok(said)
}

/// T9: a delivery's texts each say something, and each is a new document or the one new version of
/// one that the teamlead named to change (`given`).
pub(super) fn may_hand_in(row: &Row, outputs: &[Written], given: &[(TaskId, MessageId, Use)]) -> Result<(), Error> {
    let refuse = |why: String| Err(Error::Invalid(format!("{row}: {why}").into()));
    if outputs.is_empty() || outputs.len() > MOST {
        return refuse(format!("a delivery hands in 1 to {MOST} texts, not {}", outputs.len()));
    }
    let mut changed = HashSet::new();
    for (n, o) in (1..).zip(outputs) {
        let its = |what: &str| if outputs.len() == 1 { what.to_string() } else { format!("{what} of output {n} of the list") };
        nonempty(&its("the delivery note"), &o.text)?;
        if let Some(title) = &o.title {
            nonempty(&its("the title"), title)?;
        }
        match &o.of {
            Some(of) if !given.iter().any(|(_, id, used)| id == of && *used == Use::Revise) => return refuse(format!("output {of} is not one the teamlead named for this task to change; without it the text is a new document")),
            Some(of) if !changed.insert(of) => return refuse(format!("output {of} has two new versions in the list; a delivery hands in one")),
            None if o.title.is_none() && outputs.len() > 1 => return refuse(format!("output {n} of the list is a new document and needs a title")),
            _ => {}
        }
    }
    Ok(())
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

/// What the gate `id` asks the user about: what it was given.
pub(super) fn asked<B: WorkStore>(b: &B, view: &B::View<'_>, id: &TaskId) -> Result<Vec<Given>, Fault> {
    Ok(given(b, view, std::slice::from_ref(id), false)?.remove(id).unwrap_or_default())
}

/// What the message of a gate's answer says: what was answered, by numbers and by the option's id,
/// never by a title or an option's words, which an agent wrote; then the user's note, which a merge
/// gate's answer names as such.
pub(super) fn answered(gate: &Task, asked: &[Given], verdict: &Verdict) -> String {
    let said = result(gate, asked, verdict);
    let whose = if is_merge(gate) { "The user's note:\n" } else { "" };
    verdict.note().map_or(said.clone(), |note| format!("{said}\n\n{whose}{note}"))
}

fn is_merge(gate: &Task) -> bool {
    gate.subkind.as_deref() == Some(kinds::MERGE)
}

fn result(gate: &Task, asked: &[Given], verdict: &Verdict) -> String {
    let id = &gate.id;
    let which = asked.iter().filter_map(|g| g.output.as_ref()).map(|o| format!("d{} v{}", o.doc, o.version)).collect::<Vec<_>>().join(", ");
    let about = if which.is_empty() { String::new() } else { format!(", which asked about {which}") };
    let its = if which.is_empty() { format!("gate {id}") } else { format!("{which} in gate {id}") };
    let comma = if which.is_empty() { "" } else { "," };
    let done = verdict.result() == GateResult::Done;
    if let (true, Some(commit)) = (is_merge(gate), &gate.reviewed_sha) {
        return format!("The user {} to merge {commit} on line {}, in gate {id}.", if done { "agreed" } else { "did not agree" }, gate.line);
    }
    match verdict.picked() {
        Some(options::OTHER) => format!("The user answered gate {id}{about}{comma} with none of its options: Other (`other`), with a note saying what to do instead."),
        Some(option) => format!("The user answered gate {id}{about}{comma} with option `{option}`; its words: `workriver task show {id}`."),
        None if gate.subkind.as_deref() != Some(kinds::DECIDE) => format!("The user answered the gate{about}: {}.", if done { "done" } else { "problem" }),
        None if done => format!("The user confirmed {its}."),
        None => format!("The user did not confirm {its}."),
    }
}

/// What is next after the user's yes to a merge, and after a no; and what is said of a line that was
/// dropped, for after either there is nothing to do: an earlier request for another commit goes on.
const AGREED: &str = "Next: close the line if it is open and request the merge (workriver guide merge). Merge that commit as it is, also when the target branch has moved. Take that in only on a conflict or where the repository demands it, and ask again then.";
const NOT_AGREED: &str = "Next: do what the note asks. Only if the merge is still wanted, ask with a new merge gate; no merge of this commit on this line can be requested before a yes.";
const DROPPED: &str = "The line is dropped: this commit will not be merged from it.";

/// What who is given the answer `message` of the gate `id` is told with it: its number, and what is
/// next. `to_agent`: the one whose task the gate was put before goes on; else the teamlead, with the
/// command that adds a task working from it and from what the gate asked about, or with what a yes or
/// a no to a merge lets it do.
pub fn answered_with<B: WorkStore>(b: &B, view: &B::View<'_>, id: &TaskId, message: &MessageId, to_agent: bool) -> Result<String, Fault> {
    let gate = b.task(O, view, id)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {message} answers the gate {id}, which is not here")))?;
    let number = numbered(b, view, message)?;
    if is_merge(&gate) {
        let line = b.line(O, view, &gate.line)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the gate {id} is on the line {}, which is not here", gate.line)))?;
        let next = match gate.result {
            _ if line.state == LineState::Dropped => DROPPED,
            Some(GateResult::Done) => AGREED,
            _ => NOT_AGREED,
        };
        return Ok(format!("{number} {next}"));
    }
    if let (Some(held), true) = (&gate.blocks, to_agent) {
        return Ok(format!("{number} The gate was put before task {held}. {} If you cannot, tell your teamlead why.", super::go_on(held)));
    }
    let intent = gate.intent;
    let held = gate.blocks.map(|t| format!(" The gate was put before task {t}, whose agent was not sent this answer: pass on what it needs.")).unwrap_or_default();
    let asked = asked(b, view, id)?;
    let inputs: String = asked.iter().map(|g| &g.id).chain([message]).map(|o| format!(" --input {o}")).collect();
    Ok(format!(
        "{number}{held} Next, if you decide that work follows: `workriver task add {intent} --kind KIND --after {id}{inputs} --title OUTCOME --file JOB`. Nothing follows from the answer by itself."
    ))
}

/// The user's answer (`message`) to `gate`, put before `task`, that its agent was not given, or not surely.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct NotGiven {
    pub message: String,
    pub gate: String,
    pub task: String,
}

impl std::fmt::Display for NotGiven {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "The user's answer to gate {}, put before task {}, may not have reached its agent: read it with `workriver output show {}` and see to what it asks.", self.gate, self.task, self.message)
    }
}

/// What the teamlead is told of the messages `sent` to an agent that it was not given, or not surely:
/// those that answer a gate put before its task.
pub fn not_given<B: WorkStore>(b: &B, view: &B::View<'_>, sent: &[MessageId]) -> Result<Vec<NotGiven>, Fault> {
    let mut said = Vec::new();
    for m in sent {
        let Some(o) = b.output(O, view, m)? else { continue };
        let gate = b.task(O, view, &o.task)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m} answers the gate {}, which is not here", o.task)))?;
        let Some(held) = gate.blocks else { continue };
        said.push(NotGiven { message: m.to_string(), gate: gate.id.to_string(), task: held.to_string() });
    }
    Ok(said)
}

/// Whether a gate that is not answered asks about something `agent` handed in: until it is, the
/// user may discuss it with the agent.
pub fn awaited<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    b.asked_about(O, view, agent)
}

impl<B: WorkStore> Work<'_, B> {
    /// T5: gives `task` what it works from and what it is to change, each in place of all it had of
    /// that, or as it was with none: only what was handed in within its own intent, [`MOST`] at the
    /// most; to change, one version of a document, and nothing the user answered.
    pub(super) fn give(&self, unit: &mut B::Unit<'_>, row: &Row, task: &Task, inputs: Option<&[MessageId]>, revises: Option<&[MessageId]>) -> Result<(), Error> {
        if inputs.is_none() && revises.is_none() {
            return Ok(());
        }
        let refuse = |why: String| Err(Error::Invalid(format!("{row}: {why}").into()));
        let view = B::view(unit);
        let had = self.b.given_to(O, view, std::slice::from_ref(&task.id))?;
        let of = |used: Use| had.iter().filter(|(.., u)| *u == used).map(|(_, id, _)| id.clone()).collect::<Vec<_>>();
        let inputs = inputs.map_or_else(|| of(Use::Input), <[_]>::to_vec);
        let revises = revises.map_or_else(|| of(Use::Revise), <[_]>::to_vec);
        let different: BTreeSet<&MessageId> = inputs.iter().chain(&revises).collect();
        if different.len() > MOST {
            return refuse(format!("a task is given at most {MOST} outputs, not {}", different.len()));
        }
        if task.kind == Kind::Gate && !revises.is_empty() {
            return refuse("a gate changes no document: name what it asks about with --input".into());
        }
        let mut docs = HashSet::new();
        for id in different {
            let o = found("output", id, self.b.output(O, view, id)?)?;
            if o.intent != task.intent {
                return refuse(format!("output {id} is of another intent"));
            }
            if !revises.contains(id) {
                continue;
            }
            if o.gate {
                return refuse(format!("output {id} is the user's answer, which has no new version"));
            }
            if of(Use::Review).contains(id) {
                return refuse(format!("output {id} is what the task reviews; another task changes it"));
            }
            if !docs.insert(o.doc) {
                return refuse(format!("two versions of d{} are named to change; name the one to start from", o.doc));
            }
        }
        self.b.give(O, unit, &task.id, Use::Revise, &revises)?;
        Ok(self.b.give(O, unit, &task.id, Use::Input, &inputs)?)
    }

    /// Posts and numbers each text of `d`, in its order; answers the message the teamlead is sent.
    pub(super) fn hand_in(&self, unit: &mut B::Unit<'_>, by: &Poster, place: &Place, task: &Task, d: &Delivery, files: &DeliveryFiles) -> Result<MessageId, Error>
    where
        B: FilesStore,
    {
        let mut first = None;
        for (n, o) in d.outputs.iter().enumerate() {
            let base = o.of.as_ref().map(|of| found("output", of, self.b.output(O, B::view(unit), of)?)).transpose()?;
            let title = o.title.as_ref().or(base.as_ref().map(|b| &b.title)).unwrap_or(&task.title);
            let message = if first.is_none() { self.posts.delivered(unit, by, place, &task.id, &o.text)? } else { self.posts.delivered_too(unit, by, place, &task.id, &o.text)? };
            self.b.insert_output(O, unit, &message, task, title, base.as_ref())?;
            if let Some(its) = files.outputs.get(n) {
                files::attach(self.b, unit, &Owner::Message(message.clone()), its)?;
            }
            first.get_or_insert(message);
        }
        first.ok_or_else(|| broken(format!("the delivery of task {} hands in nothing", task.id)))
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
