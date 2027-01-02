//! The inputs (page.md 21.3, the generator's row A2): the requests the agents' harnesses
//! asked, of every kind, pending and settled each way, with the user's answers; the user's
//! answers to gates, both results and the refusals; the user's stops, closes and sweeps.
//!
//! A kind of its own (`seeded::kind("inputs")`), after the to-dos: its ids, its time and its
//! words are its own, and it changes no row the kinds before it wrote. What it adds beside
//! its own tables are rows of tables that existed: the requests' cards (`record_kind`
//! `approval`), the notices of what did not get through (`delivery_failed`), the
//! deliveries of the answers and of the user's stops and closes, and the gates it makes to
//! answer, which it never leaves waiting (every gate the kinds before it made waits).
//!
//! Written through the owners' functions, as a sidecar's notices and the user's routes write
//! them: `inputs::raise`, `settle` and `gone` with `agents::card` (X19, X9, X16);
//! `inputs::answer_approval`, `answer_gate` and `sweep` as the user (W27, W26, W30), and
//! `inputs::swept` for a sweep's report; `agents::close_by_user` (W29); what the sidecar
//! states of a delivery by `Deliveries::stated`. **The user's stop** (W28) is `Agents::
//! stop_turn`'s, which needs the runtime the generator has none of: its delivery is
//! written by `delivery`'s own writer, as `stop_turn` writes it (`origin` `local`, the user
//! its sender).
//!
//! **Where.** The intents that need the user each get one request pending, on a worker, the
//! kinds in turn: with their waiting gates, they are what "needs you" lists. A sweep still
//! owed is of a machine other than the first, and so is what waits for an agent's machine
//! (a close, a stop, a gate's answer to its teamlead): `serve` runs the first machine's
//! service, which would act on them; it never acts on the made-up processes of a sweep.

use std::collections::HashSet;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use fastrand::Rng;
use serde_json::json;
use crate::store::Sqlite;
use workriver_unit::{Backend, seeded};

use super::{BEGIN, Gen, m};
use crate::agents::{self, Agent, AgentState, CloseOutcome, Entry, Found, Listed, ListedAs, Process, RoleScope};
use crate::delivery::{self, Answer, New, Order, Origin, Sender, State as DState, Statement};
use crate::ids::{AgentId, ApprovalId, LineId, TaskId, ThingId};
use crate::inputs::{self, Choice, Offer, Request, Settled};
use crate::work::{Intent, IntentState, Kind, NewTask, Phase, TaskState, Verdict};

/// The kinds of request (sidecar.md 5.5).
#[derive(Clone, Copy)]
enum Ask {
    Command,
    File,
    Permissions,
    Question,
    Denied,
}

/// The kinds, in turn.
const KINDS: [Ask; 5] = [Ask::Command, Ask::File, Ask::Permissions, Ask::Question, Ask::Denied];

/// A live intent as the inputs find it: its machine, its teamlead and its workers.
pub(super) struct Live {
    pub(super) intent: Intent,
    pub(super) x: usize,
    /// Its first line.
    pub(super) line: LineId,
    pub(super) lead: Agent,
    workers: Vec<Agent>,
    /// A gate of it waits for the user.
    needs: bool,
}

impl Gen {
    /// The inputs, on their own stream.
    pub(super) fn inputs(&mut self) -> anyhow::Result<()> {
        let seed = self.seed;
        seeded::kind("inputs", || self.inputs_on_their_stream(seed))
    }

