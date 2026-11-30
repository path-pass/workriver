//! The SQLite adapter of `merges`: the only code of `merges` that names the store, SQL, a
//! table or a column. It creates and registers `merge` (the project stream's) and
//! `merge_request` and `merge_result` (machine streams'; data.md 6). A request's and a
//! result's machine is the row's `owner`; a result is keyed by its request and `owner`.

use workriver_store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use workriver_store::{Sqlite, Streams, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use super::store::{Merge, MergeRequest, MergeResult, MergeState, MergesChanged, Outcome, Own, Port, RequestState, Way};
use crate::ids::{BadId, IntentId, LineId, MachineId, MergeId, MergeRequestId, ProjectId, RepositoryId};

const MERGE_REQUEST: Table = Table {
    name: "merge_request",
    columns: &["id", "owner", "created_at", "updated_at", "line_id", "intent_id", "repository_id", "branch", "head_sha", "state"],
    key: &["id"],
    streams: Streams::Machine,
};
const MERGE: Table = Table {
    name: "merge",
    columns: &["id", "owner", "created_at", "updated_at", "request_id", "request_sha", "state", "note", "queue_no", "project_id"],
    key: &["id"],
    streams: Streams::Project,
};
const MERGE_RESULT: Table = Table {
    name: "merge_result",
    columns: &["request_id", "owner", "created_at", "repository_id", "request_sha", "outcome", "merged_sha", "how", "note", "with_turn"],
    key: &["request_id", "owner"],
    streams: Streams::Machine,
};

/// The synced tables `merges` registers at schema version 1.
pub const V1: &[Table] = &[MERGE_REQUEST, MERGE, MERGE_RESULT];

/// Schema version 1 of `merges`' tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE merge_request(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            line_id TEXT NOT NULL, intent_id TEXT NOT NULL, repository_id TEXT NOT NULL, branch TEXT NOT NULL,
            head_sha TEXT NOT NULL, state TEXT NOT NULL);
         CREATE INDEX merge_request_intent ON merge_request(intent_id, id);
         CREATE TABLE merge(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            request_id TEXT NOT NULL, request_sha TEXT NOT NULL, state TEXT NOT NULL, note TEXT,
            queue_no INTEGER NOT NULL, project_id TEXT NOT NULL);
         CREATE INDEX merge_request_of ON merge(request_id, created_at);
         CREATE INDEX merge_queue ON merge(project_id, queue_no, request_id);
         CREATE INDEX merge_queue_no ON merge(queue_no);
         CREATE TABLE merge_result(
            request_id TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL, repository_id TEXT NOT NULL,
            request_sha TEXT NOT NULL, outcome TEXT NOT NULL, merged_sha TEXT, how TEXT, note TEXT,
            with_turn INTEGER NOT NULL, PRIMARY KEY (request_id, owner));",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

fn broken(table: &str, what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a {table} row with {what} that merges does not write"))
}

fn one(changed: usize, table: &str) -> Result<(), Fault> {
    match changed {
        1 => Ok(()),
        n => Err(Fault::new(FaultKind::Broken, format!("an update of one {table} row changed {n}"))),
    }
}

fn id<T>(table: &str, s: &str, parse: impl Fn(&str) -> Result<T, BadId>) -> Result<T, Fault> {
    parse(s).map_err(|_| broken(table, "an id not in its canonical spelling"))
}

fn machine(table: &str, s: &str) -> Result<MachineId, Fault> {
    MachineId::parse(s).map_err(|_| broken(table, "an owner that is not a machine"))
}

/// The record's machine must be the one the unit writes for.
fn own(unit: &Unit<'_>, table: &str, machine: &MachineId) -> Result<(), Fault> {
    if unit.owner() != machine.as_str() {
        return Err(Fault::new(FaultKind::Refused, format!("a {table} of machine {machine} written in a unit of another side")));
    }
    Ok(())
}

fn request_state(s: RequestState) -> &'static str {
    match s {
        RequestState::Requested => "requested",
        RequestState::Withdrawn => "withdrawn",
    }
}

