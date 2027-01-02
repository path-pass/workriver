//! The SQLite adapter of `work`'s port, in the store (code.md 4.1 rule 2): what of `work`
//! names SQL, a table or a column. It creates and registers `intent`, `team`, `line`, `task`, `task_dep`,
//! `evidence`, `finding`, `note` and `commit_link` (data.md 6). A team's machine is its intent's
//! `machine_id` (data.md 2; services.md 11.3 step 1).

use std::collections::HashMap;
use std::time::SystemTime;

use rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use crate::store::{NOW, Sqlite, Table, Unit, View, broken, fault, id, json, one};
use workriver_unit::{Fault, FaultKind};

use crate::work::store::{Copied, Decider, Dropped, Ended, Evidence, Finding, FindingState, GateResult, Gates, Intent, IntentState, Phase, Kind, Level, Line, LineState, Note, Outcome, Output, Base, Own, Port, By, Standing, Task, TaskState, Team, TeamState, Times, Use, WaitingGate};
use crate::ids::{AgentId, EvidenceId, FindingId, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, TaskId, TeamId};
use crate::projects::{Model, Size};

const INTENT: Table = Table {
    name: "intent",
    columns: &[
        "id",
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
        "size",
        "findings",
    ],
    key: &["id"],
};
const TEAM: Table = Table {
    name: "team",
    columns: &["id", "created_at", "updated_at", "intent_id", "state", "tried", "fail_reason", "handoff_message_id"],
    key: &["id"],
};
const LINE: Table = Table {
    name: "line",
    columns: &["id", "created_at", "updated_at", "intent_id", "no", "title", "repository_id", "branch", "base", "worktree", "state", "handoff_message_id", "purpose", "ended_by", "ended_at", "ended_why", "left_behind"],
    key: &["id"],
};
const TASK: Table = Table {
    name: "task",
    columns: &[
        "id",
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
        "asked_harness",
        "asked_model",
        "ran_model",
        "delivery_message_id",
        "result",
        "answer_id",
        "card_message_id",
        "subkind",
        "made_by",
        "started_at",
        "delivered_at",
        "counted",
        "dropped_by",
        "dropped_at",
        "dropped_why",
        "options",
        "picked",
        "blocks",
    ],
    key: &["id"],
};
const TASK_DEP: Table = Table { name: "task_dep", columns: &["task_id", "after_id", "main", "created_at"], key: &["task_id", "after_id"] };
/// What a task answers, in the order it was given.
const TASK_CAUSE: Table = Table { name: "task_cause", columns: &["task_id", "no", "finding_id"], key: &["task_id", "no"] };
const OUTPUT: Table = Table { name: "task_output", columns: &["message_id", "created_at", "intent_id", "doc", "version", "title", "task_id", "base_id"], key: &["message_id"] };
/// The versions the teamlead gave a task. One taken away ends, and its row is there again when it is given again.
const INPUT: Table = Table { name: "task_input", columns: &["task_id", "output_id", "created_at", "use", "ended_at"], key: &["task_id", "output_id"] };
const EVIDENCE: Table = Table { name: "evidence", columns: &["id", "created_at", "task_id", "agent_id", "command", "result", "outcome"], key: &["id"] };
const FINDING: Table = Table {
    name: "finding",
    columns: &["id", "created_at", "updated_at", "task_id", "no", "level", "text", "state", "decided_note", "decided_by", "decided_at", "decided_before", "impact", "places", "suggestion", "external"],
    key: &["id"],
};
const NOTE: Table = Table { name: "note", columns: &["id", "created_at", "intent_id", "task_id", "finding_id", "agent_id", "text"], key: &["id"] };
/// The task a commit of the intent is linked to by hand: one, the later link in place of the one before.
/// One taken back ends; `by`: who wrote it last.
const COMMIT_LINK: Table = Table { name: "commit_link", columns: &["intent_id", "hash", "created_at", "task_id", "by", "ended_at"], key: &["intent_id", "hash"] };

/// The tables `work` registers at schema version 1.
pub const V1: &[Table] = &[INTENT, TEAM, LINE, TASK, TASK_DEP, TASK_CAUSE, OUTPUT, INPUT, EVIDENCE, FINDING, NOTE, COMMIT_LINK];

/// Schema version 1 of `work`'s tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE intent(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, no INTEGER NOT NULL, title TEXT NOT NULL, goal TEXT NOT NULL, state TEXT NOT NULL,
            rank INTEGER NOT NULL, machine_id TEXT, brief TEXT, lead_harness TEXT NOT NULL, lead_model TEXT,
            supersedes TEXT, split_from TEXT, start_try INTEGER NOT NULL, start_by TEXT, close_note TEXT,
            size TEXT, findings TEXT NOT NULL,
            CHECK (machine_id IS NOT NULL OR state NOT IN ('delegated', 'done')));
         CREATE UNIQUE INDEX intent_no ON intent(project_id, no) WHERE supersedes IS NULL;
         CREATE INDEX intent_project ON intent(project_id, no);
         CREATE INDEX intent_rank ON intent(project_id, rank, no, id);
         CREATE INDEX intent_machine ON intent(machine_id, state);
         CREATE UNIQUE INDEX intent_supersedes ON intent(supersedes);
         CREATE INDEX intent_split_from ON intent(split_from);
         CREATE TABLE team(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, state TEXT NOT NULL, tried INTEGER NOT NULL,
            fail_reason TEXT, handoff_message_id TEXT);
         CREATE UNIQUE INDEX team_intent ON team(intent_id);
         CREATE TABLE line(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, no INTEGER NOT NULL, title TEXT NOT NULL, repository_id TEXT NOT NULL,
            branch TEXT NOT NULL, base TEXT NOT NULL, worktree TEXT, state TEXT NOT NULL, handoff_message_id TEXT, purpose TEXT,
            ended_by TEXT, ended_at TEXT, ended_why TEXT, left_behind INTEGER NOT NULL DEFAULT 0);
         CREATE UNIQUE INDEX line_intent ON line(intent_id, no);
         CREATE INDEX line_ended ON line(ended_at);
         CREATE INDEX line_repository ON line(repository_id, state);
         CREATE TABLE task(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, no INTEGER NOT NULL, line_id TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL,
            text TEXT NOT NULL, state TEXT NOT NULL, agent_id TEXT, blind INTEGER NOT NULL, thread_root TEXT NOT NULL,
            reviews TEXT, reviewed_sha TEXT, asked_harness TEXT, asked_model TEXT, ran_model TEXT,
            delivery_message_id TEXT, result TEXT, answer_id TEXT, card_message_id TEXT,
            subkind TEXT, made_by TEXT NOT NULL, started_at TEXT, delivered_at TEXT, counted TEXT,
            dropped_by TEXT, dropped_at TEXT, dropped_why TEXT, options TEXT, picked TEXT, blocks TEXT);
         CREATE UNIQUE INDEX task_intent ON task(intent_id, no);
         CREATE INDEX task_agent ON task(agent_id, blind, state);
         CREATE INDEX task_line ON task(line_id, kind, no, id);
         CREATE INDEX task_reviewed ON task(line_id, reviewed_sha, state);
         CREATE INDEX task_gate_waiting ON task(updated_at, id) WHERE kind = 'gate' AND state = 'waiting';
         CREATE TABLE task_dep(
            task_id TEXT NOT NULL, after_id TEXT NOT NULL, main INTEGER NOT NULL, created_at TEXT NOT NULL,
            PRIMARY KEY (task_id, after_id));
         CREATE TABLE task_cause(
            task_id TEXT NOT NULL, no INTEGER NOT NULL, finding_id TEXT NOT NULL,
            PRIMARY KEY (task_id, no));
         CREATE INDEX task_cause_finding ON task_cause(finding_id, task_id);
         CREATE TABLE task_output(
            message_id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, intent_id TEXT NOT NULL,
            doc INTEGER NOT NULL, version INTEGER NOT NULL, title TEXT NOT NULL, task_id TEXT NOT NULL, base_id TEXT,
            UNIQUE (intent_id, doc, version));
         CREATE INDEX task_output_task ON task_output(task_id);
         CREATE TABLE task_input(
            task_id TEXT NOT NULL, output_id TEXT NOT NULL, created_at TEXT NOT NULL, use TEXT NOT NULL, ended_at TEXT,
            PRIMARY KEY (task_id, output_id));
         CREATE INDEX task_input_output ON task_input(output_id);
         CREATE TABLE evidence(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL,
            task_id TEXT NOT NULL, agent_id TEXT NOT NULL, command TEXT NOT NULL, result TEXT NOT NULL, outcome TEXT);
         CREATE INDEX evidence_task ON evidence(task_id, id);
         CREATE INDEX evidence_writer ON evidence(task_id, agent_id, id);
         CREATE TABLE finding(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            task_id TEXT NOT NULL, no INTEGER NOT NULL, level TEXT NOT NULL, text TEXT NOT NULL, state TEXT NOT NULL,
            decided_note TEXT, decided_by TEXT, decided_at TEXT, decided_before TEXT, impact TEXT NOT NULL, places TEXT NOT NULL, suggestion TEXT, external TEXT);
         CREATE UNIQUE INDEX finding_task ON finding(task_id, no);
         CREATE TABLE note(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL,
            intent_id TEXT NOT NULL, task_id TEXT, finding_id TEXT, agent_id TEXT, text TEXT NOT NULL);
         CREATE INDEX note_task ON note(task_id, id);
         CREATE TABLE commit_link(
            intent_id TEXT NOT NULL, hash TEXT NOT NULL, created_at TEXT NOT NULL, task_id TEXT NOT NULL, \"by\" TEXT NOT NULL, ended_at TEXT,
            PRIMARY KEY (intent_id, hash));",
    )
}

/// A row that is not a record `work` writes.
/// One update of one row that must be here.
fn opt<T, E>(table: &str, s: Option<String>, parse: impl Fn(&str) -> Result<T, E>) -> Result<Option<T>, Fault> {
    s.map(|s| id(table, &s, &parse)).transpose()
}