    fn inputs_on_their_stream(&mut self, seed: u64) -> anyhow::Result<()> {
        let mut r = Rng::with_seed(seeded::of(seed, "inputs"));
        // After every intent began (the intents take the first 97 hundredths of the days), a
        // minute a step.
        let mut at = UNIX_EPOCH + Duration::from_secs(BEGIN) + Duration::from_secs_f64(self.p.days as f64 * 86_400.0 * 0.975);
        let mut tick = || {
            at += Duration::from_secs(60);
            seeded::set(at);
            at
        };
        let live = self.live_intents()?;
        let (done_first, done_other) = (self.closed_workers(0)?, self.closed_workers(self.machines.len() - 1)?);
        let mut used: HashSet<AgentId> = HashSet::new();
        let mut seq = 1000;

        // The requests that wait: one in each intent that needs the user, on its first worker.
        for (k, l) in live.iter().filter(|l| l.needs).enumerate() {
            let w = l.workers.first().ok_or_else(|| anyhow!("live intent {} has no worker", l.intent.id))?;
            tick();
            seq += 1;
            self.raise(l.x, w, request(KINDS[k % KINDS.len()], seq, w.turn, &mut r))?;
            used.insert(w.id.clone());
        }

        // The requests settled, each way, on the other live workers.
        let mut free = live.iter().flat_map(|l| l.workers.iter().map(move |w| (l.x, w))).filter(|(_, w)| !used.contains(&w.id)).cycle();
        let mut next = || free.next().map(|(x, w)| (x, w.clone())).ok_or_else(|| anyhow!("no live worker to raise a request on"));
        // Answered, each kind that takes an answer: the answer got through, then the request
        // was settled.
        let answers = [
            (Ask::Command, Answer::Option("accept".into())),
            (Ask::File, Answer::Option("accept_session".into())),
            (Ask::Permissions, Answer::Option("deny".into())),
            (Ask::Question, Answer::Form(json!({"q1": ["SQLite"]}))),
        ];
        for (kind, answer) in answers {
            let (x, w) = next()?;
            tick();
            seq += 1;
            let id = self.raise(x, &w, request(kind, seq, w.turn, &mut r))?;
            tick();
            let thing = m("approval answer", inputs::answer_approval(self.machines[0].b, &self.user, &id, answer))?;
            tick();
            self.stated(x, &w, &thing, DState::Effect, None)?;
            self.settle_request(x, &w, seq, Settled::Answered)?;
        }
        // A denial's request nobody answered, withdrawn at its minute; a command's withdrawn,
        // then the answer that came after it ended.
        let (x, w) = next()?;
        tick();
        seq += 1;
        self.raise(x, &w, request(Ask::Denied, seq, w.turn, &mut r))?;
        tick();
        self.settle_request(x, &w, seq, Settled::Withdrawn)?;
        let (x, w) = next()?;
        tick();
        seq += 1;
        let id = self.raise(x, &w, request(Ask::Command, seq, w.turn, &mut r))?;
        tick();
        self.settle_request(x, &w, seq, Settled::Withdrawn)?;
        let thing = m("approval answer", inputs::answer_approval(self.machines[0].b, &self.user, &id, Answer::Option("cancel".into())))?;
        tick();
        self.stated(x, &w, &thing, DState::NotDone, Some(delivery::reason::REQUEST_ENDED))?;
        // A file's request of a start that is over: gone at its close (X16).
        let gone = done_first.first().ok_or_else(|| anyhow!("no closed worker on the first machine"))?;
        tick();
        seq += 1;
        self.raise(0, gone, request(Ask::File, seq, gone.turn, &mut r))?;
        self.machines[0].b.write(|u| inputs::gone(self.machines[0].b, u, &gone.id, gone.generation))?;

        self.gates(&live, &mut tick)?;
        self.orders(&live, &mut tick)?;
        self.sweeps(&done_first, &done_other, &mut r, &mut tick)?;
        Ok(())
    }

