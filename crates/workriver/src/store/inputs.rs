//! The SQLite adapter of `inputs`' port, in the store (code.md 4.1 rule 2): what of `inputs`
//! names SQL, a table or a column. It creates and registers `approval`, `approval_answer`, `gate_answer`
//! and `sweep` (inputs.md section 2). A gate answer and a sweep carry their receipt in their
//! own columns (inputs.md 1.1); an answer's order number, start and request are its
//! delivery's, and no row but a sweep names a machine.

use serde_json::{Value, json};
use rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use crate::store::chat::Card;
use crate::store::{NOW, Sqlite, json as list, Table, Unit, View, broken, fault, id, one};
use workriver_unit::{Fault, FaultKind};

use crate::inputs::question::{self, State};
use crate::inputs::store::{Answered, Approval, ApprovalState, Choice, GateAnswer, Offer, Own, Port, Settled, Sweep, Waiting};
use crate::access::AgentRef;
use crate::agents::{CloseOutcome, Listed};
use crate::work::{GateRefusal, GateResult, Verdict};
use crate::delivery::Answer;
use crate::ids::{AgentId, ApprovalId, InputId, IntentId, MachineId, MessageId, ProjectId, TaskId, ThingId};

const APPROVAL: Table = Table {
    name: "approval",
    columns: &[
        "id", "created_at", "updated_at", "agent_id", "generation", "request", "turn", "source", "kind", "summary", "why", "why_kind", "shape", "offer", "state",
        "settled_how", "card", "cwd",
    ],
    key: &["id"],
};
const APPROVAL_ANSWER: Table = Table { name: "approval_answer", columns: &["id", "created_at", "updated_at", "approval_id", "option", "answer"], key: &["id"] };
const GATE_ANSWER: Table = Table { name: "gate_answer", columns: &["id", "created_at", "updated_at", "task_id", "no", "result", "option", "text", "progress", "reason", "message_id"], key: &["id"] };
const SWEEP: Table = Table { name: "sweep", columns: &["id", "created_at", "updated_at", "machine_id", "no", "processes", "progress", "result"], key: &["id"] };

const QUESTION: Table = Table { name: "question", columns: &["id", "created_at", "updated_at", "agent_id", "project_id", "intent_id", "state", "opening", "answer"], key: &["id"] };

/// The tables `inputs` registers at schema version 1.
pub const V1: &[Table] = &[APPROVAL, APPROVAL_ANSWER, GATE_ANSWER, SWEEP];
/// Those of today, since schema version 5: what its notice is of.
pub const TABLES: &[Table] = &[APPROVAL, APPROVAL_ANSWER, GATE_ANSWER, SWEEP, QUESTION];

/// Schema version 1 of `inputs`' tables. `offer` is a request's options or its form, as JSON,
/// by `shape`; a sweep's `processes` and `result` are JSON lists. A gate answer's `no` is its
/// written number among its task's, a sweep's among its machine's: given in the unit that
/// writes the row, one above the highest, so it is the order written (data.md 3: no order is
/// taken from ids).
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE approval(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            agent_id TEXT NOT NULL, generation INTEGER NOT NULL, request INTEGER NOT NULL, turn INTEGER NOT NULL,
            source TEXT, kind TEXT NOT NULL, summary TEXT NOT NULL, why TEXT, why_kind TEXT,
            shape TEXT NOT NULL, offer TEXT NOT NULL, state TEXT NOT NULL, settled_how TEXT, card TEXT NOT NULL, cwd TEXT);
         CREATE UNIQUE INDEX approval_request ON approval(agent_id, generation, request);
         CREATE INDEX approval_pending ON approval(agent_id, id) WHERE state = 'pending';
         CREATE TABLE approval_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            approval_id TEXT NOT NULL, option TEXT, answer TEXT);
         CREATE INDEX approval_answer_of ON approval_answer(approval_id, id);
         CREATE TABLE gate_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            task_id TEXT NOT NULL, no INTEGER NOT NULL, result TEXT NOT NULL, option TEXT, text TEXT, progress TEXT NOT NULL, reason TEXT, message_id TEXT);
         CREATE UNIQUE INDEX gate_answer_task ON gate_answer(task_id, no);
         CREATE TABLE sweep(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            machine_id TEXT NOT NULL, no INTEGER NOT NULL, processes TEXT NOT NULL, progress TEXT NOT NULL, result TEXT);
         CREATE UNIQUE INDEX sweep_machine ON sweep(machine_id, no);
         CREATE INDEX sweep_owed ON sweep(machine_id, no) WHERE progress = 'accepted';",
    )
}