fn machine(table: &str, s: &str) -> Result<MachineId, Fault> {
    MachineId::parse(s).map_err(|_| broken(table, "a machine that is not one"))
}

fn text<T: Copy + PartialEq>(pairs: &[(T, &'static str)], v: T) -> &'static str {
    pairs.iter().find(|(k, _)| *k == v).map(|(_, s)| *s).expect("a value with no text")
}

fn from_text<T: Copy>(table: &str, what: &str, pairs: &[(T, &'static str)], s: &str) -> Result<T, Fault> {
    pairs.iter().find(|(_, t)| *t == s).map(|(k, _)| *k).ok_or_else(|| broken(table, what))
}

const INTENT_STATES: &[(IntentState, &str)] = &[(IntentState::Draft, "draft"), (IntentState::Delegated, "delegated"), (IntentState::Done, "done"), (IntentState::Abandoned, "abandoned")];
const TEAM_STATES: &[(TeamState, &str)] =
    &[(TeamState::Starting, "starting"), (TeamState::Working, "working"), (TeamState::Finished, "finished"), (TeamState::Stopped, "stopped"), (TeamState::Failed, "failed")];
const LINE_STATES: &[(LineState, &str)] = &[(LineState::Open, "open"), (LineState::Closed, "closed"), (LineState::Dropped, "dropped")];
const STANDINGS_OF: &[(Standing, &str)] = &[(Standing::Working, "working"), (Standing::Waiting, "waiting"), (Standing::Unreviewed, "unreviewed"), (Standing::Ready, "ready")];
const KINDS: &[(Kind, &str)] = &[(Kind::Implement, "implement"), (Kind::Review, "review"), (Kind::Tests, "tests"), (Kind::Gate, "gate"), (Kind::Design, "design"), (Kind::Research, "research")];
const TASK_STATES: &[(TaskState, &str)] = &[
    (TaskState::Todo, "todo"),
    (TaskState::Doing, "doing"),
    (TaskState::Delivered, "delivered"),
    (TaskState::Dropped, "dropped"),
    (TaskState::Waiting, "waiting"),
    (TaskState::Answered, "answered"),
];
const RESULTS: &[(GateResult, &str)] = &[(GateResult::Done, "done"), (GateResult::Problem, "problem"), (GateResult::Answered, "answered")];
const OUTCOMES: &[(Outcome, &str)] = &[(Outcome::Passed, "passed"), (Outcome::Failed, "failed")];
const USES: &[(Use, &str)] = &[(Use::Input, "input"), (Use::Review, "review"), (Use::Revise, "revise")];
const LEVELS: &[(Level, &str)] = &[(Level::P1, "P1"), (Level::P2, "P2"), (Level::P3, "P3")];
const DECIDERS: &[(Decider, &str)] = &[(Decider::Teamlead, "teamlead"), (Decider::User, "user")];
const FINDING_STATES: &[(FindingState, &str)] = &[(FindingState::Open, "open"), (FindingState::Accepted, "accepted"), (FindingState::Rejected, "rejected"), (FindingState::Deferred, "deferred"), (FindingState::Revised, "revised"), (FindingState::Scheduled, "scheduled"), (FindingState::Done, "done"), (FindingState::Dropped, "dropped")];

/// Reads the rows `sql` selects with `args`, each as `row` makes it, then converts them.
fn all<R, T>(view: &View<'_>, sql: &str, args: impl rusqlite::Params, row: fn(&Row<'_>) -> SqlResult<R>, convert: fn(R) -> Result<T, Fault>) -> Result<Vec<T>, Fault> {
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map(args, row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(convert).collect()
}

fn first<R, T>(view: &View<'_>, sql: &str, args: impl rusqlite::Params, row: fn(&Row<'_>) -> SqlResult<R>, convert: fn(R) -> Result<T, Fault>) -> Result<Option<T>, Fault> {
    view.conn().query_row(sql, args, row).optional().map_err(fault)?.map(convert).transpose()
}

// --- intent ---

const INTENT_COLUMNS: &str = "id, project_id, no, title, goal, state, rank, machine_id, brief, lead_harness, lead_model, supersedes, split_from, start_try, start_by, close_note, size, findings";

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
    lead_harness: String,
    lead_model: Option<String>,
    supersedes: Option<String>,
    split_from: Option<String>,
    start_try: i64,
    start_by: Option<String>,
    close_note: Option<String>,
    size: Option<String>,
    findings: String,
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
        size: r.get(16)?,
        findings: r.get(17)?,
    })
}

fn intent(r: IntentRow) -> Result<Intent, Fault> {
    const T: &str = "intent";
    let start_by = r.start_by.as_deref().map(|s| by_of(T, s)).transpose()?;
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
        lead: Model { harness: r.lead_harness, model: r.lead_model },
        supersedes: opt(T, r.supersedes, IntentId::parse)?,
        split_from: opt(T, r.split_from, IntentId::parse)?,
        start_try: r.start_try,
        start_by,
        close_note: r.close_note,
        findings: from_text(T, "who decides its findings", DECIDERS, &r.findings)?,
    })
}

fn by_of(table: &str, s: &str) -> Result<By, Fault> {
    if s == "human" { Ok(By::Human) } else { id(table, s, AgentId::parse).map(By::Agent) }
}

fn by_text(b: &By) -> String {
    match b {
        By::Human => "human".to_string(),
        By::Agent(a) => a.to_string(),
    }
}

// --- team ---

/// A team's columns, its machine its intent's (data.md 2): read from `team t JOIN intent i`.
const TEAM_COLUMNS: &str = "t.id, i.machine_id, t.intent_id, t.state, t.tried, t.fail_reason, t.handoff_message_id";
const TEAMS: &str = "team t JOIN intent i ON i.id = t.intent_id";

type TeamRow = (String, String, String, String, i64, Option<String>, Option<String>);

fn team_row(r: &Row<'_>) -> SqlResult<TeamRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
}

fn team(r: TeamRow) -> Result<Team, Fault> {
    const T: &str = "team";
    let (id_, machine_id, intent, state, tried, fail_reason, handoff) = r;
    Ok(Team {
        id: id(T, &id_, TeamId::parse)?,
        intent: id(T, &intent, IntentId::parse)?,
        machine: machine(T, &machine_id)?,
        state: from_text(T, "a state", TEAM_STATES, &state)?,
        tried,
        fail_reason,
        handoff: opt(T, handoff, MessageId::parse)?,
    })
}

// --- line ---

const LINE_COLUMNS: &str = "id, intent_id, no, title, repository_id, branch, base, worktree, state, handoff_message_id, purpose, ended_by, ended_at, ended_why";

type LineRow = (String, String, i64, String, String, String, String, Option<String>, String, Option<String>, Option<String>, (Option<String>, Option<String>, Option<String>));

fn line_row(r: &Row<'_>) -> SqlResult<LineRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, (r.get(11)?, r.get(12)?, r.get(13)?)))
}

fn line(r: LineRow) -> Result<Line, Fault> {
    const T: &str = "line";
    let (id_, intent, no, title, repository, branch, base, worktree, state, handoff, purpose, ended) = r;
    Ok(Line {
        id: id(T, &id_, LineId::parse)?,
        intent: id(T, &intent, IntentId::parse)?,
        no,
        title,
        repository: id(T, &repository, RepositoryId::parse)?,
        branch,
        base,
        worktree,
        state: from_text(T, "a state", LINE_STATES, &state)?,
        handoff: opt(T, handoff, MessageId::parse)?,
        purpose,
        ended: match ended {
            (Some(by), Some(at), why) => Some(Ended { by: by_of(T, &by)?, at, why }),
            _ => None,
        },
    })
}

// --- task ---

const TASK_COLUMNS: &str = "id, intent_id, no, line_id, kind, title, text, state, agent_id, blind, thread_root, reviews, reviewed_sha, \
                            (SELECT json_group_array(finding_id) FROM (SELECT finding_id FROM task_cause c WHERE c.task_id = task.id ORDER BY c.no)), \
                            asked_harness, asked_model, ran_model, delivery_message_id, result, answer_id, card_message_id, \
                            subkind, made_by, created_at, started_at, delivered_at, counted, dropped_by, dropped_at, dropped_why, options, picked, blocks";

struct TaskRow {
    id: String,
    intent: String,
    no: i64,
    line: String,
    kind: String,
    title: String,
    text: String,
    state: String,
    agent: Option<String>,
    blind: bool,
    thread_root: String,
    reviews: Option<String>,
    reviewed_sha: Option<String>,
    causes: String,
    asked_harness: Option<String>,
    asked_model: Option<String>,
    ran_model: Option<String>,
    delivery: Option<String>,
    result: Option<String>,
    answer: Option<String>,
    card: Option<String>,
    subkind: Option<String>,
    made_by: String,
    times: Times,
    counted: Option<String>,
    dropped: (Option<String>, Option<String>, Option<String>),
    options: Option<String>,
    picked: Option<String>,
    blocks: Option<String>,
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
        causes: r.get(13)?,
        asked_harness: r.get(14)?,
        asked_model: r.get(15)?,
        ran_model: r.get(16)?,
        delivery: r.get(17)?,
        result: r.get(18)?,
        answer: r.get(19)?,
        card: r.get(20)?,
        subkind: r.get(21)?,
        made_by: r.get(22)?,
        times: Times { made: r.get(23)?, started: r.get(24)?, delivered: r.get(25)? },
        counted: r.get(26)?,
        dropped: (r.get(27)?, r.get(28)?, r.get(29)?),
        options: r.get(30)?,
        picked: r.get(31)?,
        blocks: r.get(32)?,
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
        line: id(T, &r.line, LineId::parse)?,
        kind: from_text(T, "a kind", KINDS, &r.kind)?,
        title: r.title,
        text: r.text,
        state: from_text(T, "a state", TASK_STATES, &r.state)?,
        agent: opt(T, r.agent, AgentId::parse)?,
        blind: r.blind,
        thread_root: id(T, &r.thread_root, MessageId::parse)?,
        reviews: opt(T, r.reviews, TaskId::parse)?,
        reviewed_sha: r.reviewed_sha,
        causes: of_json::<Vec<String>>(T, "what it answers", &r.causes)?.iter().map(|f| id(T, f, FindingId::parse)).collect::<Result<_, _>>()?,
        asked,
        ran_model: r.ran_model,
        delivery: opt(T, r.delivery, MessageId::parse)?,
        result: r.result.map(|s| from_text(T, "a gate's result", RESULTS, &s)).transpose()?,
        answer: opt(T, r.answer, InputId::parse)?,
        card: opt(T, r.card, MessageId::parse)?,
        subkind: r.subkind,
        made_by: Some(by_of(T, &r.made_by)?),
        times: r.times,
        counted: r.counted.map(|c| of_json(T, "what a delivery counted", &c)).transpose()?,
        options: r.options.map(|o| of_json(T, "what a gate offers", &o)).transpose()?.unwrap_or_default(),
        picked: r.picked,
        blocks: opt(T, r.blocks, TaskId::parse)?,
        dropped: match r.dropped {
            (Some(by), Some(at), Some(why)) => Some(Dropped { by: by_of(T, &by)?, at, why }),
            _ => None,
        },
    })
}