    /// The live intents, project by project, with their agents.
    pub(super) fn live_intents(&self) -> anyhow::Result<Vec<Live>> {
        let a = &self.machines[0];
        let mut out = Vec::new();
        for (project, _, _) in &self.projects {
            let intents = a.b.read(|v| work_intents(a, v, &self.user, project, Phase::UnderWay))?;
            for intent in intents.into_iter().filter(|i| i.state == IntentState::Delegated) {
                let me = intent.machine.clone().ok_or_else(|| anyhow!("delegated intent {} names no machine", intent.id))?;
                let x = self.machines.iter().position(|mc| mc.me == me).ok_or_else(|| anyhow!("intent {}'s machine is none of the profile's", intent.id))?;
                let (agents, needs, line) = a.b.read(|v| -> anyhow::Result<_> {
                    let agents = m("agents", agents::list_agents(a.b, v, &self.user, project, Some(&intent.id), false))?;
                    let tasks = m("tasks", crate::work::tasks(a.b, v, &self.user, &intent.id))?;
                    let line = m("lines", crate::work::lines(a.b, v, &self.user, &intent.id))?.swap_remove(0).id;
                    Ok((agents, tasks.iter().any(|t| t.task.kind == Kind::Gate && t.task.state == TaskState::Waiting), line))
                })?;
                let lead = agents.iter().find(|g| matches!(g.scope, RoleScope::Teamlead(_))).cloned().ok_or_else(|| anyhow!("live intent {} has no teamlead", intent.id))?;
                let workers = agents.into_iter().filter(|g| matches!(g.scope, RoleScope::Worker(_))).collect();
                out.push(Live { intent, x, line, lead, workers, needs });
            }
        }
        Ok(out)
    }

    /// The closed workers of the done intents of machine `x`, in the order made.
    fn closed_workers(&self, x: usize) -> anyhow::Result<Vec<Agent>> {
        let a = &self.machines[0];
        let me = &self.machines[x].me;
        let mut out = Vec::new();
        for (project, _, _) in &self.projects {
            let intents = a.b.read(|v| work_intents(a, v, &self.user, project, Phase::Ended))?;
            for intent in intents.into_iter().filter(|i| i.state == IntentState::Done && i.machine.as_ref() == Some(me)) {
                let closed = a.b.read(|v| m("agents", agents::list_agents(a.b, v, &self.user, project, Some(&intent.id), true)))?;
                out.extend(closed.into_iter().filter(|g| matches!(g.scope, RoleScope::Worker(_)) && g.state == AgentState::Closed));
            }
        }
        Ok(out)
    }

    /// X19 for request `req` of `w`'s present start, with its card (X9), as the consumer
    /// applies the sidecar's `pending_added`. Returns the request's id.
    fn raise(&self, x: usize, w: &Agent, req: Request) -> anyhow::Result<ApprovalId> {
        let mx = &self.machines[x];
        // The card is posted with the new request's id: the one way its id comes out.
        let made = std::cell::RefCell::new(None);
        mx.b.write(|u| {
            inputs::raise(mx.b, u, &w.id, w.generation, req.clone(), |u, id, text| {
                made.replace(Some(id.clone()));
                agents::card(mx.b, mx.chat, u, &w.id, id, text)
            })
        })
        .map_err(|e| anyhow!("raise a request of {}: {e}", w.id))?;
        made.into_inner().ok_or_else(|| anyhow!("a request of {} was stated before", w.id))
    }

    /// X19 for a request settled, as the consumer applies the sidecar's `pending_settled`.
    fn settle_request(&self, x: usize, w: &Agent, req: u64, how: Settled) -> anyhow::Result<()> {
        let mx = &self.machines[x];
        Ok(mx.b.write(|u| inputs::settle(mx.b, u, &w.id, w.generation, req, how))?)
    }

    /// What `w`'s sidecar states of the delivery `thing`, under the id it was given it by.
    fn stated(&self, x: usize, w: &Agent, thing: &ThingId, state: DState, reason: Option<&str>) -> anyhow::Result<()> {
        let mx = &self.machines[x];
        let given = mx.b.read(|v| mx.deliveries.given_one(v, thing)).map_err(|e| anyhow!("{e}"))?.ok_or_else(|| anyhow!("delivery {thing} is not waiting"))?;
        let st = Statement { id: given.id, state, reason: reason.map(str::to_string), generation: Some(w.generation), turn: None };
        mx.b.write(|u| mx.deliveries.stated(u, &w.id, &st).map(drop)).map_err(|e| anyhow!("{e}"))
    }

