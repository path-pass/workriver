//! What a test of the sidecar, this crate's or the daemon's (N2.2: N1's invariants test with
//! the real core and the fake harness in the stand-in's place), needs: the fake harness's
//! adapter, a rig that drives the real core one input at a time over a real output file,
//! and requests as the daemon writes them. Built only with the `testing` feature.

/// For a walk that meets the writer just before it gives the file its identity.
pub const OUTPUT_SCHEMA: &str = crate::file::SCHEMA;

/// A temporary directory with no link above it (macOS's own is under /var, a link): the services
/// resolve their data directory's parent and SQLite's no-follow reader refuses a link, so a test
/// that compares paths or reads such a file makes its directory here.
pub fn output_dir() -> tempfile::TempDir {
    tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

/// Whether a test binary with a `main` of its own runs the case of this name, by the arguments
/// `cargo test` hands to every binary alike: libtest's names, `--skip NAME` and `--exact`; its
/// other flags choose nothing.
pub fn chosen(args: &[String]) -> impl Fn(&str) -> bool + use<> {
    let (mut names, mut skipped, mut exact) = (Vec::new(), Vec::new(), false);
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--skip" => skipped.push(args.next().expect("--skip takes a name").clone()),
            "--exact" => exact = true,
            flag if flag.starts_with('-') => {}
            _ => names.push(a.clone()),
        }
    }
    move |case| {
        let is = |n: &String| if exact { case == n } else { case.contains(n.as_str()) };
        (names.is_empty() || names.iter().any(is)) && !skipped.iter().any(is)
    }
}

#[test]
fn a_binary_with_its_own_main_is_filtered_as_libtest_is() {
    let of = |args: &str| {
        let chosen = chosen(&args.split_whitespace().map(String::from).collect::<Vec<_>>());
        ["w2", "w20", "v1"].into_iter().filter(|n| chosen(n)).collect::<Vec<_>>()
    };
    assert_eq!(of("--nocapture"), ["w2", "w20", "v1"]);
    assert_eq!(of("w2"), ["w2", "w20"]);
    assert_eq!(of("--exact w2"), ["w2"]);
    assert_eq!(of("--skip w2"), ["v1"]);
    assert_eq!(of("--exact --skip w2 --skip v1"), ["w20"]);
    assert_eq!(of("w --exact --skip w2"), [] as [&str; 0]);
}

pub mod fake {
    //! The fake harness's protocol and its test adapter (sidecar.md 14.1: "a test program that
    //! speaks a ten-line protocol through a test adapter, so the core is tested with no Codex at
    //! all"). One JSON object per line, its type in `t`.
    //!
    //! To the harness: `begin`; `prompt {id, text}` (`id`: the message's entry); `stop
    //! {turn}`; `answer {req, instance, payload}` (`req`: the harness's own id, which the reply
    //! is addressed with; `instance`: the adapter's number of the request, which the harness
    //! gives back in a word about the answer); `error {req}` (a refusal of a request the
    //! adapter does not know); `ask {reason}` (the adapter's read of whether it can be used
    //! again, written only when it is made with one, [`Fake::reads`]).
    //!
    //! From the harness: `up {session, model, version}`; `fail {reason}`; `started {turn}`;
    //! `ended {turn, how}`; `accepted {id, turn}` (the reply to a prompt's write); `echo {id,
    //! turn}`; `refused {id, error}`; `output {turn}` (the
    //! model's output: a message row and the fact that it began); `request {req, turn?,
    //! kind, options, holds?, expires_ms?}` (`holds`: true unless said; `expires_ms`: a
    //! limit; the adapter numbers these lines 1, 2, ... in the order it reads them); `strange
    //! {req, method}` (a request of a kind the adapter does not know); `resolved {req}` (read
    //! through [`Requests`]: it names the request when exactly one of that id is owed one);
    //! `answer_refused {instance}` (a word about the answer written to the request of that
    //! number; never read by `req`); `say {text}`; `unusable {reason, text?, id | turn}` (`id`:
    //! the entry whose write was answered so; `turn`: the harness turn that failed so); `usable`;
    //! `delta {text, item?, of?}`; `compacted`; `mixed {item?}` (two facts of one line:
    //! `compacted`, then output);
    //! `tool {item, phase, title, pid?}` (a command's item); `background {text, count?}` (what
    //! runs in the background now: `count` 1 unless said; a blank `text` is nothing).

    use std::path::PathBuf;

    use serde_json::{Value, json};
    use crate::adapter::{Adapter, Asked, Command, Environment, Fact, HarnessEnd, HarnessRequest, Offer, Out, Requests, Span, UnusableOf, row};
    use crate::launch::{Guide, Launch};
    use crate::protocol::Background;

    fn line(v: impl serde::Serialize) -> Vec<u8> {
        let mut b = serde_json::to_vec(&v).expect("a test harness line");
        b.push(b'\n');
        b
    }

    /// The test adapter of the fake harness.
    #[derive(Default)]
    pub struct Fake {
        /// The program to start, when not `harness_path`.
        pub program: Option<PathBuf>,
        /// Joins the pieces of two delta lines into one `delta` row (decision 99 allows it):
        /// the first piece is held and gives nothing; the next delta line gives both; any
        /// other line gives the held piece first, then its own.
        pub join: bool,
        held: Option<String>,
        requests: Requests<()>,
        /// What `leave` writes (6.1 step 4); none: nothing, as the merged code.
        pub leave: Option<Vec<u8>>,
        /// The environment it was made with: written to the harness as a line `env` at
        /// `begin` (C1), when set.
        pub environment: Option<Environment>,
        /// A reply to an answer's write is to come (rule E): its `effect` is the request's
        /// `resolved`; without, the write done.
        pub replies: bool,
        /// It has a read for "cannot be used now" (8.2): `ask` writes a line `ask` and says so.
        pub reads: bool,
    }

    impl Fake {
        pub fn joining() -> Fake {
            Fake { join: true, ..Fake::default() }
        }

        /// The adapter of the fake harness at `program`.
        pub fn at(program: PathBuf) -> Fake {
            Fake { program: Some(program), ..Fake::default() }
        }
    }

    impl Adapter for Fake {
        fn command(&self, launch: &Launch) -> Command {
            // A session asked to be resumed is the one it reports (`--resume`).
            let mut args = vec![std::ffi::OsString::from("--fake-harness")];
            if let Some(r) = &launch.resume {
                args.extend(["--resume".into(), r.into()]);
            }
            Command { program: self.program.clone().unwrap_or_else(|| launch.harness_path.clone()), args, remove: vec!["FAKE_SESSION".into()] }
        }

        fn begin(&mut self, out: &mut Out) {
            out.write(line(json!({"t": "begin"})));
            if let Some(e) = &self.environment {
                out.write(line(json!({"t": "env", "vars": e.vars()})));
            }
        }

        fn prompt(&mut self, entry: &str, text: &str, guide: Option<&Guide>, out: &mut Out) {
            // process::x1_delegated reads id and t in the first 200 bytes of the fake harness log.
            #[derive(serde::Serialize)]
            struct Prompt<'a> {
                id: &'a str,
                t: &'static str,
                text: &'a str,
                #[serde(skip_serializing_if = "Option::is_none")]
                guide: Option<&'a str>,
            }
            out.write(line(Prompt { id: entry, t: "prompt", text, guide: guide.map(|g| g.text.as_str()) }));
        }

        fn stop(&mut self, span: &Span, out: &mut Out) {
            if let Some(h) = &span.harness_turn {
                out.write(line(json!({"t": "stop", "turn": h})));
            }
        }

        fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool {
            // A reply of an id that two calls await could answer either: none is written.
            if self.requests.reply(request.instance).is_some() {
                out.write(line(json!({"t": "answer", "req": request.id, "instance": request.instance, "payload": payload})));
            }
            self.replies
        }

        fn ask(&mut self, reason: &str, out: &mut Out) -> bool {
            if self.reads {
                out.write(line(json!({"t": "ask", "reason": reason})));
            }
            self.reads
        }

        fn read(&mut self, bytes: &[u8], out: &mut Out) -> Vec<Fact> {
            if !self.join {
                return self.read_line(bytes, out);
            }
            let delta = serde_json::from_slice::<Value>(bytes).ok().filter(|v| v["t"] == "delta").map(|v| v["text"].as_str().unwrap_or_default().to_owned());
            let joined = |text: String| row("delta", json!({"item": "m", "of": "message", "text": text}));
            match (delta, self.held.take()) {
                (Some(piece), None) => {
                    self.held = Some(piece);
                    vec![Fact::Streamed]
                }
                (Some(piece), Some(first)) => vec![Fact::Streamed, joined(first + &piece)],
                (None, held) => held.map(joined).into_iter().chain(self.read_line(bytes, out)).collect(),
            }
        }

        fn leave(&mut self, out: &mut Out) {
            if let Some(b) = &self.leave {
                out.write(b.clone());
            }
        }