// --- finding, evidence, note ---

const FINDING_BY_ID: &str = "SELECT id, task_id, no, level, text, state, decided_note, impact, places, suggestion, external, decided_by, decided_at, decided_before,
    (SELECT count(*) FROM finding f WHERE f.task_id = finding.task_id AND f.level = finding.level AND f.no <= finding.no) FROM finding WHERE id = ?1";
const UNCHECKED_IN: &str = "SELECT id FROM task WHERE intent_id = ?1 AND kind = 'implement' AND state = 'delivered' AND NOT EXISTS (SELECT 1 FROM evidence e WHERE e.task_id = task.id)";
const CAUSED_BY: &str = "SELECT c.finding_id, t.id FROM task_cause c JOIN task t ON t.id = c.task_id WHERE c.finding_id IN (SELECT value FROM json_each(?1)) ORDER BY c.finding_id, t.no, t.id";

struct FindingRow {
    id: String,
    task: String,
    no: i64,
    level: String,
    text: String,
    state: String,
    decided_note: Option<String>,
    impact: String,
    places: String,
    suggestion: Option<String>,
    external: Option<String>,
    decided: (Option<String>, Option<String>, Option<String>),
    place: i64,
}

/// Each with its place within its level, as `FINDING_BY_ID`'s, counted in one pass.
const FINDINGS_OF: &str = "SELECT id, task_id, no, level, text, state, decided_note, impact, places, suggestion, external, decided_by, decided_at, decided_before,
    row_number() OVER (PARTITION BY task_id, level ORDER BY no) FROM finding WHERE task_id IN (SELECT value FROM json_each(?1)) ORDER BY task_id, no, id";

fn as_json(v: &impl serde::Serialize) -> String {
    serde_json::to_string(v).expect("a list or an object of texts")
}

fn of_json<T: serde::de::DeserializeOwned>(table: &str, what: &str, s: &str) -> Result<T, Fault> {
    serde_json::from_str(s).map_err(|_| broken(table, what))
}

fn finding_row(r: &Row<'_>) -> SqlResult<FindingRow> {
    Ok(FindingRow {
        id: r.get(0)?,
        task: r.get(1)?,
        no: r.get(2)?,
        level: r.get(3)?,
        text: r.get(4)?,
        state: r.get(5)?,
        decided_note: r.get(6)?,
        impact: r.get(7)?,
        places: r.get(8)?,
        suggestion: r.get(9)?,
        external: r.get(10)?,
        decided: (r.get(11)?, r.get(12)?, r.get(13)?),
        place: r.get(14)?,
    })
}

fn finding(r: FindingRow) -> Result<Finding, Fault> {
    const T: &str = "finding";
    Ok(Finding {
        id: id(T, &r.id, FindingId::parse)?,
        task: id(T, &r.task, TaskId::parse)?,
        no: r.no,
        level: from_text(T, "a level", LEVELS, &r.level)?,
        place: r.place,
        text: r.text,
        impact: r.impact,
        places: of_json(T, "its places", &r.places)?,
        suggestion: r.suggestion.map(|s| of_json(T, "a suggestion", &s)).transpose()?,
        external: r.external.map(|s| of_json(T, "an outside number", &s)).transpose()?,
        state: from_text(T, "a state", FINDING_STATES, &r.state)?,
        decided_note: r.decided_note,
        decided_by: r.decided.0.map(|s| by_of(T, &s)).transpose()?,
        decided_at: r.decided.1,
        decided_before: r.decided.2.map(|s| from_text(T, "the state before", FINDING_STATES, &s)).transpose()?,
    })
}

type OutputRow = (String, String, i64, i64, String, String, i64, String, Option<String>, Option<(i64, String)>);

/// Outputs with their task's number and kind, and the version each was made from, where `$cond`.
macro_rules! outputs_where {
    ($cond:literal) => {
        concat!("SELECT o.message_id, o.intent_id, o.doc, o.version, o.title, o.task_id, t.no, t.kind, o.base_id, k.version, k.title
                 FROM task_output o JOIN task t ON t.id = o.task_id LEFT JOIN task_output k ON k.message_id = o.base_id WHERE ", $cond)
    };
}
const OUTPUTS: &str = outputs_where!("o.intent_id = ?1 ORDER BY o.doc, o.version");
const OUTPUTS_OF: &str = outputs_where!("o.task_id IN (SELECT value FROM json_each(?1)) ORDER BY o.doc, o.version");
const VERSIONS_OF: &str = outputs_where!("(o.intent_id, o.doc) IN (SELECT n.intent_id, n.doc FROM task_output n WHERE n.message_id IN (SELECT value FROM json_each(?1))) ORDER BY o.doc, o.version");
const ASKED_ABOUT: &str = "SELECT EXISTS (SELECT 1 FROM task t JOIN task_output o ON o.task_id = t.id JOIN task_input i ON i.output_id = o.message_id AND i.ended_at IS NULL
     JOIN task g ON g.id = i.task_id WHERE t.agent_id = ?1 AND t.blind IN (0, 1) AND g.kind = 'gate' AND g.state IN ('todo', 'waiting'))";
const GIVEN_TO: &str = "SELECT task_id, output_id, use FROM task_input WHERE task_id IN (SELECT value FROM json_each(?1)) AND ended_at IS NULL";
const GIVEN_SOURCES: &str = "SELECT DISTINCT i.task_id, o.task_id FROM task_input i JOIN task_output o ON o.message_id = i.output_id
    WHERE i.task_id IN (SELECT value FROM json_each(?1)) AND i.use IN ('input', 'revise') AND i.ended_at IS NULL ORDER BY i.task_id, o.task_id";
const DOCUMENT_REVIEWS: &str = "SELECT i.task_id, o.task_id FROM task_input i JOIN task_output o ON o.message_id = i.output_id
    WHERE i.task_id IN (SELECT value FROM json_each(?1)) AND i.use = 'review' AND i.ended_at IS NULL";
const FINDING_SOURCES: &str = "SELECT c.task_id, f.task_id FROM task_cause c JOIN finding f ON f.id = c.finding_id
    WHERE c.task_id IN (SELECT value FROM json_each(?1)) GROUP BY c.task_id, f.task_id ORDER BY c.task_id, min(c.no)";
/// An intent's commits linked by hand, by their ids.
const COMMIT_LINKS: &str = "SELECT hash, task_id FROM commit_link WHERE intent_id = ?1 AND ended_at IS NULL ORDER BY hash";

fn output_row(r: &Row<'_>) -> SqlResult<OutputRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get::<_, Option<i64>>(9)?.zip(r.get(10)?)))
}

fn output((message, intent, doc, version, title, task, task_no, kind, base, of): OutputRow) -> Result<Output, Fault> {
    const T: &str = "task_output";
    let base = base.map(|b| -> Result<_, Fault> {
        let (version, title) = of.ok_or_else(|| super::broken(T, &format!("a base, {b},")))?;
        Ok(Base { id: id(T, &b, MessageId::parse)?, version, title })
    }).transpose()?;
    Ok(Output { id: id(T, &message, MessageId::parse)?, intent: id(T, &intent, IntentId::parse)?, doc, version, title, task: id(T, &task, TaskId::parse)?, task_no, gate: from_text("task", "a kind", KINDS, &kind)? == Kind::Gate, base })
}

type EvidenceRow = (String, String, String, String, String, Option<String>);

fn evidence_row(r: &Row<'_>) -> SqlResult<EvidenceRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
}

fn evidence(r: EvidenceRow) -> Result<Evidence, Fault> {
    const T: &str = "evidence";
    let (id_, task, by, command, result, outcome) = r;
    let outcome = outcome.map(|o| from_text(T, "an outcome", OUTCOMES, &o)).transpose()?;
    Ok(Evidence { id: id(T, &id_, EvidenceId::parse)?, task: id(T, &task, TaskId::parse)?, by: id(T, &by, AgentId::parse)?, command, result, outcome })
}

type NoteRow = (String, String, Option<String>, Option<String>, Option<String>, String, String);

const NOTE_COLUMNS: &str = "id, intent_id, task_id, finding_id, agent_id, text, created_at";

fn note(r: NoteRow) -> Result<Note, Fault> {
    const T: &str = "note";
    let (id_, intent, task, finding, by, text, at) = r;
    Ok(Note { id: id(T, &id_, NoteId::parse)?, intent: id(T, &intent, IntentId::parse)?, task: opt(T, task, TaskId::parse)?, finding: opt(T, finding, FindingId::parse)?, by: opt(T, by, AgentId::parse)?.map_or(By::Human, By::Agent), text, at })
}