    /// The user's answers to gates (W26): done and a problem, each on a gate made to wait and then
    /// answered; the pass answered again (`already_answered`); a gate still waiting for a
    /// task (`not_waiting`); a task that is no gate (`no_target`). The intents first that need
    /// nobody and are of a machine other than the first: what the answer tells the teamlead
    /// waits for its machine.
    fn gates(&self, live: &[Live], tick: &mut impl FnMut() -> SystemTime) -> anyhow::Result<()> {
        let mut order: Vec<&Live> = live.iter().collect();
        order.sort_by_key(|l| (l.needs, l.x == 0));
        let (one, two) = match order.as_slice() {
            [] => bail!("no live intent to answer a gate of"),
            [one] => (*one, *one),
            [one, two, ..] => (*one, *two),
        };
        let pass = self.gate_waits(one, Vec::new(), tick)?;
        let fail = self.gate_waits(two, Vec::new(), tick)?;
        let a = &self.machines[0];
        let tasks = a.b.read(|v| m("tasks", crate::work::tasks(a.b, v, &self.user, &one.intent.id)))?;
        let open = tasks.iter().find(|t| t.task.kind == Kind::Implement && matches!(t.task.state, TaskState::Todo | TaskState::Doing)).ok_or_else(|| anyhow!("live intent {} has no open task", one.intent.id))?;
        let early = self.gate_waits(one, vec![open.task.id.clone()], tick)?;
        let answers = [
            (&pass, Verdict::Done(None)),
            (&fail, Verdict::Problem("The check printed an error on the second device: the build is for the wrong architecture.".into())),
            (&pass, Verdict::Done(None)),
            (&early, Verdict::Done(None)),
            (&open.task.id, Verdict::Done(None)),
        ];
        for (task, verdict) in answers {
            tick();
            m("gate answer", inputs::answer_gate(a.b, &a.work(), &self.user, task, verdict, Ok(&[])))?;
        }
        Ok(())
    }

    /// The checks that failed, on their own stream, after the attachments: one on the first
    /// implementation delivered in each live intent, run again by its teamlead. Every check the
    /// kinds before made passed.
    pub(super) fn failed_checks(&mut self) -> anyhow::Result<()> {
        workriver_unit::seeded::kind("failed checks", || {
            workriver_unit::seeded::set(UNIX_EPOCH + Duration::from_secs(BEGIN) + Duration::from_secs_f64(self.p.days as f64 * 86_400.0 * 0.995));
            for l in self.live_intents()? {
                let mx = &self.machines[l.x];
                let tl = mx.caller(&agents::reference(&l.lead))?;
                let tasks = mx.b.read(|v| m("tasks", crate::work::tasks(mx.b, v, &tl, &l.intent.id)))?;
                if let Some(t) = tasks.iter().find(|t| t.task.kind == Kind::Implement && t.task.state == TaskState::Delivered) {
                    m("a failed check", mx.work().add_evidence(&tl, &t.task.id, "cargo clippy --workspace", "1 warning, denied", Some(crate::work::Outcome::Failed)))?;
                }
            }
            Ok(())
        })
    }

    /// A gate the teamlead of `l` adds after `after`, made to wait when nothing is before it.
    fn gate_waits(&self, l: &Live, after: Vec<TaskId>, tick: &mut impl FnMut() -> SystemTime) -> anyhow::Result<TaskId> {
        let mx = &self.machines[l.x];
        let tl = mx.caller(&agents::reference(&l.lead))?;
        tick();
        let waits = after.is_empty();
        let new = NewTask { kind: Kind::Gate, subkind: Some("test".into()), title: "Try it on the staging server".into(), text: "Open the staging page and say whether the new form saves.".into(), line: Some(l.line.clone()), blind: false, after, reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: None };
        let gate = m("gate add", mx.work().add_task(&tl, &l.intent.id, &new))?;
        if waits {
            super::ran("gate waits", mx.work().make_gates_wait(&mx.me))?;
            let state = mx.b.read(|v| m("gate", crate::work::show_task(mx.b, v, mx.others, &tl, &gate)))?.task.state;
            if state != TaskState::Waiting {
                bail!("gate {gate} of intent {} does not wait", l.intent.id);
            }
        }
        Ok(gate)
    }