/// Schema version 5 adds `question`: the state of each question's card, whose id it has. `answer`
/// is the message of the user that answers it at this `opening`, and only an answered one has it.
/// `cards` are those asked before, each with whether its answer came to nothing: that opens it again.
pub fn v5(conn: &Connection, cards: &[(Card, bool)]) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE question(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            agent_id TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT,
            state TEXT NOT NULL CHECK (state IN ('open', 'answered', 'settled')),
            opening INTEGER NOT NULL DEFAULT 1, answer TEXT,
            CHECK ((state = 'answered') = (answer IS NOT NULL)));
         CREATE INDEX question_open ON question(agent_id, id) WHERE state = 'open';
         CREATE INDEX question_answer ON question(answer) WHERE answer IS NOT NULL;",
    )?;
    let mut insert = conn.prepare("INSERT INTO question VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
    for (c, nothing) in cards {
        let answer = c.answer.as_ref().filter(|_| !nothing);
        insert.execute(params![c.id, c.at, c.agent, c.project, c.intent, if answer.is_some() { "answered" } else { "open" }, if *nothing { 2 } else { 1 }, answer])?;
    }
    Ok(())
}

fn settled(s: Settled) -> &'static str {
    match s {
        Settled::Answered => "answered",
        Settled::Withdrawn => "withdrawn",
        Settled::Gone => "gone",
    }
}

// --- approval ---

const APPROVAL_COLUMNS: &str = "id, agent_id, generation, request, turn, source, kind, summary, why, why_kind, shape, offer, state, settled_how, card, cwd";

/// An approval's columns as read, before they are checked.
type ApprovalRow = (String, String, u32, i64, u32, Option<String>, String, String, Option<String>, Option<String>, String, String, String, Option<String>, String, Option<String>);

fn approval_row(r: &Row<'_>) -> SqlResult<ApprovalRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?, r.get(15)?))
}

fn approval((i, agent, generation, request, turn, source, kind, summary, why, why_kind, shape, offer, state, how, card, cwd): ApprovalRow) -> Result<Approval, Fault> {
    const T: &str = "approval";
    let offer: Value = serde_json::from_str(&offer).map_err(|_| broken(T, "an offer that is not JSON"))?;
    let offer = match shape.as_str() {
        "options" => Offer::Options(
            offer
                .as_array()
                .ok_or_else(|| broken(T, "options that are not a list"))?
                .iter()
                .map(|c| {
                    let id = c["id"].as_str().ok_or_else(|| broken(T, "an option with no id"))?.to_string();
                    let label = c.get("label").map(|l| l.as_str().map(str::to_string).ok_or_else(|| broken(T, "a label that is not text"))).transpose()?;
                    Ok(Choice { id, label })
                })
                .collect::<Result<_, Fault>>()?,
        ),
        "form" => Offer::Form(offer),
        _ => return Err(broken(T, "a shape")),
    };
    let state = match (state.as_str(), how.as_deref()) {
        ("pending", None) => ApprovalState::Pending,
        ("settled", Some("answered")) => ApprovalState::Settled(Settled::Answered),
        ("settled", Some("withdrawn")) => ApprovalState::Settled(Settled::Withdrawn),
        ("settled", Some("gone")) => ApprovalState::Settled(Settled::Gone),
        _ => return Err(broken(T, "a state")),
    };
    Ok(Approval {
        id: id(T, &i, ApprovalId::parse)?,
        agent: id(T, &agent, AgentId::parse)?,
        generation,
        request: u64::try_from(request).map_err(|_| broken(T, "a negative request"))?,
        turn,
        source,
        kind,
        summary,
        cwd,
        why,
        why_kind,
        offer,
        state,
        card: id(T, &card, MessageId::parse)?,
    })
}

fn offer_columns(o: &Offer) -> (&'static str, String) {
    match o {
        Offer::Options(cs) => (
            "options",
            Value::Array(cs.iter().map(|c| match &c.label {
                Some(l) => json!({"id": c.id, "label": l}),
                None => json!({"id": c.id}),
            }).collect()).to_string(),
        ),
        Offer::Form(f) => ("form", f.to_string()),
    }
}

// --- question ---

const QUESTION_COLUMNS: &str = "id, agent_id, project_id, intent_id, state, opening, answer";

