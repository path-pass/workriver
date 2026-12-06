//! The SQLite adapter of `work`: the only code of `work` that names the store, SQL, a table
//! or a column. It creates and registers `intent` (the project stream's) and `team`,
//! `line`, `task`, `task_dep`, `evidence`, `finding` and `note` (machine
//! streams'; data.md 6). A team's machine is its intent's `machine_id` (data.md 2; services.md
//! 11.3 step 1); `owner` is the stream that wrote a row and says nothing of a machine.
//! `commit_link` is not in N1.

use workriver_store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use workriver_store::{Changed, Inserts, Places, Shown, Sqlite, Streams, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind, Place};

use super::store::{Evidence, Finding, FindingState, GateResult, Intent, IntentList, IntentState, Phase, Kind, Level, Line, LineState, Note, Own, Port, StartBy, Task, TaskState, Team, TeamState, WorkChanged};
use crate::ids::{AgentId, EvidenceId, FindingId, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, TaskId, TeamId};
use crate::projects::{Model, Size};

const INTENT: Table = Table {
    name: "intent",
    columns: &[
        "id",
        "owner",
        "created_at",
        "updated_at",
        "project_id",
        "no",
        "title",
        "goal",
        "state",
        "rank",
        "machine_id",
        "brief",
        "lead_harness",
        "lead_model",
        "supersedes",
        "split_from",
        "start_try",
        "start_by",
        "close_note",
        "human_try",
        "ranked_no",
        "size",
    ],
    key: &["id"],
    streams: Streams::Project,
    // An intent's id is drawn as its name, title and attempt in any conversation of any
    // project (page.md 3.4): a change of its title or state (its end, which a supersede is
    // part of), and an intent that arrives (it was "not here"), say everywhere.
    places: Places::Shown(&Places::Columns(&["project_id"]), Shown { columns: &["title", "state"], inserts: Inserts::Arrived, keep: 0 }),
};
const TEAM: Table = Table {
    name: "team",
    columns: &["id", "owner", "created_at", "updated_at", "intent_id", "state", "lead_agent_id", "tried", "fail_reason", "handoff_message_id"],
    key: &["id"],
    streams: Streams::Machine,
    places: Places::Lookup(&["intent_id"], intent_place),
};
const LINE: Table = Table {
    name: "line",
    columns: &["id", "owner", "created_at", "updated_at", "intent_id", "no", "title", "repository_id", "branch", "base", "worktree", "state", "handoff_message_id"],
    key: &["id"],
    streams: Streams::Machine,
    places: Places::Lookup(&["intent_id"], intent_place),
};
const TASK: Table = Table {
    name: "task",
    columns: &[
        "id",
        "owner",
        "created_at",
        "updated_at",
        "intent_id",
        "no",
        "line_id",
        "kind",
        "title",
        "text",
        "state",
        "agent_id",
        "blind",
        "thread_root",
        "reviews",
        "reviewed_sha",
        "cause",
        "asked_harness",
        "asked_model",
        "ran_model",
        "delivery_message_id",
        "result",
        "answer_id",
    ],
    key: &["id"],
    streams: Streams::Machine,
    // A task's id is drawn as its name and title anywhere, as an intent's: a change of its
    // title, and a task that arrives, say everywhere; its state is shown in its intent only.
    places: Places::Shown(&Places::Lookup(&["intent_id"], intent_place), Shown { columns: &["title"], inserts: Inserts::Arrived, keep: 0 }),
};
const TASK_DEP: Table = Table { name: "task_dep", columns: &["task_id", "after_id", "owner", "created_at"], key: &["task_id", "after_id", "owner"], streams: Streams::Machine, places: Places::Lookup(&["task_id"], task_place) };
const EVIDENCE: Table = Table { name: "evidence", columns: &["id", "owner", "created_at", "task_id", "agent_id", "command", "result"], key: &["id"], streams: Streams::Machine, places: Places::Lookup(&["task_id"], task_place) };
const FINDING: Table = Table {
    name: "finding",
    columns: &["id", "owner", "created_at", "updated_at", "task_id", "no", "level", "text", "state", "decided_note", "fix_task_id"],
    key: &["id"],
    streams: Streams::Machine,
    places: Places::Lookup(&["task_id"], task_place),
};
const NOTE: Table = Table { name: "note", columns: &["id", "owner", "created_at", "intent_id", "task_id", "agent_id", "text"], key: &["id"], streams: Streams::Machine, places: Places::Lookup(&["intent_id"], intent_place) };

/// Where a row that names its intent is: the intent's project, and the intent (code.md 4.5,
/// a lookup in the same unit, after the change).
fn intent_place(c: &Connection, values: &[Option<String>]) -> SqlResult<Option<Vec<Option<String>>>> {
    let Some(intent) = &values[0] else { return Ok(None) };
    let project: Option<String> = c.prepare_cached("SELECT project_id FROM intent WHERE id = ?1")?.query_row([intent], |r| r.get(0)).optional()?;
    Ok(project.map(|p| vec![Some(p), Some(intent.clone())]))
}

/// Where a row that names its task is: the task's intent's project, and that intent.
fn task_place(c: &Connection, values: &[Option<String>]) -> SqlResult<Option<Vec<Option<String>>>> {
    let Some(task) = &values[0] else { return Ok(None) };
    c.prepare_cached("SELECT i.project_id, t.intent_id FROM task t JOIN intent i ON i.id = t.intent_id WHERE t.id = ?1")?
        .query_row([task], |r| Ok(vec![Some(r.get(0)?), Some(r.get(1)?)]))
        .optional()
}

/// The synced tables `work` registers at schema version 1.
pub const V1: &[Table] = &[INTENT, TEAM, LINE, TASK, TASK_DEP, EVIDENCE, FINDING, NOTE];