fn note_row(r: &Row<'_>) -> SqlResult<NoteRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
}

/// A list of texts as a JSON array, for `json_each`: one parameter however long the list.
/// A phase as [`INTENTS`]' `?2` has it.
fn phase_no(phase: Option<Phase>) -> u8 {
    match phase {
        None => 0,
        Some(Phase::UnderWay) => 1,
        Some(Phase::Ended) => 2,
    }
}

/// A project's current attempts in a phase (`?2`: 0 any, 1 under way, 2 ended): what
/// [`INTENTS`] lists and [`INTENT_COUNT`] counts.
macro_rules! current_in_phase {
    () => {
        " FROM intent WHERE project_id = ?1
       AND NOT EXISTS (SELECT 1 FROM intent successor WHERE successor.supersedes = intent.id)
       AND (?2 = 0 OR (?2 = 1) = (state IN ('draft', 'delegated')))"
    };
}

/// A project's intents by rank, then number, then id: current attempts in a phase.
const INTENTS: &str = concat!(
    "SELECT id, project_id, no, title, goal, state, rank, machine_id, brief, lead_harness, lead_model, supersedes, split_from, start_try, start_by, close_note, size, findings",
    current_in_phase!(),
    " ORDER BY rank, no, id"
);

/// How many of a project's current attempts are in a phase.
const INTENT_COUNT: &str = concat!("SELECT count(*)", current_in_phase!());

/// An intent's lines.
const LINES: &str = "SELECT id, intent_id, no, title, repository_id, branch, base, worktree, state, handoff_message_id, purpose, ended_by, ended_at, ended_why
     FROM line WHERE intent_id = ?1 ORDER BY no, id";

/// Where an intent's open lines stand (task-panel.md 2.16, the present version's rule): what waits for
/// someone comes before work going on, and a finding whose every task was dropped waits again.
const STANDINGS: &str = "SELECT l.id, CASE
        WHEN EXISTS (SELECT 1 FROM task t WHERE t.line_id = l.id AND t.state = 'waiting')
          OR EXISTS (SELECT 1 FROM task t JOIN finding f ON f.task_id = t.id WHERE t.line_id = l.id AND (f.state = 'open' OR f.state IN ('accepted', 'revised')
             AND NOT EXISTS (SELECT 1 FROM task_cause c JOIN task x ON x.id = c.task_id WHERE c.finding_id = f.id AND x.state <> 'dropped'))) THEN 'waiting'
        WHEN EXISTS (SELECT 1 FROM task t WHERE t.line_id = l.id AND t.state IN ('todo', 'doing'))
          OR NOT EXISTS (SELECT 1 FROM task t WHERE t.line_id = l.id) THEN 'working'
        WHEN l.branch NOT GLOB 'spike/*' AND NOT EXISTS (SELECT 1 FROM task t WHERE t.line_id = l.id AND t.kind = 'review' AND t.state = 'delivered' AND t.reviewed_sha IS NOT NULL) THEN 'unreviewed'
        ELSE 'ready' END
     FROM line l WHERE l.intent_id = ?1 AND l.state = 'open'";

/// A machine's lines that are copied: open, or ended since. A line has an end when it is not
/// open, so one index serves both.
const COPIED_LINES: &str = "SELECT l.id, l.intent_id, l.no, l.title, l.repository_id, l.branch, l.base, l.worktree, l.state, l.handoff_message_id, l.purpose, l.ended_by, l.ended_at, l.ended_why
     FROM line l JOIN intent i ON i.id = l.intent_id
     WHERE i.machine_id = ?1 AND (l.ended_at IS NULL OR l.ended_at > ?2) AND NOT l.left_behind
     ORDER BY l.repository_id, l.id";

/// An intent's tasks.
const TASKS: &str = "SELECT id, intent_id, no, line_id, kind, title, text, state, agent_id, blind, thread_root, reviews, reviewed_sha,
            (SELECT json_group_array(finding_id) FROM (SELECT finding_id FROM task_cause c WHERE c.task_id = task.id ORDER BY c.no)),
            asked_harness, asked_model, ran_model, delivery_message_id, result, answer_id, card_message_id,
            subkind, made_by, created_at, started_at, delivered_at, counted, dropped_by, dropped_at, dropped_why, options, picked, blocks
     FROM task WHERE intent_id = ?1 ORDER BY no, id";

/// The delivered reviews of (line, commit) pairs, and the tests that named the commit they ran on.
const REVIEWS_OF: &str = "SELECT t.id, t.intent_id, t.no, t.line_id, t.kind, t.title, t.text, t.state, t.agent_id, t.blind, t.thread_root, t.reviews,
            t.reviewed_sha, (SELECT json_group_array(finding_id) FROM (SELECT finding_id FROM task_cause c WHERE c.task_id = t.id ORDER BY c.no)), t.asked_harness, t.asked_model, t.ran_model, t.delivery_message_id, t.result, t.answer_id, t.card_message_id,
            t.subkind, t.made_by, t.created_at, t.started_at, t.delivered_at, t.counted, t.dropped_by, t.dropped_at, t.dropped_why, t.options, t.picked, t.blocks
     FROM json_each(?1) j JOIN task t ON t.line_id = json_extract(j.value, '$[0]') AND t.reviewed_sha = json_extract(j.value, '$[1]')
     WHERE t.kind IN ('review', 'tests') AND t.state = 'delivered' ORDER BY t.no, t.id";

/// The findings of lines' reviews and tests, counted by state and by whether a delivered task fixes them.
const FINDING_COUNTS: &str = "SELECT t.line_id, f.state, EXISTS (SELECT 1 FROM task_cause c JOIN task x ON x.id = c.task_id WHERE c.finding_id = f.id AND x.state = 'delivered') AS handled, count(*)
     FROM json_each(?1) j JOIN task t ON t.line_id = j.value AND t.kind IN ('review', 'tests') JOIN finding f ON f.task_id = t.id
     GROUP BY t.line_id, f.state, handled ORDER BY t.line_id";

/// The implementation tasks of the lines of the list `?1`.
const IMPLEMENTATIONS_OF: &str = "SELECT t.id, t.intent_id, t.no, t.line_id, t.kind, t.title, t.text, t.state, t.agent_id, t.blind, t.thread_root, t.reviews,
            t.reviewed_sha, (SELECT json_group_array(finding_id) FROM (SELECT finding_id FROM task_cause c WHERE c.task_id = t.id ORDER BY c.no)), t.asked_harness, t.asked_model, t.ran_model, t.delivery_message_id, t.result, t.answer_id, t.card_message_id,
            t.subkind, t.made_by, t.created_at, t.started_at, t.delivered_at, t.counted, t.dropped_by, t.dropped_at, t.dropped_why, t.options, t.picked, t.blocks
     FROM json_each(?1) j JOIN task t ON t.line_id = j.value WHERE t.kind = 'implement' ORDER BY t.line_id, t.no, t.id";

/// The findings in one of the states `?2` of the tasks of the intents `?1`.
fn findings_in_sql() -> String {
    // Its place is counted among all of its task's, whatever their states.
    let of = FINDINGS_OF.replace("SELECT value FROM json_each(?1)", "SELECT t.id FROM json_each(?1) j JOIN task t ON t.intent_id = j.value WHERE t.kind IN ('review', 'tests')");
    format!("SELECT * FROM ({of}) WHERE state IN (SELECT value FROM json_each(?2))")
}

/// Every gate waiting for the user, oldest first: those of intents under way in the projects
/// of the list `?1`.
const WAITING_GATES: &str = "SELECT t.id, t.intent_id, t.no, t.line_id, t.kind, t.title, t.text, t.state, t.agent_id, t.blind, t.thread_root, t.reviews,
            t.reviewed_sha, (SELECT json_group_array(finding_id) FROM (SELECT finding_id FROM task_cause c WHERE c.task_id = t.id ORDER BY c.no)), t.asked_harness, t.asked_model, t.ran_model, t.delivery_message_id, t.result, t.answer_id, t.card_message_id,
            t.subkind, t.made_by, t.created_at, t.started_at, t.delivered_at, t.counted, t.dropped_by, t.dropped_at, t.dropped_why, t.options, t.picked, t.blocks, t.updated_at
     FROM task t INDEXED BY task_gate_waiting JOIN intent i ON i.id = t.intent_id
     WHERE t.kind = 'gate' AND t.state = 'waiting' AND i.state IN ('draft', 'delegated')
       AND i.project_id IN (SELECT value FROM json_each(?1)) ORDER BY t.updated_at, t.id";

/// What follows each intent of a list: per (intent, follower), whether it supersedes it.
const FOLLOWERS: &str = "SELECT j.value, i.id, i.supersedes IS j.value FROM json_each(?1) j JOIN intent i ON i.supersedes = j.value OR i.split_from = j.value
     ORDER BY 1, 2";

/// The present attempt of a project's intent number.
const INTENT_BY_NO: &str = "SELECT id, project_id, no, title, goal, state, rank, machine_id, brief, lead_harness, lead_model, supersedes, split_from, start_try, start_by, close_note, size, findings
     FROM intent WHERE project_id = ?1 AND no = ?2
       AND NOT EXISTS (SELECT 1 FROM intent successor WHERE successor.supersedes = intent.id)";

/// An intent's tasks counted by state.
const TASK_COUNTS: &str = "SELECT state, count(*) FROM task WHERE intent_id = ?1 GROUP BY state ORDER BY state";

/// The intents of a list of ids.
fn intents_in_sql() -> String {
    format!("SELECT {INTENT_COLUMNS} FROM intent WHERE id IN (SELECT value FROM json_each(?1))")
}