fn merge_state(s: MergeState) -> &'static str {
    match s {
        MergeState::Queued => "queued",
        MergeState::Turn => "turn",
        MergeState::Returned => "returned",
    }
}

fn way(w: Way) -> &'static str {
    match w {
        Way::FastForward => "fast-forward",
        Way::MergeCommit => "merge-commit",
        Way::Other => "other",
    }
}

// --- merge_request ---

const REQUEST_COLUMNS: &str = "id, owner, line_id, intent_id, repository_id, branch, head_sha, state";

type RequestRow = (String, String, String, String, String, String, String, String);

fn request_row(r: &Row<'_>) -> SqlResult<RequestRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
}

fn request(r: RequestRow) -> Result<MergeRequest, Fault> {
    const T: &str = "merge_request";
    let (id_, owner, line, intent, repository, branch, head_sha, state) = r;
    let state = match state.as_str() {
        "requested" => RequestState::Requested,
        "withdrawn" => RequestState::Withdrawn,
        _ => return Err(broken(T, "a state")),
    };
    Ok(MergeRequest {
        id: id(T, &id_, MergeRequestId::parse)?,
        line: id(T, &line, LineId::parse)?,
        intent: id(T, &intent, IntentId::parse)?,
        repository: id(T, &repository, RepositoryId::parse)?,
        branch,
        head_sha,
        state,
        machine: machine(T, &owner)?,
    })
}

// --- merge ---

const MERGE_COLUMNS: &str = "m.id, m.request_id, m.request_sha, m.state, m.note, m.queue_no, m.project_id";

type MergeRow = (String, String, String, String, Option<String>, i64, String);

fn merge_row(r: &Row<'_>, at: usize) -> SqlResult<MergeRow> {
    Ok((r.get(at)?, r.get(at + 1)?, r.get(at + 2)?, r.get(at + 3)?, r.get(at + 4)?, r.get(at + 5)?, r.get(at + 6)?))
}

fn merge(r: MergeRow) -> Result<Merge, Fault> {
    const T: &str = "merge";
    let (id_, request, request_sha, state, note, queue_no, project) = r;
    let state = match state.as_str() {
        "queued" => MergeState::Queued,
        "turn" => MergeState::Turn,
        "returned" => MergeState::Returned,
        _ => return Err(broken(T, "a state")),
    };
    Ok(Merge { id: id(T, &id_, MergeId::parse)?, request: id(T, &request, MergeRequestId::parse)?, request_sha, state, note, queue_no, project: id(T, &project, ProjectId::parse)? })
}

// --- merge_result ---

type ResultRow = (String, String, String, String, String, Option<String>, Option<String>, Option<String>, bool);

fn result(r: ResultRow) -> Result<MergeResult, Fault> {
    const T: &str = "merge_result";
    let (request, owner, repository, request_sha, outcome, merged_sha, how, note, with_turn) = r;
    let outcome = match (outcome.as_str(), merged_sha, how.as_deref(), note) {
        ("merged", Some(sha), Some(how), None) => Outcome::Merged {
            sha,
            how: match how {
                "fast-forward" => Way::FastForward,
                "merge-commit" => Way::MergeCommit,
                "other" => Way::Other,
                _ => return Err(broken(T, "a way of merging")),
            },
        },
        ("failed", None, None, Some(note)) => Outcome::Failed { note },
        _ => return Err(broken(T, "an outcome")),
    };
    Ok(MergeResult { request: id(T, &request, MergeRequestId::parse)?, machine: machine(T, &owner)?, repository: id(T, &repository, RepositoryId::parse)?, request_sha, outcome, with_turn })
}