fn questions(view: &View<'_>, sql: &str, args: impl rusqlite::Params) -> Result<Vec<question::Row>, Fault> {
    const T: &str = "question";
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map(args, |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get(5)?, r.get::<_, Option<String>>(6)?)))
        .map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(|(card, agent, project, intent, state, opening, answer)| {
        let state = match (state.as_str(), answer) {
            ("open", None) => State::Open,
            ("settled", None) => State::Settled,
            ("answered", Some(m)) => State::Answered(id(T, &m, MessageId::parse)?),
            _ => return Err(broken(T, "a state")),
        };
        Ok(question::Row {
            card: id(T, &card, MessageId::parse)?,
            agent: id(T, &agent, AgentId::parse)?,
            project: id(T, &project, ProjectId::parse)?,
            intent: intent.map(|i| id(T, &i, IntentId::parse)).transpose()?,
            state,
            opening,
        })
    }).collect()
}

// --- approval_answer ---

/// An answer's columns as read: id, request, option, answer.
type AnswerRow = (String, String, Option<String>, Option<String>);

fn answer_row(r: &Row<'_>) -> SqlResult<AnswerRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
}

fn answered((i, approval, option, answer): AnswerRow) -> Result<Answered, Fault> {
    const T: &str = "approval_answer";
    let answer = match (option, answer) {
        (Some(o), None) => Answer::Option(o),
        (None, Some(a)) => Answer::Form(serde_json::from_str(&a).map_err(|_| broken(T, "an answer that is not JSON"))?),
        _ => return Err(broken(T, "an option and an answer, or neither")),
    };
    Ok(Answered { id: id(T, &i, ThingId::parse)?, approval: id(T, &approval, ApprovalId::parse)?, answer })
}

// --- gate_answer ---

const GATE_ANSWER_COLUMNS: &str = "id, task_id, result, text, progress, reason, message_id, created_at, option";

/// A gate answer's columns as read, in [`GATE_ANSWER_COLUMNS`]' order.
type GateRow = (String, String, String, Option<String>, String, Option<String>, Option<String>, String, Option<String>);

fn gate_row(r: &Row<'_>) -> SqlResult<GateRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?))
}

fn gate_answer((i, task, result, text, progress, reason, message, at, option): GateRow) -> Result<GateAnswer, Fault> {
    const T: &str = "gate_answer";
    let verdict = match (result.as_str(), text, option) {
        ("done", note, None) => Verdict::Done(note),
        ("problem", Some(t), None) => Verdict::Problem(t),
        ("answered", note, Some(option)) => Verdict::Answered { option, note },
        _ => return Err(broken(T, "a result, an option and a text that do not go together")),
    };
    let receipt = match (progress.as_str(), reason, message) {
        ("confirmed", None, Some(m)) => Ok(id(T, &m, MessageId::parse)?),
        ("not_accepted", Some(r), None) => Err(GateRefusal::ALL.into_iter().find(|x| x.code() == r).ok_or_else(|| broken(T, "an unknown reason"))?),
        _ => return Err(broken(T, "a progress, a reason and a message that do not go together")),
    };
    Ok(GateAnswer { id: id(T, &i, InputId::parse)?, task: id(T, &task, TaskId::parse)?, verdict, receipt, at })
}

fn gate_answer_by_id() -> String {
    format!("SELECT {GATE_ANSWER_COLUMNS} FROM gate_answer WHERE id = ?1")
}

// --- sweep ---

type SweepRow = (String, String, String, String, Option<String>);