        fn flush(&mut self, _: &mut Out) -> Vec<Fact> {
            self.held.take().map(|text| row("delta", json!({"item": "m", "of": "message", "text": text}))).into_iter().collect()
        }
    }

    impl Fake {
        fn read_line(&mut self, bytes: &[u8], out: &mut Out) -> Vec<Fact> {
            let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
                return vec![row("other", json!({"native": String::from_utf8_lossy(bytes)}))];
            };
            let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            let o = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
            let id = || v.get("req").cloned().unwrap_or(Value::Null);
            // A word about an answer names it by the adapter's number alone.
            let instance = || v.get("instance").and_then(Value::as_u64).unwrap_or(0);
            vec![match v.get("t").and_then(Value::as_str).unwrap_or_default() {
                "up" => Fact::Up { session: s("session"), model: o("model"), version: o("version"), guide: o("guide") },
                "fail" => Fact::Failed { reason: s("reason") },
                "no session" => Fact::NoSession { reason: s("reason") },
                "started" => Fact::TurnStarted { turn: s("turn") },
                "ended" => Fact::TurnEnded {
                    turn: s("turn"),
                    how: match s("how").as_str() {
                        "interrupted" => HarnessEnd::Interrupted,
                        "failed" => HarnessEnd::Failed,
                        _ => HarnessEnd::Completed,
                    },
                    usage: v.get("usage").cloned(),
                    diff: v.get("diff").cloned(),
                },
                "accepted" => Fact::Accepted { entry: s("id"), turn: s("turn") },
                "echo" => Fact::Echo { entry: s("id"), turn: s("turn") },
                "refused" => Fact::Refused { entry: s("id"), error: s("error") },
                // The model's output in that turn: its row, then the fact that it began.
                "output" => return vec![row("message", json!({"item": "o", "text": s("text")})), Fact::ModelOutput { turn: s("turn") }],
                // A request: its options by id (each its own payload) or whole (`{id, label,
                // payload}`, as [`asks`] gives an adapter's), and the fields an adapter fills.
                "request" => Fact::Request(Box::new(Asked {
                    instance: self.requests.asked(id(), ()),
                    id: Some(id()),
                    turn: o("turn"),
                    kind: s("kind"),
                    item: o("item"),
                    summary: s("summary"),
                    cwd: o("cwd"),
                    why: o("why"),
                    why_kind: o("why_kind"),
                    source: o("source"),
                    options: v
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|l| {
                            l.iter()
                                .map(|o| match o.as_str() {
                                    Some(i) => Offer { id: i.into(), label: None, payload: json!(i) },
                                    None => Offer { id: o["id"].as_str().expect("an option has an id").into(), label: o["label"].as_str().map(str::to_owned), payload: o["payload"].clone() },
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    form: v.get("form").cloned(),
                    native: v.get("native").cloned().unwrap_or_else(|| v.clone()),
                    holds: v.get("holds").and_then(Value::as_bool).unwrap_or(true),
                    expires: v.get("expires_ms").and_then(Value::as_u64).map(std::time::Duration::from_millis),
                })),
                "strange" => {
                    // A request of a kind this adapter does not know: refused at once (5.5).
                    out.write(line(json!({"t": "error", "req": id()})));
                    return vec![
                        row("other", json!({"native": v})),
                        Fact::Notice { text: format!("the agent asked for something workriver cannot show: {}", s("method")), level: "warning".into(), show: true },
                    ];
                }
                "resolved" => match self.requests.resolved(&id()) {
                    Some(instance) => Fact::Resolved { instance },
                    // None of that id owed one, or more than one: the frame names nothing.
                    None => return Vec::new(),
                },
                "answer_refused" => Fact::AnswerRefused { instance: instance() },
                "say" => row("message", json!({"item": v.get("item").unwrap_or(&json!("m")), "of": "message", "text": s("text")})),
                // A streamed piece of a message's text.
                "delta" => return vec![Fact::Streamed, row("delta", json!({"item": v.get("item").unwrap_or(&json!("m")), "of": v.get("of").unwrap_or(&json!("message")), "text": s("text")}))],
                // A command's item, with the process the harness gives for it (4.3, 97).
                "tool" => row("tool", json!({"item": s("item"), "tool": "command", "phase": s("phase"), "title": s("title"), "pid": v.get("pid")})),
                "unusable" => Fact::Unusable {
                    reason: s("reason"),
                    text: o("text"),
                    of: match (o("id"), o("turn")) {
                        (Some(entry), None) => UnusableOf::Write { entry },
                        (None, Some(turn)) => UnusableOf::Turn { turn },
                        _ => panic!("an unusable line names the write or the turn that failed so: {v}"),
                    },
                },
                // A row of the output as an adapter writes it: its kind and body whole. One that
                // names a turn is the model's output in it.
                "row" => {
                    let began = o("turn").map(|turn| Fact::ModelOutput { turn });
                    return [row(&s("kind"), v["body"].clone())].into_iter().chain(began).collect();
                }
                "usable" => Fact::Usable,
                // What runs in the background now, in a row as each adapter writes one.
                "background" => return vec![row("other", json!({"native": v})), Fact::Background(Background::new(&s("text"), v["count"].as_u64().unwrap_or(1) as u32))],
                "compacted" => Fact::Compacted,
                // Two facts of one line: a row with a notice, then output.
                "mixed" => return vec![Fact::Compacted, row("delta", json!({"item": v.get("item").unwrap_or(&json!("m")), "of": "message", "text": "x"}))],
                _ => row("other", json!({"native": v})),
            }]
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Every `delta` row the fake harness's adapter writes, one by one or joined, says an
        /// `of` of the page's type (`page_delta_of`). Red: an `of` the page does not draw.
        #[test]
        fn its_deltas_are_of_the_page_s_type() {
            let lines = [json!({"t": "delta", "text": "a"}), json!({"t": "delta", "text": "b"}), json!({"t": "mixed"}), json!({"t": "say", "text": "c"}), json!({"t": "delta", "text": "d"})];
            let mut written = Vec::new();
            for mut f in [Fake::default(), Fake::joining()] {
                let mut out = Out::default();
                for l in &lines {
                    written.extend(f.read(&line(l.clone()), &mut out));
                }
                written.extend(f.flush(&mut out));
            }
            let of: Vec<Value> = written.into_iter().filter_map(|f| match f {
                Fact::Output(e) if e.kind == "delta" => Some(e.body["of"].clone()),
                _ => None,
            }).collect();
            assert!(of.len() >= 6, "{of:?}");
            let page = crate::testing::page_delta_of();
            for o in of {
                assert!(o.as_str().is_some_and(|o| page.contains(o)), "{o} is not of the page's DeltaOf {page:?}");
            }
        }
    }
}


use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use crate::core::{Core, Effect, Input, Timer};
use crate::file::{EntryKind, Loaded, NotDone, Writer};
use crate::launch::Launch;
use crate::protocol::{Added, Background, Choice, CloseOutcome, Entry, EntryResult, EntryState, FromDaemon, Given, Hello, Live, Offer, Pending, Process, Settled, ToDaemon, TurnHow, Why};

pub const AGENT: &str = "a7";

/// What a `delta` row's `of` may be: the page's type `DeltaOf` (frontend/web/src/next/api/harness.ts),
/// read from its source, so each producer's test (both adapters, the fake harness, the seed)
/// pins what it writes to what the page draws, which fails at once on any other.
pub fn page_delta_of() -> std::collections::BTreeSet<String> {
    const TYPES: &str = include_str!("../../../frontend/web/src/next/api/harness.ts");
    let line = TYPES.lines().find_map(|l| l.strip_prefix("export type DeltaOf = ")).expect("the page's types name DeltaOf on one line");
    let of: std::collections::BTreeSet<String> = line.split('|').map(|v| v.trim().trim_matches('\'').to_owned()).collect();
    assert!(!of.is_empty() && of.iter().all(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_lowercase())), "DeltaOf as the page writes it: {line}");
    of
}

/// The one way a test signals a process that is not its own child: one it can neither reach
/// through a child handle nor stop through a channel of its own (the present system's hosted
/// hosts; a harness's group after its sidecar is gone). `pid` is signalled only if its start
/// time, read again just before, is the one recorded (`start`, never 0); whether it was.
///
/// It goes through the table's hold: on Linux the pid descriptor, taken before the
/// start is read again, so the signal reaches that process or none. **On macOS the window
/// between that read and the send is accepted**, by the manager's decision for the tests of
/// the present system that predate the sidecar slice: a process that ends in that window and
/// whose pid is taken by another of this account at once could be signalled. No group is
/// ever signalled.
pub fn signal_checked(pid: u32, start: u64, sig: libc::c_int) -> bool {
    use crate::process::{System, Table};
    if start == 0 {
        return false;
    }
    let Ok(hold) = System.hold(pid) else { return false };
    if crate::process::start(pid) != Some(start) {
        return false;
    }
    System.signal(&hold, sig).unwrap_or(false)
}

/// A `launch.json` for the fake harness at `harness`, connecting to `daemon`.
pub fn launch(generation: u32, harness: &Path, daemon: &str, dir: &Path) -> Launch {
    Launch {
        protocol: 1,
        agent: AGENT.into(),
        generation,
        role: "worker".into(),
        name: "w1".into(),
        harness: "fake".into(),
        harness_path: harness.to_path_buf(),
        model: None,
        dir: dir.to_path_buf(),
        resume: None,
        daemon: daemon.into(),
        home: dir.to_path_buf(),
        port: 1,
        path: "/usr/bin:/bin".into(),
        marker: format!("{AGENT}/{generation}/000000000000"),
        guide: None,
    }
}

/// A delivery as the data service gives it (sidecar.md 3.4), with the order number of its
/// kind (delivery.md section 5).
pub fn given(id: &str, kind: &str, what: Value, order_no: u32, no: i64) -> Given {
    Given { id: id.into(), kind: kind.into(), what, order_no, no, void: false, begun: false }
}

/// A message from the user, written `no`-th.
pub fn prompt(id: &str, no: i64, text: &str) -> Given {
    given(id, "prompt", json!({"prompt": {"text": text}}), 1000, no)
}

/// The user's answer to what the agent asked without waiting in start `generation`: a message it
/// asked for.
pub fn asked_for(id: &str, no: i64, generation: u32, text: &str) -> Given {
    given(id, "prompt", json!({"prompt": {"text": text, "asked_for": generation}}), 1000, no)
}

pub fn stop(id: &str, generation: u32, turn: u32) -> Given {
    given(id, "stop", json!({"stop": {"generation": generation, "turn": turn}}), 200, 0)
}

/// A close of `generation`, whose id is `close:c<generation>`: each close is its own
/// delivery; the sidecar reads ids as opaque.
pub fn close(generation: u32) -> Given {
    given(&format!("close:c{generation}"), "close", json!({"close": {"generation": generation}}), 100, 0)
}

pub fn answer(id: &str, generation: u32, request: u64, option: &str) -> Given {
    given(id, "answer", json!({"answer": {"generation": generation, "request": request, "answer": {"option": option}}}), 300, 0)
}

/// The fake harness's lines that raise a request of `kind` (its JSON-RPC id `req`, in the
/// harness turn `turn`) whose rows are the ones the adapters write of the frames their own
/// tests give: `command`, `file`, `permissions`, `question` and `denied` the Codex adapter's
/// (`tests/codex.rs`: M13's command with its offers, `a2_a_file_and_a_permissions_approval`, `q5_a_question_as_a_form`,
/// `d1_a_denial_is_a_card_that_holds_nothing`), a file's item's `tool`
/// row first; `tool` and `choose` (a question) the Claude adapter's (`tests/claude.rs`:
/// `an_approval_is_a_tool_request_and_its_accept_a_reply`,
/// `a_question_is_a_form_and_its_answers_go_back_by_text`), each its item's `tool` row first. Each
/// adapter's test holds them equal (`the_fake_harness_asks_as_this_adapter_writes`).
pub fn asks(kind: &str, req: u64, turn: &str) -> Vec<Value> {
    let rq = |method: &str, params: Value| json!({"id": req, "method": method, "params": params});
    let offer = |id: &str, payload: Value| json!({"id": id, "payload": payload});
    let request = |fields: Value| {
        let mut l = json!({"t": "request", "req": req, "turn": turn});
        l.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        l
    };
    match kind {
        "file" => vec![
            json!({"t": "row", "kind": "tool", "body": {"item": "call_file", "tool": "file", "phase": "started", "title": "approved.txt", "diff": "--- /dev/null\n+++ b/approved.txt\n@@ -0,0 +1,1 @@\n+approved\n"}}),
            request(json!({"kind": "file", "item": "call_file", "summary": "write approved.txt", "why": "write approved.txt",
                "options": [offer("accept", json!("accept")), offer("accept_session", json!("acceptForSession")), offer("decline", json!("decline")), offer("cancel", json!("cancel"))],
                "native": rq("item/fileChange/requestApproval", json!({"threadId": "th1", "turnId": turn, "itemId": "call_file", "startedAtMs": 1, "reason": "write approved.txt"}))})),
        ],
        "command" => {
            let amend = json!({"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["/bin/echo", "m13"]}});
            vec![request(json!({"kind": "command", "item": format!("call_{req}"), "summary": "/bin/echo m13", "cwd": "/work", "why": "needs the network",
                "options": [offer("accept", json!("accept")), offer("amend_exec_policy", amend.clone()), offer("cancel", json!("cancel"))],
                "native": rq("item/commandExecution/requestApproval", json!({"threadId": "th1", "turnId": turn, "itemId": format!("call_{req}"), "startedAtMs": 1, "command": "/bin/echo m13", "cwd": "/work", "reason": "needs the network",
                    "availableDecisions": ["accept", amend, "cancel"]}))}))]
        }
        "permissions" => {
            let asked = json!({"file_system": {"read": ["/work"]}});
            vec![request(json!({"kind": "permissions", "item": "call_perm", "summary": "Read the directory", "cwd": "/work", "why": "Read the directory",
                "options": [offer("grant_turn", json!({"permissions": asked, "scope": "turn"})), offer("grant_session", json!({"permissions": asked, "scope": "session"})), offer("deny", json!({"permissions": {}, "scope": "turn"}))],
                "native": rq("item/permissions/requestApproval", json!({"threadId": "th1", "turnId": turn, "itemId": "call_perm", "startedAtMs": 1, "cwd": "/work", "permissions": asked, "reason": "Read the directory"}))}))]
        }
        "question" => vec![request(json!({"kind": "question", "item": "call_q", "summary": "Which shade?",
            "form": {"questions": [{"id": "shade", "header": "Shade", "text": "Which shade?", "other": true, "options": [{"label": "Blue", "description": "A blue sample."}, {"label": "Green", "description": "A green sample."}]}]},
            "native": rq("item/tool/requestUserInput", json!({"threadId": "th1", "turnId": turn, "itemId": "call_q", "isBlocking": false, "autoResolutionMs": null,
                "questions": [{"id": "shade", "header": "Shade", "question": "Which shade?", "isOther": true, "isSecret": false, "options": [{"label": "Blue", "description": "A blue sample."}, {"label": "Green", "description": "A green sample."}]}]}))}))],
        "tool" => {
            let input = json!({"command": "echo ask-me > a1.txt", "description": "Write a file"});
            let declined = "The user declined this action.";
            vec![
                json!({"t": "row", "kind": "tool", "body": {"item": "msg_1:0", "call": "toolu_k1", "tool": "command", "phase": "started", "title": "Bash", "input": input}}),
                request(json!({"kind": "tool", "item": "msg_1:0", "summary": "echo ask-me > a1.txt", "why_kind": "rule",
                    "options": [offer("accept", json!({"behavior": "allow"})), offer("decline", json!({"behavior": "deny", "message": declined})), offer("cancel", json!({"behavior": "deny", "message": declined, "interrupt": true}))],
                    "native": {"type": "control_request", "request_id": format!("r-{req}"), "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": input, "tool_use_id": "toolu_k1", "decision_reason_type": "rule", "decision_reason_rule_source": "projectSettings"}}})),
            ]
        }
        "denied" => {
            let action = json!({"type": "command", "source": "unifiedExec", "command": "/bin/echo m20", "cwd": "/work"});
            let call = json!({"threadId": "th1", "event": {"id": "rev-1", "turn_id": turn, "started_at_ms": 10, "completed_at_ms": 20, "status": "denied", "decision_source": "agent",
                "action": {"type": "command", "source": "unified_exec", "command": "/bin/echo m20", "cwd": "/work"}, "risk_level": "low", "user_authorization": "low", "rationale": "Scripted refusal."}});
            vec![request(json!({"kind": "denied", "item": "call_den", "summary": "/bin/echo m20", "cwd": "/work", "why": "Scripted refusal.", "why_kind": "auto_review",
                "options": [offer("approve_retry", call)], "holds": false, "expires_ms": 60_000,
                "native": {"method": "item/autoApprovalReview/completed", "params": {"threadId": "th1", "turnId": turn, "reviewId": "rev-1", "targetItemId": "call_den", "startedAtMs": 10, "completedAtMs": 20, "decisionSource": "agent",
                    "review": {"status": "denied", "riskLevel": "low", "userAuthorization": "low", "rationale": "Scripted refusal."}, "action": action}}}))]
        }
        "choose" => {
            let input = json!({"questions": [
                {"question": "Q1 colour?", "header": "Colour", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue", "description": "cold"}], "multiSelect": false},
                {"question": "Q2 which parts?", "header": "Parts", "options": [{"label": "A", "description": "first"}, {"label": "B", "description": "second"}], "multiSelect": true}
            ]});
            vec![
                json!({"t": "row", "kind": "tool", "body": {"item": "msg_1:0", "call": "toolu_q", "tool": "other", "phase": "started", "title": "AskUserQuestion", "input": input}}),
                request(json!({"kind": "question", "item": "msg_1:0", "summary": "Q1 colour? / Q2 which parts?", "why_kind": "rule",
                    "form": {"questions": [
                        {"id": "1", "header": "Colour", "text": "Q1 colour?", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue", "description": "cold"}], "other": true, "multi": false},
                        {"id": "2", "header": "Parts", "text": "Q2 which parts?", "options": [{"label": "A", "description": "first"}, {"label": "B", "description": "second"}], "other": true, "multi": true}
                    ]},
                    "native": {"type": "control_request", "request_id": format!("r-{req}"), "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": input, "tool_use_id": "toolu_q", "decision_reason_type": "rule", "decision_reason_rule_source": "projectSettings"}}})),
            ]
        }
        // What a harness's next version may write and ask, of a kind nobody here knows yet: the
        // page draws each as itself (wire.md 3).
        "unknown" => vec![
            json!({"t": "row", "kind": "hologram", "body": {"beam": "<b>wide</b>", "n": 2}}),
            request(json!({"kind": "hologram", "item": "call_holo", "summary": "project the hologram",
                "options": [offer("accept", json!("accept")), offer("decline", json!("decline"))],
                "native": rq("item/hologram/requestApproval", json!({"threadId": "th1", "turnId": turn, "itemId": "call_holo"}))})),
        ],
        other => panic!("the fake harness asks no {other}"),
    }
}

// ---- every frame: one sample of each, for the tests that must reach each ---------------------

/// The values of an enumeration in the order `next` names them: each value names the next,
/// in a `match` with no wildcard, so a variant added to the enumeration does not compile
/// until it has its arm, which is where it joins the walk.
fn walk<T>(next: fn(Option<&T>) -> Option<T>) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    while let Some(t) = next(out.last()) {
        out.push(t);
    }
    out
}

fn next_live(l: Option<&Live>) -> Option<Live> {
    match l {
        None => Some(Live::Idle),
        Some(Live::Idle) => Some(Live::Working),
        Some(Live::Working) => Some(Live::Blocked),
        Some(Live::Blocked) => None,
    }
}

fn next_how(h: Option<&TurnHow>) -> Option<TurnHow> {
    match h {
        None => Some(TurnHow::Finished),
        Some(TurnHow::Finished) => Some(TurnHow::Interrupted),
        Some(TurnHow::Interrupted) => Some(TurnHow::Unknown),
        Some(TurnHow::Unknown) => None,
    }
}

fn next_why(w: Option<&Why>) -> Option<Why> {
    match w {
        None => Some(Why::Failed),
        Some(Why::Failed) => None,
    }
}

fn next_settled(s: Option<&Settled>) -> Option<Settled> {
    match s {
        None => Some(Settled::Answered),
        Some(Settled::Answered) => Some(Settled::Withdrawn),
        Some(Settled::Withdrawn) => Some(Settled::Gone),
        Some(Settled::Gone) => None,
    }
}

fn next_state(s: Option<&EntryState>) -> Option<EntryState> {
    match s {
        None => Some(EntryState::Todo),
        Some(EntryState::Todo) => Some(EntryState::Begun),
        Some(EntryState::Begun) => Some(EntryState::Ended { result: EntryResult::Effect, reason: None }),
        Some(EntryState::Ended { .. }) => None,
    }
}

fn next_result(r: Option<&EntryResult>) -> Option<EntryResult> {
    match r {
        None => Some(EntryResult::Effect),
        Some(EntryResult::Effect) => Some(EntryResult::NotDone),
        Some(EntryResult::NotDone) => Some(EntryResult::Unknown),
        Some(EntryResult::Unknown) => Some(EntryResult::TakenBack),
        Some(EntryResult::TakenBack) => None,
    }
}

fn next_reason(r: Option<&NotDone>) -> Option<NotDone> {
    match r {
        None => Some(NotDone::Refused),
        Some(NotDone::Refused) => Some(NotDone::NoOutput),
        Some(NotDone::NoOutput) => Some(NotDone::TurnEnded),
        Some(NotDone::TurnEnded) => Some(NotDone::RequestEnded),
        Some(NotDone::RequestEnded) => Some(NotDone::CannotRead),
        Some(NotDone::CannotRead) => None,
    }
}

fn next_kind(k: Option<&EntryKind>) -> Option<EntryKind> {
    match k {
        None => Some(EntryKind::Prompt),
        Some(EntryKind::Prompt) => Some(EntryKind::Stop),
        Some(EntryKind::Stop) => Some(EntryKind::Answer),
        Some(EntryKind::Answer) => Some(EntryKind::Close),
        Some(EntryKind::Close) => None,
    }
}

/// One frame of each method a sidecar sends, each naming the next.
fn next_report(f: Option<&ToDaemon>) -> Option<ToDaemon> {
    let process = Process { pid: 41, start: "1764547200".into(), marker: "WORKRIVER_AGENT=a1".into(), why: None };
    Some(match f {
        None => ToDaemon::Hello(Hello {
            protocol: crate::protocol::PROTOCOL,
            agent: "a1".into(),
            generation: 1,
            harness: "codex".into(),
            state: None,
            turn: 0,
            session: Some("s1".into()),
            runs_model: Some("m1".into()),
            runs_version: Some("v1".into()),
            head: 0,
            file: "f1".into(),
            unusable: None,
            background: None,
        }),
        Some(ToDaemon::Hello(_)) => ToDaemon::State { seq: 1, state: Live::Idle, turn: 0, session: Some("s1".into()), runs_model: Some("m1".into()), runs_version: Some("v1".into()) },
        Some(ToDaemon::State { .. }) => ToDaemon::Stopped { seq: 2, reason: Some("the harness exited".into()), no_session: false },
        Some(ToDaemon::Stopped { .. }) => ToDaemon::Unusable { seq: 3, reason: "quota".into(), text: Some("out of quota".into()) },
        Some(ToDaemon::Unusable { .. }) => ToDaemon::Usable { seq: 4 },
        Some(ToDaemon::Usable { .. }) => ToDaemon::TurnEnded { seq: 5, turn: 1, how: TurnHow::Finished, why: None },
        Some(ToDaemon::TurnEnded { .. }) => ToDaemon::PendingAdded(Added {
            seq: 6,
            pending: Pending {
                request: 6,
                turn: 1,
                kind: "command".into(),
                summary: "ls".into(),
                cwd: Some("/work".into()),
                why: None,
                why_kind: None,
                source: None,
                offer: Offer::Options(vec![Choice { id: "accept".into(), label: None }, Choice { id: "x".into(), label: Some("the harness's own words".into()) }]),
            },
        }),
        Some(ToDaemon::PendingAdded(_)) => ToDaemon::PendingSettled { seq: 7, request: 6, how: Settled::Answered },
        Some(ToDaemon::PendingSettled { .. }) => ToDaemon::Notice { seq: 8, text: "a notice".into(), level: "warning".into() },
        Some(ToDaemon::Notice { .. }) => ToDaemon::Compacted { seq: 9 },
        Some(ToDaemon::Compacted { .. }) => ToDaemon::Head { head: 9, background: None },
        Some(ToDaemon::Head { .. }) => ToDaemon::Closed {
            seq: 10,
            outcome: CloseOutcome { ended: vec![process.clone()], alive: Vec::new(), unverifiable: vec![Process { why: Some("its start could not be read".into()), ..process }], incomplete: vec!["the session".into()] },
        },
        Some(ToDaemon::Closed { .. }) => ToDaemon::Entry(Entry { id: "prompt:m1/human".into(), state: EntryState::Todo, generation: None, turn: None }),
        Some(ToDaemon::Entry(_)) => return None,
    })
}

/// Every frame a sidecar can send, one of each method and, in the frames that carry one, one
/// of each value of each enumeration (a live state, how and why a turn ended, how a request
/// settled, an entry's state, result and reason; `unusable`'s reasons as the adapters give
/// them), for the tests that must reach each: the frames' round trip and the data service's
/// application. A variant added to any of them does not compile until it is walked here.
pub fn every_report() -> Vec<ToDaemon> {
    let mut out = Vec::new();
    for f in walk(next_report) {
        match f {
            ToDaemon::Hello(h) => {
                out.push(ToDaemon::Hello(h.clone()));
                out.extend(walk(next_live).into_iter().map(|l| ToDaemon::Hello(Hello { state: Some(l), turn: 1, ..h.clone() })));
                out.push(ToDaemon::Hello(Hello { state: Some(Live::Idle), background: Background::new("sleep 5", 1), ..h.clone() }));
                out.push(ToDaemon::Hello(Hello { state: Some(Live::Idle), unusable: Some("quota".into()), ..h }));
            }
            ToDaemon::Head { head, .. } => out.extend([None, Background::new("sleep 5", 2)].map(|background| ToDaemon::Head { head, background })),
            ToDaemon::State { seq, turn, session, runs_model, runs_version, .. } => {
                out.extend(walk(next_live).into_iter().map(|state| ToDaemon::State { seq, state, turn, session: session.clone(), runs_model: runs_model.clone(), runs_version: runs_version.clone() }));
            }
            ToDaemon::Unusable { seq, text, .. } => {
                // The adapters' list (sidecar.md 8.2): text to the data service.
                out.extend(["quota", "sign_in"].map(|reason| ToDaemon::Unusable { seq, reason: reason.into(), text: text.clone() }));
            }
            ToDaemon::TurnEnded { seq, turn, .. } => {
                for how in walk(next_how) {
                    out.extend(std::iter::once(None).chain(walk(next_why).into_iter().map(Some)).map(|why| ToDaemon::TurnEnded { seq, turn, how, why }));
                }
            }
            ToDaemon::PendingSettled { seq, request, .. } => {
                out.extend(walk(next_settled).into_iter().map(|how| ToDaemon::PendingSettled { seq, request, how }));
            }
            ToDaemon::Entry(e) => {
                for state in walk(next_state) {
                    match state {
                        EntryState::Todo => out.push(ToDaemon::Entry(Entry { state, ..e.clone() })),
                        EntryState::Begun => out.push(ToDaemon::Entry(Entry { state, generation: Some(1), turn: Some(1), ..e.clone() })),
                        EntryState::Ended { .. } => {
                            for result in walk(next_result) {
                                let reasons: Vec<Option<&str>> = match result {
                                    EntryResult::NotDone => walk(next_reason).into_iter().map(|r| Some(r.text())).collect(),
                                    EntryResult::Effect | EntryResult::Unknown | EntryResult::TakenBack => vec![None],
                                };
                                for reason in reasons {
                                    out.push(ToDaemon::Entry(Entry { state: EntryState::Ended { result, reason: reason.map(str::to_owned) }, generation: Some(1), turn: Some(1), ..e.clone() }));
                                }
                            }
                        }
                    }
                }
            }
            f @ (ToDaemon::Stopped { .. } | ToDaemon::Usable { .. } | ToDaemon::PendingAdded(_) | ToDaemon::Notice { .. } | ToDaemon::Compacted { .. } | ToDaemon::Closed { .. }) => out.push(f),
        }
    }
    out
}

/// One frame of each method the data service sends, each naming the next.
fn next_order(f: Option<&FromDaemon>) -> Option<FromDaemon> {
    Some(match f {
        None => FromDaemon::Give { deliveries: Vec::new() },
        Some(FromDaemon::Give { .. }) => FromDaemon::Events { after: 7 },
        Some(FromDaemon::Events { .. }) => FromDaemon::Recorded { seq: 8 },
        Some(FromDaemon::Recorded { .. }) => FromDaemon::Refused { reason: "protocol".into() },
        Some(FromDaemon::Refused { .. }) => return None,
    })
}

/// Every frame the data service can send, one of each method; a `give` empty and one with a
/// delivery of each kind the sidecar has, void and begun as each can be. A variant added does
/// not compile until it is walked here.
pub fn every_order() -> Vec<FromDaemon> {
    let mut out = Vec::new();
    for f in walk(next_order) {
        match f {
            FromDaemon::Give { deliveries } => {
                out.push(FromDaemon::Give { deliveries });
                let one = |k: EntryKind| match k {
                    EntryKind::Prompt => prompt("prompt:m1/human", 1, "hi"),
                    EntryKind::Stop => stop("order:o1", 1, 1),
                    EntryKind::Answer => answer("order:o2", 1, 6, "accept"),
                    EntryKind::Close => close(1),
                };
                let all: Vec<Given> = walk(next_kind).into_iter().map(one).collect();
                out.push(FromDaemon::Give { deliveries: all.iter().map(|g| Given { void: true, begun: true, ..g.clone() }).chain(all.iter().cloned()).collect() });
            }
            f @ (FromDaemon::Events { .. } | FromDaemon::Recorded { .. } | FromDaemon::Refused { .. }) => out.push(f),
        }
    }
    out
}

/// The real core over a real file, with the fake adapter. The test is the loop: it gives one
/// input, and the rig performs the commits on the file and keeps what was sent and written.
pub struct Rig {
    pub core: Core,
    pub writer: Writer,
    pub path: PathBuf,
    _dir: Option<tempfile::TempDir>,
    /// Every frame sent, in order.
    pub sent: Vec<ToDaemon>,
    /// Every write to the harness, parsed, with the entry it carried out.
    pub written: Vec<(Value, Option<String>)>,
    /// Every effect, in order.
    pub effects: Vec<Effect>,
    pub exited: Option<i32>,
    pub generation: u32,
    /// The connection takes every frame at once: after each input the rig says
    /// [`Input::Drained`] while frames were sent. Off, the test says it.
    pub drains: bool,
    /// It plays the data service that records a start: the first `state` is answered
    /// `recorded` (3.4).
    pub records: bool,
    /// Frames handed to the present connection (`hello` included): what [`Rig::drained`]
    /// acknowledges.
    pub handed: u64,
    /// The time the rig gives the core with each input, in milliseconds after
    /// 2026-12-01T00:00:00Z: one more at each input, and what [`Rig::later`] adds.
    clock: u64,
    /// The last `seq` the core's commits made durable, as their effects say.
    head: u64,
}

impl Rig {
    pub fn new(generation: u32) -> Rig {
        let dir = output_dir();
        let path = dir.path().join("output.sqlite");
        let mut r = Rig::on(&path, generation);
        r._dir = Some(dir);
        r
    }

    /// A rig on a file of its own, with this fake adapter.
    pub fn of(generation: u32, adapter: fake::Fake) -> Rig {
        let dir = output_dir();
        let path = dir.path().join("output.sqlite");
        let mut r = Rig::with(&path, generation, adapter);
        r._dir = Some(dir);
        r
    }

    /// Entry `id`'s bytes went into the harness's input whole.
    pub fn wrote(&mut self, id: &str) -> Vec<Effect> {
        self.step(Input::Written { entry: id.into() })
    }

    /// A rig on the file at `path`, which may hold earlier generations.
    pub fn on(path: &Path, generation: u32) -> Rig {
        Rig::with(path, generation, fake::Fake::default())
    }

    /// The same, with this fake adapter.
    pub fn with(path: &Path, generation: u32, adapter: fake::Fake) -> Rig {
        let l = launch(generation, Path::new("/nonexistent"), "ws://127.0.0.1:1/api/sidecar", path.parent().unwrap());
        Rig::launched(path, l, adapter)
    }

    /// The same, with this launch.
    pub fn launched(path: &Path, l: Launch, adapter: fake::Fake) -> Rig {
        Rig::adapted(path, l, Box::new(adapter))
    }

    /// The same, with any adapter (a harness's own, made directly).
    pub fn adapted(path: &Path, l: Launch, adapter: Box<dyn crate::adapter::Adapter>) -> Rig {
        let (writer, loaded): (Writer, Loaded) = Writer::resuming(path, l.generation, l.resume.as_deref()).unwrap();
        Rig::opened(path, l, adapter, writer, loaded)
    }

    /// In the host's order (`host::run`): the file opened, the launch as the file lets it
    /// resume ([`crate::host::resumable`]), and the adapter made from that launch.
    pub fn hosted(path: &Path, l: Launch, make: impl FnOnce(&Launch) -> Box<dyn crate::adapter::Adapter>) -> Rig {
        let (writer, loaded): (Writer, Loaded) = Writer::resuming(path, l.generation, l.resume.as_deref()).unwrap();
        let l = crate::host::resumable(l, &loaded);
        let adapter = make(&l);
        Rig::opened(path, l, adapter, writer, loaded)
    }

    fn opened(path: &Path, l: Launch, adapter: Box<dyn crate::adapter::Adapter>, writer: Writer, loaded: Loaded) -> Rig {
        let generation = l.generation;
        let loaded_head = loaded.head;
        Rig {
            core: Core::new(l, adapter, loaded),
            writer,
            path: path.to_path_buf(),
            _dir: None,
            sent: Vec::new(),
            written: Vec::new(),
            effects: Vec::new(),
            exited: None,
            generation,
            drains: true,
            records: false,
            handed: 0,
            clock: 0,
            head: loaded_head,
        }
    }

    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        let mut effects = self.drained_step(input);
        let up = effects.iter().find_map(|e| match e {
            Effect::Send(ToDaemon::State { seq, session: Some(_), .. }) => Some(*seq),
            _ => None,
        });
        if let Some(seq) = up.filter(|_| self.records && self.exited.is_none()) {
            effects.extend(self.drained_step(Input::Frame(FromDaemon::Recorded { seq })));
        }
        effects
    }

    fn drained_step(&mut self, input: Input) -> Vec<Effect> {
        let mut effects = self.one(input);
        let mut n = 0;
        while self.drains && n < 1000 && effects.iter().any(|e| matches!(e, Effect::Send(_))) && self.exited.is_none() {
            n += 1;
            let more = self.one(self.drained());
            if !more.iter().any(|e| matches!(e, Effect::Send(_))) {
                effects.extend(more);
                break;
            }
            effects.extend(more);
        }
        effects
    }

    fn one(&mut self, input: Input) -> Vec<Effect> {
        let effects = self.feed(input);
        for e in &effects {
            self.perform(e);
        }
        effects
    }

    /// Gives the core one input and keeps what it returns, performing none of it: a test that
    /// is the loop performs each effect with [`Rig::perform`], in order, and does its own part
    /// between two of them.
    pub fn feed(&mut self, input: Input) -> Vec<Effect> {
        if input == Input::Connected {
            self.handed = 0;
        }
        self.clock += 1;
        let at = humantime::format_rfc3339_millis(humantime::parse_rfc3339("2026-12-01T00:00:00Z").unwrap() + std::time::Duration::from_millis(self.clock)).to_string();
        let effects = self.core.step(&at, input);
        self.reported_after_durable(&effects);
        self.effects.extend(effects.iter().cloned());
        effects
    }

    /// What is reported was made durable first (sidecar.md 3.3), checked of every input: in
    /// one input's effects no commit follows a frame that reports the state (`hello`, `head`,
    /// `entry`), and each reported head is the last committed sequence.
    fn reported_after_durable(&mut self, effects: &[Effect]) {
        let mut reported = None;
        for (i, e) in effects.iter().enumerate() {
            match e {
                Effect::Commit(tx) => {
                    assert!(reported.is_none(), "a commit at effect {i} after the frame that reports the state at effect {}: {effects:?}", reported.unwrap_or(0));
                    if let Some(last) = tx.rows.last() {
                        self.head = self.head.max(last.seq);
                    }
                }
                Effect::Send(ToDaemon::Hello(h)) => {
                    assert_eq!(h.head, self.head, "hello's head is not the last seq committed before it: {effects:?}");
                    reported = Some(i);
                }
                Effect::Send(ToDaemon::Head { head, .. }) => {
                    assert_eq!(*head, self.head, "head is not the last seq committed before it: {effects:?}");
                    reported = Some(i);
                }
                Effect::Send(ToDaemon::Entry(_)) => reported = Some(i),
                _ => {}
            }
        }
    }

    /// Moves the clock the next inputs are given at by `d`: time passing, which the core
    /// learns only with an input.
    pub fn later(&mut self, d: std::time::Duration) {
        self.clock += d.as_millis() as u64;
    }

    /// Moves the clock to at least `d` after its start: a test with a clock of its own keeps
    /// the core's time with it. The clock never goes back.
    pub fn not_before(&mut self, d: std::time::Duration) {
        self.clock = self.clock.max(d.as_millis() as u64);
    }

    /// Performs the rig's part of one effect: a commit on the file (durable when this
    /// returns), a frame sent, a write kept, the exit.
    pub fn perform(&mut self, e: &Effect) {
        match e {
            Effect::Commit(tx) => self.writer.commit(tx).expect("every transaction the core makes commits"),
            Effect::Send(f) => {
                self.handed += 1;
                self.sent.push(f.clone());
            }
            Effect::Write { bytes, entry } => self.written.push((serde_json::from_slice(bytes).unwrap(), entry.clone())),
            Effect::Exit(s) => self.exited = Some(*s),
            _ => {}
        }
    }

    /// The connection's word that it sent every frame handed to it so far.
    pub fn drained(&self) -> Input {
        Input::Drained { taken: self.handed }
    }

    /// Gives [`Rig::drained`].
    pub fn drain(&mut self) -> Vec<Effect> {
        let d = self.drained();
        self.step(d)
    }

    pub fn frame(&mut self, f: FromDaemon) -> Vec<Effect> {
        self.step(Input::Frame(f))
    }

    pub fn give(&mut self, deliveries: Vec<Given>) -> Vec<Effect> {
        self.frame(FromDaemon::Give { deliveries })
    }

    pub fn harness(&mut self, v: Value) -> Vec<Effect> {
        self.step(Input::Line(v.to_string().into_bytes()))
    }

    /// The harness runs turn `h` for the prompt written last, as Codex answers a write (5.2):
    /// `started`, then, while that prompt's entry is begun, the echo that names `h` as its turn.
    pub fn runs(&mut self, h: &str) -> Vec<Effect> {
        let mut effects = self.harness(json!({"t": "started", "turn": h}));
        let last = self.written.iter().rev().find(|(v, _)| v["t"] == "prompt").map(|(v, _)| v["id"].as_str().expect("a prompt's id").to_owned());
        if let Some(id) = last.filter(|id| self.kept(id).is_some_and(|(w, ..)| w == "begun")) {
            effects.extend(self.harness(json!({"t": "echo", "id": id, "turn": h})));
        }
        effects
    }

    /// Connected, `hello`, the first `give` (empty), `events {after: 0}`, the harness started
    /// and up, and its start recorded.
    pub fn up(&mut self) {
        self.records = true;
        self.step(Input::Connected);
        self.give(vec![]);
        self.frame(FromDaemon::Events { after: 0 });
        self.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
        self.harness(json!({"t": "up", "session": "s1", "model": "m", "version": "v"}));
    }

    /// What the connection was last told runs in the background, the output's next `head` sent:
    /// the first command's text and how many there are.
    pub fn in_background(&mut self) -> Option<(String, u32)> {
        self.step(Input::Timer(Timer::Flush));
        self.step(Input::Timer(Timer::Head));
        let said = self.sent.iter().rev().find_map(|f| match f {
            ToDaemon::Hello(h) => Some(h.background.clone()),
            ToDaemon::Head { background, .. } => Some(background.clone()),
            _ => None,
        });
        said.flatten().map(|b| (b.text().to_owned(), b.count()))
    }

    /// The statements sent of entry `id`, in order.
    pub fn stated(&self, id: &str) -> Vec<Entry> {
        self.sent.iter().filter_map(|f| match f {
            ToDaemon::Entry(e) if e.id == id => Some(e.clone()),
            _ => None,
        }).collect()
    }

    /// The last statement sent of entry `id`.
    pub fn last(&self, id: &str) -> Option<Entry> {
        self.stated(id).pop()
    }

    /// The results stated of entry `id`, in order: `effect`, `not_done:<reason>`, `unknown`,
    /// `taken_back`; and `todo`, `begun` for the statements before.
    pub fn states(&self, id: &str) -> Vec<String> {
        self.stated(id).iter().map(word).collect()
    }

    /// Entry `id` as the file has it: its state's word (as [`Rig::states`] spells it), its
    /// start and turn. None when the file has no such entry.
    pub fn kept(&self, id: &str) -> Option<(String, Option<u32>, Option<u32>)> {
        let c = rusqlite::Connection::open_with_flags(&self.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let row = c.query_row("SELECT state, result, reason, generation, turn FROM entry WHERE id = ?1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get(3)?, r.get(4)?)));
        match row {
            Ok((state, result, reason, g, t)) => Some((kept_word(&state, result.as_deref(), reason.as_deref()), g, t)),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => panic!("{e}"),
        }
    }

    /// The prompts written to the harness for entry `id`.
    pub fn prompt_writes(&self, id: &str) -> usize {
        self.written.iter().filter(|(v, _)| v["t"] == "prompt" && v["id"] == id).count()
    }

    /// The writes the core gave for entry `id`, as [`Input::Written`] would report them once
    /// written whole: the test says when.
    pub fn written_of(&self, id: &str) -> usize {
        self.written.iter().filter(|(_, e)| e.as_deref() == Some(id)).count()
    }

    pub fn turn_ends(&self) -> Vec<ToDaemon> {
        self.sent.iter().filter(|f| matches!(f, ToDaemon::TurnEnded { .. })).cloned().collect()
    }

    /// Every row committed so far, in order.
    pub fn rows(&self) -> Vec<crate::file::Row> {
        self.effects.iter().filter_map(|e| match e {
            Effect::Commit(tx) => Some(tx.rows.clone()),
            _ => None,
        }).flatten().collect()
    }

    pub fn clear(&mut self) {
        self.sent.clear();
        self.written.clear();
        self.effects.clear();
    }
}

/// A statement's word: `todo`, `begun`, or the result, `not_done:<reason>` for `not_done`.
pub fn word(e: &Entry) -> String {
    match &e.state {
        EntryState::Todo => "todo".into(),
        EntryState::Begun => "begun".into(),
        EntryState::Ended { result, reason } => {
            let result = serde_json::to_value(result).unwrap();
            kept_word("ended", result.as_str(), reason.as_deref())
        }
    }
}

fn kept_word(state: &str, result: Option<&str>, reason: Option<&str>) -> String {
    match (state, result, reason) {
        ("ended", Some(r), Some(why)) => format!("{r}:{why}"),
        ("ended", Some(r), None) => r.into(),
        (s, ..) => s.into(),
    }
}

/// The guard of what the fake harness's script `spawn` started (sidecar.md 14.1.2), shared by
/// the sidecar's and the daemon's process tests: each process ended through its own stop
/// channel, never by a number, and checked gone after the test.
pub mod shapes {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use crate::process::{Row, System, Table, Var};

    /// How long the guard waits for one process to go.
    pub const WAIT: Duration = Duration::from_secs(10);

/// Every process a fixture of the running test recorded (pid and start), as it was recorded:
/// after the test, each must be gone, whether it is still this process's child or not.
static MADE: std::sync::Mutex<Vec<(u32, u64)>> = std::sync::Mutex::new(Vec::new());

/// What a fixture made and could not identify (its start not read, its record not read or
/// without sense): each fails the test, since it cannot be checked gone.
static UNKNOWN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn unknown(why: String) {
    UNKNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(why);
}

pub fn made(pid: u32, start: u64) {
    let mut m = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !m.contains(&(pid, start)) {
        m.push((pid, start));
    }
}

/// What the fixtures recorded that is still there, as the same process, or that could not be
/// checked (a read that failed is never "gone"): each with why; forgotten after.
pub fn left_made() -> Vec<String> {
    let mut m = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let left = m
        .iter()
        .filter_map(|(pid, start)| match System.row(*pid) {
            Ok(Some(r)) if r.start == *start && !r.exited => Some(format!("{pid} (start {start}) is still there")),
            Ok(_) => None,
            Err(e) => Some(format!("{pid} (start {start}) could not be checked: {e}")),
        })
        .collect::<Vec<_>>();
    m.clear();
    let mut u = UNKNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    left.into_iter().chain(u.drain(..).map(|w| format!("a process that could not be identified: {w}"))).collect()
}

/// The processes the fake harness's script `spawn` started, by role, as it wrote them: ended
/// when this is dropped through their own stop channels, never by a number: the stop file,
/// and the FIFO beside it for those that cannot watch the file (`/bin/sh` on macOS); each
/// waited for, within a bound of its own. Made before the script runs, so that a test that
/// fails before the script's list is read still ends what each shape wrote it started (its
/// own file, each line with the start its creator read while it held the process); and
/// each recorded for the check after the test.
pub struct Shapes {
    pub stop: PathBuf,
    /// The script's list (`spawned`): the shapes' own files are `spawned.<k>`.
    pub list: PathBuf,
    pub procs: std::collections::BTreeMap<String, (u32, u64)>,
}

impl Shapes {
    pub fn of(&self, role: &str) -> (u32, u64) {
        *self.procs.get(role).unwrap_or_else(|| panic!("no {role} among {:?}", self.procs))
    }

    pub fn pid(&self, role: &str) -> u32 {
        self.of(role).0
    }

    /// Whether `role`'s process is alive as the one that was started.
    pub fn alive(&self, role: &str) -> bool {
        let (pid, start) = self.of(role);
        System.row(pid).ok().flatten().is_some_and(|r| r.start == start && !r.exited)
    }

    pub fn row(&self, role: &str) -> Row {
        System.row(self.pid(role)).unwrap().unwrap_or_else(|| panic!("{role} is gone"))
    }

    pub fn var(&self, role: &str, name: &str) -> Var {
        System.var(self.pid(role), name)
    }
}

impl Drop for Shapes {
    fn drop(&mut self) {
        let _ = std::fs::write(&self.stop, "");
        // The FIFO's line to each that waits on it: written without waiting for a reader (none
        // is there when none waits).
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(format!("{}.fifo", self.stop.display())) {
            let _ = f.write_all(&[b'\n'; 64]);
        }
        // What the shapes wrote they started, though the script's list was never read: with
        // the start recorded then, never one read from the number now. Exactly the manifests
        // the script's ledger names (written before each start, so no ledger: nothing was
        // started); each start in it, and each manifest it names, read: one missing,
        // unreadable or empty, a line without sense or without a start, is a process the test
        // cannot identify, which fails it; never left out.
        let mut procs = self.procs.clone();
        let ledger = format!("{}.ledger", self.list.display());
        let entries = match std::fs::read_to_string(&ledger) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                unknown(format!("{ledger} cannot be read: {e}"));
                String::new()
            }
        };
        for entry in entries.lines() {
            let w: Vec<&str> = entry.split_whitespace().collect();
            let Some(k) = w.first().and_then(|k| k.parse::<usize>().ok()) else {
                unknown(format!("a line of {ledger} names no shape: {entry:?}"));
                continue;
            };
            match (w.get(2).and_then(|p| p.parse::<u32>().ok()), w.get(3).and_then(|s| s.parse::<u64>().ok())) {
                (Some(pid), Some(start)) => {
                    procs.entry(format!("shape#{k}")).or_insert((pid, start));
                }
                _ => unknown(format!("shape {k} was being started and was not recorded: {entry:?}")),
            }
            let path = format!("{}.{k}", self.list.display());
            // What a shape started later (`spawner`), in a file of its own beside its manifest.
            let late = std::fs::read_to_string(format!("{path}.late")).unwrap_or_default();
            let text = match std::fs::read_to_string(&path) {
                Ok(t) if !t.trim().is_empty() => format!("{t}\n{late}"),
                Ok(_) => {
                    unknown(format!("{path} is empty"));
                    continue;
                }
                Err(e) => {
                    unknown(format!("{path} cannot be read: {e}"));
                    continue;
                }
            };
            for l in text.lines().filter(|l| !l.trim().is_empty()) {
                let mut w = l.split_whitespace();
                let (Some(role), Some(pid), Some(start)) = (w.next(), w.next().and_then(|p| p.parse::<u32>().ok()), w.next().and_then(|s| s.parse::<u64>().ok())) else {
                    unknown(format!("a line of {path} names no identity: {l:?}"));
                    continue;
                };
                let role = role.trim_end_matches('!').to_string();
                if !procs.values().any(|(p, s)| *p == pid && *s == start) {
                    procs.insert(format!("{role}#{k}"), (pid, start));
                }
            }
        }
        for (pid, start) in procs.values() {
            made(*pid, *start);
            let until = Instant::now() + WAIT;
            while System.row(*pid).ok().flatten().is_some_and(|r| r.start == *start && !r.exited) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}


    /// Its stop channel and its list, for the script's file `out` (`FAKE_SPAWNED`).
    impl Shapes {
        pub fn new(out: &std::path::Path) -> Shapes {
            Shapes { stop: PathBuf::from(format!("{}.stop", out.display())), list: out.to_path_buf(), procs: Default::default() }
        }

        /// Read the list once, returning None only if it has not been published.
        pub fn try_read(&mut self) -> Option<()> {
            let text = match std::fs::read_to_string(&self.list) {
                Ok(text) => text,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
                Err(e) => panic!("cannot read the shapes: {e}"),
            };
            for l in text.lines() {
                let w: Vec<&str> = l.split_whitespace().collect();
                self.procs.insert(w[1].to_string(), (w[2].parse().unwrap(), w[3].parse().unwrap()));
            }
            Some(())
        }
    }
}


pub mod program {
    //! The fake harness as a program, and the sidecar's loop with the fake adapter: the two
    //! roles a process test's own executable plays (sidecar.md 14.1.1), in this crate's tests
    //! and the daemon's alike. The test binary's `main` calls them for `--fake-harness` and
    //! `--host <dir>`; nothing of the product knows them.

    use std::io::{BufRead, Write};
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    /// The one option of the requests `deaf` makes with `FAKE_ASKS`: long, so that each answer
    /// line is about 370 bytes, shorter than `PIPE_BUF` (a write of one is never cut) and
    /// enough of them fill a pipe.
    pub fn long_option() -> String {
        format!("accept-{}", "p".repeat(300))
    }

    use super::fake;

    // The script supplies only post data. No program, option, path or caller comes from it.
    fn chat_post(body: &str) -> std::io::Result<String> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Post { intent: String, to: String, text: String }
        let Post { intent, to, text } = serde_json::from_str(body)?;
        let bin = std::env::current_exe()?.with_file_name("workriver");
        let out = Command::new(bin).args(["chat","post"])
            .arg(format!("--intent={intent}")).arg(format!("--to={to}")).arg(format!("--text={text}"))
            .output()?;
        let code = out.status.code().unwrap_or(-1);
        let text = if code == 0 && out.stderr.is_empty() { String::from_utf8_lossy(&out.stdout) }
            else { "command failed".into() };
        Ok(format!("chat post: {code} {text}"))
    }

    /// One `call` line, `chat post JSON` through the adjacent binary or
    /// `METHOD PATH JSON` (the body may be left out): an HTTP/1.1 request to
    /// `127.0.0.1:$WORKRIVER_PORT` with `Authorization: Bearer $WORKRIVER_TOKEN`, the two the
    /// daemon gives every harness it starts. Its answer as `STATUS BODY`; a line that cannot be
    /// sent, `failed: ...`.
    fn call(line: &str) -> String {
        use std::io::Read;
        if let Some(body) = line.strip_prefix("chat post ") {
            return chat_post(body).unwrap_or_else(|e| format!("chat post: failed: {e}"));
        }
        let mut parts = line.trim().splitn(3, ' ');
        let (method, path, body) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or("").trim());
        let sent = || -> std::io::Result<String> {
            let port = std::env::var("WORKRIVER_PORT").map_err(std::io::Error::other)?;
            let token = std::env::var("WORKRIVER_TOKEN").map_err(std::io::Error::other)?;
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port.parse::<u16>().map_err(std::io::Error::other)?))?;
            s.set_read_timeout(Some(Duration::from_secs(30)))?;
            write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
            let mut got = String::new();
            s.read_to_string(&mut got)?;
            let status = got.split(' ').nth(1).unwrap_or_default().to_string();
            let answer = got.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or_default();
            Ok(format!("{status} {answer}"))
        };
        sent().unwrap_or_else(|e| format!("failed: {e}"))
    }

    /// The fake harness: the protocol of `testing::fake`, played by a script per prompt, named
    /// by the last word of its text:
    /// `quick` (a turn that ends at once), `reply` (one in which the model says something,
    /// then it ends), `hold` (a turn that runs until stopped), `slow` (one
    /// that ends after 300 ms), `refuse` (an error reply), `quota` (no quota for this prompt),
    /// `gate` (a turn that ends, then it
    /// reads nothing until the file `FAKE_GATE` holds a close begun, and logs how much then
    /// reaches it), `chatty` (it ignores TERM, keeps talking every 5 ms and outlives
    /// its input), `tool` (a command's item with its own process), `closein` (it closes its own
    /// input and lives on), `silent` (it reads the prompt and says nothing of it), `ask` (a
    /// turn that opens a request with the options `accept` and `decline`, says something of
    /// the answer it reads, then ends), `aside` and `asides` (one that asks one question or two
    /// and does not wait, then runs as `hold`, and says something of an answer that comes), `late` (it reads the prompt and says nothing until the file
    /// named by `FAKE_RELEASE` exists, reading on meanwhile; then it says `started` and the
    /// echo and runs as `hold`: the window before the harness names its turn, decision 137),
    /// `released` (a turn that runs until the file `FAKE_RELEASE` exists, then the model says
    /// something and it ends), `background` (as `reply`, and a command runs on in the background
    /// after it), `stream` (a reply streamed as 250 deltas of one item, one each
    /// 20 ms, then it ends: what the page draws while a reply streams). When the file named by `FAKE_DOWN` exists it exits at once, before
    /// it is up; when the one named by `FAKE_MUTE` exists it never says it is up, and exits as
    /// soon as the `FAKE_DOWN` file appears.
    /// While the file named by `FAKE_LINGER` exists it outlives its input (at most 60 s), and it
    /// exits once that file is removed.
    /// A prompt whose text holds lines `call METHOD PATH JSON` runs those instead of a script:
    /// each is a request to the local API with the agent's own token ([`call`]), its answer the
    /// model's output, then the turn ends.
    /// With `FAKE_LOG` it appends every line it reads, whole or cut short, to that file: what
    /// the harness itself received; and each call with its answer. When the file named by `FAKE_END` appears it exits at once:
    /// a test's way to end it with no signal.
    pub fn fake_harness() -> i32 {
        let exists = |var: &str| std::env::var(var).is_ok_and(|p| Path::new(&p).exists());
        if exists("FAKE_DOWN") {
            return 1;
        }
        if std::env::var("FAKE_END").is_ok() {
            std::thread::spawn(move || {
                loop {
                    if exists("FAKE_END") {
                        std::process::exit(0);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
        }
        let mute = exists("FAKE_MUTE");
        if mute {
            std::thread::spawn(move || {
                let until = Instant::now() + Duration::from_secs(60);
                while Instant::now() < until {
                    if exists("FAKE_DOWN") {
                        std::process::exit(1);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
        }
        let stdin = std::io::stdin();
        let out = std::sync::Arc::new(std::sync::Mutex::new(std::io::stdout()));
        let say = |v: Value| {
            let mut o = out.lock().unwrap();
            let _ = writeln!(o, "{v}");
            let _ = o.flush();
        };
        // Its stop channel (`FAKE_STOP`): a test's guard ends it by that file, never by its
        // number.
        if let Ok(stop) = std::env::var("FAKE_STOP") {
            std::thread::spawn(move || {
                loop {
                    if Path::new(&stop).exists() {
                        std::process::exit(0);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
        }
        // With FAKE_MEMBER it starts at once a process of its own group that outlives it, and
        // names it in that file by pid and start time, read while it holds it; the member
        // watches the same stop file.
        if let Ok(path) = std::env::var("FAKE_MEMBER") {
            let stop = std::env::var("FAKE_STOP").unwrap_or_else(|_| format!("{path}.stop"));
            let mut member = Command::new(std::env::current_exe().unwrap()).arg("--shape").arg("wait").arg(&stop).arg("-").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
            let tmp = format!("{path}.tmp");
            // Its pid and start time: whoever ends it later checks it is still this process.
            // A start that cannot be read is written `?`: the test then knows it has a process
            // it cannot identify, and fails.
            let start = crate::process::start(member.id()).map_or_else(|| "?".to_string(), |s| s.to_string());
            std::fs::write(&tmp, format!("{} {start}", member.id())).unwrap();
            std::fs::rename(&tmp, &path).unwrap();
            // Reaped here if it ends while the harness lives; it outlives the harness otherwise.
            std::thread::spawn(move || {
                let _ = member.wait();
            });
        }
        let log = std::env::var("FAKE_LOG").ok().map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap());
        // The session it reports: the one it was asked to resume, else one made from its pid.
        let args: Vec<String> = std::env::args().collect();
        let session = args.iter().position(|a| a == "--resume").and_then(|i| args.get(i + 1).cloned()).unwrap_or_else(|| format!("s{}", std::process::id()));
        let mut n = 0;
        let running: std::sync::Arc<std::sync::Mutex<Option<String>>> = std::sync::Arc::default();
        let mut asking: Option<String> = None;
        let mut outlive = false;
        let mut reader = stdin.lock();
        loop {
            let mut raw = Vec::new();
            if reader.read_until(b'\n', &mut raw).unwrap_or(0) == 0 {
                // Its input's end, logged (L1).
                if let Some(mut l) = log.as_ref() {
                    let _ = writeln!(l, "cut 0 end");
                }
                break;
            }
            let whole = raw.last() == Some(&b'\n');
            if let Some(mut l) = log.as_ref() {
                let head = String::from_utf8_lossy(&raw[..raw.len().min(200)]).into_owned();
                let _ = writeln!(l, "{} {} {}", if whole { "whole" } else { "cut" }, raw.len(), head.replace('\n', " "));
            }
            let Ok(v) = serde_json::from_slice::<Value>(&raw) else { continue };
            match v["t"].as_str().unwrap_or_default() {
                // The environment its adapter was made with (C1): compared with its own, each
                // name `equal` or `differs`, and `PATH` whole, into the file `FAKE_ENVCHECK`;
                // no other value.
                "env" => {
                    let mut report = String::new();
                    for pair in v["vars"].as_array().into_iter().flatten() {
                        let (name, value) = (pair[0].as_str().unwrap_or_default(), pair[1].as_str());
                        let same = std::env::var(name).ok().as_deref() == value;
                        report.push_str(&format!("{name} {}\n", if same { "equal" } else { "differs" }));
                    }
                    report.push_str(&format!("PATH= {}\n", std::env::var("PATH").unwrap_or_default()));
                    if let Ok(p) = std::env::var("FAKE_ENVCHECK") {
                        std::fs::write(format!("{p}.tmp"), report).unwrap();
                        std::fs::rename(format!("{p}.tmp"), p).unwrap();
                    }
                }
                "begin" if mute => {}
                "begin" => {
                    say(json!({"t": "up", "session": session, "model": "fake-1", "version": "0.1"}));
                    // The script's shapes at once, with no prompt, when `<FAKE_SPAWN>.now` is
                    // there (an agent no test prompts: a manager).
                    if std::env::var("FAKE_SPAWN").is_ok_and(|f| Path::new(&format!("{f}.now")).exists()) {
                        spawn(&session);
                    }
                }
                // One that comes while its turn runs is read in it, as Codex does (5.3).
                "prompt" if running.lock().unwrap().is_some() => {
                    let t = running.lock().unwrap().clone();
                    say(json!({"t": "accepted", "id": v["id"], "turn": t}));
                    say(json!({"t": "echo", "id": v["id"], "turn": t}));
                    say(json!({"t": "output", "turn": t, "text": "read"}));
                }
                "prompt" => {
                    n += 1;
                    let t = format!("h{n}");
                    let id = v["id"].clone();
                    // The script is the text's last word: the daemon's prompt is the message as
                    // its recipient reads it, with who sent it before its text.
                    let text = v["text"].as_str().unwrap_or_default();
                    // A prompt with `call METHOD PATH JSON` lines: the agent calls the local
                    // API with its own token, as its command line would, line by line; the
                    // model says each answer, and the turn ends.
                    let calls: Vec<&str> = text.lines().filter_map(|l| l.trim().strip_prefix("call ")).collect();
                    if !calls.is_empty() {
                        say(json!({"t": "started", "turn": t}));
                        say(json!({"t": "echo", "id": id, "turn": t}));
                        for c in calls {
                            let answer = call(c);
                            if let Some(mut l) = log.as_ref() {
                                let _ = writeln!(l, "call {c} -> {answer}");
                            }
                            say(json!({"t": "output", "turn": t, "text": answer}));
                        }
                        say(json!({"t": "ended", "turn": t, "how": "completed"}));
                        continue;
                    }
                    let script = text.split_whitespace().rev().map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric())).find(|w| !w.is_empty()).unwrap_or_default();
                    match script {
                        "refuse" => say(json!({"t": "refused", "id": id, "error": "no"})),
                        "quota" => say(json!({"t": "unusable", "id": id, "reason": "quota"})),
                        "hide" => {
                            // U4: the turn ends, then the harness becomes a program whose
                            // environment the system does not show (macOS `/bin/sh`, Linux not
                            // dumpable) and outlives its sidecar, until `FAKE_STOP` (or its FIFO).
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            say(json!({"t": "ended", "turn": t, "how": "completed"}));
                            let stop = std::env::var("FAKE_STOP").unwrap();
                            // TERM ignored, as across its exec: a sweep needs its KILL.
                            // SAFETY: sets this process's disposition of one signal.
                            unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
                            fifo(&stop);
                            return become_hidden(&stop, || {
                                let until = Instant::now() + Duration::from_secs(60);
                                while !Path::new(&stop).exists() && Instant::now() < until {
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                                0
                            });
                        }
                        "chatty" => {
                            // SAFETY: sets this process's disposition of one signal.
                            unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            let out = out.clone();
                            std::thread::spawn(move || loop {
                                {
                                    let mut o = out.lock().unwrap();
                                    let _ = writeln!(o, "{}", json!({"t": "say", "text": "still here"}));
                                    let _ = o.flush();
                                }
                                std::thread::sleep(Duration::from_millis(5));
                            });
                            outlive = true;
                        }
                        "spawn" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            for (pid, line) in spawn(&session) {
                                if let Some(pid) = pid {
                                    say(json!({"t": "tool", "item": format!("c{pid}"), "phase": "started", "title": line, "pid": pid}));
                                }
                            }
                            *running.lock().unwrap() = Some(t);
                        }
                        "tool" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            // A command's process under the harness, leading a session of its
                            // own as a tool shell does; ended by its handle below.
                            let mut c = std::process::Command::new("/bin/sleep");
                            c.arg("30").stdin(std::process::Stdio::null());
                            // SAFETY: setsid between fork and exec.
                            unsafe {
                                std::os::unix::process::CommandExt::pre_exec(&mut c, || {
                                    libc::setsid();
                                    Ok(())
                                });
                            }
                            let mut command = c.spawn().unwrap();
                            say(json!({"t": "tool", "item": "c1", "phase": "started", "title": "under", "pid": command.id()}));
                            // A command that is already gone when its row is written.
                            let mut gone = std::process::Command::new("/usr/bin/true").spawn().unwrap();
                            let pid = gone.id();
                            gone.wait().unwrap();
                            say(json!({"t": "tool", "item": "c2", "phase": "completed", "title": "gone", "pid": pid}));
                            // A live process that is not under the harness: the sidecar's parent.
                            // SAFETY: getppid has no arguments.
                            let outside = crate::process::parent(unsafe { libc::getppid() } as u32).unwrap_or(1);
                            say(json!({"t": "tool", "item": "c3", "phase": "started", "title": "outside", "pid": outside}));
                            // The rows are written while it lives.
                            std::thread::sleep(Duration::from_millis(500));
                            let _ = command.kill();
                            let _ = command.wait();
                            say(json!({"t": "ended", "turn": t, "how": "completed"}));
                        }
                        "gate" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            say(json!({"t": "ended", "turn": t, "how": "completed"}));
                            // It reads nothing until the file says a close was read; then it takes
                            // whatever reaches it until nothing more comes for 200 ms, and logs
                            // how much that was.
                            let db = std::env::var("FAKE_GATE").unwrap();
                            let until = Instant::now() + Duration::from_secs(60);
                            while Instant::now() < until {
                                let seen = rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                                    .and_then(|c| c.query_row("SELECT COUNT(*) FROM entry WHERE kind = 'close' AND state <> 'todo'", [], |r| r.get::<_, i64>(0)))
                                    .unwrap_or(0);
                                if seen > 0 {
                                    break;
                                }
                                std::thread::sleep(Duration::from_millis(10));
                            }
                            // SAFETY: changes the flags of this process's own standard input.
                            let flags = unsafe { libc::fcntl(0, libc::F_GETFL) };
                            unsafe { libc::fcntl(0, libc::F_SETFL, flags | libc::O_NONBLOCK) };
                            let mut got = 0;
                            let mut taken = Vec::new();
                            loop {
                                match reader.fill_buf() {
                                    Ok([]) => break,
                                    Ok(b) => {
                                        let k = b.len();
                                        got += k;
                                        taken.extend_from_slice(b);
                                        reader.consume(k);
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                        let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
                                        // SAFETY: one valid pollfd.
                                        if unsafe { libc::poll(&mut p, 1, 200) } <= 0 {
                                            break;
                                        }
                                    }
                                    Err(_) => break,
                                }
                            }
                            // SAFETY: as above.
                            unsafe { libc::fcntl(0, libc::F_SETFL, flags) };
                            if let Some(mut l) = log.as_ref() {
                                let _ = writeln!(l, "cut {got} drained");
                                // `leave`'s line among what it took (L2).
                                if taken.windows(11).any(|w| w == b"\"t\":\"leave\"") {
                                    let _ = writeln!(l, "cut 0 left");
                                }
                            }
                        }
                        // L2: it reads nothing more and keeps its input open; TERM is ignored
                        // and makes it take what reached its input, a line logged for each,
                        // and exit.
                        "deaf" => {
                            static TERMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                            extern "C" fn termed(_: libc::c_int) {
                                TERMED.store(true, std::sync::atomic::Ordering::SeqCst);
                            }
                            // SAFETY: sets this process's handler of one signal; the handler
                            // only stores to an atomic.
                            unsafe { libc::signal(libc::SIGTERM, termed as *const () as libc::sighandler_t) };
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            // With `FAKE_ASKS=<n>`: n requests, each of the one option
                            // [`long_option`], whose answers it never reads (K3a, L2).
                            let asks = std::env::var("FAKE_ASKS").ok().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                            for k in 0..asks {
                                say(json!({"t": "request", "req": format!("q{k}"), "turn": t, "kind": "command", "summary": "run it", "options": [long_option()]}));
                            }
                            say(json!({"t": "ended", "turn": t, "how": "completed"}));
                            let until = Instant::now() + Duration::from_secs(60);
                            while !TERMED.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < until {
                                std::thread::sleep(Duration::from_millis(5));
                            }
                            // SAFETY: changes the flags of this process's own standard input.
                            let flags = unsafe { libc::fcntl(0, libc::F_GETFL) };
                            unsafe { libc::fcntl(0, libc::F_SETFL, flags | libc::O_NONBLOCK) };
                            loop {
                                let mut raw = Vec::new();
                                match reader.read_until(b'\n', &mut raw) {
                                    Ok(0) => break,
                                    Ok(_) => {
                                        if let Some(mut l) = log.as_ref() {
                                            let head = String::from_utf8_lossy(&raw[..raw.len().min(200)]).into_owned();
                                            let _ = writeln!(l, "{} {} {}", if raw.last() == Some(&b'\n') { "whole" } else { "cut" }, raw.len(), head.replace('\n', " "));
                                        }
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                                    Err(_) => break,
                                }
                            }
                            if let Some(mut l) = log.as_ref() {
                                let _ = writeln!(l, "cut 0 deaf-end");
                            }
                            return 0;
                        }
                        "closein" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            say(json!({"t": "ended", "turn": t, "how": "completed"}));
                            // SAFETY: closes this process's own standard input.
                            unsafe { libc::close(0) };
                            std::thread::sleep(Duration::from_secs(30));
                            return 0;
                        }
                        // A prompt read and never confirmed: nothing comes of it.
                        "silent" => {}
                        "late" => {
                            let release = std::env::var("FAKE_RELEASE").unwrap();
                            let (out, running) = (out.clone(), running.clone());
                            std::thread::spawn(move || {
                                let until = Instant::now() + Duration::from_secs(60);
                                while !Path::new(&release).exists() && Instant::now() < until {
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                                // The two locks are never held together: `stop` holds `running` and says.
                                *running.lock().unwrap() = Some(t.clone());
                                let mut o = out.lock().unwrap();
                                let _ = writeln!(o, "{}", json!({"t": "started", "turn": t}));
                                let _ = writeln!(o, "{}", json!({"t": "echo", "id": id, "turn": t}));
                                let _ = o.flush();
                            });
                        }
                        "stream" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            let out = out.clone();
                            std::thread::spawn(move || {
                                for k in 0..250 {
                                    std::thread::sleep(Duration::from_millis(20));
                                    let mut o = out.lock().unwrap();
                                    let _ = writeln!(o, "{}", json!({"t": "delta", "text": format!("word{k} ")}));
                                    let _ = o.flush();
                                }
                                let mut o = out.lock().unwrap();
                                let _ = writeln!(o, "{}", json!({"t": "ended", "turn": t, "how": "completed"}));
                                let _ = o.flush();
                            });
                        }
                        "backlog" | "released" => {
                            let backlog = text.ends_with("backlog");
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            let release = std::env::var("FAKE_RELEASE").unwrap();
                            let out = out.clone();
                            std::thread::spawn(move || {
                                while !Path::new(&release).exists() {
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                                let mut o = out.lock().unwrap();
                                if backlog {
                                    for n in 0..1001 {
                                        writeln!(o, "{}", json!({"t":"output","turn":t,"text":format!("mark-{n}")})).unwrap();
                                    }
                                }
                                let _ = writeln!(o, "{}", json!({"t": "output", "turn": t, "text": "hi"}));
                                let _ = writeln!(o, "{}", json!({"t": "ended", "turn": t, "how": "completed"}));
                                let _ = o.flush();
                            });
                        }
                        // A turn that asks (one request with two options), says something of the
                        // answer it reads and ends.
                        "ask" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            say(json!({"t": "request", "req": format!("r{n}"), "turn": t, "kind": "command", "summary": "run it", "options": ["accept", "decline"]}));
                            asking = Some(t);
                        }
                        // A turn that asks as an adapter does (`ask_file`, `ask_permissions`,
                        // `ask_question`, `ask_tool`, `ask_unknown`: [`asks`]), says something of the answer it
                        // reads and ends.
                        w if w.starts_with("ask_") => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            for l in crate::testing::asks(&w["ask_".len()..], 100 + n, &t) {
                                say(l);
                            }
                            asking = Some(t);
                        }
                        // A turn that asks the user and does not wait, as the Codex adapter writes
                        // it, one question or two, and runs until stopped (sidecar.md 5.5).
                        "aside" | "asides" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            let two = [json!({"title": "Which colour should the button be?", "options": ["red", "blue"]}), json!({"title": "What should it say?", "options": null})];
                            let (text, asked) = if script == "aside" { ("Which colour should the button be?\n- red\n- blue", &two[..1]) } else { ("Which colour should the button be?\n- red\n- blue\n\nWhat should it say?", &two[..]) };
                            say(json!({"t": "row", "turn": t, "kind": "message", "body": {"item": format!("q{n}"), "text": text, "phase": "final_answer", "questions": asked}}));
                            *running.lock().unwrap() = Some(t);
                        }
                        // A turn that makes an offer nobody waits on, with a limit of 300 ms, and
                        // ends (sidecar.md 4.5).
                        "offer" => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            say(json!({"t": "request", "req": format!("o{n}"), "turn": t, "kind": "denied", "summary": "retry it", "options": ["approve_retry"], "holds": false, "expires_ms": 300}));
                            say(json!({"t": "ended", "turn": t, "how": "completed"}));
                        }
                        text => {
                            say(json!({"t": "started", "turn": t}));
                            say(json!({"t": "echo", "id": id, "turn": t}));
                            match text {
                                "hold" => *running.lock().unwrap() = Some(t),
                                // A turn in which the model says something: the prompt's evidence of effect.
                                word if word.starts_with("trace") && word.len() == 37 => {
                                    say(json!({"t":"output", "turn":t, "text":word}));
                                    say(json!({"t":"ended", "turn":t, "how":"completed"}));
                                }
                                "reply" | "background" => {
                                    say(json!({"t": "output", "turn": t, "text": "hi"}));
                                    if text == "background" {
                                        say(json!({"t": "background", "text": "Wait five seconds"}));
                                    }
                                    say(json!({"t": "ended", "turn": t, "how": "completed"}));
                                }
                                "slow" => {
                                    std::thread::sleep(Duration::from_millis(300));
                                    say(json!({"t": "say", "text": "slow work done"}));
                                    say(json!({"t": "ended", "turn": t, "how": "completed"}));
                                }
                                _ => {
                                    say(json!({"t": "say", "text": "done"}));
                                    say(json!({"t": "ended", "turn": t, "how": "completed"}));
                                }
                            }
                        }
                    }
                }
                "answer" => {
                    if let Some(t) = asking.take() {
                        say(json!({"t": "output", "turn": t, "text": format!("answered {}", v["payload"])}));
                        say(json!({"t": "ended", "turn": t, "how": "completed"}));
                    }
                }
                "stop" => {
                    let t = v["turn"].as_str().unwrap_or_default().to_owned();
                    let mut running = running.lock().unwrap();
                    if running.as_deref() == Some(t.as_str()) {
                        *running = None;
                        say(json!({"t": "ended", "turn": t, "how": "interrupted"}));
                    }
                }
                _ => {}
            }
        }
        if outlive {
            std::thread::sleep(Duration::from_secs(60));
        }
        let until = Instant::now() + Duration::from_secs(60);
        while exists("FAKE_LINGER") && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        0
    }

    /// The script `spawn` (sidecar.md 14.1.2): the shapes named one a line in the file
    /// `FAKE_SPAWN`, each started; what each is, as `shape role pid start` lines, written whole
    /// to the file `FAKE_SPAWNED`, each start the one its creator read while it held it (the
    /// process itself, or its parent right after making it). Every process of it ends through
    /// its own stop channel: the file `<FAKE_SPAWNED>.stop`, or, for those whose environment is
    /// made unreadable on macOS (`/bin/sh`), a line of the FIFO beside it; the test's guard
    /// uses both and signals none. For a `command`, its pid, which the harness reports in a
    /// `tool` line `started`.
    fn spawn(session: &str) -> Vec<(Option<u32>, String)> {
        use crate::launch::MARKER;
        use crate::process::{System, Table, Var};
        let spawned = std::env::var("FAKE_SPAWNED").unwrap();
        let stop = format!("{spawned}.stop");
        let shapes = std::fs::read_to_string(std::env::var("FAKE_SPAWN").unwrap()).unwrap();
        let me = std::env::current_exe().unwrap();
        let (other_agent, other_tag) = others();
        let mut lines = Vec::new();
        let mut tools = Vec::new();
        fifo(&stop);
        // The ledger, `<FAKE_SPAWNED>.ledger`: a line `k shape` written whole before shape `k` is
        // started, made `k shape pid start` once it is; so every start is in it before it is
        // made, and a test's guard reads exactly the manifests it names.
        let ledger = format!("{spawned}.ledger");
        let mut started: Vec<String> = Vec::new();
        let publish = |rows: &[String]| {
            let tmp = format!("{ledger}.tmp");
            std::fs::write(&tmp, rows.join("\n")).unwrap();
            std::fs::rename(&tmp, &ledger).unwrap();
        };
        for (k, shape) in shapes.lines().map(str::trim).filter(|l| !l.is_empty()).enumerate() {
            let out = format!("{spawned}.{k}");
            started.push(format!("{k} {shape}"));
            publish(&started);
            let mut c = Command::new(&me);
            c.arg("--shape").arg(shape).arg(&stop).arg(&out).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            match shape {
                "second" | "daemon" => {
                    c.env_remove(MARKER).env("FAKE_SESSION", session);
                }
                "both:agent" => {
                    c.env(MARKER, &other_agent).env("FAKE_SESSION", session);
                }
                "both:tag" => {
                    c.env(MARKER, &other_tag).env("FAKE_SESSION", session);
                }
                "other" => {
                    c.env(MARKER, &other_tag);
                }
                _ => {}
            }
            let mut child = c.spawn().unwrap();
            // Its start, read while it is held unreaped.
            let at = crate::process::start(child.id()).map_or_else(|| "?".to_string(), |s| s.to_string());
            *started.last_mut().expect("pushed just now") = format!("{k} {shape} {} {at}", child.id());
            publish(&started);
            let until = Instant::now() + Duration::from_secs(10);
            while !settled(&out) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            if matches!(shape, "far" | "second" | "both:agent" | "both:tag") {
                // The middle process: it exits once its child is made, which then has parent 1.
                let _ = child.wait();
            }
            // A manifest missing, unreadable or empty names no identity: a line that fails the
            // test, never one left out.
            let text = match std::fs::read_to_string(&out) {
                Ok(t) if !t.trim().is_empty() => t,
                Ok(_) => format!("{shape}-empty ? ?"),
                Err(e) => format!("{shape}-unread({}) ? ?", e.kind()),
            };
            for l in text.lines() {
                let mut w = l.split_whitespace();
                let (Some(role), Some(pid), Some(start)) = (w.next(), w.next().and_then(|p| p.parse::<u32>().ok()), w.next().and_then(|s| s.parse::<u64>().ok())) else { continue };
                if role.ends_with('!') {
                    // Shown as it is only once its environment cannot be read any more.
                    let until = Instant::now() + Duration::from_secs(10);
                    while System.var(pid, MARKER) != Var::Unreadable && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                let role = role.trim_end_matches('!');
                // The start its creator recorded while it held it, never one read from the
                // number now.
                lines.push(format!("{shape} {role} {pid} {start}"));
                if role == "command" {
                    tools.push((Some(pid), format!("{shape} {role}")));
                }
            }
        }
        let tmp = format!("{spawned}.tmp");
        std::fs::write(&tmp, lines.join("\n")).unwrap();
        std::fs::rename(&tmp, &spawned).unwrap();
        tools
    }

    /// Whether a shape's manifest is written and names no start still being made.
    fn settled(path: &str) -> bool {
        std::fs::read_to_string(path).is_ok_and(|t| !t.contains("-starting "))
    }

    /// Another start's markers beside this process's own (`WORKRIVER_AGENT`): another agent of
    /// this directory (`FAKE_OTHER_AGENT`, else `a8`), and this agent and generation under
    /// another directory's tag.
    fn others() -> (String, String) {
        let mine = std::env::var(crate::launch::MARKER).unwrap_or_default();
        let parts: Vec<&str> = mine.split('/').collect();
        let (generation, tag) = (parts.get(1).copied().unwrap_or("1"), parts.get(2).copied().unwrap_or(""));
        let agent = std::env::var("FAKE_OTHER_AGENT").unwrap_or_else(|_| "a8".into());
        (format!("{agent}/{generation}/{tag}"), format!("{}/{generation}/ffffffffffff", parts.first().copied().unwrap_or(super::AGENT)))
    }

    /// A shape's process (`--shape <shape> <stop> <out>`): it makes itself what the shape says,
    /// writes `role pid` lines whole to `out` (a role marked `!` is shown once its environment
    /// cannot be read), and waits until `stop` exists (at most 60 s).
    pub fn shape(args: &[String]) -> i32 {
        use crate::launch::MARKER;
        let (name, stop, out) = (args[0].as_str(), args[1].clone(), args[2].clone());
        let me = std::env::current_exe().unwrap();
        let wait = || {
            let until = Instant::now() + Duration::from_secs(60);
            while !Path::new(&stop).exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            0
        };
        // Each process's start, read while its creator holds it: this process's own, and each
        // child's right after it is made, unreaped (`made`); a line of a process below gives
        // its own.
        // A start that could not be read is written `?`, never left out: the test then knows it
        // has a process it cannot identify, and fails.
        let made: std::cell::RefCell<std::collections::HashMap<u32, Option<u64>>> = Default::default();
        let own = crate::process::start(std::process::id());
        let start_of = |p: u32| if p == std::process::id() { own } else { made.borrow().get(&p).copied().flatten() };
        let record = |lines: &[(&str, u32)]| {
            let text: Vec<String> = lines.iter().map(|(r, p)| format!("{r} {p} {}", start_of(*p).map_or_else(|| "?".to_string(), |s| s.to_string()))).collect();
            let tmp = format!("{out}.tmp");
            std::fs::write(&tmp, text.join("\n")).unwrap();
            std::fs::rename(&tmp, &out).unwrap();
        };
        // Before each process this one makes, its manifest names what it made so far and the
        // one being made, which names no identity: a shape that fails between the two leaves a
        // manifest that fails the test, never one without that start.
        let so_far: std::cell::RefCell<Vec<(String, u32)>> = Default::default();
        let pending = |role: &str| {
            if out == "-" {
                return;
            }
            let mut text: Vec<String> = so_far.borrow().iter().map(|(r, p)| format!("{r} {p} {}", start_of(*p).map_or_else(|| "?".to_string(), |s| s.to_string()))).collect();
            text.push(format!("{role}-starting ? ?"));
            let tmp = format!("{out}.tmp");
            std::fs::write(&tmp, text.join("\n")).unwrap();
            std::fs::rename(&tmp, &out).unwrap();
        };
        // A process under this one that only waits, the environment changed by `env`.
        let under = |role: &str, env: &dyn Fn(&mut Command)| {
            let mut c = Command::new(&me);
            c.arg("--shape").arg(role).arg(&stop).arg("-").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            env(&mut c);
            pending(role);
            let pid = c.spawn().unwrap().id();
            made.borrow_mut().insert(pid, crate::process::start(pid));
            so_far.borrow_mut().push((format!("{role}-made"), pid));
            pid
        };
        let pid = std::process::id();
        // SAFETY: system calls on this process alone.
        let setsid = || unsafe { libc::setsid() };
        match name {
            "wait" => wait(),
            "wait-ignoring" => {
                // SAFETY: sets this process's disposition of one signal.
                unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
                wait()
            }
            "hidden" => {
                hide();
                wait()
            }
            "child" => {
                record(&[("child", pid)]);
                wait()
            }
            "outside" => {
                // A process of this one's environment that stands under nothing its creator
                // runs: made, named with its start, and left (this one exits at once, so it is
                // taken by the system's reaper); it waits on the same stop channel.
                let p = under("wait", &|_| {});
                record(&[("outside", p)]);
                0
            }
            "stubborn" => {
                // A member of the harness's group that ignores TERM: KILL ends it.
                // SAFETY: sets this process's disposition of one signal.
                unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
                record(&[("stubborn", pid)]);
                wait()
            }
            "foreign" | "fsidecar" | "fharness" => {
                // A daemon of another data directory (`foreign`), as far as a close can tell: it
                // removed the marker it was started with, names itself in its own `lock`, and
                // what it runs carries its own directory's tag: its sidecar, its harness, and
                // a `child` of that harness, all in the agent's tree.
                let tag = format!("{}/1/eeeeeeeeeeee", std::env::var("FAKE_OTHER_AGENT").unwrap_or_else(|_| "a8".into()));
                let next = match name {
                    "foreign" => {
                        // SAFETY: before any thread of its own.
                        unsafe { std::env::remove_var(MARKER) };
                        let data = format!("{out}.data");
                        std::fs::create_dir_all(&data).unwrap();
                        let path = std::path::PathBuf::from(format!("{data}/lock"));
                        let f = crate::host::lock::open_file(&path).unwrap();
                        crate::host::lock::Holder::me(None).unwrap().write(&f, &path).unwrap();
                        "fsidecar"
                    }
                    "fsidecar" => "fharness",
                    _ => "child",
                };
                let sub = format!("{out}.{next}");
                pending(next);
                let mut c = Command::new(&me);
                c.arg("--shape").arg(next).arg(&stop).arg(&sub).env(MARKER, &tag).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                let child = c.spawn().unwrap();
                let until = Instant::now() + Duration::from_secs(10);
                while !settled(&sub) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                // Waited for by its own stop channel, never here.
                drop(child);
                // What the process below wrote, passed on with the start it wrote (`?` where it
                // had none); what cannot be read or makes no sense is passed on as a line that
                // names no identity, so that the test fails rather than leaves it out.
                let mut lines: Vec<(String, u32)> = vec![(name.to_string(), pid)];
                let mut senseless = Vec::new();
                match std::fs::read_to_string(&sub) {
                    Ok(below) => {
                        for l in below.lines() {
                            let mut w = l.split_whitespace();
                            match (w.next(), w.next().and_then(|p| p.parse::<u32>().ok()), w.next()) {
                                (Some(r), Some(p), Some(st)) => {
                                    made.borrow_mut().insert(p, st.parse().ok());
                                    lines.push((if r == "child" { "foreign-child".into() } else { r.to_string() }, p));
                                }
                                _ => senseless.push(format!("{name}-below ? {l:?}")),
                            }
                        }
                    }
                    Err(e) => senseless.push(format!("{name}-below ? {e}")),
                }
                let refs: Vec<(&str, u32)> = lines.iter().map(|(r, p)| (r.as_str(), *p)).collect();
                record(&refs);
                if !senseless.is_empty() {
                    let mut text = std::fs::read_to_string(&out).unwrap();
                    for l in senseless {
                        text.push('\n');
                        text.push_str(&l);
                    }
                    let tmp = format!("{out}.tmp");
                    std::fs::write(&tmp, text).unwrap();
                    std::fs::rename(&tmp, &out).unwrap();
                }
                wait()
            }
            "session" => {
                setsid();
                record(&[("session", pid)]);
                wait()
            }
            "spawner" => {
                // W7: a session of its own, our marker as it came, TERM ignored; at its first
                // TERM it starts two processes, one with the marker and one without, and names
                // them, with their starts, in `<out>.late`.
                static TERMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                extern "C" fn on_term(_: libc::c_int) {
                    TERMED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                setsid();
                // SAFETY: sets this process's disposition of one signal; the handler only
                // stores to an atomic.
                unsafe { libc::signal(libc::SIGTERM, on_term as extern "C" fn(libc::c_int) as libc::sighandler_t) };
                record(&[("spawner", pid)]);
                let until = Instant::now() + Duration::from_secs(60);
                while !TERMED.load(std::sync::atomic::Ordering::SeqCst) && !Path::new(&stop).exists() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if TERMED.load(std::sync::atomic::Ordering::SeqCst) {
                    let marked = under("wait", &|_| {});
                    let bare = under("wait", &|c| {
                        c.env_remove(MARKER);
                    });
                    let line = |r: &str, p: u32| format!("{r} {p} {}", start_of(p).map_or_else(|| "?".to_string(), |s| s.to_string()));
                    let tmp = format!("{out}.late.tmp");
                    std::fs::write(&tmp, [line("late-marked", marked), line("late-bare", bare)].join("\n")).unwrap();
                    std::fs::rename(&tmp, format!("{out}.late")).unwrap();
                    // Its own manifest as it was: what it started is in `.late`.
                    record(&[("spawner", pid)]);
                }
                wait()
            }
            "alone" => {
                setsid();
                wait()
            }
            "parent" => {
                // A child of the harness in a session of its own, the marker inherited, and
                // under it a process of no marker in a session of its own: tied to the
                // harness by nothing but its parent.
                setsid();
                let p = under("alone", &|c| {
                    c.env_clear().env("FAKE_UNRELATED", "1");
                });
                record(&[("parent", pid), ("parent-under", p)]);
                wait()
            }
            "far" | "second" | "both:agent" | "both:tag" => {
                setsid();
                let p = under("wait", &|_| {});
                record(&[(name, p)]);
                0
            }
            "own" | "quiet" => {
                if name == "own" {
                    setsid();
                } else {
                    // SAFETY: a group of its own, in the session it is in.
                    unsafe { libc::setpgid(0, 0) };
                }
                pending("hidden");
                let p = hidden_under(&stop);
                made.borrow_mut().insert(p, crate::process::start(p));
                let (a, b) = (format!("{name}!"), format!("{name}-under!"));
                record(&[(a.as_str(), pid), (b.as_str(), p)]);
                become_hidden(&stop, wait)
            }
            "other" => {
                let p = under("wait", &|c| {
                    c.env_clear().env("FAKE_UNRELATED", "1");
                });
                record(&[("other", pid), ("other-under", p)]);
                wait()
            }
            "command" => {
                setsid();
                let (other_agent, other_tag) = others();
                let quiet = under("wait-ignoring", &|c| {
                    c.env_remove(MARKER);
                });
                let agent = under("wait", &|c| {
                    c.env(MARKER, &other_agent);
                });
                let tag = under("wait", &|c| {
                    c.env(MARKER, &other_tag);
                });
                record(&[("command!", pid), ("command-quiet", quiet), ("command-agent", agent), ("command-tag", tag)]);
                become_hidden(&stop, wait)
            }
            "daemon" => {
                let p = under("wait", &|_| {});
                record(&[("daemon", pid), ("daemon-under", p)]);
                wait()
            }
            other => {
                eprintln!("no shape {other}");
                2
            }
        }
    }

    /// This process's environment made unreadable to others of its account (Linux: not
    /// dumpable).
    #[cfg(target_os = "linux")]
    fn hide() {
        // SAFETY: changes a property of this process alone.
        unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    }

    #[cfg(target_os = "macos")]
    fn hide() {}

    /// The stop channel of the processes that are `/bin/sh` (macOS, whose environment the
    /// system withholds): a FIFO beside the stop file, `<stop>.fifo`. Each waits for a line of
    /// it, a second at a time, and looks for the stop file between (at most 60 s): a guard's
    /// line written before it opened the FIFO is lost, the stop file is not.
    fn fifo(stop: &str) {
        let path = std::ffi::CString::new(format!("{stop}.fifo")).unwrap();
        // SAFETY: a path that is a valid C string.
        unsafe { libc::mkfifo(path.as_ptr(), 0o600) };
    }

    /// A command for a process whose environment cannot be read and that ends through its
    /// stop channel (macOS): `/bin/sh` waiting for a line of the FIFO or the stop file.
    fn hidden_sh(stop: &str) -> Command {
        let mut c = Command::new("/bin/sh");
        c.arg("-c")
            .arg("exec 3<>\"$1\"; i=0; while [ ! -e \"$2\" ] && [ $i -lt 60 ]; do read -t 1 x <&3 && exit 0; i=$((i+1)); done")
            .arg("sh")
            .arg(format!("{stop}.fifo"))
            .arg(stop);
        c
    }

    /// A process under this one whose environment cannot be read: macOS `/bin/sh` on the
    /// stop channel's FIFO, Linux the role made not dumpable.
    fn hidden_under(stop: &str) -> u32 {
        let mut c = if cfg!(target_os = "macos") {
            hidden_sh(stop)
        } else {
            let mut c = Command::new(std::env::current_exe().unwrap());
            c.arg("--shape").arg("hidden").arg(stop).arg("-");
            c
        };
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap().id()
    }

    /// This process made one whose environment cannot be read, then waiting: macOS by its
    /// image becoming `/bin/sh` on the stop channel's FIFO, Linux by being made not dumpable.
    fn become_hidden(stop: &str, wait: impl FnOnce() -> i32) -> i32 {
        if cfg!(target_os = "macos") {
            use std::os::unix::process::CommandExt;
            let e = hidden_sh(stop).exec();
            eprintln!("cannot become /bin/sh: {e}");
            return 2;
        }
        hide();
        wait()
    }

    /// The role "run the sidecar's loop with the fake adapter" (`--host <dir>`, with the
    /// descriptor of the lock it was born holding when it was): the fake harness is this same
    /// executable (`--fake-harness`).
    pub fn host(dir: &Path, lock_fd: Option<std::os::fd::RawFd>) -> i32 {
        let me = std::env::current_exe().unwrap();
        // `FAKE_TABLE`: the adapters' table makes the adapter (G4); `FAKE_LEAVE`: what the
        // fake's `leave` writes, a line; `FAKE_ENV`: the fake writes its environment (C1).
        if std::env::var("FAKE_TABLE").is_ok() {
            return crate::host::run(dir, lock_fd, &|l, e| crate::adapter::make(&l.harness, l, e));
        }
        let leave = std::env::var("FAKE_LEAVE").ok().map(|l| format!("{l}\n").into_bytes());
        let report = std::env::var("FAKE_ENV").is_ok();
        crate::host::run(dir, lock_fd, &|_, e| {
            let mut f = fake::Fake::at(me.clone());
            f.leave = leave.clone();
            f.environment = report.then(|| e.clone());
            Ok(Box::new(f))
        })
    }

    /// `--lock-fd <n>` among `args`, when it is there.
    pub fn lock_fd(args: &[String]) -> Option<std::os::fd::RawFd> {
        let i = args.iter().position(|a| a == "--lock-fd")?;
        args.get(i + 1)?.parse().ok()
    }
}

/// A picture of `n` bytes as a harness gives one: its base64, and its SHA-256 in hex.
pub fn picture(n: usize) -> (String, String) {
    use base64::prelude::*;
    use sha2::{Digest, Sha256};
    let bytes: Vec<u8> = (0..n).map(|i| (i * 31 % 251) as u8).collect();
    (BASE64_STANDARD.encode(&bytes), Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect())
}

pub fn epoch() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
}

#[inline(never)]
pub fn measure_mark(dir: &std::path::Path, event: &str) {
    use std::io::Write;
    let line = format!("{} {event}\n", epoch());
    std::fs::OpenOptions::new().append(true).open(dir.join("events")).unwrap().write_all(line.as_bytes()).unwrap();
}