fn requests(view: &View<'_>, sql: &str, args: impl workriver_store::rusqlite::Params) -> Result<Vec<MergeRequest>, Fault> {
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map(args, request_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(request).collect()
}

/// A list of ids as a JSON array, for `json_each`.
fn json<T: std::fmt::Display>(items: &[T]) -> String {
    serde_json::Value::from(items.iter().map(|i| i.to_string()).collect::<Vec<_>>()).to_string()
}

// A page starts at its place by an index: a range on the key, from values the caller gives
// (`work::Page` 1, 6). The first page passes the lowest place there is: no number is below
// `i64::MIN` and no id is below the empty text. Never a nullable cursor in an `OR`, which
// the planner cannot seek with.

/// The lowest place: before every row.
const LOW: (i64, &str) = (i64::MIN, "");

/// A page of an intent's requests, after a request.
const REQUESTS_PAGE: &str = "SELECT id, owner, line_id, intent_id, repository_id, branch, head_sha, state FROM merge_request
     WHERE intent_id = ?1 AND id > ?2 ORDER BY id LIMIT ?3";

/// A page of an intent's requests with no `merge` row, after a request.
// ponytail: walks the intent's queued requests between the position and the next unqueued one (about 27,000 VM steps at 2,000); upgrade path: an owner's derive step run by the store inside an apply, keeping a local index of unqueued requests to seek.
const UNQUEUED_PAGE: &str = "SELECT r.id, r.owner, r.line_id, r.intent_id, r.repository_id, r.branch, r.head_sha, r.state FROM merge_request r
     WHERE r.intent_id = ?1 AND r.id > ?2 AND NOT EXISTS (SELECT 1 FROM merge m WHERE m.request_id = r.id)
     ORDER BY r.id LIMIT ?3";

/// A page of a project's queue, after a place in it.
const QUEUED_PAGE: &str = "SELECT r.id, r.owner, r.line_id, r.intent_id, r.repository_id, r.branch, r.head_sha, r.state,
            m.id, m.request_id, m.request_sha, m.state, m.note, m.queue_no, m.project_id
     FROM merge m JOIN merge_request r ON r.id = m.request_id
     WHERE m.project_id = ?1 AND (m.queue_no, m.request_id) > (?2, ?3)
     ORDER BY m.queue_no, m.request_id LIMIT ?4";

/// The first request with no `merge` row of each intent, none when it has none (left out in
/// Rust: a `WHERE` on the alias would run the subquery a second time).
// ponytail: walks each intent's queued requests up to its first unqueued one; upgrade path as at UNQUEUED_PAGE.
const FIRST_UNQUEUED: &str = "SELECT j.value, (SELECT r.id FROM merge_request r WHERE r.intent_id = j.value
            AND NOT EXISTS (SELECT 1 FROM merge m WHERE m.request_id = r.id) ORDER BY r.id LIMIT 1)
     FROM json_each(?1) j";

/// The results of requests, each its own machine's.
const RESULTS_OF: &str = "SELECT x.request_id, x.owner, x.repository_id, x.request_sha, x.outcome, x.merged_sha, x.how, x.note, x.with_turn
     FROM json_each(?1) j JOIN merge_request r ON r.id = j.value JOIN merge_result x ON x.request_id = r.id AND x.owner = r.owner";