/// Schema version 1 of `work`'s tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE intent(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, no INTEGER NOT NULL, title TEXT NOT NULL, goal TEXT NOT NULL, state TEXT NOT NULL,
            rank INTEGER NOT NULL, machine_id TEXT, brief TEXT, lead_harness TEXT, lead_model TEXT,
            supersedes TEXT, split_from TEXT, start_try INTEGER NOT NULL, start_by TEXT, close_note TEXT,
            human_try INTEGER NOT NULL, ranked_no INTEGER NOT NULL, size TEXT);
         CREATE INDEX intent_project ON intent(project_id, no);
         CREATE INDEX intent_rank ON intent(project_id, rank, no, id);
         CREATE INDEX intent_ranked ON intent(ranked_no);
         CREATE INDEX intent_machine ON intent(machine_id, state);
         CREATE INDEX intent_supersedes ON intent(supersedes);
         CREATE INDEX intent_split_from ON intent(split_from);
         CREATE TABLE team(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, state TEXT NOT NULL, lead_agent_id TEXT, tried INTEGER NOT NULL,
            fail_reason TEXT, handoff_message_id TEXT);
         CREATE UNIQUE INDEX team_intent ON team(intent_id, owner);
         CREATE INDEX team_owner ON team(owner, state);
         CREATE TABLE line(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, no INTEGER NOT NULL, title TEXT NOT NULL, repository_id TEXT,
            branch TEXT, base TEXT, worktree TEXT, state TEXT NOT NULL, handoff_message_id TEXT);
         CREATE INDEX line_intent ON line(intent_id, no, id);
         CREATE INDEX line_repository ON line(repository_id, state);
         CREATE TABLE task(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, no INTEGER NOT NULL, line_id TEXT, kind TEXT NOT NULL, title TEXT NOT NULL,
            text TEXT NOT NULL, state TEXT NOT NULL, agent_id TEXT, blind INTEGER NOT NULL, thread_root TEXT NOT NULL,
            reviews TEXT, reviewed_sha TEXT, cause TEXT, asked_harness TEXT, asked_model TEXT, ran_model TEXT,
            delivery_message_id TEXT, result TEXT, answer_id TEXT);
         CREATE INDEX task_intent ON task(intent_id, no, id);
         CREATE INDEX task_agent ON task(agent_id, blind, state);
         CREATE INDEX task_line ON task(line_id, kind, no, id);
         CREATE INDEX task_reviewed ON task(line_id, reviewed_sha, state);
         CREATE INDEX task_cause ON task(cause, state);
         CREATE TABLE task_dep(
            task_id TEXT NOT NULL, after_id TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL,
            PRIMARY KEY (task_id, after_id, owner));
         CREATE TABLE evidence(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL,
            task_id TEXT NOT NULL, agent_id TEXT NOT NULL, command TEXT NOT NULL, result TEXT NOT NULL);
         CREATE INDEX evidence_task ON evidence(task_id, id);
         CREATE INDEX evidence_writer ON evidence(task_id, agent_id, id);
         CREATE TABLE finding(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            task_id TEXT NOT NULL, no INTEGER NOT NULL, level TEXT NOT NULL, text TEXT NOT NULL, state TEXT NOT NULL,
            decided_note TEXT, fix_task_id TEXT);
         CREATE INDEX finding_task ON finding(task_id, no, id);
         CREATE TABLE note(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, task_id TEXT, agent_id TEXT NOT NULL, text TEXT NOT NULL);
         CREATE INDEX note_task ON note(task_id, id);",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// A row that is not a record `work` writes.
fn broken(table: &str, what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a {table} row with {what} that work does not write"))
}

/// One update of one row that must be here.
fn one(changed: usize, table: &str) -> Result<(), Fault> {
    match changed {
        1 => Ok(()),
        n => Err(Fault::new(FaultKind::Broken, format!("an update of one {table} row changed {n}"))),
    }
}

fn id<T, E>(table: &str, s: &str, parse: impl Fn(&str) -> Result<T, E>) -> Result<T, Fault> {
    parse(s).map_err(|_| broken(table, "an id not in its canonical spelling"))
}

fn opt<T, E>(table: &str, s: Option<String>, parse: impl Fn(&str) -> Result<T, E>) -> Result<Option<T>, Fault> {
    s.map(|s| id(table, &s, &parse)).transpose()
}

fn machine(table: &str, s: &str) -> Result<MachineId, Fault> {
    MachineId::parse(s).map_err(|_| broken(table, "a machine that is not one"))
}

