//! The SQLite adapter of `inputs`: the only code of `inputs` that names the store, SQL, a
//! table or a column. It creates and registers `approval`, `approval_answer`, `gate_answer`
//! and `sweep` (inputs.md section 2). A gate answer and a sweep carry their receipt in their
//! own columns (inputs.md 1.1); an answer's order number, start and request are its
//! delivery's, and no row but a sweep names a machine.

use serde_json::{Value, json};
use workriver_store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use workriver_store::{Sqlite, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use super::store::{Answered, Approval, ApprovalState, Choice, GateAnswer, Offer, Own, Port, Settled, Sweep, Waiting};
use crate::agents::{CloseOutcome, Listed};
use crate::work::{GateRefusal, Verdict};
use crate::delivery::Answer;
use crate::ids::{AgentId, ApprovalId, InputId, IntentId, MachineId, MessageId, ProjectId, TaskId, ThingId};

const APPROVAL: Table = Table {
    name: "approval",
    columns: &[
        "id", "created_at", "updated_at", "agent_id", "generation", "request", "turn", "source", "kind", "summary", "why", "why_kind", "shape", "offer", "state",
        "settled_how", "card",
    ],
    key: &["id"],
};
const APPROVAL_ANSWER: Table = Table { name: "approval_answer", columns: &["id", "created_at", "updated_at", "approval_id", "option", "answer"], key: &["id"] };
const GATE_ANSWER: Table = Table { name: "gate_answer", columns: &["id", "created_at", "updated_at", "task_id", "no", "result", "text", "progress", "reason"], key: &["id"] };
const SWEEP: Table = Table { name: "sweep", columns: &["id", "created_at", "updated_at", "machine_id", "no", "processes", "progress", "result"], key: &["id"] };

/// The tables `inputs` registers at schema version 1.
pub const V1: &[Table] = &[APPROVAL, APPROVAL_ANSWER, GATE_ANSWER, SWEEP];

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
            shape TEXT NOT NULL, offer TEXT NOT NULL, state TEXT NOT NULL, settled_how TEXT, card TEXT NOT NULL);
         CREATE UNIQUE INDEX approval_request ON approval(agent_id, generation, request);
         CREATE INDEX approval_pending ON approval(agent_id, id) WHERE state = 'pending';
         CREATE TABLE approval_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            approval_id TEXT NOT NULL, option TEXT, answer TEXT);
         CREATE INDEX approval_answer_of ON approval_answer(approval_id, id);
         CREATE TABLE gate_answer(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            task_id TEXT NOT NULL, no INTEGER NOT NULL, result TEXT NOT NULL, text TEXT, progress TEXT NOT NULL, reason TEXT);
         CREATE UNIQUE INDEX gate_answer_task ON gate_answer(task_id, no);
         CREATE TABLE sweep(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            machine_id TEXT NOT NULL, no INTEGER NOT NULL, processes TEXT NOT NULL, progress TEXT NOT NULL, result TEXT);
         CREATE UNIQUE INDEX sweep_machine ON sweep(machine_id, no);
         CREATE INDEX sweep_owed ON sweep(machine_id, no) WHERE progress = 'accepted';",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

fn broken(table: &str, what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a {table} row with {what} that inputs does not write"))
}

fn one(changed: usize, table: &str) -> Result<(), Fault> {
    match changed {
        1 => Ok(()),
        n => Err(Fault::new(FaultKind::Broken, format!("a write of one {table} row changed {n}"))),
    }
}

fn id<T, E>(table: &str, s: &str, parse: impl Fn(&str) -> Result<T, E>) -> Result<T, Fault> {
    parse(s).map_err(|_| broken(table, "an id not in its canonical spelling"))
}

fn settled(s: Settled) -> &'static str {
    match s {
        Settled::Answered => "answered",
        Settled::Withdrawn => "withdrawn",
        Settled::Gone => "gone",
    }
}

// --- approval ---

const APPROVAL_COLUMNS: &str = "id, agent_id, generation, request, turn, source, kind, summary, why, why_kind, shape, offer, state, settled_how, card";

/// An approval's columns as read, before they are checked.
type ApprovalRow = (String, String, u32, i64, u32, Option<String>, String, String, Option<String>, Option<String>, String, String, String, Option<String>, String);

fn approval_row(r: &Row<'_>) -> SqlResult<ApprovalRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?))
}