fn sweep_row(r: &Row<'_>) -> SqlResult<SweepRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

fn sweep((i, machine, processes, progress, result): SweepRow) -> Result<Sweep, Fault> {
    const T: &str = "sweep";
    let list: Vec<Value> = serde_json::from_str(&processes).map_err(|_| broken(T, "processes that are not a JSON list"))?;
    if list.is_empty() {
        return Err(broken(T, "no process"));
    }
    let processes = list.into_iter().map(Listed::of_value).collect::<Result<Vec<_>, _>>().map_err(|_| broken(T, "an entry not in its form"))?;
    let report = match (progress.as_str(), result) {
        ("accepted", None) => None,
        ("confirmed", Some(r)) => Some(CloseOutcome::of_json(&r).ok_or_else(|| broken(T, "a report not in its form"))?),
        _ => return Err(broken(T, "a progress and a result that do not go together")),
    };
    Ok(Sweep { id: id(T, &i, InputId::parse)?, machine: id(T, &machine, MachineId::parse)?, processes, report })
}

const SWEEP_BY_ID: &str = "SELECT id, machine_id, processes, progress, result FROM sweep WHERE id = ?1";
const OWED: &str = "SELECT id, machine_id, processes, progress, result FROM sweep INDEXED BY sweep_owed WHERE machine_id = ?1 AND progress = 'accepted' ORDER BY no";

fn gate_answers_of() -> String {
    format!("SELECT {GATE_ANSWER_COLUMNS} FROM gate_answer WHERE task_id = ?1 ORDER BY no")
}

const PENDING_OF: &str = "SELECT id, agent_id, generation, request, turn, source, kind, summary, why, why_kind, shape, offer, state, settled_how, card, cwd
                            FROM approval WHERE agent_id = ?1 AND state = 'pending' ORDER BY id";
const ANSWERS_OF: &str = "SELECT id, approval_id, option, answer FROM approval_answer WHERE approval_id = ?1 ORDER BY id";
/// Every request pending, from the partial index that holds them alone, oldest first, and the ids of its answers.
const WAITING: &str = "SELECT id, agent_id, generation, request, turn, source, kind, summary, why, why_kind, shape, offer, state, settled_how, card, cwd, created_at,
                              (SELECT group_concat(a.id) FROM approval_answer a WHERE a.approval_id = approval.id)
                       FROM approval INDEXED BY approval_pending WHERE state = 'pending' ORDER BY created_at, id";

impl Port for Sqlite {
    fn insert_approval(&self, _: Own, unit: &mut Unit<'_>, a: &Approval) -> Result<(), Fault> {
        let (shape, offer) = offer_columns(&a.offer);
        let (state, how) = match a.state {
            ApprovalState::Pending => ("pending", None),
            ApprovalState::Settled(s) => ("settled", Some(settled(s))),
        };
        let request = i64::try_from(a.request).map_err(|_| Fault::new(FaultKind::Broken, format!("request {} of agent {} is past what a row holds", a.request, a.agent)))?;
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO approval({APPROVAL_COLUMNS}, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, {NOW}, {NOW})"
                ),
                params![
                    a.id.as_str(),
                    a.agent.as_str(),
                    a.generation,
                    request,
                    a.turn,
                    a.source,
                    a.kind,
                    a.summary,
                    a.why,
                    a.why_kind,
                    shape,
                    offer,
                    state,
                    how,
                    a.card.as_str(),
                    a.cwd
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn approval_of(&self, _: Own, view: &View<'_>, agent: &AgentId, generation: u32, request: u64) -> Result<Option<Approval>, Fault> {
        let Ok(request) = i64::try_from(request) else { return Ok(None) };
        view.conn()
            .query_row(
                &format!("SELECT {APPROVAL_COLUMNS} FROM approval WHERE agent_id = ?1 AND generation = ?2 AND request = ?3"),
                params![agent.as_str(), generation, request],
                approval_row,
            )
            .optional()
            .map_err(fault)?
            .map(approval)
            .transpose()
    }

    fn approval(&self, _: Own, view: &View<'_>, id: &ApprovalId) -> Result<Option<Approval>, Fault> {
        view.conn()
            .query_row(&format!("SELECT {APPROVAL_COLUMNS} FROM approval WHERE id = ?1"), params![id.as_str()], approval_row)
            .optional()
            .map_err(fault)?
            .map(approval)
            .transpose()
    }

    fn insert_answer(&self, _: Own, unit: &mut Unit<'_>, a: &Answered) -> Result<(), Fault> {
        let (option, answer) = match &a.answer {
            Answer::Option(o) => (Some(o.as_str()), None),
            Answer::Form(v) => (None, Some(v.to_string())),
        };
        unit.conn()
            .execute(
                &format!("INSERT INTO approval_answer(id, approval_id, option, answer, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, {NOW}, {NOW})"),
                params![a.id.as_str(), a.approval.as_str(), option, answer],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn answered(&self, _: Own, view: &View<'_>, thing: &ThingId) -> Result<Option<Answered>, Fault> {
        view.conn()
            .query_row("SELECT id, approval_id, option, answer FROM approval_answer WHERE id = ?1", params![thing.as_str()], answer_row)
            .optional()
            .map_err(fault)?
            .map(answered)
            .transpose()
    }

    fn answers_of(&self, _: Own, view: &View<'_>, approval: &ApprovalId) -> Result<Vec<Answered>, Fault> {
        let mut st = view.conn().prepare_cached(ANSWERS_OF).map_err(fault)?;
        let rows = st.query_map(params![approval.as_str()], answer_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(answered).collect()
    }

    fn insert_gate_answer(&self, _: Own, unit: &mut Unit<'_>, id: InputId, task: TaskId, verdict: Verdict, receipt: Result<MessageId, GateRefusal>) -> Result<GateAnswer, Fault> {
        let result = match verdict.result() {
            GateResult::Done => "done",
            GateResult::Problem => "problem",
            GateResult::Answered => "answered",
        };
        let (progress, reason, message) = match &receipt {
            Ok(m) => ("confirmed", None, Some(m.as_str())),
            Err(r) => ("not_accepted", Some(r.code()), None),
        };
        let at = unit
            .conn()
            .query_row(
                &format!(
                    "INSERT INTO gate_answer(id, task_id, no, result, text, progress, reason, message_id, option, created_at, updated_at)
                     VALUES (?1, ?2, (SELECT COALESCE(MAX(no), 0) + 1 FROM gate_answer WHERE task_id = ?2), ?3, ?4, ?5, ?6, ?7, ?8, {NOW}, {NOW}) RETURNING created_at"
                ),
                params![id.as_str(), task.as_str(), result, verdict.note(), progress, reason, message, verdict.picked()],
                |r| r.get(0),
            )
            .map_err(fault)?;
        Ok(GateAnswer { id, task, verdict, receipt, at })
    }

    fn gate_answers_of(&self, _: Own, view: &View<'_>, task: &TaskId) -> Result<Vec<GateAnswer>, Fault> {
        let mut st = view.conn().prepare_cached(&gate_answers_of()).map_err(fault)?;
        let rows = st.query_map(params![task.as_str()], gate_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(gate_answer).collect()
    }

    fn gate_answer(&self, _: Own, view: &View<'_>, id: &InputId) -> Result<Option<GateAnswer>, Fault> {
        let row = view.conn().prepare_cached(&gate_answer_by_id()).map_err(fault)?.query_row(params![id.as_str()], gate_row).optional().map_err(fault)?;
        row.map(gate_answer).transpose()
    }

    fn insert_sweep(&self, _: Own, unit: &mut Unit<'_>, s: &Sweep) -> Result<(), Fault> {
        let processes = Value::Array(s.processes.iter().map(Listed::value).collect()).to_string();
        let (progress, result) = match &s.report {
            None => ("accepted", None),
            Some(r) => ("confirmed", Some(r.json())),
        };
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO sweep(id, machine_id, no, processes, progress, result, created_at, updated_at)
                     VALUES (?1, ?2, (SELECT COALESCE(MAX(no), 0) + 1 FROM sweep WHERE machine_id = ?2), ?3, ?4, ?5, {NOW}, {NOW})"
                ),
                params![s.id.as_str(), s.machine.as_str(), processes, progress, result],
            )
            .map_err(fault)
            .and_then(|n| one(n, "sweep"))
    }

    fn sweep(&self, _: Own, view: &View<'_>, id: &InputId) -> Result<Option<Sweep>, Fault> {
        let row = view.conn().prepare_cached(SWEEP_BY_ID).map_err(fault)?.query_row(params![id.as_str()], sweep_row).optional().map_err(fault)?;
        row.map(sweep).transpose()
    }

    fn owed(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<Sweep>, Fault> {
        let mut st = view.conn().prepare_cached(OWED).map_err(fault)?;
        let rows = st.query_map(params![machine.as_str()], sweep_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(sweep).collect()
    }

    fn confirm(&self, _: Own, unit: &mut Unit<'_>, id: &InputId, report: &CloseOutcome) -> Result<bool, Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE sweep SET progress = 'confirmed', result = ?2, updated_at = {NOW} WHERE id = ?1 AND progress = 'accepted'"),
                params![id.as_str(), report.json()],
            )
            .map_err(fault)?;
        Ok(n == 1)
    }

    fn settle(&self, _: Own, unit: &mut Unit<'_>, id: &ApprovalId, how: Settled) -> Result<bool, Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE approval SET state = 'settled', settled_how = ?2, updated_at = {NOW} WHERE id = ?1 AND state = 'pending'"),
                params![id.as_str(), settled(how)],
            )
            .map_err(fault)?;
        match n {
            0 => Ok(false),
            n => one(n, "approval").map(|()| true),
        }
    }

    fn pending_of(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Vec<Approval>, Fault> {
        let mut st = view.conn().prepare_cached(PENDING_OF).map_err(fault)?;
        let rows = st.query_map(params![agent.as_str()], approval_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(approval).collect()
    }

    fn waiting(&self, _: Own, view: &View<'_>) -> Result<Vec<Waiting>, Fault> {
        let mut st = view.conn().prepare_cached(WAITING).map_err(fault)?;
        let rows = st.query_map([], |r| Ok((approval_row(r)?, r.get::<_, String>(16)?, r.get::<_, Option<String>>(17)?))).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(|(a, since, answers)| Ok(Waiting { approval: approval(a)?, since, answers: answers.iter().flat_map(|ids| ids.split(',')).map(|i| id("approval_answer", i, ThingId::parse)).collect::<Result<_, _>>()? })).collect()
    }

    fn insert_question(&self, _: Own, unit: &mut Unit<'_>, card: &MessageId, agent: &AgentRef, intent: Option<&IntentId>) -> Result<(), Fault> {
        unit.conn().prepare_cached(&format!("INSERT INTO question(id, created_at, updated_at, agent_id, project_id, intent_id, state) VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, 'open')")).map_err(fault)?
            .execute(params![card.as_str(), agent.id.as_str(), agent.project.as_str(), intent.map(|i| i.as_str())]).map(drop).map_err(fault)
    }

    fn questions_in(&self, _: Own, view: &View<'_>, cards: &[MessageId]) -> Result<Vec<question::Row>, Fault> {
        questions(view, &format!("SELECT {QUESTION_COLUMNS} FROM question WHERE id IN (SELECT value FROM json_each(?1))"), [list(cards)])
    }

    fn open_questions(&self, _: Own, view: &View<'_>, agent: Option<&AgentId>) -> Result<Vec<question::Row>, Fault> {
        match agent {
            Some(a) => questions(view, &format!("SELECT {QUESTION_COLUMNS} FROM question WHERE state = 'open' AND agent_id = ?1 ORDER BY created_at, rowid"), [a.as_str()]),
            None => questions(view, &format!("SELECT {QUESTION_COLUMNS} FROM question WHERE state = 'open' ORDER BY created_at, rowid"), []),
        }
    }

    fn answer_question(&self, _: Own, unit: &mut Unit<'_>, card: &MessageId, message: &MessageId) -> Result<(), Fault> {
        let n = unit.conn().execute(&format!("UPDATE question SET state = 'answered', answer = ?2, updated_at = {NOW} WHERE id = ?1 AND state = 'open'"), [card.as_str(), message.as_str()]).map_err(fault)?;
        one(n, "open question")
    }

    fn settle_question(&self, _: Own, unit: &mut Unit<'_>, card: &MessageId) -> Result<(), Fault> {
        let n = unit.conn().execute(&format!("UPDATE question SET state = 'settled', updated_at = {NOW} WHERE id = ?1 AND state = 'open'"), [card.as_str()]).map_err(fault)?;
        one(n, "open question")
    }

    fn reopen_question(&self, _: Own, unit: &mut Unit<'_>, message: &MessageId) -> Result<(), Fault> {
        unit.conn().execute(&format!("UPDATE question SET state = 'open', opening = opening + 1, answer = NULL, updated_at = {NOW} WHERE answer = ?1"), [message.as_str()]).map(drop).map_err(fault)
    }

    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(TABLES, tables) {
                f();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reads of requests and their answers seek by an index and never scan a table (README 9.1
    /// item 34: query plans asserted).
    #[test]
    fn the_reads_of_requests_and_answers_seek_and_never_scan_a_table() {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        crate::store::agents::v1(&conn).unwrap();
        for (name, sql) in [("pending_of", PENDING_OF), ("answers_of", ANSWERS_OF), ("gate_answers_of", &gate_answers_of()), ("owed", OWED)] {
            let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let plan = st.query_map(["x"], |r| r.get::<_, String>(3)).unwrap().collect::<SqlResult<Vec<_>>>().unwrap();
            let bad: Vec<&String> = plan.iter().filter(|l| l.starts_with("SCAN") || l.contains("TEMP B-TREE")).collect();
            assert!(bad.is_empty(), "{name}: {plan:?}");
        }
        // Every request pending: the partial index of them, and no other table.
        let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {WAITING}")).unwrap();
        let plan = st.query_map([], |r| r.get::<_, String>(3)).unwrap().collect::<SqlResult<Vec<_>>>().unwrap();
        assert!(plan.iter().any(|l| l.contains("approval USING INDEX approval_pending")) && plan.iter().all(|l| !l.contains("agent") && !l.contains("intent")), "waiting: {plan:?}");
    }
}