    /// The user's stops and closes (W28, W29): a stop the sidecar could not read (an unread
    /// notice), then a retry after the turn ended (no notice); a stop of a worker's turn and a close
    /// of another, both waiting for their machine; a close of the first start of the worker on
    /// its second start whose first was never closed, over at once (delivery.md R8).
    fn orders(&self, live: &[Live], tick: &mut impl FnMut() -> SystemTime) -> anyhow::Result<()> {
        let mut used = HashSet::new();
        let mut pick = |want: &dyn Fn(usize, &Agent) -> bool, what: &str| -> anyhow::Result<(usize, Agent)> {
            let (x, w) = live.iter().flat_map(|l| l.workers.iter().map(move |w| (l.x, w))).find(|(x, w)| !used.contains(&w.id) && want(*x, w)).ok_or_else(|| anyhow!("no live worker {what}"))?;
            used.insert(w.id.clone());
            Ok((x, w.clone()))
        };
        let (xi, idle) = pick(&|_, w| w.state == AgentState::Idle && w.turn > 0, "idle")?;
        let (xw, working) = pick(&|x, _| x != 0, "on a machine other than the first")?;
        let (xc, closing) = pick(&|x, _| x != 0, "on a machine other than the first")?;
        tick();
        let stop = self.stop(xi, &idle)?;
        self.stated(xi, &idle, &stop, DState::NotDone, Some(delivery::reason::CANNOT_READ))?;
        tick();
        let again = self.stop(xi, &idle)?;
        self.stated(xi, &idle, &again, DState::NotDone, Some(delivery::reason::TURN_ENDED))?;
        tick();
        self.stop(xw, &working)?;
        tick();
        self.close(xc, &closing)?;
        let a = &self.machines[0];
        let (_, restarted) = pick(&|x, w| x == 0 && w.generation > 1 && w.closed_generation.is_none(), "on a later start without a close")?;
        tick();
        let ended = a.b.write(|u| agents::close_by_user(a.b, u, ThingId::new(), &restarted.id, restarted.generation - 1)).map_err(|e| anyhow!("close {}: {e}", restarted.id))?;
        if ended.state != DState::Effect {
            bail!("the user's close of {}'s start that is over is {:?}, not effect", restarted.id, ended.state);
        }
        Ok(())
    }

    /// The user's stop of `w`'s present turn, as `Agents::stop_turn` writes it.
    fn stop(&self, x: usize, w: &Agent) -> anyhow::Result<ThingId> {
        let mx = &self.machines[x];
        let new = New { order: Order::Stop { turn: w.turn }, thing: ThingId::new(), origin: Origin::Local, by: Sender::User, agent: w.id.clone(), generation: w.generation };
        Ok(mx.b.write(|u| mx.deliveries.write(u, &new)).map_err(|e| anyhow!("stop {}: {e}", w.id))?.thing)
    }

    /// The user's close of `w`'s present start (W29).
    fn close(&self, x: usize, w: &Agent) -> anyhow::Result<delivery::Delivery> {
        let mx = &self.machines[x];
        mx.b.write(|u| agents::close_by_user(mx.b, u, ThingId::new(), &w.id, w.generation)).map_err(|e| anyhow!("close {}: {e}", w.id))
    }