impl Port for Sqlite {
    fn insert_request(&self, _: Own, unit: &mut Unit<'_>, r: &MergeRequest) -> Result<(), Fault> {
        own(unit, "merge request", &r.machine)?;
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO merge_request(id, owner, created_at, updated_at, line_id, intent_id, repository_id, branch, head_sha, state)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8)"
                ),
                params![r.id.as_str(), unit.owner(), r.line.as_str(), r.intent.as_str(), r.repository.as_str(), r.branch, r.head_sha, request_state(r.state)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_request(&self, _: Own, unit: &mut Unit<'_>, r: &MergeRequest) -> Result<(), Fault> {
        own(unit, "merge request", &r.machine)?;
        let n = unit.conn().execute(&format!("UPDATE merge_request SET updated_at = {NOW}, state = ?2 WHERE id = ?1"), params![r.id.as_str(), request_state(r.state)]).map_err(fault)?;
        one(n, "merge_request")
    }

    fn request(&self, _: Own, view: &View<'_>, id: &MergeRequestId) -> Result<Option<MergeRequest>, Fault> {
        view.conn().query_row(&format!("SELECT {REQUEST_COLUMNS} FROM merge_request WHERE id = ?1"), [id.as_str()], request_row).optional().map_err(fault)?.map(request).transpose()
    }

    fn requests_page(&self, _: Own, view: &View<'_>, intent: &IntentId, after: Option<&MergeRequestId>, limit: u32) -> Result<Vec<MergeRequest>, Fault> {
        requests(view, REQUESTS_PAGE, params![intent.as_str(), after.map_or(LOW.1, |a| a.as_str()), limit])
    }

    fn unsettled(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<bool, Fault> {
        let found = view
            .conn()
            .query_row(
                "SELECT 1 FROM merge_request r WHERE r.intent_id = ?1 AND r.state = 'requested'
                   AND NOT EXISTS (SELECT 1 FROM merge_result x WHERE x.request_id = r.id AND x.owner = r.owner) LIMIT 1",
                [intent.as_str()],
                |_| Ok(()),
            )
            .optional()
            .map_err(fault)?;
        Ok(found.is_some())
    }

    fn insert_merge(&self, _: Own, unit: &mut Unit<'_>, m: &Merge) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO merge(id, owner, created_at, updated_at, request_id, request_sha, state, note, queue_no, project_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8)"
                ),
                params![m.id.as_str(), unit.owner(), m.request.as_str(), m.request_sha, merge_state(m.state), m.note, m.queue_no, m.project.as_str()],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_merge(&self, _: Own, unit: &mut Unit<'_>, m: &Merge) -> Result<(), Fault> {
        let n = unit.conn().execute(&format!("UPDATE merge SET updated_at = {NOW}, state = ?2, note = ?3 WHERE id = ?1"), params![m.id.as_str(), merge_state(m.state), m.note]).map_err(fault)?;
        one(n, "merge")
    }

    fn merge_of(&self, _: Own, view: &View<'_>, request: &MergeRequestId) -> Result<Option<Merge>, Fault> {
        view.conn()
            .query_row(&format!("SELECT {MERGE_COLUMNS} FROM merge m WHERE m.request_id = ?1 ORDER BY m.queue_no, m.id LIMIT 1"), [request.as_str()], |r| merge_row(r, 0))
            .optional()
            .map_err(fault)?
            .map(merge)
            .transpose()
    }

    fn last_queue_no(&self, _: Own, view: &View<'_>) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(queue_no) FROM merge", [], |r| r.get(0)).map_err(fault)
    }

    fn queued(&self, _: Own, view: &View<'_>, project: &ProjectId, after: Option<(i64, &MergeRequestId)>, limit: u32) -> Result<Vec<(MergeRequest, Merge)>, Fault> {
        let (no, id) = after.map_or(LOW, |(n, i)| (n, i.as_str()));
        let mut st = view.conn().prepare_cached(QUEUED_PAGE).map_err(fault)?;
        let rows = st
            .query_map(params![project.as_str(), no, id, limit], |r| Ok((request_row(r)?, merge_row(r, 8)?)))
            .map_err(fault)?
            .collect::<SqlResult<Vec<_>>>()
            .map_err(fault)?;
        rows.into_iter().map(|(r, m)| Ok((request(r)?, merge(m)?))).collect()
    }

    fn insert_result(&self, _: Own, unit: &mut Unit<'_>, r: &MergeResult) -> Result<(), Fault> {
        own(unit, "merge result", &r.machine)?;
        let (outcome, merged_sha, how, note) = match &r.outcome {
            Outcome::Merged { sha, how } => ("merged", Some(sha.as_str()), Some(way(*how)), None),
            Outcome::Failed { note } => ("failed", None, None, Some(note.as_str())),
        };
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO merge_result(request_id, owner, created_at, repository_id, request_sha, outcome, merged_sha, how, note, with_turn)
                     VALUES (?1, ?2, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
                ),
                params![r.request.as_str(), unit.owner(), r.repository.as_str(), r.request_sha, outcome, merged_sha, how, note, r.with_turn],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn result(&self, _: Own, view: &View<'_>, request: &MergeRequestId, machine: &MachineId) -> Result<Option<MergeResult>, Fault> {
        view.conn()
            .query_row(
                "SELECT request_id, owner, repository_id, request_sha, outcome, merged_sha, how, note, with_turn FROM merge_result WHERE request_id = ?1 AND owner = ?2",
                params![request.as_str(), machine.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
            )
            .optional()
            .map_err(fault)?
            .map(result)
            .transpose()
    }

    fn unqueued_page(&self, _: Own, view: &View<'_>, intent: &IntentId, after: Option<&MergeRequestId>, limit: u32) -> Result<Vec<MergeRequest>, Fault> {
        requests(view, UNQUEUED_PAGE, params![intent.as_str(), after.map_or(LOW.1, |a| a.as_str()), limit])
    }

    fn first_unqueued(&self, _: Own, view: &View<'_>, intents: &[IntentId]) -> Result<Vec<(IntentId, MergeRequestId)>, Fault> {
        let mut st = view.conn().prepare_cached(FIRST_UNQUEUED).map_err(fault)?;
        let rows = st.query_map([json(intents)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().filter_map(|(i, r)| r.map(|r| Ok((id("merge_request", &i, IntentId::parse)?, id("merge_request", &r, MergeRequestId::parse)?)))).collect()
    }

    fn merges_of(&self, _: Own, view: &View<'_>, requests: &[MergeRequestId]) -> Result<Vec<Merge>, Fault> {
        let mut st = view
            .conn()
            .prepare_cached(&format!("SELECT {MERGE_COLUMNS} FROM json_each(?1) j JOIN merge m ON m.request_id = j.value ORDER BY m.queue_no, m.id"))
            .map_err(fault)?;
        let rows = st.query_map([json(requests)], |r| merge_row(r, 0)).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(merge).collect()
    }

    fn results_of(&self, _: Own, view: &View<'_>, requests: &[MergeRequestId]) -> Result<Vec<MergeResult>, Fault> {
        let mut st = view.conn().prepare_cached(RESULTS_OF).map_err(fault)?;
        let rows = st
            .query_map([json(requests)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))
            .map_err(fault)?
            .collect::<SqlResult<Vec<_>>>()
            .map_err(fault)?;
        rows.into_iter().map(result).collect()
    }

    fn watch(&self, _: Own, f: Box<dyn Fn(MergesChanged) + Send + Sync>) {
        self.on_commit(move |tables| {
            if let Some(notice) = notice(tables) {
                f(notice);
            }
        });
    }
}

/// The one mapping from changed tables to `merges`' notice.
fn notice(tables: &[&str]) -> Option<MergesChanged> {
    let mut n = MergesChanged::default();
    for t in tables {
        match t.to_ascii_lowercase().as_str() {
            "merge_request" => n.requests = true,
            "merge" => n.merges = true,
            "merge_result" => n.results = true,
            _ => {}
        }
    }
    (n != MergesChanged::default()).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages of the queue, of its tail and of an intent's requests, and their batched
    /// reads, seek by an index and scan no table, and a page sorts nothing (README 9.1 item
    /// 34: query plans asserted).
    #[test]
    fn the_reads_of_a_queue_page_seek_and_never_scan_a_table() {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        let one = json(&["a"]);
        type Args<'a> = Vec<&'a dyn workriver_store::rusqlite::ToSql>;
        let cases: Vec<(&str, &str, Args<'_>)> = vec![
            ("unqueued_page", UNQUEUED_PAGE, vec![&"i", &"a", &10]),
            ("requests_page", REQUESTS_PAGE, vec![&"i", &"a", &10]),
            ("queued_page", QUEUED_PAGE, vec![&"p", &3, &"a", &10]),
            ("first_unqueued", FIRST_UNQUEUED, vec![&one]),
            ("results_of", RESULTS_OF, vec![&one]),
        ];
        for (name, sql, args) in cases {
            let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let plan = st.query_map(&args[..], |r| r.get::<_, String>(3)).unwrap().collect::<SqlResult<Vec<_>>>().unwrap();
            let bad: Vec<&String> = plan.iter().filter(|l| (l.starts_with("SCAN") && !l.contains("VIRTUAL TABLE") && !l.contains("CONSTANT")) || (name.contains("_page") && l.contains("TEMP B-TREE"))).collect();
            assert!(bad.is_empty(), "{name}: {plan:?}");
        }
    }
}