fn text<T: Copy + PartialEq>(pairs: &[(T, &'static str)], v: T) -> &'static str {
    pairs.iter().find(|(k, _)| *k == v).map(|(_, s)| *s).unwrap_or_default()
}

fn from_text<T: Copy>(table: &str, what: &str, pairs: &[(T, &'static str)], s: &str) -> Result<T, Fault> {
    pairs.iter().find(|(_, t)| *t == s).map(|(k, _)| *k).ok_or_else(|| broken(table, what))
}

const INTENT_STATES: &[(IntentState, &str)] = &[(IntentState::Draft, "draft"), (IntentState::Delegated, "delegated"), (IntentState::Done, "done"), (IntentState::Abandoned, "abandoned")];
const TEAM_STATES: &[(TeamState, &str)] =
    &[(TeamState::Starting, "starting"), (TeamState::Working, "working"), (TeamState::Finished, "finished"), (TeamState::Stopped, "stopped"), (TeamState::Failed, "failed")];
const LINE_STATES: &[(LineState, &str)] = &[(LineState::Open, "open"), (LineState::Closed, "closed"), (LineState::Dropped, "dropped")];
const KINDS: &[(Kind, &str)] = &[(Kind::Implement, "implement"), (Kind::Review, "review"), (Kind::Gate, "gate"), (Kind::Research, "research")];
const TASK_STATES: &[(TaskState, &str)] = &[
    (TaskState::Todo, "todo"),
    (TaskState::Doing, "doing"),
    (TaskState::Delivered, "delivered"),
    (TaskState::Dropped, "dropped"),
    (TaskState::Waiting, "waiting"),
    (TaskState::Answered, "answered"),
];
const RESULTS: &[(GateResult, &str)] = &[(GateResult::Pass, "pass"), (GateResult::Fail, "fail")];
const LEVELS: &[(Level, &str)] = &[(Level::P1, "P1"), (Level::P2, "P2"), (Level::P3, "P3")];
const FINDING_STATES: &[(FindingState, &str)] = &[(FindingState::Open, "open"), (FindingState::Accepted, "accepted"), (FindingState::Rejected, "rejected"), (FindingState::Deferred, "deferred")];

/// Reads the rows `sql` selects with `args`, each as `row` makes it, then converts them.
fn all<R, T>(view: &View<'_>, sql: &str, args: impl workriver_store::rusqlite::Params, row: fn(&Row<'_>) -> SqlResult<R>, convert: fn(R) -> Result<T, Fault>) -> Result<Vec<T>, Fault> {
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map(args, row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(convert).collect()
}

fn first<R, T>(view: &View<'_>, sql: &str, args: impl workriver_store::rusqlite::Params, row: fn(&Row<'_>) -> SqlResult<R>, convert: fn(R) -> Result<T, Fault>) -> Result<Option<T>, Fault> {
    view.conn().query_row(sql, args, row).optional().map_err(fault)?.map(convert).transpose()
}

// --- intent ---

const INTENT_COLUMNS: &str = "id, project_id, no, title, goal, state, rank, machine_id, brief, lead_harness, lead_model, supersedes, split_from, start_try, start_by, close_note, human_try, ranked_no, size";

struct IntentRow {
    id: String,
    project: String,
    no: i64,
    title: String,
    goal: String,
    state: String,
    rank: i64,
    machine: Option<String>,
    brief: Option<String>,
    lead_harness: Option<String>,
    lead_model: Option<String>,
    supersedes: Option<String>,
    split_from: Option<String>,
    start_try: i64,
    start_by: Option<String>,
    close_note: Option<String>,
    human_try: i64,
    ranked: i64,
    size: Option<String>,
}

fn intent_row(r: &Row<'_>) -> SqlResult<IntentRow> {
    Ok(IntentRow {
        id: r.get(0)?,
        project: r.get(1)?,
        no: r.get(2)?,
        title: r.get(3)?,
        goal: r.get(4)?,
        state: r.get(5)?,
        rank: r.get(6)?,
        machine: r.get(7)?,
        brief: r.get(8)?,
        lead_harness: r.get(9)?,
        lead_model: r.get(10)?,
        supersedes: r.get(11)?,
        split_from: r.get(12)?,
        start_try: r.get(13)?,
        start_by: r.get(14)?,
        close_note: r.get(15)?,
        human_try: r.get(16)?,
        ranked: r.get(17)?,
        size: r.get(18)?,
    })
}

fn intent(r: IntentRow) -> Result<Intent, Fault> {
    const T: &str = "intent";
    let start_by = match r.start_by.as_deref() {
        None => None,
        Some("human") => Some(StartBy::Human),
        Some(a) => Some(StartBy::Agent(id(T, a, AgentId::parse)?)),
    };
    Ok(Intent {
        id: id(T, &r.id, IntentId::parse)?,
        project: id(T, &r.project, ProjectId::parse)?,
        no: r.no,
        title: r.title,
        goal: r.goal,
        state: from_text(T, "a state", INTENT_STATES, &r.state)?,
        rank: r.rank,
        size: r.size.map(|x| Size::parse(&x).ok_or_else(|| broken(T, "a size"))).transpose()?,
        machine: r.machine.map(|m| machine(T, &m)).transpose()?,
        brief: r.brief,
        lead: Model { harness: r.lead_harness.ok_or_else(|| broken(T, "no teamlead's harness"))?, model: r.lead_model },
        supersedes: opt(T, r.supersedes, IntentId::parse)?,
        split_from: opt(T, r.split_from, IntentId::parse)?,
        start_try: r.start_try,
        start_by,
        human_try: r.human_try,
        ranked: r.ranked,
        close_note: r.close_note,
    })
}

fn start_by(s: &Option<StartBy>) -> Option<String> {
    s.as_ref().map(|s| match s {
        StartBy::Human => "human".to_string(),
        StartBy::Agent(a) => a.to_string(),
    })
}

// --- team ---

/// A team's columns, its machine its intent's (data.md 2): read from `team t JOIN intent i`.
const TEAM_COLUMNS: &str = "t.id, i.machine_id, t.intent_id, t.state, t.lead_agent_id, t.tried, t.fail_reason, t.handoff_message_id";
const TEAMS: &str = "team t JOIN intent i ON i.id = t.intent_id";

type TeamRow = (String, String, String, String, Option<String>, i64, Option<String>, Option<String>);

fn team_row(r: &Row<'_>) -> SqlResult<TeamRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
}

fn team(r: TeamRow) -> Result<Team, Fault> {
    const T: &str = "team";
    let (id_, machine_id, intent, state, lead, tried, fail_reason, handoff) = r;
    Ok(Team {
        id: id(T, &id_, TeamId::parse)?,
        intent: id(T, &intent, IntentId::parse)?,
        machine: machine(T, &machine_id)?,
        state: from_text(T, "a state", TEAM_STATES, &state)?,
        lead: opt(T, lead, AgentId::parse)?,
        tried,
        fail_reason,
        handoff: opt(T, handoff, MessageId::parse)?,
    })
}

// --- line ---

const LINE_COLUMNS: &str = "id, intent_id, no, title, repository_id, branch, base, worktree, state, handoff_message_id";

type LineRow = (String, String, i64, String, Option<String>, Option<String>, Option<String>, Option<String>, String, Option<String>);

fn line_row(r: &Row<'_>) -> SqlResult<LineRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?))
}

fn line(r: LineRow) -> Result<Line, Fault> {
    const T: &str = "line";
    let (id_, intent, no, title, repository, branch, base, worktree, state, handoff) = r;
    Ok(Line {
        id: id(T, &id_, LineId::parse)?,
        intent: id(T, &intent, IntentId::parse)?,
        no,
        title,
        repository: opt(T, repository, RepositoryId::parse)?,
        branch,
        base,
        worktree,
        state: from_text(T, "a state", LINE_STATES, &state)?,
        handoff: opt(T, handoff, MessageId::parse)?,
    })
}

// --- task ---

const TASK_COLUMNS: &str = "id, intent_id, no, line_id, kind, title, text, state, agent_id, blind, thread_root, reviews, reviewed_sha, cause, \
                            asked_harness, asked_model, ran_model, delivery_message_id, result, answer_id";

struct TaskRow {
    id: String,
    intent: String,
    no: i64,
    line: Option<String>,
    kind: String,
    title: String,
    text: String,
    state: String,
    agent: Option<String>,
    blind: bool,
    thread_root: String,
    reviews: Option<String>,
    reviewed_sha: Option<String>,
    cause: Option<String>,
    asked_harness: Option<String>,
    asked_model: Option<String>,
    ran_model: Option<String>,
    delivery: Option<String>,
    result: Option<String>,
    answer: Option<String>,
}

fn task_row(r: &Row<'_>) -> SqlResult<TaskRow> {
    Ok(TaskRow {
        id: r.get(0)?,
        intent: r.get(1)?,
        no: r.get(2)?,
        line: r.get(3)?,
        kind: r.get(4)?,
        title: r.get(5)?,
        text: r.get(6)?,
        state: r.get(7)?,
        agent: r.get(8)?,
        blind: r.get(9)?,
        thread_root: r.get(10)?,
        reviews: r.get(11)?,
        reviewed_sha: r.get(12)?,
        cause: r.get(13)?,
        asked_harness: r.get(14)?,
        asked_model: r.get(15)?,
        ran_model: r.get(16)?,
        delivery: r.get(17)?,
        result: r.get(18)?,
        answer: r.get(19)?,
    })
}

fn task(r: TaskRow) -> Result<Task, Fault> {
    const T: &str = "task";
    let asked = match (r.asked_harness, r.asked_model) {
        (Some(harness), model) => Some(Model { harness, model }),
        (None, None) => None,
        (None, Some(_)) => return Err(broken(T, "a model asked for without a harness")),
    };
    Ok(Task {
        id: id(T, &r.id, TaskId::parse)?,
        intent: id(T, &r.intent, IntentId::parse)?,
        no: r.no,
        line: opt(T, r.line, LineId::parse)?,
        kind: from_text(T, "a kind", KINDS, &r.kind)?,
        title: r.title,
        text: r.text,
        state: from_text(T, "a state", TASK_STATES, &r.state)?,
        agent: opt(T, r.agent, AgentId::parse)?,
        blind: r.blind,
        thread_root: id(T, &r.thread_root, MessageId::parse)?,
        reviews: opt(T, r.reviews, TaskId::parse)?,
        reviewed_sha: r.reviewed_sha,
        cause: opt(T, r.cause, FindingId::parse)?,
        asked,
        ran_model: r.ran_model,
        delivery: opt(T, r.delivery, MessageId::parse)?,
        result: r.result.map(|s| from_text(T, "a gate's result", RESULTS, &s)).transpose()?,
        answer: opt(T, r.answer, InputId::parse)?,
    })
}

// --- finding, evidence, note ---

const FINDING_COLUMNS: &str = "id, task_id, no, level, text, state, decided_note, fix_task_id";

type FindingRow = (String, String, i64, String, String, String, Option<String>, Option<String>);

fn finding_row(r: &Row<'_>) -> SqlResult<FindingRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
}

fn finding(r: FindingRow) -> Result<Finding, Fault> {
    const T: &str = "finding";
    let (id_, task, no, level, text, state, decided_note, fix) = r;
    Ok(Finding {
        id: id(T, &id_, FindingId::parse)?,
        task: id(T, &task, TaskId::parse)?,
        no,
        level: from_text(T, "a level", LEVELS, &level)?,
        text,
        state: from_text(T, "a state", FINDING_STATES, &state)?,
        decided_note,
        fix_task: opt(T, fix, TaskId::parse)?,
    })
}

fn evidence(r: (String, String, String, String, String)) -> Result<Evidence, Fault> {
    const T: &str = "evidence";
    let (id_, task, by, command, result) = r;
    Ok(Evidence { id: id(T, &id_, EvidenceId::parse)?, task: id(T, &task, TaskId::parse)?, by: id(T, &by, AgentId::parse)?, command, result })
}

fn note(r: (String, String, Option<String>, String, String)) -> Result<Note, Fault> {
    const T: &str = "note";
    let (id_, intent, task, by, text) = r;
    Ok(Note { id: id(T, &id_, NoteId::parse)?, intent: id(T, &intent, IntentId::parse)?, task: opt(T, task, TaskId::parse)?, by: id(T, &by, AgentId::parse)?, text })
}

fn five<A: workriver_store::rusqlite::types::FromSql, B: workriver_store::rusqlite::types::FromSql, C: workriver_store::rusqlite::types::FromSql, D: workriver_store::rusqlite::types::FromSql, E: workriver_store::rusqlite::types::FromSql>(
    r: &Row<'_>,
) -> SqlResult<(A, B, C, D, E)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

fn intent_id(r: (String,)) -> Result<IntentId, Fault> {
    id("intent", &r.0, IntentId::parse)
}

/// A list of texts as a JSON array, for `json_each`: one parameter however long the list.
fn json<T: std::fmt::Display>(items: &[T]) -> String {
    serde_json::Value::from(items.iter().map(|i| i.to_string()).collect::<Vec<_>>()).to_string()
}

// A page starts at its place by an index: a range on the key, from values the caller gives
// (`work::Page` 1, 6). The first page passes the lowest place there is: no number is below
// `i64::MIN` and no id is below the empty text. Never a nullable cursor in an `OR`, which
// the planner cannot seek with.

/// The lowest place: before every row.
const LOW: (i64, &str) = (i64::MIN, "");

/// A page of a project's intents ranked by the reading's epoch, by rank, then number, then
/// id, after a place.
const INTENTS_PAGE: &str = "SELECT id, project_id, no, title, goal, state, rank, machine_id, brief, lead_harness, lead_model, supersedes, split_from, start_try, start_by, close_note, human_try, ranked_no, size
     FROM intent WHERE project_id = ?1 AND (rank, no, id) > (?2, ?3, ?4) AND ranked_no <= ?5
       AND (?7 OR NOT EXISTS (SELECT 1 FROM intent successor WHERE successor.supersedes = intent.id))
       AND (?8 = 0 OR (?8 = 1) = (state IN ('draft', 'delegated')))
     ORDER BY rank, no, id LIMIT ?6";

/// A page of an intent's lines.
const LINES_PAGE: &str = "SELECT id, intent_id, no, title, repository_id, branch, base, worktree, state, handoff_message_id
     FROM line WHERE intent_id = ?1 AND (no, id) > (?2, ?3) ORDER BY no, id LIMIT ?4";

/// A page of an intent's tasks.
const TASKS_PAGE: &str = "SELECT id, intent_id, no, line_id, kind, title, text, state, agent_id, blind, thread_root, reviews, reviewed_sha, cause,
            asked_harness, asked_model, ran_model, delivery_message_id, result, answer_id
     FROM task WHERE intent_id = ?1 AND (no, id) > (?2, ?3) ORDER BY no, id LIMIT ?4";

/// A page of a task's findings.
const FINDINGS_PAGE: &str = "SELECT id, task_id, no, level, text, state, decided_note, fix_task_id
     FROM finding WHERE task_id = ?1 AND (no, id) > (?2, ?3) ORDER BY no, id LIMIT ?4";

/// A page of a task's evidence, and of what one agent added of it.
const EVIDENCE_PAGE: &str = "SELECT id, task_id, agent_id, command, result FROM evidence WHERE task_id = ?1 AND id > ?2 ORDER BY id LIMIT ?3";
const EVIDENCE_PAGE_BY: &str = "SELECT id, task_id, agent_id, command, result FROM evidence WHERE task_id = ?1 AND agent_id = ?2 AND id > ?3 ORDER BY id LIMIT ?4";

/// A page of a task's notes.
const NOTES_PAGE: &str = "SELECT id, intent_id, task_id, agent_id, text FROM note WHERE task_id = ?1 AND id > ?2 ORDER BY id LIMIT ?3";

/// The delivered reviews of (line, commit) pairs.
const REVIEWS_OF: &str = "SELECT t.id, t.intent_id, t.no, t.line_id, t.kind, t.title, t.text, t.state, t.agent_id, t.blind, t.thread_root, t.reviews,
            t.reviewed_sha, t.cause, t.asked_harness, t.asked_model, t.ran_model, t.delivery_message_id, t.result, t.answer_id
     FROM json_each(?1) j JOIN task t ON t.line_id = json_extract(j.value, '$[0]') AND t.reviewed_sha = json_extract(j.value, '$[1]')
     WHERE t.kind = 'review' AND t.state = 'delivered' ORDER BY t.no, t.id";

/// The findings of lines' reviews, counted by state and by whether a delivered task fixes them.
const FINDING_COUNTS: &str = "SELECT t.line_id, f.state, EXISTS (SELECT 1 FROM task x WHERE x.cause = f.id AND x.state = 'delivered') AS handled, count(*)
     FROM json_each(?1) j JOIN task t ON t.line_id = j.value AND t.kind = 'review' JOIN finding f ON f.task_id = t.id
     GROUP BY t.line_id, f.state, handled ORDER BY t.line_id";

/// A page of a line's implementation tasks.
const IMPLEMENTATIONS_PAGE: &str = "SELECT id, intent_id, no, line_id, kind, title, text, state, agent_id, blind, thread_root, reviews, reviewed_sha, cause,
            asked_harness, asked_model, ran_model, delivery_message_id, result, answer_id
     FROM task WHERE line_id = ?1 AND kind = 'implement' AND (no, id) > (?2, ?3) ORDER BY no, id LIMIT ?4";

fn single(r: &Row<'_>) -> SqlResult<(String,)> {
    Ok((r.get(0)?,))
}

fn number(r: &Row<'_>) -> SqlResult<Option<i64>> {
    r.get(0)
}

impl Port for Sqlite {
    fn insert_intent(&self, _: Own, unit: &mut Unit<'_>, i: &Intent) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO intent(id, owner, created_at, updated_at, project_id, no, title, goal, state, rank, machine_id, brief,
                                        lead_harness, lead_model, supersedes, split_from, start_try, start_by, close_note, human_try, ranked_no, size)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)"
                ),
                params![
                    i.id.as_str(),
                    unit.owner(),
                    i.project.as_str(),
                    i.no,
                    i.title,
                    i.goal,
                    text(INTENT_STATES, i.state),
                    i.rank,
                    i.machine.as_ref().map(|m| m.as_str()),
                    i.brief,
                    i.lead.harness,
                    i.lead.model,
                    i.supersedes.as_ref().map(|x| x.as_str()),
                    i.split_from.as_ref().map(|x| x.as_str()),
                    i.start_try,
                    start_by(&i.start_by),
                    i.close_note,
                    i.human_try,
                    i.ranked,
                    i.size.map(Size::letter)
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_intent(&self, _: Own, unit: &mut Unit<'_>, i: &Intent) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE intent SET updated_at = {NOW}, title = ?2, goal = ?3, state = ?4, rank = ?5, machine_id = ?6, brief = ?7,
                            lead_harness = ?8, lead_model = ?9, supersedes = ?10, split_from = ?11, start_try = ?12, start_by = ?13,
                            close_note = ?14, human_try = ?15, ranked_no = ?16, size = ?17
                     WHERE id = ?1"
                ),
                params![
                    i.id.as_str(),
                    i.title,
                    i.goal,
                    text(INTENT_STATES, i.state),
                    i.rank,
                    i.machine.as_ref().map(|m| m.as_str()),
                    i.brief,
                    i.lead.harness,
                    i.lead.model,
                    i.supersedes.as_ref().map(|x| x.as_str()),
                    i.split_from.as_ref().map(|x| x.as_str()),
                    i.start_try,
                    start_by(&i.start_by),
                    i.close_note,
                    i.human_try,
                    i.ranked,
                    i.size.map(Size::letter)
                ],
            )
            .map_err(fault)?;
        one(n, "intent")
    }

    fn intent(&self, _: Own, view: &View<'_>, id: &IntentId) -> Result<Option<Intent>, Fault> {
        first(view, &format!("SELECT {INTENT_COLUMNS} FROM intent WHERE id = ?1"), [id.as_str()], intent_row, intent)
    }

    fn last_ranked(&self, _: Own, view: &View<'_>) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(ranked_no) FROM intent", [], number).map_err(fault)
    }

    fn last_intent_no(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(no) FROM intent WHERE project_id = ?1", [project.as_str()], number).map_err(fault)
    }

    fn followed_by(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<IntentId>, Fault> {
        all(view, "SELECT id FROM intent WHERE supersedes = ?1 UNION SELECT id FROM intent WHERE split_from = ?1 ORDER BY id", [intent.as_str()], single, intent_id)
    }

    fn delegated_to(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<Intent>, Fault> {
        all(view, &format!("SELECT {INTENT_COLUMNS} FROM intent WHERE machine_id = ?1 AND state = 'delegated' ORDER BY created_at, id"), [machine.as_str()], intent_row, intent)
    }

    fn insert_team(&self, _: Own, unit: &mut Unit<'_>, t: &Team) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO team(id, owner, created_at, updated_at, intent_id, state, lead_agent_id, tried, fail_reason, handoff_message_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8)"
                ),
                params![
                    t.id.as_str(),
                    unit.owner(),
                    t.intent.as_str(),
                    text(TEAM_STATES, t.state),
                    t.lead.as_ref().map(|a| a.as_str()),
                    t.tried,
                    t.fail_reason,
                    t.handoff.as_ref().map(|m| m.as_str())
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_team(&self, _: Own, unit: &mut Unit<'_>, t: &Team) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE team SET updated_at = {NOW}, state = ?2, lead_agent_id = ?3, tried = ?4, fail_reason = ?5, handoff_message_id = ?6 WHERE id = ?1"),
                params![t.id.as_str(), text(TEAM_STATES, t.state), t.lead.as_ref().map(|a| a.as_str()), t.tried, t.fail_reason, t.handoff.as_ref().map(|m| m.as_str())],
            )
            .map_err(fault)?;
        one(n, "team")
    }

    fn team(&self, _: Own, view: &View<'_>, intent: &IntentId, machine: &MachineId) -> Result<Option<Team>, Fault> {
        first(view, &format!("SELECT {TEAM_COLUMNS} FROM {TEAMS} WHERE t.intent_id = ?1 AND i.machine_id = ?2"), params![intent.as_str(), machine.as_str()], team_row, team)
    }

    fn insert_line(&self, _: Own, unit: &mut Unit<'_>, l: &Line) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO line(id, owner, created_at, updated_at, intent_id, no, title, repository_id, branch, base, worktree, state, handoff_message_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
                ),
                params![
                    l.id.as_str(),
                    unit.owner(),
                    l.intent.as_str(),
                    l.no,
                    l.title,
                    l.repository.as_ref().map(|r| r.as_str()),
                    l.branch,
                    l.base,
                    l.worktree,
                    text(LINE_STATES, l.state),
                    l.handoff.as_ref().map(|m| m.as_str())
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_line(&self, _: Own, unit: &mut Unit<'_>, l: &Line) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE line SET updated_at = {NOW}, title = ?2, branch = ?3, base = ?4, worktree = ?5, state = ?6, handoff_message_id = ?7 WHERE id = ?1"),
                params![l.id.as_str(), l.title, l.branch, l.base, l.worktree, text(LINE_STATES, l.state), l.handoff.as_ref().map(|m| m.as_str())],
            )
            .map_err(fault)?;
        one(n, "line")
    }

    fn line(&self, _: Own, view: &View<'_>, id: &LineId) -> Result<Option<Line>, Fault> {
        first(view, &format!("SELECT {LINE_COLUMNS} FROM line WHERE id = ?1"), [id.as_str()], line_row, line)
    }

    fn last_line_no(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(no) FROM line WHERE intent_id = ?1", [intent.as_str()], number).map_err(fault)
    }

    fn open_line_in(&self, _: Own, view: &View<'_>, repository: &RepositoryId) -> Result<bool, Fault> {
        Ok(view.conn().query_row("SELECT 1 FROM line WHERE repository_id = ?1 AND state = 'open' LIMIT 1", [repository.as_str()], |_| Ok(())).optional().map_err(fault)?.is_some())
    }

    fn insert_task(&self, _: Own, unit: &mut Unit<'_>, t: &Task) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO task(id, owner, created_at, updated_at, intent_id, no, line_id, kind, title, text, state, agent_id, blind,
                                      thread_root, reviews, reviewed_sha, cause, asked_harness, asked_model, ran_model,
                                      delivery_message_id, result, answer_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)"
                ),
                params![
                    t.id.as_str(),
                    unit.owner(),
                    t.intent.as_str(),
                    t.no,
                    t.line.as_ref().map(|x| x.as_str()),
                    text(KINDS, t.kind),
                    t.title,
                    t.text,
                    text(TASK_STATES, t.state),
                    t.agent.as_ref().map(|x| x.as_str()),
                    t.blind,
                    t.thread_root.as_str(),
                    t.reviews.as_ref().map(|x| x.as_str()),
                    t.reviewed_sha,
                    t.cause.as_ref().map(|x| x.as_str()),
                    t.asked.as_ref().map(|m| m.harness.as_str()),
                    t.asked.as_ref().and_then(|m| m.model.as_deref()),
                    t.ran_model,
                    t.delivery.as_ref().map(|x| x.as_str()),
                    t.result.map(|r| text(RESULTS, r)),
                    t.answer.as_ref().map(|x| x.as_str())
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_task(&self, _: Own, unit: &mut Unit<'_>, t: &Task) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE task SET updated_at = {NOW}, line_id = ?2, title = ?3, text = ?4, state = ?5, agent_id = ?6,
                            reviews = ?7, reviewed_sha = ?8, cause = ?9, asked_harness = ?10, asked_model = ?11, ran_model = ?12,
                            delivery_message_id = ?13, result = ?14, answer_id = ?15
                     WHERE id = ?1"
                ),
                params![
                    t.id.as_str(),
                    t.line.as_ref().map(|x| x.as_str()),
                    t.title,
                    t.text,
                    text(TASK_STATES, t.state),
                    t.agent.as_ref().map(|x| x.as_str()),
                    t.reviews.as_ref().map(|x| x.as_str()),
                    t.reviewed_sha,
                    t.cause.as_ref().map(|x| x.as_str()),
                    t.asked.as_ref().map(|m| m.harness.as_str()),
                    t.asked.as_ref().and_then(|m| m.model.as_deref()),
                    t.ran_model,
                    t.delivery.as_ref().map(|x| x.as_str()),
                    t.result.map(|r| text(RESULTS, r)),
                    t.answer.as_ref().map(|x| x.as_str())
                ],
            )
            .map_err(fault)?;
        one(n, "task")
    }

    fn task(&self, _: Own, view: &View<'_>, id: &TaskId) -> Result<Option<Task>, Fault> {
        first(view, &format!("SELECT {TASK_COLUMNS} FROM task WHERE id = ?1"), [id.as_str()], task_row, task)
    }

    fn last_task_no(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(no) FROM task WHERE intent_id = ?1", [intent.as_str()], number).map_err(fault)
    }

    fn doing_of(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault> {
        all(view, &format!("SELECT {TASK_COLUMNS} FROM task WHERE agent_id = ?1 AND blind IN (0, 1) AND state = 'doing' ORDER BY id"), [agent.as_str()], task_row, task)
    }

    fn held_by(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault> {
        all(view, &format!("SELECT {TASK_COLUMNS} FROM task WHERE agent_id = ?1 AND blind IN (0, 1) AND state IN ('todo', 'doing') ORDER BY id"), [agent.as_str()], task_row, task)
    }

    fn put_dep(&self, _: Own, unit: &mut Unit<'_>, task: &TaskId, after: &TaskId) -> Result<(), Fault> {
        unit.conn()
            .execute(&format!("INSERT INTO task_dep(task_id, after_id, owner, created_at) VALUES (?1, ?2, ?3, {NOW})"), params![task.as_str(), after.as_str(), unit.owner()])
            .map_err(fault)?;
        Ok(())
    }

    fn insert_finding(&self, _: Own, unit: &mut Unit<'_>, f: &Finding) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO finding(id, owner, created_at, updated_at, task_id, no, level, text, state, decided_note, fix_task_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
                ),
                params![
                    f.id.as_str(),
                    unit.owner(),
                    f.task.as_str(),
                    f.no,
                    text(LEVELS, f.level),
                    f.text,
                    text(FINDING_STATES, f.state),
                    f.decided_note,
                    f.fix_task.as_ref().map(|x| x.as_str())
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_finding(&self, _: Own, unit: &mut Unit<'_>, f: &Finding) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE finding SET updated_at = {NOW}, state = ?2, decided_note = ?3, fix_task_id = ?4 WHERE id = ?1"),
                params![f.id.as_str(), text(FINDING_STATES, f.state), f.decided_note, f.fix_task.as_ref().map(|x| x.as_str())],
            )
            .map_err(fault)?;
        one(n, "finding")
    }

    fn finding(&self, _: Own, view: &View<'_>, id: &FindingId) -> Result<Option<Finding>, Fault> {
        first(view, &format!("SELECT {FINDING_COLUMNS} FROM finding WHERE id = ?1"), [id.as_str()], finding_row, finding)
    }

    fn insert_evidence(&self, _: Own, unit: &mut Unit<'_>, e: &Evidence) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO evidence(id, owner, created_at, task_id, agent_id, command, result) VALUES (?1, ?2, {NOW}, ?3, ?4, ?5, ?6)"),
                params![e.id.as_str(), unit.owner(), e.task.as_str(), e.by.as_str(), e.command, e.result],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn insert_note(&self, _: Own, unit: &mut Unit<'_>, n: &Note) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO note(id, owner, created_at, intent_id, task_id, agent_id, text) VALUES (?1, ?2, {NOW}, ?3, ?4, ?5, ?6)"),
                params![n.id.as_str(), unit.owner(), n.intent.as_str(), n.task.as_ref().map(|t| t.as_str()), n.by.as_str(), n.text],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn teams_in(&self, _: Own, view: &View<'_>, machine: &MachineId, states: &[TeamState]) -> Result<Vec<Team>, Fault> {
        let states: Vec<&str> = states.iter().map(|s| text(TEAM_STATES, *s)).collect();
        all(view, &format!("SELECT {TEAM_COLUMNS} FROM {TEAMS} WHERE i.machine_id = ?1 AND t.state IN (SELECT value FROM json_each(?2)) ORDER BY t.created_at, t.id"), params![machine.as_str(), json(&states)], team_row, team)
    }

    fn open_line(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Option<Line>, Fault> {
        first(view, &format!("SELECT {LINE_COLUMNS} FROM line WHERE intent_id = ?1 AND state = 'open' ORDER BY no, id LIMIT 1"), [intent.as_str()], line_row, line)
    }

    fn tasks_page(&self, _: Own, view: &View<'_>, intent: &IntentId, after: Option<(i64, &TaskId)>, limit: u32) -> Result<Vec<Task>, Fault> {
        let (no, id) = after.map_or(LOW, |(n, i)| (n, i.as_str()));
        all(view, TASKS_PAGE, params![intent.as_str(), no, id, limit], task_row, task)
    }

    fn unsettled_task(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Option<Task>, Fault> {
        first(view, &format!("SELECT {TASK_COLUMNS} FROM task WHERE intent_id = ?1 AND state NOT IN ('delivered', 'dropped', 'answered') ORDER BY no, id LIMIT 1"), [intent.as_str()], task_row, task)
    }

    fn todo_gates(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<TaskId>, Fault> {
        all(view, "SELECT id FROM task WHERE intent_id = ?1 AND kind = 'gate' AND state = 'todo' ORDER BY no, id", [intent.as_str()], single, |r| id("task", &r.0, TaskId::parse))
    }

    fn findings_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId], each: u32) -> Result<Vec<Finding>, Fault> {
        all(
            view,
            &format!(
                "SELECT {FINDING_COLUMNS} FROM (SELECT *, row_number() OVER (PARTITION BY task_id ORDER BY no, id) AS k FROM finding
                 WHERE task_id IN (SELECT value FROM json_each(?1))) WHERE k <= ?2 ORDER BY task_id, no, id"
            ),
            params![json(tasks), each],
            finding_row,
            finding,
        )
    }

    fn findings_page(&self, _: Own, view: &View<'_>, task: &TaskId, after: Option<(i64, &FindingId)>, limit: u32) -> Result<Vec<Finding>, Fault> {
        let (no, id) = after.map_or(LOW, |(n, i)| (n, i.as_str()));
        all(view, FINDINGS_PAGE, params![task.as_str(), no, id, limit], finding_row, finding)
    }

    fn notes_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId], each: u32) -> Result<Vec<Note>, Fault> {
        all(
            view,
            "SELECT id, intent_id, task_id, agent_id, text FROM (SELECT *, row_number() OVER (PARTITION BY task_id ORDER BY id) AS k FROM note
             WHERE task_id IN (SELECT value FROM json_each(?1))) WHERE k <= ?2 ORDER BY task_id, id",
            params![json(tasks), each],
            five,
            note,
        )
    }

    fn notes_page(&self, _: Own, view: &View<'_>, task: &TaskId, after: Option<&NoteId>, limit: u32) -> Result<Vec<Note>, Fault> {
        all(view, NOTES_PAGE, params![task.as_str(), after.map_or(LOW.1, |a| a.as_str()), limit], five, note)
    }

    fn evidence_in(&self, _: Own, view: &View<'_>, task: &TaskId, id: &EvidenceId) -> Result<bool, Fault> {
        view.conn().prepare_cached("SELECT EXISTS (SELECT 1 FROM evidence WHERE id = ?1 AND task_id = ?2)").and_then(|mut st| st.query_row([id.as_str(), task.as_str()], |r| r.get(0))).map_err(fault)
    }

    fn note_in(&self, _: Own, view: &View<'_>, task: &TaskId, id: &NoteId) -> Result<bool, Fault> {
        view.conn().prepare_cached("SELECT EXISTS (SELECT 1 FROM note WHERE id = ?1 AND task_id = ?2)").and_then(|mut st| st.query_row([id.as_str(), task.as_str()], |r| r.get(0))).map_err(fault)
    }

    fn intents_page(&self, _: Own, view: &View<'_>, list: IntentList<'_>, after: Option<(i64, i64, &IntentId)>, epoch: i64, limit: u32) -> Result<Vec<Intent>, Fault> {
        let (rank, no, id) = after.map_or((LOW.0, LOW.0, LOW.1), |(r, n, i)| (r, n, i.as_str()));
        let (project, all_attempts, phase) = match list {
            IntentList::Current(project) => (project, false, 0),
            IntentList::All(project) => (project, true, 0),
            IntentList::CurrentIn(project, Phase::UnderWay) => (project, false, 1),
            IntentList::CurrentIn(project, Phase::Ended) => (project, false, 2),
        };
        all(view, INTENTS_PAGE, params![project.as_str(), rank, no, id, epoch, limit, all_attempts, phase], intent_row, intent)
    }

    fn lines_page(&self, _: Own, view: &View<'_>, intent: &IntentId, after: Option<(i64, &LineId)>, limit: u32) -> Result<Vec<Line>, Fault> {
        let (no, id) = after.map_or(LOW, |(n, i)| (n, i.as_str()));
        all(view, LINES_PAGE, params![intent.as_str(), no, id, limit], line_row, line)
    }

    fn lines_here(&self, _: Own, view: &View<'_>, lines: &[LineId]) -> Result<Vec<LineId>, Fault> {
        all(view, "SELECT l.id FROM json_each(?1) j JOIN line l ON l.id = j.value ORDER BY l.id", [json(lines)], single, |r| id("line", &r.0, LineId::parse))
    }

    fn reviews_of(&self, _: Own, view: &View<'_>, commits: &[(LineId, String)]) -> Result<Vec<Task>, Fault> {
        let pairs: Vec<(&str, &str)> = commits.iter().map(|(l, c)| (l.as_str(), c.as_str())).collect();
        let pairs = serde_json::to_string(&pairs).map_err(|e| Fault::new(FaultKind::Broken, e.to_string()))?;
        all(view, REVIEWS_OF, [pairs], task_row, task)
    }

    fn implementations_page(&self, _: Own, view: &View<'_>, line: &LineId, after: Option<(i64, &TaskId)>, limit: u32) -> Result<Vec<Task>, Fault> {
        let (no, id) = after.map_or(LOW, |(n, i)| (n, i.as_str()));
        all(view, IMPLEMENTATIONS_PAGE, params![line.as_str(), no, id, limit], task_row, task)
    }

    fn deps_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId, Option<TaskState>)>, Fault> {
        all(
            view,
            "SELECT d.task_id, d.after_id, a.state FROM json_each(?1) j JOIN task_dep d ON d.task_id = j.value LEFT JOIN task a ON a.id = d.after_id
             ORDER BY d.task_id, d.after_id",
            [json(tasks)],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
            |(t, a, s)| {
                let state = s.map(|s| from_text("task", "a state", TASK_STATES, &s)).transpose()?;
                Ok((id("task_dep", &t, TaskId::parse)?, id("task_dep", &a, TaskId::parse)?, state))
            },
        )
    }

    fn finding_counts(&self, _: Own, view: &View<'_>, lines: &[LineId]) -> Result<Vec<(LineId, FindingState, bool, i64)>, Fault> {
        all(
            view,
            FINDING_COUNTS,
            [json(lines)],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?, r.get::<_, i64>(3)?)),
            |(l, s, handled, n)| Ok((id("task", &l, LineId::parse)?, from_text("finding", "a state", FINDING_STATES, &s)?, handled, n)),
        )
    }

    fn evidence_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId], by: Option<&AgentId>, each: u32) -> Result<Vec<Evidence>, Fault> {
        all(
            view,
            "SELECT id, task_id, agent_id, command, result FROM (SELECT *, row_number() OVER (PARTITION BY task_id ORDER BY id) AS k FROM evidence
             WHERE task_id IN (SELECT value FROM json_each(?1)) AND (?2 IS NULL OR agent_id = ?2)) WHERE k <= ?3 ORDER BY task_id, id",
            params![json(tasks), by.map(|a| a.as_str()), each],
            five,
            evidence,
        )
    }

    fn evidence_page(&self, _: Own, view: &View<'_>, task: &TaskId, by: Option<&AgentId>, after: Option<&EvidenceId>, limit: u32) -> Result<Vec<Evidence>, Fault> {
        let after = after.map_or(LOW.1, |a| a.as_str());
        match by {
            Some(by) => all(view, EVIDENCE_PAGE_BY, params![task.as_str(), by.as_str(), after, limit], five, evidence),
            None => all(view, EVIDENCE_PAGE, params![task.as_str(), after, limit], five, evidence),
        }
    }

    fn watch(&self, _: Own, f: Box<dyn Fn(WorkChanged) + Send + Sync>) {
        self.on_commit(move |tables| {
            if let Some(notice) = notice(tables) {
                f(notice);
            }
        });
    }
}