fn approval((i, agent, generation, request, turn, source, kind, summary, why, why_kind, shape, offer, state, how, card): ApprovalRow) -> Result<Approval, Fault> {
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

/// A gate answer's columns as read: id, task, result, text, progress, reason.
type GateRow = (String, String, String, Option<String>, String, Option<String>);

fn gate_row(r: &Row<'_>) -> SqlResult<GateRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
}

fn gate_answer((i, task, result, text, progress, reason): GateRow) -> Result<GateAnswer, Fault> {
    const T: &str = "gate_answer";
    let verdict = match (result.as_str(), text) {
        ("pass", None) => Verdict::Pass,
        ("fail", Some(t)) => Verdict::Fail(t),
        _ => return Err(broken(T, "a result and a text that do not go together")),
    };
    let receipt = match (progress.as_str(), reason) {
        ("confirmed", None) => Ok(()),
        ("not_accepted", Some(r)) => Err(GateRefusal::ALL.into_iter().find(|x| x.code() == r).ok_or_else(|| broken(T, "an unknown reason"))?),
        _ => return Err(broken(T, "a progress and a reason that do not go together")),
    };
    Ok(GateAnswer { id: id(T, &i, InputId::parse)?, task: id(T, &task, TaskId::parse)?, verdict, receipt })
}

const GATE_ANSWER_BY_ID: &str = "SELECT id, task_id, result, text, progress, reason FROM gate_answer WHERE id = ?1";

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

const GATE_ANSWERS_OF: &str = "SELECT id, task_id, result, text, progress, reason FROM gate_answer WHERE task_id = ?1 ORDER BY no";

const PENDING_OF: &str = "SELECT id, agent_id, generation, request, turn, source, kind, summary, why, why_kind, shape, offer, state, settled_how, card
                            FROM approval WHERE agent_id = ?1 AND state = 'pending' ORDER BY id";
const ANSWERS_OF: &str = "SELECT id, approval_id, option, answer FROM approval_answer WHERE approval_id = ?1 ORDER BY id";
/// The requests pending of agents of a set of projects, a manager's or of an intent under
/// way (page.md 7.2: what waits in an abandoned intent needs nobody), oldest first.
const WAITING: &str = "SELECT a.id, a.agent_id, a.generation, a.request, a.turn, a.source, a.kind, a.summary, a.why, a.why_kind, a.shape, a.offer, a.state, a.settled_how, a.card,
                              g.project_id, g.intent_id, a.created_at
                       FROM approval a INDEXED BY approval_pending JOIN agent g ON g.id = a.agent_id LEFT JOIN intent i ON i.id = g.intent_id
                       WHERE a.state = 'pending' AND g.project_id IN (SELECT value FROM json_each(?1))
                         AND (g.intent_id IS NULL OR i.state IN ('draft', 'delegated'))
                       ORDER BY a.created_at, a.id";
const PENDING_IN: &str = "SELECT 1 FROM agent g JOIN approval a ON a.agent_id = g.id AND a.state = 'pending' WHERE g.intent_id = ?1 LIMIT 1";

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
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, {NOW}, {NOW})"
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
                    a.card.as_str()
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

    fn insert_gate_answer(&self, _: Own, unit: &mut Unit<'_>, a: &GateAnswer) -> Result<(), Fault> {
        let (result, text) = match &a.verdict {
            Verdict::Pass => ("pass", None),
            Verdict::Fail(t) => ("fail", Some(t.as_str())),
        };
        let (progress, reason) = match a.receipt {
            Ok(()) => ("confirmed", None),
            Err(r) => ("not_accepted", Some(r.code())),
        };
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO gate_answer(id, task_id, no, result, text, progress, reason, created_at, updated_at)
                     VALUES (?1, ?2, (SELECT COALESCE(MAX(no), 0) + 1 FROM gate_answer WHERE task_id = ?2), ?3, ?4, ?5, ?6, {NOW}, {NOW})"
                ),
                params![a.id.as_str(), a.task.as_str(), result, text, progress, reason],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn gate_answers_of(&self, _: Own, view: &View<'_>, task: &TaskId) -> Result<Vec<GateAnswer>, Fault> {
        let mut st = view.conn().prepare_cached(GATE_ANSWERS_OF).map_err(fault)?;
        let rows = st.query_map(params![task.as_str()], gate_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(gate_answer).collect()
    }

    fn gate_answer(&self, _: Own, view: &View<'_>, id: &InputId) -> Result<Option<GateAnswer>, Fault> {
        let row = view.conn().prepare_cached(GATE_ANSWER_BY_ID).map_err(fault)?.query_row(params![id.as_str()], gate_row).optional().map_err(fault)?;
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

    fn waiting(&self, _: Own, view: &View<'_>, projects: &[ProjectId]) -> Result<Vec<Waiting>, Fault> {
        let projects = Value::from(projects.iter().map(|p| p.as_str()).collect::<Vec<_>>()).to_string();
        let mut st = view.conn().prepare_cached(WAITING).map_err(fault)?;
        let rows = st
            .query_map(params![projects], |r| Ok((approval_row(r)?, r.get::<_, String>(15)?, r.get::<_, Option<String>>(16)?, r.get::<_, String>(17)?)))
            .map_err(fault)?
            .collect::<SqlResult<Vec<_>>>()
            .map_err(fault)?;
        rows.into_iter()
            .map(|(a, project, intent, since)| {
                const T: &str = "agent";
                Ok(Waiting { approval: approval(a)?, project: id(T, &project, ProjectId::parse)?, intent: intent.map(|i| id(T, &i, IntentId::parse)).transpose()?, since })
            })
            .collect()
    }

    fn pending_in(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<bool, Fault> {
        Ok(view.conn().query_row(PENDING_IN, params![intent.as_str()], |_| Ok(())).optional().map_err(fault)?.is_some())
    }

    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(V1, tables) {
                f();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{Entry, Found, ListedAs};
    use crate::ids::Fresh;
    use workriver_store::{Schema, Version};
    use workriver_unit::Backend;

    /// The gate answers of a task and the sweeps owed to a machine are read in the order they
    /// were written, whatever their ids say (data.md 3: no order is taken from ids). Each
    /// second row here has an id that sorts before the first's, as an id made before a writer
    /// that took the store after another would. Red: read by id.
    #[test]
    fn gate_answers_and_sweeps_are_read_in_the_order_written_not_by_id() {
        const O: Own = Own(());
        let dir = tempfile::TempDir::new().unwrap();
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        let b = Sqlite::open(&dir.path().join("db.sqlite"), &schema).unwrap();
        let (late, early) = (InputId::parse("0193a000-0000-7000-8000-0000000000ff").unwrap(), InputId::parse("0193a000-0000-7000-8000-000000000001").unwrap());
        let task = TaskId::parse("0193a000-0000-7000-8000-0000000000aa").unwrap();
        let machine = MachineId::parse("0193a000-0000-7000-8000-0000000000bb").unwrap();
        let listed = Listed { entry: Entry { pid: 7, start: 1, boot: "b".into(), found: Found::Record, agent: AgentId::new(), sidecar: false, fence: None, command: "codex".into() }, listed: ListedAs::Leftover };
        for id in [&late, &early] {
            let gate = GateAnswer { id: id.clone(), task: task.clone(), verdict: Verdict::Pass, receipt: Ok(()) };
            let sweep = Sweep { id: id.clone(), machine: machine.clone(), processes: vec![listed.clone()], report: None };
            b.write(|u| {
                b.insert_gate_answer(O, u, &gate)?;
                b.insert_sweep(O, u, &sweep)
            })
            .unwrap();
        }
        let gates = b.read(|v| b.gate_answers_of(O, v, &task)).unwrap();
        assert_eq!(gates.iter().map(|g| &g.id).collect::<Vec<_>>(), vec![&late, &early], "gate answers as written");
        let owed = b.read(|v| b.owed(O, v, &machine)).unwrap();
        assert_eq!(owed.iter().map(|s| &s.id).collect::<Vec<_>>(), vec![&late, &early], "sweeps owed as written");
    }

    /// The reads of requests and their answers seek by an index and never scan a table (README 9.1
    /// item 34: query plans asserted).
    #[test]
    fn the_reads_of_requests_and_answers_seek_and_never_scan_a_table() {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        crate::agents::sqlite::v1(&conn).unwrap();
        for (name, sql) in [("pending_of", PENDING_OF), ("pending_in", PENDING_IN), ("answers_of", ANSWERS_OF), ("gate_answers_of", GATE_ANSWERS_OF), ("owed", OWED)] {
            let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let plan = st.query_map(["x"], |r| r.get::<_, String>(3)).unwrap().collect::<SqlResult<Vec<_>>>().unwrap();
            let bad: Vec<&String> = plan.iter().filter(|l| l.starts_with("SCAN") || l.contains("TEMP B-TREE")).collect();
            assert!(bad.is_empty(), "{name}: {plan:?}");
        }
    }
}
