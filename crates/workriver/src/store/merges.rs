//! The SQLite adapter of `merges`' port, in the store (code.md 4.1 rule 2): what of `merges`
//! names SQL, a table or a column. It creates and registers `merge_request` and `merge_result` (data.md
//! 6). A request's and its result's machine is its intent's `machine_id`, as a team's is; a
//! result is keyed by its request.

use crate::store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use crate::store::{Sqlite, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use crate::merges::store::{MergeRequest, MergeResult, Outcome, Own, Port, RequestState, Way};
use crate::ids::{IntentId, LineId, MachineId, MergeRequestId, ProjectId, RepositoryId};

const MERGE_REQUEST: Table = Table {
    name: "merge_request",
    columns: &["id", "created_at", "updated_at", "line_id", "intent_id", "repository_id", "branch", "head_sha", "state"],
    key: &["id"],
};
const MERGE_RESULT: Table = Table {
    name: "merge_result",
    columns: &["request_id", "created_at", "repository_id", "request_sha", "outcome", "merged_sha", "how", "note"],
    key: &["request_id"],
};

/// The tables `merges` registers at schema version 1.
pub const V1: &[Table] = &[MERGE_REQUEST, MERGE_RESULT];

/// Schema version 1 of `merges`' tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE merge_request(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            line_id TEXT NOT NULL, intent_id TEXT NOT NULL, repository_id TEXT NOT NULL, branch TEXT NOT NULL,
            head_sha TEXT NOT NULL, state TEXT NOT NULL);
         CREATE INDEX merge_request_intent ON merge_request(intent_id, id);
         CREATE TABLE merge_result(
            request_id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, repository_id TEXT NOT NULL,
            request_sha TEXT NOT NULL, outcome TEXT NOT NULL, merged_sha TEXT, how TEXT, note TEXT);",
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

fn id<T, E>(table: &str, s: &str, parse: impl Fn(&str) -> Result<T, E>) -> Result<T, Fault> {
    parse(s).map_err(|_| broken(table, "an id not in its canonical spelling"))
}

fn machine(table: &str, s: &str) -> Result<MachineId, Fault> {
    MachineId::parse(s).map_err(|_| broken(table, "an intent with no machine"))
}

fn request_state(s: RequestState) -> &'static str {
    match s {
        RequestState::Requested => "requested",
        RequestState::Withdrawn => "withdrawn",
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

/// A request's columns, read from `merge_request r JOIN intent i` ([`REQUEST_FROM`]).
const REQUEST_COLUMNS: &str = "r.id, i.machine_id, r.line_id, r.intent_id, r.repository_id, r.branch, r.head_sha, r.state";

/// A request with its intent, whose `machine_id` is the request's machine.
const REQUEST_FROM: &str = "merge_request r JOIN intent i ON i.id = r.intent_id";

type RequestRow = (String, String, String, String, String, String, String, String);

fn request_row(r: &Row<'_>) -> SqlResult<RequestRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
}

fn request(r: RequestRow) -> Result<MergeRequest, Fault> {
    const T: &str = "merge_request";
    let (id_, machine_id, line, intent, repository, branch, head_sha, state) = r;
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
        machine: machine(T, &machine_id)?,
    })
}

// --- merge_result ---

type ResultRow = (String, String, String, String, String, Option<String>, Option<String>, Option<String>);

fn result(r: ResultRow) -> Result<MergeResult, Fault> {
    const T: &str = "merge_result";
    let (request, machine_id, repository, request_sha, outcome, merged_sha, how, note) = r;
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
    Ok(MergeResult { request: id(T, &request, MergeRequestId::parse)?, machine: machine(T, &machine_id)?, repository: id(T, &repository, RepositoryId::parse)?, request_sha, outcome })
}