/// The tasks of these intents to do that an agent holds.
fn held_in_sql() -> String {
    format!("SELECT {TASK_COLUMNS} FROM task WHERE intent_id IN (SELECT value FROM json_each(?1)) AND agent_id IS NOT NULL AND state IN ('todo', 'doing') ORDER BY no, id")
}

/// Every intent of a project.
fn all_intents_sql() -> String {
    format!("SELECT {INTENT_COLUMNS} FROM intent WHERE project_id = ?1")
}

/// The delegated intents of these projects.
fn delegated_in_sql() -> String {
    format!("SELECT {INTENT_COLUMNS} FROM intent WHERE project_id IN (SELECT value FROM json_each(?1)) AND state = 'delegated' ORDER BY no, id")
}

/// When the last gate before a task the agent holds ended.
const GATE_ENDED: &str = "SELECT max(g.updated_at) FROM task t JOIN task_dep d ON d.task_id = t.id JOIN task g ON g.id = d.after_id
     WHERE t.agent_id = ?1 AND t.blind IN (0, 1) AND t.state IN ('todo', 'doing') AND g.kind = 'gate' AND g.state IN ('answered', 'dropped')";

/// Whether a gate of an intent waits, and when the last of them ended.
const GATES_IN: &str = "SELECT ifnull(max(state = 'waiting'), 0), max(CASE WHEN state IN ('answered', 'dropped') THEN updated_at END)
     FROM task WHERE intent_id = ?1 AND kind = 'gate'";

/// The tasks of a list of ids.
fn tasks_in_sql() -> String {
    format!("SELECT {TASK_COLUMNS} FROM task WHERE id IN (SELECT value FROM json_each(?1))")
}

/// A line's merge gates that are not dropped.
fn merge_gates_sql() -> String {
    format!("SELECT {TASK_COLUMNS} FROM task WHERE line_id = ?1 AND kind = 'gate' AND subkind = 'merge' AND state <> 'dropped' ORDER BY no, id")
}

/// Whether a commit has the user's yes on any line of a repository and base: a yes is an answer, and a gate
/// answered is never dropped.
const AGREED_TO_MERGE: &str = "SELECT EXISTS (SELECT 1 FROM line l JOIN task t ON t.line_id = l.id
     WHERE l.repository_id = ?1 AND l.base = ?2 AND t.reviewed_sha = ?3 AND t.kind = 'gate' AND t.subkind = 'merge' AND t.result = 'done')";

/// An intent's task by its number.
fn task_by_no_sql() -> String {
    format!("SELECT {TASK_COLUMNS} FROM task WHERE intent_id = ?1 AND no = ?2")
}

fn gate_row(r: &Row<'_>) -> SqlResult<(TaskRow, String)> {
    Ok((task_row(r)?, r.get(33)?))
}

/// A gate waiting and its card: the card is kept in the unit that makes it wait, so one
/// waiting without one is a fault.
fn waiting_gate(r: (TaskRow, String)) -> Result<WaitingGate, Fault> {
    let task = task(r.0)?;
    let card = task.card.clone().ok_or_else(|| Fault::new(FaultKind::Broken, format!("gate {} waits with no card", task.id)))?;
    Ok(WaitingGate { card, task, since: r.1 })
}

fn count_row(r: &Row<'_>) -> SqlResult<(String, i64)> {
    Ok((r.get(0)?, r.get(1)?))
}