/// The one mapping from changed tables, and where their rows are, to `work`'s notice.
fn notice(tables: &[Changed<'_>]) -> Option<WorkChanged> {
    let mut n = WorkChanged::default();
    let mut any = false;
    for t in tables {
        match t.table.to_ascii_lowercase().as_str() {
            "intent" => n.intents = true,
            "team" => n.teams = true,
            "line" => n.lines = true,
            "task" | "task_dep" | "evidence" | "note" => n.tasks = true,
            "finding" => n.findings = true,
            _ => continue,
        }
        any = true;
        // An intent's row is in its project; every other row (completed by its lookup) is in
        // its project and its intent.
        n.places.join(t.rows.places(|v| {
            let project = ProjectId::parse(v.first()?.as_deref()?).ok()?;
            let intent = match v.get(1) {
                Some(i) => Some(IntentId::parse(i.as_deref()?).ok()?),
                None => None,
            };
            Some(Place::intent(project, intent))
        }));
    }
    any.then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// services.md 11.3 step 1: a team's machine is its intent's `machine_id` (data.md 2),
    /// not the `owner` of the unit that wrote the team. A team written in a unit of machine A
    /// for an intent delegated to machine B is B's for every read that names a machine.
    #[test]
    fn a_teams_machine_is_its_intents_column_not_its_owner() {
        use crate::ids::Fresh;
        use workriver_store::{Schema, Version};
        use workriver_unit::{Backend, Side};
        const O: Own = Own(());
        let (a, b_) = (MachineId::parse("0193a000-0000-7000-8000-00000000000a").unwrap(), MachineId::parse("0193a000-0000-7000-8000-00000000000b").unwrap());
        let dir = tempfile::TempDir::new().unwrap();
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        let b = Sqlite::open(&dir.path().join("db.sqlite"), &a, &schema).unwrap();
        let intent = Intent {
            id: IntentId::new(),
            project: ProjectId::new(),
            no: 1,
            title: "t".into(),
            goal: "g".into(),
            state: IntentState::Delegated,
            rank: 1,
            size: None,
            machine: Some(b_.clone()),
            brief: None,
            lead: Model { harness: "claude".into(), model: None },
            supersedes: None,
            split_from: None,
            start_try: 0,
            start_by: None,
            human_try: 0,
            ranked: 1,
            close_note: None,
        };
        b.write(&Side::Project, |u| b.insert_intent(O, u, &intent)).unwrap();
        let t = Team { id: TeamId::new(), intent: intent.id.clone(), machine: b_.clone(), state: TeamState::Starting, lead: None, tried: 0, fail_reason: None, handoff: None };
        b.write(&Side::Machine(a.clone()), |u| b.insert_team(O, u, &t)).unwrap();
        let working = Team { state: TeamState::Working, ..t.clone() };
        b.write(&Side::Machine(a.clone()), |u| b.update_team(O, u, &working)).unwrap();
        b.read(|v| {
            assert_eq!(b.team(O, v, &intent.id, &b_)?, Some(working.clone()));
            assert_eq!(b.team(O, v, &intent.id, &a)?, None);
            assert_eq!(b.teams_in(O, v, &b_, &[TeamState::Working])?, vec![working.clone()]);
            assert!(b.teams_in(O, v, &a, &[TeamState::Working])?.is_empty());
            Ok::<_, Fault>(())
        })
        .unwrap();
    }

    /// The query plan of `sql`: its detail lines.
    fn plan(sql: &str, args: &[&dyn workriver_store::rusqlite::ToSql]) -> Vec<String> {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        st.query_map(args, |r| r.get::<_, String>(3)).unwrap().collect::<SqlResult<Vec<_>>>().unwrap()
    }

    /// The reads a page of a project's merge requests makes, and every page of `work`, seek by an
    /// index and scan no table, and a page sorts nothing (README 9.1 item 34: query plans
    /// asserted).
    #[test]
    fn the_reads_of_a_page_seek_and_never_scan_a_table() {
        let one = json(&["a"]);
        type Args<'a> = Vec<&'a dyn workriver_store::rusqlite::ToSql>;
        let (low, none) = (LOW.0, LOW.1);
        let cases: Vec<(&str, &str, Args<'_>)> = vec![
            ("reviews_of", REVIEWS_OF, vec![&r#"[["a","b"]]"#]),
            ("finding_counts", FINDING_COUNTS, vec![&one]),
            ("implementations_page", IMPLEMENTATIONS_PAGE, vec![&"a", &low, &none, &10]),
            ("intents_page", INTENTS_PAGE, vec![&"p", &low, &low, &none, &5, &10, &false, &1]),
            ("lines_page", LINES_PAGE, vec![&"i", &low, &none, &10]),
            ("tasks_page", TASKS_PAGE, vec![&"i", &3, &"t", &10]),
            ("findings_page", FINDINGS_PAGE, vec![&"t", &3, &"f", &10]),
            ("evidence_page", EVIDENCE_PAGE, vec![&"t", &"e", &10]),
            ("evidence_page_by", EVIDENCE_PAGE_BY, vec![&"t", &"a", &"e", &10]),
            ("notes_page", NOTES_PAGE, vec![&"t", &"n", &10]),
        ];
        for (name, sql, args) in cases {
            let plan = plan(sql, &args);
            let bad: Vec<&String> = plan.iter().filter(|l| (l.starts_with("SCAN") && !l.contains("VIRTUAL TABLE") && !l.contains("CONSTANT")) || (name.contains("_page") && l.contains("TEMP B-TREE"))).collect();
            assert!(bad.is_empty(), "{name}: {plan:?}");
        }
    }

    #[test]
    fn every_state_has_its_text_both_ways() {
        for (k, s) in TASK_STATES {
            assert_eq!(from_text("task", "a state", TASK_STATES, s).unwrap(), *k);
            assert_eq!(text(TASK_STATES, *k), *s);
        }
        assert!(from_text("task", "a state", TASK_STATES, "lost").is_err());
    }
}