    /// The user's sweeps (W30) of what closed workers left: on the first machine, one whose
    /// processes all ended and one with a process that could not be checked again, both
    /// confirmed by their report; on the last machine, one still owed.
    fn sweeps(&self, first: &[Agent], last: &[Agent], r: &mut Rng, tick: &mut impl FnMut() -> SystemTime) -> anyhow::Result<()> {
        let n = self.machines.len() - 1;
        if n == 0 || first.is_empty() || last.is_empty() {
            bail!("a sweep owed needs a machine other than the first, and each a closed worker");
        }
        let at = |list: &[Agent], i: usize| list[i % list.len()].clone();
        let a = &self.machines[0];
        let sweeps = [
            (0, vec![at(first, 2), at(first, 3)], Some(vec![None, None])),
            (0, vec![at(first, 4), at(first, 5)], Some(vec![None, Some("its start time could not be read again")])),
            (n, vec![at(last, 0)], None),
        ];
        for (x, agents, report) in sweeps {
            let now = tick().duration_since(UNIX_EPOCH).map_err(|e| anyhow!("{e}"))?.as_secs();
            let listed: Vec<(Listed, String)> = agents.iter().map(|w| leftover(self.machines[x].name, w, r.u32(20_000..90_000), now - r.u64(3_600..86_400))).collect();
            let sweep = m("sweep", inputs::sweep(a.b, &self.user, &self.machines[x].me, listed.iter().map(|(l, _)| l.clone()).collect()))?;
            let Some(why) = report else { continue };
            tick();
            let mut out = CloseOutcome { ended: Vec::new(), alive: Vec::new(), unverifiable: Vec::new(), incomplete: Vec::new() };
            for ((l, marker), why) in listed.iter().zip(why) {
                let p = Process { pid: l.entry.pid, start: l.entry.start.to_string(), marker: marker.clone(), why: why.map(str::to_string) };
                match why {
                    None => out.ended.push(p),
                    Some(_) => out.unverifiable.push(p),
                }
            }
            a.b.write(|u| inputs::swept(a.b, u, &sweep.machine, &inputs::order(&sweep.id), &out))?;
        }
        Ok(())
    }
}

/// A process `w`'s start left on machine `machine`, as the list gives it, with its marker.
fn leftover(machine: &str, w: &Agent, pid: u32, start: u64) -> (Listed, String) {
    let marker = format!("{}={}/{}/seed", workriver_sidecar::launch::MARKER, w.id, w.generation);
    let entry = Entry { pid, start, boot: format!("boot-{machine}"), found: Found::Marker(marker.clone()), agent: w.id.clone(), sidecar: false, fence: Some(w.generation), command: "codex".into() };
    (Listed { machine: w.machine.clone().expect("worker has a machine"), entry, listed: ListedAs::Leftover }, marker)
}

/// The intents of `project` in `phase`, as the user reads them.
fn work_intents(a: &super::Mach, v: &<Sqlite as Backend>::View<'_>, user: &super::Calling, project: &crate::ids::ProjectId, phase: Phase) -> anyhow::Result<Vec<Intent>> {
    m("intents", crate::work::intents_of(a.b, v, user, project, Some(phase)))
}

/// A request of `kind` as a sidecar states it (sidecar.md 5.5): the options Codex offers for
/// it by workriver's ids, or a question's form.
fn request(kind: Ask, seq: u64, turn: u32, r: &mut Rng) -> Request {
    let options = |ids: &[&str]| Offer::Options(ids.iter().map(|id| Choice { id: (*id).into(), label: None }).collect());
    let dir = ["src/cache", "src/api", "tests", "docs"][r.usize(..4)];
    let (code, summary, why, why_kind, offer) = match kind {
        Ask::Command => ("command", format!("cargo test --manifest-path {dir}/Cargo.toml"), Some("The sandbox sends this command for approval.".to_string()), None, options(&["accept", "amend_exec_policy", "cancel"])),
        Ask::File => ("file", format!("Edit {dir}/mod.rs: 14 lines added, 3 removed"), None, None, options(&["accept", "accept_session", "decline", "cancel"])),
        Ask::Permissions => ("permissions", format!("Write to {dir} outside the workspace, and reach the network"), None, None, options(&["grant_turn", "grant_session", "deny"])),
        Ask::Question => (
            "question",
            "Which database should the cache use?".to_string(),
            None,
            None,
            Offer::Form(json!({"questions": [{"id": "q1", "header": "Database", "text": "Which database should the cache use?", "options": [{"label": "SQLite", "description": "One file beside the service."}, {"label": "Redis"}], "other": true}]})),
        ),
        Ask::Denied => ("denied", format!("rm -rf {dir}/target"), Some("The command deletes files outside what the task names.".to_string()), Some("auto_review".to_string()), options(&["approve_retry"])),
    };
    // Where a command runs, as Codex's command, permissions and review frames say it.
    let cwd = matches!(kind, Ask::Command | Ask::Permissions | Ask::Denied).then(|| "/work".to_string());
    Request { request: seq, turn, source: None, kind: code.into(), summary, cwd, why, why_kind, offer }
}