fn requests(view: &View<'_>, sql: &str, args: impl crate::store::rusqlite::Params) -> Result<Vec<MergeRequest>, Fault> {
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map(args, request_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(request).collect()
}

/// A list of ids as a JSON array, for `json_each`.
fn json<T: std::fmt::Display>(items: &[T]) -> String {
    serde_json::Value::from(items.iter().map(|i| i.to_string()).collect::<Vec<_>>()).to_string()
}

/// An intent's requests.
const REQUESTS: &str = "SELECT r.id, i.machine_id, r.line_id, r.intent_id, r.repository_id, r.branch, r.head_sha, r.state
     FROM merge_request r JOIN intent i ON i.id = r.intent_id
     WHERE r.intent_id = ?1 ORDER BY r.id";

const PROJECT_REQUESTS: &str = "SELECT r.id, i.machine_id, r.line_id, r.intent_id, r.repository_id, r.branch, r.head_sha, r.state
     FROM intent i JOIN merge_request r ON r.intent_id = i.id
     WHERE i.project_id = ?1 ORDER BY i.rank, r.id";

/// The results of requests, each with its request's machine.
const RESULTS_OF: &str = "SELECT x.request_id, i.machine_id, x.repository_id, x.request_sha, x.outcome, x.merged_sha, x.how, x.note
     FROM json_each(?1) j JOIN merge_result x ON x.request_id = j.value JOIN merge_request r ON r.id = x.request_id JOIN intent i ON i.id = r.intent_id";

impl Port for Sqlite {
    fn insert_request(&self, _: Own, unit: &mut Unit<'_>, r: &MergeRequest) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO merge_request(id, created_at, updated_at, line_id, intent_id, repository_id, branch, head_sha, state)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7)"
                ),
                params![r.id.as_str(), r.line.as_str(), r.intent.as_str(), r.repository.as_str(), r.branch, r.head_sha, request_state(r.state)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_request(&self, _: Own, unit: &mut Unit<'_>, r: &MergeRequest) -> Result<(), Fault> {
        let n = unit.conn().execute(&format!("UPDATE merge_request SET updated_at = {NOW}, state = ?2 WHERE id = ?1"), params![r.id.as_str(), request_state(r.state)]).map_err(fault)?;
        one(n, "merge_request")
    }

    fn request(&self, _: Own, view: &View<'_>, id: &MergeRequestId) -> Result<Option<MergeRequest>, Fault> {
        view.conn().query_row(&format!("SELECT {REQUEST_COLUMNS} FROM {REQUEST_FROM} WHERE r.id = ?1"), [id.as_str()], request_row).optional().map_err(fault)?.map(request).transpose()
    }

    fn requests(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<MergeRequest>, Fault> {
        requests(view, REQUESTS, [intent.as_str()])
    }

    fn project_requests(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Vec<MergeRequest>, Fault> {
        requests(view, PROJECT_REQUESTS, [project.as_str()])
    }

    fn unsettled(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<bool, Fault> {
        let found = view
            .conn()
            .query_row(
                "SELECT 1 FROM merge_request r WHERE r.intent_id = ?1 AND r.state = 'requested'
                   AND NOT EXISTS (SELECT 1 FROM merge_result x WHERE x.request_id = r.id) LIMIT 1",
                [intent.as_str()],
                |_| Ok(()),
            )
            .optional()
            .map_err(fault)?;
        Ok(found.is_some())
    }

    fn insert_result(&self, _: Own, unit: &mut Unit<'_>, r: &MergeResult) -> Result<(), Fault> {
        let (outcome, merged_sha, how, note) = match &r.outcome {
            Outcome::Merged { sha, how } => ("merged", Some(sha.as_str()), Some(way(*how)), None),
            Outcome::Failed { note } => ("failed", None, None, Some(note.as_str())),
        };
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO merge_result(request_id, created_at, repository_id, request_sha, outcome, merged_sha, how, note)
                     VALUES (?1, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7)"
                ),
                params![r.request.as_str(), r.repository.as_str(), r.request_sha, outcome, merged_sha, how, note],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn result(&self, _: Own, view: &View<'_>, request: &MergeRequestId) -> Result<Option<MergeResult>, Fault> {
        view.conn()
            .query_row(
                "SELECT x.request_id, i.machine_id, x.repository_id, x.request_sha, x.outcome, x.merged_sha, x.how, x.note
                   FROM merge_result x JOIN merge_request r ON r.id = x.request_id JOIN intent i ON i.id = r.intent_id WHERE x.request_id = ?1",
                params![request.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
            )
            .optional()
            .map_err(fault)?
            .map(result)
            .transpose()
    }

    fn results_of(&self, _: Own, view: &View<'_>, requests: &[MergeRequestId]) -> Result<Vec<MergeResult>, Fault> {
        let mut st = view.conn().prepare_cached(RESULTS_OF).map_err(fault)?;
        let rows = st
            .query_map([json(requests)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))
            .map_err(fault)?
            .collect::<SqlResult<Vec<_>>>()
            .map_err(fault)?;
        rows.into_iter().map(result).collect()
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

    /// An intent's requests and the batched read of results seek by an index and scan no
    /// table, and the list of requests sorts nothing (README 9.1 item 34: query plans asserted).
    #[test]
    fn the_reads_of_requests_seek_and_never_scan_a_table() {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        crate::work::sqlite::v1(&conn).unwrap();
        let one = json(&["a"]);
        type Args<'a> = Vec<&'a dyn crate::store::rusqlite::ToSql>;
        let cases: Vec<(&str, &str, Args<'_>)> = vec![
            ("requests", REQUESTS, vec![&"i"]),
            ("project_requests", PROJECT_REQUESTS, vec![&"p"]),
            ("results_of", RESULTS_OF, vec![&one]),
        ];
        for (name, sql, args) in cases {
            let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let plan = st.query_map(&args[..], |r| r.get::<_, String>(3)).unwrap().collect::<SqlResult<Vec<_>>>().unwrap();
            if name == "project_requests" {
                for key in ["project_id=?", "intent_id=?"] {
                    assert!(plan.iter().any(|step| step.starts_with("SEARCH") && step.contains(key)), "{name}: {plan:?}");
                }
            }
            let bad: Vec<&String> = plan.iter().filter(|l| (l.starts_with("SCAN") && !l.contains("VIRTUAL TABLE") && !l.contains("CONSTANT")) || (name == "requests" && l.contains("TEMP B-TREE"))).collect();
            assert!(bad.is_empty(), "{name}: {plan:?}");
        }
    }
}