fn task_count(r: (String, i64)) -> Result<(TaskState, i64), Fault> {
    Ok((from_text("task", "state", TASK_STATES, &r.0)?, r.1))
}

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
                    "INSERT INTO intent(id, created_at, updated_at, project_id, no, title, goal, state, rank, machine_id, brief,
                                        lead_harness, lead_model, supersedes, split_from, start_try, start_by, close_note, size, findings)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)"
                ),
                params![
                    i.id.as_str(),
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
                    i.start_by.as_ref().map(by_text),
                    i.close_note,
                    i.size.map(Size::letter),
                    text(DECIDERS, i.findings)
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
                            close_note = ?14, size = ?15, findings = ?16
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
                    i.start_by.as_ref().map(by_text),
                    i.close_note,
                    i.size.map(Size::letter),
                    text(DECIDERS, i.findings)
                ],
            )
            .map_err(fault)?;
        one(n, "intent")
    }

    fn intent(&self, _: Own, view: &View<'_>, id: &IntentId) -> Result<Option<Intent>, Fault> {
        first(view, &format!("SELECT {INTENT_COLUMNS} FROM intent WHERE id = ?1"), [id.as_str()], intent_row, intent)
    }

    fn last_intent_no(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(no) FROM intent WHERE project_id = ?1", [project.as_str()], number).map_err(fault)
    }

    fn followers(&self, _: Own, view: &View<'_>, intents: &[IntentId]) -> Result<Vec<(IntentId, IntentId, bool)>, Fault> {
        all(view, FOLLOWERS, [json(intents)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?)), |(of, by, supersedes)| {
            Ok((id("intent", &of, IntentId::parse)?, id("intent", &by, IntentId::parse)?, supersedes))
        })
    }

    fn intents_in(&self, _: Own, view: &View<'_>, ids: &[IntentId]) -> Result<Vec<Intent>, Fault> {
        all(view, &intents_in_sql(), [json(ids)], intent_row, intent)
    }

    fn intent_by_no(&self, _: Own, view: &View<'_>, project: &ProjectId, no: i64) -> Result<Option<Intent>, Fault> {
        first(view, INTENT_BY_NO, params![project.as_str(), no], intent_row, intent)
    }

    fn delegated_to(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<IntentId>, Fault> {
        all(view, "SELECT id FROM intent WHERE machine_id = ?1 AND state = 'delegated' ORDER BY created_at, id", [machine.as_str()], single, |r| id("intent", &r.0, IntentId::parse))
    }

    fn insert_team(&self, _: Own, unit: &mut Unit<'_>, t: &Team) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO team(id, created_at, updated_at, intent_id, state, tried, fail_reason, handoff_message_id)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6)"
                ),
                params![
                    t.id.as_str(),
                    t.intent.as_str(),
                    text(TEAM_STATES, t.state),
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
                &format!("UPDATE team SET updated_at = {NOW}, state = ?2, tried = ?3, fail_reason = ?4, handoff_message_id = ?5 WHERE id = ?1"),
                params![t.id.as_str(), text(TEAM_STATES, t.state), t.tried, t.fail_reason, t.handoff.as_ref().map(|m| m.as_str())],
            )
            .map_err(fault)?;
        one(n, "team")
    }

    fn teams_of(&self, _: Own, view: &View<'_>, intents: &[IntentId]) -> Result<Vec<Team>, Fault> {
        all(view, &format!("SELECT {TEAM_COLUMNS} FROM {TEAMS} WHERE t.intent_id IN (SELECT value FROM json_each(?1))"), [json(intents)], team_row, team)
    }

    fn team(&self, _: Own, view: &View<'_>, intent: &IntentId, machine: &MachineId) -> Result<Option<Team>, Fault> {
        first(view, &format!("SELECT {TEAM_COLUMNS} FROM {TEAMS} WHERE t.intent_id = ?1 AND i.machine_id = ?2"), params![intent.as_str(), machine.as_str()], team_row, team)
    }

    fn insert_line(&self, _: Own, unit: &mut Unit<'_>, l: &Line) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO line(id, created_at, updated_at, intent_id, no, title, repository_id, branch, base, worktree, state, handoff_message_id, purpose)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
                ),
                params![
                    l.id.as_str(),
                    l.intent.as_str(),
                    l.no,
                    l.title,
                    l.repository.as_str(),
                    l.branch,
                    l.base,
                    l.worktree,
                    text(LINE_STATES, l.state),
                    l.handoff.as_ref().map(|m| m.as_str()),
                    l.purpose
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_line(&self, _: Own, unit: &mut Unit<'_>, l: &Line) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE line SET updated_at = {NOW}, title = ?2, branch = ?3, base = ?4, worktree = ?5, state = ?6, handoff_message_id = ?7, purpose = ?8,
                    ended_by = CASE WHEN ?6 = 'open' THEN NULL ELSE ended_by END, ended_at = CASE WHEN ?6 = 'open' THEN NULL ELSE ended_at END,
                    ended_why = CASE WHEN ?6 = 'open' THEN NULL ELSE ended_why END, left_behind = CASE WHEN ?6 = 'open' THEN 0 ELSE left_behind END WHERE id = ?1"),
                params![l.id.as_str(), l.title, l.branch, l.base, l.worktree, text(LINE_STATES, l.state), l.handoff.as_ref().map(|m| m.as_str()), l.purpose],
            )
            .map_err(fault)?;
        one(n, "line")
    }

    fn end_line(&self, _: Own, unit: &mut Unit<'_>, id: &LineId, to: LineState, by: &By, handoff: Option<&MessageId>, why: Option<&str>) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE line SET updated_at = {NOW}, state = ?2, ended_by = ?3, ended_at = {NOW}, ended_why = ?4, handoff_message_id = ?5 WHERE id = ?1"),
                params![id.as_str(), text(LINE_STATES, to), by_text(by), why, handoff.map(|m| m.as_str())],
            )
            .map_err(fault)?;
        one(n, "line")
    }

    fn line(&self, _: Own, view: &View<'_>, id: &LineId) -> Result<Option<Line>, Fault> {
        first(view, &format!("SELECT {LINE_COLUMNS} FROM line WHERE id = ?1"), [id.as_str()], line_row, line)
    }

    fn lines_in(&self, _: Own, view: &View<'_>, ids: &[LineId]) -> Result<Vec<Line>, Fault> {
        all(view, &format!("SELECT {LINE_COLUMNS} FROM line WHERE id IN (SELECT value FROM json_each(?1))"), [json(ids)], line_row, line)
    }

    fn last_line_no(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(no) FROM line WHERE intent_id = ?1", [intent.as_str()], number).map_err(fault)
    }

    fn open_line_in(&self, _: Own, view: &View<'_>, repository: &RepositoryId) -> Result<bool, Fault> {
        Ok(view.conn().query_row("SELECT 1 FROM line WHERE repository_id = ?1 AND state = 'open' LIMIT 1", [repository.as_str()], |_| Ok(())).optional().map_err(fault)?.is_some())
    }

    fn leave_lines(&self, _: Own, unit: &mut Unit<'_>, repository: &RepositoryId) -> Result<(), Fault> {
        unit.conn().execute("UPDATE line SET left_behind = 1 WHERE repository_id = ?1 AND state != 'open'", [repository.as_str()]).map_err(fault)?;
        Ok(())
    }

    fn leave_lines_of(&self, _: Own, unit: &mut Unit<'_>, intent: &IntentId) -> Result<(), Fault> {
        unit.conn().execute("UPDATE line SET left_behind = 1 WHERE intent_id = ?1", [intent.as_str()]).map_err(fault)?;
        Ok(())
    }

    fn left_behind(&self, _: Own, view: &View<'_>, id: &LineId) -> Result<bool, Fault> {
        view.conn().query_row("SELECT left_behind FROM line WHERE id = ?1", [id.as_str()], |r| r.get(0)).map_err(fault)
    }

    fn copied_lines(&self, _: Own, view: &View<'_>, machine: &MachineId, since: SystemTime) -> Result<Vec<Copied>, Fault> {
        // As `NOW` writes a time, so the two compare as text.
        let since = humantime::format_rfc3339_millis(since).to_string();
        all(view, COPIED_LINES, params![machine.as_str(), since], |r| Ok((line_row(r)?, r.get::<_, Option<String>>(12)?)), |(row, ended_at)| {
            let ended_at = ended_at.map(|t| humantime::parse_rfc3339(&t).map_err(|_| broken("line", "a time"))).transpose()?;
            Ok(Copied { line: line(row)?, ended_at })
        })
    }

    fn insert_task(&self, _: Own, unit: &mut Unit<'_>, t: &Task) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO task(id, created_at, updated_at, intent_id, no, line_id, kind, title, text, state, agent_id, blind,
                                      thread_root, reviews, reviewed_sha, asked_harness, asked_model, ran_model,
                                      delivery_message_id, result, answer_id, card_message_id, subkind, made_by, options, blocks)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)"
                ),
                params![
                    t.id.as_str(),
                    t.intent.as_str(),
                    t.no,
                    t.line.as_str(),
                    text(KINDS, t.kind),
                    t.title,
                    t.text,
                    text(TASK_STATES, t.state),
                    t.agent.as_ref().map(|x| x.as_str()),
                    t.blind,
                    t.thread_root.as_str(),
                    t.reviews.as_ref().map(|x| x.as_str()),
                    t.reviewed_sha,
                    t.asked.as_ref().map(|m| m.harness.as_str()),
                    t.asked.as_ref().and_then(|m| m.model.as_deref()),
                    t.ran_model,
                    t.delivery.as_ref().map(|x| x.as_str()),
                    t.result.map(|r| text(RESULTS, r)),
                    t.answer.as_ref().map(|x| x.as_str()),
                    t.card.as_ref().map(|x| x.as_str()),
                    t.subkind,
                    t.made_by.as_ref().map(by_text),
                    (!t.options.is_empty()).then(|| as_json(&t.options)),
                    t.blocks.as_ref().map(|x| x.as_str())
                ],
            )
            .map_err(fault)?;
        for (no, f) in t.causes.iter().enumerate() {
            unit.conn().execute("INSERT INTO task_cause(task_id, finding_id, no) VALUES (?1, ?2, ?3)", params![t.id.as_str(), f.as_str(), no as i64]).map_err(fault)?;
        }
        Ok(())
    }

    fn update_task(&self, _: Own, unit: &mut Unit<'_>, t: &Task) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE task SET updated_at = {NOW}, line_id = ?2, title = ?3, text = ?4, state = ?5, agent_id = ?6,
                            reviews = ?7, reviewed_sha = ?8, asked_harness = ?9, asked_model = ?10, ran_model = ?11,
                            delivery_message_id = ?12, result = ?13, answer_id = ?14, card_message_id = ?15, counted = ?16, options = ?17, picked = ?18,
                            started_at = CASE WHEN ?5 = 'doing' THEN coalesce(started_at, {NOW}) ELSE started_at END,
                            delivered_at = CASE WHEN ?5 = 'delivered' THEN coalesce(delivered_at, {NOW}) ELSE delivered_at END
                     WHERE id = ?1"
                ),
                params![
                    t.id.as_str(),
                    t.line.as_str(),
                    t.title,
                    t.text,
                    text(TASK_STATES, t.state),
                    t.agent.as_ref().map(|x| x.as_str()),
                    t.reviews.as_ref().map(|x| x.as_str()),
                    t.reviewed_sha,
                    t.asked.as_ref().map(|m| m.harness.as_str()),
                    t.asked.as_ref().and_then(|m| m.model.as_deref()),
                    t.ran_model,
                    t.delivery.as_ref().map(|x| x.as_str()),
                    t.result.map(|r| text(RESULTS, r)),
                    t.answer.as_ref().map(|x| x.as_str()),
                    t.card.as_ref().map(|x| x.as_str()),
                    t.counted.as_ref().map(|c| serde_json::json!(c).to_string()),
                    (!t.options.is_empty()).then(|| as_json(&t.options)),
                    t.picked
                ],
            )
            .map_err(fault)?;
        one(n, "task")
    }

    fn drop_task(&self, _: Own, unit: &mut Unit<'_>, id: &TaskId, by: &By, why: &str) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE task SET updated_at = {NOW}, state = ?2, dropped_by = ?3, dropped_at = {NOW}, dropped_why = ?4 WHERE id = ?1"),
                params![id.as_str(), text(TASK_STATES, TaskState::Dropped), by_text(by), why],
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
        all(view, &format!("SELECT {TASK_COLUMNS} FROM task WHERE agent_id = ?1 AND blind IN (0, 1) AND state = 'doing' ORDER BY no, id"), [agent.as_str()], task_row, task)
    }

    fn doing_in(&self, _: Own, view: &View<'_>, agents: &[AgentId]) -> Result<Vec<Task>, Fault> {
        all(
            view,
            &format!("SELECT {TASK_COLUMNS} FROM task WHERE agent_id IN (SELECT value FROM json_each(?1)) AND blind IN (0, 1) AND state = 'doing' ORDER BY no, id"),
            [json(agents)],
            task_row,
            task,
        )
    }

    fn held_by(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault> {
        all(view, &format!("SELECT {TASK_COLUMNS} FROM task WHERE agent_id = ?1 AND blind IN (0, 1) AND state IN ('todo', 'doing') ORDER BY no, id"), [agent.as_str()], task_row, task)
    }

    fn asked_about(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        view.conn().query_row(ASKED_ABOUT, [agent.as_str()], |r| r.get(0)).map_err(fault)
    }

    fn gate_ended(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Option<SystemTime>, Fault> {
        let at: Option<String> = view.conn().query_row(GATE_ENDED, [agent.as_str()], |r| r.get(0)).map_err(fault)?;
        at.map(|t| humantime::parse_rfc3339(&t).map_err(|_| broken("task", "a time"))).transpose()
    }

    fn gates_in(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Gates, Fault> {
        let (waits, ended): (bool, Option<String>) = view.conn().query_row(GATES_IN, [intent.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).map_err(fault)?;
        Ok(Gates { waits, ended: ended.map(|t| humantime::parse_rfc3339(&t).map_err(|_| broken("task", "a time"))).transpose()? })
    }

    fn unchecked_in(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<TaskId>, Fault> {
        all(view, UNCHECKED_IN, [intent.as_str()], |r| r.get::<_, String>(0), |t| id("task", &t, TaskId::parse))
    }

    fn held_in(&self, _: Own, view: &View<'_>, intents: &[IntentId]) -> Result<Vec<Task>, Fault> {
        all(view, &held_in_sql(), [json(intents)], task_row, task)
    }

    fn all_intents(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Vec<Intent>, Fault> {
        all(view, &all_intents_sql(), [project.as_str()], intent_row, intent)
    }

    fn delegated_in(&self, _: Own, view: &View<'_>, projects: &[ProjectId]) -> Result<Vec<Intent>, Fault> {
        all(view, &delegated_in_sql(), [json(projects)], intent_row, intent)
    }

    fn put_dep(&self, _: Own, unit: &mut Unit<'_>, task: &TaskId, after: &TaskId, main: bool) -> Result<(), Fault> {
        unit.conn()
            .execute(&format!("INSERT INTO task_dep(task_id, after_id, main, created_at) VALUES (?1, ?2, ?3, {NOW})"), params![task.as_str(), after.as_str(), main])
            .map_err(fault)?;
        Ok(())
    }

    fn insert_finding(&self, _: Own, unit: &mut Unit<'_>, f: &Finding) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO finding(id, created_at, updated_at, task_id, no, level, text, state, decided_note, impact, places, suggestion, external)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
                ),
                params![
                    f.id.as_str(),
                    f.task.as_str(),
                    f.no,
                    text(LEVELS, f.level),
                    f.text,
                    text(FINDING_STATES, f.state),
                    f.decided_note,
                    f.impact,
                    as_json(&f.places),
                    f.suggestion.as_ref().map(as_json),
                    f.external.as_ref().map(as_json)
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn decide_finding(&self, _: Own, unit: &mut Unit<'_>, id: &FindingId, to: FindingState, by: &By, note: Option<&str>, before: Option<FindingState>) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE finding SET updated_at = {NOW}, state = ?2, decided_by = ?3, decided_at = {NOW}, decided_note = ?4, decided_before = ?5 WHERE id = ?1"),
                params![id.as_str(), text(FINDING_STATES, to), by_text(by), note, before.map(|s| text(FINDING_STATES, s))],
            )
            .map_err(fault)?;
        one(n, "finding")
    }

    fn move_findings(&self, _: Own, unit: &mut Unit<'_>, ids: &[FindingId], to: FindingState) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(&format!("UPDATE finding SET updated_at = {NOW}, state = ?2 WHERE id IN (SELECT value FROM json_each(?1))"), params![json(ids), text(FINDING_STATES, to)])
            .map_err(fault)?;
        if n == ids.len() { Ok(()) } else { Err(broken("finding", "a row that is not here")) }
    }

    fn findings_in(&self, _: Own, view: &View<'_>, intents: &[IntentId], states: &[FindingState]) -> Result<Vec<Finding>, Fault> {
        let states: Vec<&str> = states.iter().map(|s| text(FINDING_STATES, *s)).collect();
        all(view, &findings_in_sql(), [json(intents), json(&states)], finding_row, finding)
    }

    fn finding(&self, _: Own, view: &View<'_>, id: &FindingId) -> Result<Option<Finding>, Fault> {
        first(view, FINDING_BY_ID, [id.as_str()], finding_row, finding)
    }

    fn insert_output(&self, _: Own, unit: &mut Unit<'_>, message: &MessageId, task: &Task, title: &str, base: Option<&Output>) -> Result<(), Fault> {
        let sql = format!("INSERT INTO task_output(message_id, created_at, intent_id, doc, version, title, task_id, base_id)
                           VALUES (?1, {NOW}, ?2, COALESCE(?5, (SELECT COALESCE(MAX(doc), 0) + 1 FROM task_output WHERE intent_id = ?2)),
                                   (SELECT COALESCE(MAX(version), 0) + 1 FROM task_output WHERE intent_id = ?2 AND doc = ?5), ?3, ?4, ?6)");
        one(unit.conn().execute(&sql, params![message.as_str(), task.intent.as_str(), title, task.id.as_str(), base.map(|b| b.doc), base.map(|b| b.id.as_str())]).map_err(fault)?, "task_output")
    }

    fn output(&self, _: Own, view: &View<'_>, id: &MessageId) -> Result<Option<Output>, Fault> {
        first(view, outputs_where!("o.message_id = ?1"), [id.as_str()], output_row, output)
    }

    fn outputs(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<Output>, Fault> {
        all(view, OUTPUTS, [intent.as_str()], output_row, output)
    }

    fn outputs_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<Output>, Fault> {
        all(view, OUTPUTS_OF, [json(tasks)], output_row, output)
    }

    fn versions_of(&self, _: Own, view: &View<'_>, ids: &[MessageId]) -> Result<Vec<Output>, Fault> {
        all(view, VERSIONS_OF, [json(ids)], output_row, output)
    }

    fn give(&self, _: Own, unit: &mut Unit<'_>, task: &TaskId, used: Use, outputs: &[MessageId]) -> Result<(), Fault> {
        let ended = format!("UPDATE task_input SET ended_at = {NOW} WHERE task_id = ?1 AND use = ?2 AND ended_at IS NULL AND output_id NOT IN (SELECT value FROM json_each(?3))");
        unit.conn().execute(&ended, params![task.as_str(), text(USES, used), json(outputs)]).map_err(fault)?;
        let given = format!("INSERT INTO task_input(task_id, output_id, created_at, use) SELECT ?1, value, {NOW}, ?2 FROM json_each(?3) WHERE true
                             ON CONFLICT(task_id, output_id) DO UPDATE SET ended_at = NULL,
                                 use = CASE WHEN ended_at IS NULL AND excluded.use = 'input' THEN use ELSE excluded.use END");
        unit.conn().execute(&given, params![task.as_str(), text(USES, used), json(outputs)]).map_err(fault)?;
        Ok(())
    }

    fn given_to(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, MessageId, Use)>, Fault> {
        const T: &str = "task_input";
        let row = |r: &Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?));
        all(view, GIVEN_TO, [json(tasks)], row, |(task, output, used)| Ok((id(T, &task, TaskId::parse)?, id(T, &output, MessageId::parse)?, from_text(T, "a use", USES, &used)?)))
    }

    fn given_sources(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId)>, Fault> {
        let row = |r: &Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
        all(view, GIVEN_SOURCES, [json(tasks)], row, |(task, source)| Ok((id("task_input", &task, TaskId::parse)?, id("task_output", &source, TaskId::parse)?)))
    }

    fn document_reviews(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId)>, Fault> {
        let row = |r: &Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
        all(view, DOCUMENT_REVIEWS, [json(tasks)], row, |(review, source)| Ok((id("task_input", &review, TaskId::parse)?, id("task_output", &source, TaskId::parse)?)))
    }

    fn finding_sources(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId)>, Fault> {
        let row = |r: &Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
        all(view, FINDING_SOURCES, [json(tasks)], row, |(task, source)| Ok((id("task_cause", &task, TaskId::parse)?, id("finding", &source, TaskId::parse)?)))
    }

    fn link_commit(&self, _: Own, unit: &mut Unit<'_>, task: &Task, hash: &str, by: &By) -> Result<(), Fault> {
        let sql = format!("INSERT INTO commit_link(intent_id, hash, created_at, task_id, \"by\") VALUES (?1, ?2, {NOW}, ?3, ?4)
                           ON CONFLICT(intent_id, hash) DO UPDATE SET created_at = excluded.created_at, task_id = excluded.task_id, \"by\" = excluded.\"by\", ended_at = NULL");
        unit.conn().execute(&sql, params![task.intent.as_str(), hash, task.id.as_str(), by_text(by)]).map_err(fault)?;
        Ok(())
    }

    fn unlink_commit(&self, _: Own, unit: &mut Unit<'_>, intent: &IntentId, hash: &str, by: &By) -> Result<(), Fault> {
        let sql = format!("UPDATE commit_link SET ended_at = {NOW}, \"by\" = ?3 WHERE intent_id = ?1 AND hash = ?2 AND ended_at IS NULL");
        one(unit.conn().execute(&sql, params![intent.as_str(), hash, by_text(by)]).map_err(fault)?, "commit_link")
    }

    fn commit_links(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<(String, TaskId)>, Fault> {
        all(view, COMMIT_LINKS, [intent.as_str()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)), |(hash, task)| Ok((hash, id("commit_link", &task, TaskId::parse)?)))
    }

    fn insert_evidence(&self, _: Own, unit: &mut Unit<'_>, e: &Evidence) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO evidence(id, created_at, task_id, agent_id, command, result, outcome) VALUES (?1, {NOW}, ?2, ?3, ?4, ?5, ?6)"),
                params![e.id.as_str(), e.task.as_str(), e.by.as_str(), e.command, e.result, e.outcome.map(|o| text(OUTCOMES, o))],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn insert_note(&self, _: Own, unit: &mut Unit<'_>, id: &NoteId, task: &Task, finding: Option<&FindingId>, by: &By, text: &str) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO note(id, created_at, intent_id, task_id, finding_id, agent_id, text) VALUES (?1, {NOW}, ?2, ?3, ?4, ?5, ?6)"),
                params![id.as_str(), task.intent.as_str(), task.id.as_str(), finding.map(FindingId::as_str), match by { By::Agent(a) => Some(a.as_str()), By::Human => None }, text],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn live_teams_of(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<IntentId>, Fault> {
        all(view, &format!("SELECT t.intent_id FROM {TEAMS} WHERE i.machine_id = ?1 AND t.state IN ('starting', 'working', 'failed') ORDER BY t.created_at, t.id"), [machine.as_str()], single, |r| id("intent", &r.0, IntentId::parse))
    }

    fn open_line(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Option<Line>, Fault> {
        first(view, &format!("SELECT {LINE_COLUMNS} FROM line WHERE intent_id = ?1 AND state = 'open' ORDER BY no, id LIMIT 1"), [intent.as_str()], line_row, line)
    }

    fn tasks(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<Task>, Fault> {
        all(view, TASKS, [intent.as_str()], task_row, task)
    }

    fn tasks_in(&self, _: Own, view: &View<'_>, ids: &[TaskId]) -> Result<Vec<Task>, Fault> {
        all(view, &tasks_in_sql(), [json(ids)], task_row, task)
    }

    fn task_by_no(&self, _: Own, view: &View<'_>, intent: &IntentId, no: i64) -> Result<Option<Task>, Fault> {
        first(view, &task_by_no_sql(), params![intent.as_str(), no], task_row, task)
    }

    fn task_counts(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<(TaskState, i64)>, Fault> {
        all(view, TASK_COUNTS, [intent.as_str()], count_row, task_count)
    }

    fn waiting_gates(&self, _: Own, view: &View<'_>, projects: &[ProjectId]) -> Result<Vec<WaitingGate>, Fault> {
        all(view, WAITING_GATES, [json(projects)], gate_row, waiting_gate)
    }

    fn unsettled_task(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Option<Task>, Fault> {
        first(view, &format!("SELECT {TASK_COLUMNS} FROM task WHERE intent_id = ?1 AND state NOT IN ('delivered', 'dropped', 'answered') ORDER BY no, id LIMIT 1"), [intent.as_str()], task_row, task)
    }

    fn todo_gates_on(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<TaskId>, Fault> {
        all(
            view,
            "SELECT t.id FROM task t JOIN intent i ON i.id = t.intent_id WHERE i.machine_id = ?1 AND i.state = 'delegated' AND t.kind = 'gate' AND t.state = 'todo' ORDER BY i.created_at, i.id, t.no, t.id",
            [machine.as_str()],
            single,
            |r| id("task", &r.0, TaskId::parse),
        )
    }

    fn findings_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<Finding>, Fault> {
        all(view, FINDINGS_OF, [json(tasks)], finding_row, finding)
    }

    fn caused_by(&self, _: Own, view: &View<'_>, findings: &[FindingId]) -> Result<Vec<(FindingId, TaskId)>, Fault> {
        let ids = json(&findings.iter().map(FindingId::as_str).collect::<Vec<_>>());
        let row = |r: &Row<'_>| Ok((r.get(0)?, r.get(1)?));
        all(view, CAUSED_BY, [ids], row, |(f, t): (String, String)| Ok((id("task", &f, FindingId::parse)?, id("task", &t, TaskId::parse)?)))
    }

    fn latest_notes(&self, _: Own, view: &View<'_>, intent: &IntentId, by: &AgentId, limit: u32) -> Result<Vec<Note>, Fault> {
        all(view, &format!("SELECT {NOTE_COLUMNS} FROM note WHERE intent_id=?1 AND agent_id=?2 AND task_id IS NOT NULL AND finding_id IS NULL
            ORDER BY created_at DESC, id DESC LIMIT ?3"), params![intent.as_str(),by.as_str(),limit], note_row, note)
    }

    fn note(&self, _: Own, view: &View<'_>, id: &NoteId) -> Result<Option<Note>, Fault> {
        first(view, &format!("SELECT {NOTE_COLUMNS} FROM note WHERE id = ?1"), [id.as_str()], note_row, note)
    }

    fn notes_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<Note>, Fault> {
        all(view, &format!("SELECT {NOTE_COLUMNS} FROM note WHERE task_id IN (SELECT value FROM json_each(?1)) ORDER BY task_id, id"), [json(tasks)], note_row, note)
    }

    fn intents(&self, _: Own, view: &View<'_>, project: &ProjectId, phase: Option<Phase>) -> Result<Vec<Intent>, Fault> {
        all(view, INTENTS, params![project.as_str(), phase_no(phase)], intent_row, intent)
    }

    fn intent_count(&self, _: Own, view: &View<'_>, project: &ProjectId, phase: Phase) -> Result<u32, Fault> {
        view.conn().query_row(INTENT_COUNT, params![project.as_str(), phase_no(Some(phase))], |r| r.get(0)).map_err(fault)
    }

    fn lines(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<Line>, Fault> {
        all(view, LINES, [intent.as_str()], line_row, line)
    }

    fn standings(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<HashMap<LineId, Standing>, Fault> {
        let all = all(view, STANDINGS, [intent.as_str()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)), |(l, s)| Ok((id("line", &l, LineId::parse)?, from_text("line", "where it stands", STANDINGS_OF, &s)?)))?;
        Ok(all.into_iter().collect())
    }

    fn reviews_of(&self, _: Own, view: &View<'_>, commits: &[(LineId, String)]) -> Result<Vec<Task>, Fault> {
        let pairs: Vec<(&str, &str)> = commits.iter().map(|(l, c)| (l.as_str(), c.as_str())).collect();
        let pairs = serde_json::to_string(&pairs).map_err(|e| Fault::new(FaultKind::Broken, e.to_string()))?;
        all(view, REVIEWS_OF, [pairs], task_row, task)
    }

    fn merge_gates(&self, _: Own, view: &View<'_>, line: &LineId) -> Result<Vec<Task>, Fault> {
        all(view, &merge_gates_sql(), [line.as_str()], task_row, task)
    }

    fn agreed_to_merge(&self, _: Own, view: &View<'_>, repository: &RepositoryId, base: &str, commit: &str) -> Result<bool, Fault> {
        view.conn().query_row(AGREED_TO_MERGE, params![repository.as_str(), base, commit], |r| r.get(0)).map_err(fault)
    }

    fn implementations_of(&self, _: Own, view: &View<'_>, lines: &[LineId]) -> Result<Vec<Task>, Fault> {
        all(view, IMPLEMENTATIONS_OF, [json(lines)], task_row, task)
    }

    fn deps_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId, Option<TaskState>)>, Fault> {
        all(
            view,
            "SELECT d.task_id, d.after_id, a.state FROM json_each(?1) j JOIN task_dep d ON d.task_id = j.value LEFT JOIN task a ON a.id = d.after_id
             ORDER BY d.task_id, d.main DESC, d.after_id",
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

    fn evidence(&self, _: Own, view: &View<'_>, id: &EvidenceId) -> Result<Option<Evidence>, Fault> {
        first(view, "SELECT id, task_id, agent_id, command, result, outcome FROM evidence WHERE id = ?1", [id.as_str()], evidence_row, evidence)
    }

    fn evidence_of(&self, _: Own, view: &View<'_>, tasks: &[TaskId], by: Option<&AgentId>) -> Result<Vec<Evidence>, Fault> {
        all(
            view,
            "SELECT id, task_id, agent_id, command, result, outcome FROM evidence WHERE task_id IN (SELECT value FROM json_each(?1)) AND (?2 IS NULL OR agent_id = ?2) ORDER BY task_id, id",
            params![json(tasks), by.map(|a| a.as_str())],
            evidence_row,
            evidence,
        )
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

    /// A value left out of its table of texts is a mistake of this code, and stops where it is met.
    #[test]
    #[should_panic(expected = "a value with no text")]
    fn a_value_left_out_of_its_texts_is_not_written() {
        text(&KINDS[1..], Kind::Implement);
    }

    /// The query plan of `sql`: its detail lines, over `work`'s tables alone (a gate's card is
    /// its task's column, not a read of chat's).
    fn plan(sql: &str, args: &[&dyn rusqlite::ToSql]) -> Vec<String> {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        st.query_map(args, |r| r.get::<_, String>(3)).unwrap().collect::<SqlResult<Vec<_>>>().unwrap()
    }

    /// `work`'s reads of a list seek by an index and scan no table, and a list's own read sorts
    /// nothing (README 9.1 item 34: query plans asserted).
    #[test]
    fn the_reads_of_a_list_seek_and_never_scan_a_table() {
        let one = json(&["a"]);
        let (intents_in, tasks_in, task_by_no, merge_gates) = (intents_in_sql(), tasks_in_sql(), task_by_no_sql(), merge_gates_sql());
        let (held_in, delegated_in, findings_in, all_intents) = (held_in_sql(), delegated_in_sql(), findings_in_sql(), all_intents_sql());
        type Args<'a> = Vec<&'a dyn rusqlite::ToSql>;
        let cases: Vec<(&str, &str, Args<'_>, bool)> = vec![
            ("reviews_of", REVIEWS_OF, vec![&r#"[["a","b"]]"#], false),
            ("finding_counts", FINDING_COUNTS, vec![&one], false),
            ("implementations_of", IMPLEMENTATIONS_OF, vec![&one], false),
            ("merge_gates", &merge_gates, vec![&"l"], false),
            ("agreed_to_merge", AGREED_TO_MERGE, vec![&"r", &"main", &"c"], false),
            ("intents", INTENTS, vec![&"p", &1], true),
            ("intent_count", INTENT_COUNT, vec![&"p", &1], false),
            ("lines", LINES, vec![&"i"], true),
            ("standings", STANDINGS, vec![&"i"], true),
            ("tasks", TASKS, vec![&"i"], true),
            ("copied_lines", COPIED_LINES, vec![&"m", &"2026"], false),
            ("intents_in", &intents_in, vec![&one], false),
            ("followers", FOLLOWERS, vec![&one], false),
            ("intent_by_no", INTENT_BY_NO, vec![&"p", &1], false),
            ("tasks_in", &tasks_in, vec![&one], false),
            ("task_by_no", &task_by_no, vec![&"i", &1], false),
            ("held_in", &held_in, vec![&one], false),
            ("delegated_in", &delegated_in, vec![&one], false),
            ("all_intents", &all_intents, vec![&"p"], false),
            ("task_counts", TASK_COUNTS, vec![&"i"], false),
            ("unchecked_in", UNCHECKED_IN, vec![&"i"], false),
            ("outputs", OUTPUTS, vec![&"i"], true),
            ("outputs_of", OUTPUTS_OF, vec![&one], false),
            ("versions_of", VERSIONS_OF, vec![&one], false),
            ("given_to", GIVEN_TO, vec![&one], false),
            ("given_sources", GIVEN_SOURCES, vec![&one], false),
            ("document_reviews", DOCUMENT_REVIEWS, vec![&one], false),
            ("finding_sources", FINDING_SOURCES, vec![&one], false),
            ("commit_links", COMMIT_LINKS, vec![&"i"], true),
            ("asked_about", ASKED_ABOUT, vec![&"a"], false),
            ("gates_in", GATES_IN, vec![&"i"], false),
            ("caused_by", CAUSED_BY, vec![&one], false),
            ("findings_of", FINDINGS_OF, vec![&one], false),
            ("findings_in", &findings_in, vec![&one, &one], false),
        ];
        // A window function's rows, found by an index already, are gone over as "(subquery-N)": no table.
        for (name, sql, args, sorted) in cases {
            let plan = plan(sql, &args);
            let bad: Vec<&String> = plan.iter().filter(|l| (l.starts_with("SCAN") && !l.contains("VIRTUAL TABLE") && !l.contains("CONSTANT") && !l.starts_with("SCAN (subquery-")) || (sorted && l.contains("TEMP B-TREE"))).collect();
            assert!(bad.is_empty(), "{name}: {plan:?}");
        }
        // Each finding's place is counted in one pass over the rows, not by a query of its own.
        let plan_of_findings = plan(FINDINGS_OF, &[&one]);
        assert!(!plan_of_findings.iter().any(|l| l.contains("CORRELATED")), "{plan_of_findings:?}");
        // The gates waiting are read whole: the partial index holds them and nothing else,
        // in the order they are read; each one's intent by its key.
        let plan_of_gates = plan(WAITING_GATES, &[&one]);
        assert_eq!(plan_of_gates[..2], ["SCAN t USING INDEX task_gate_waiting", "SEARCH i USING INDEX sqlite_autoindex_intent_1 (id=?)"], "{plan_of_gates:?}");
        assert!(!plan_of_gates.iter().any(|l| l.contains("TEMP B-TREE")), "{plan_of_gates:?}");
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
