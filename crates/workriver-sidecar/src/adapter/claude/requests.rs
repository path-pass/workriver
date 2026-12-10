//! Requests of the CLI (sidecar.md 5B.7): a `can_use_tool` opened as a request, of kind `tool`
//! with three options, or of kind `question` with the flat form of 5.5 when the tool is
//! `AskUserQuestion`; every other `control_request` refused at once by an error reply. The
//! adapter's part of rule E: an answer is a reply to the CLI's request, with none to come, so
//! the core settles it at its write; `Resolved` at the frame that ends the request, the CLI's
//! `control_cancel_request` (s5, s8) or its echo of our answer (s4), when it names one request
//! ([`Requests`](crate::adapter::Requests)). Per request the adapter keeps what the answer
//! needs ([`Kept`]) until its reply is written, and the request's id until that frame.
//!
//! Every shape here is the vendor's schema, `@anthropic-ai/claude-agent-sdk` 0.3.337,
//! `sdk.d.ts` and `sdk-tools.d.ts`, as a checked point of 2.1.340 showed it:
//!
//! ```text
//! export declare type SDKControlRequest = {
//!     type: 'control_request';
//!     request_id: string;
//!     request: SDKControlRequestInner;
//! declare type SDKControlPermissionRequest = {
//!     subtype: 'can_use_tool';
//!     tool_name: string;
//!     input: Record<string, unknown>;
//!     decision_reason?: string;
//!     decision_reason_type?: 'rule' | 'mode' | ... | 'classifier' | 'other';
//!     tool_use_id: string;
//! export declare type PermissionResult = {
//!     behavior: 'allow';
//!     updatedInput?: Record<string, unknown>;
//!     ...
//! } | {
//!     behavior: 'deny';
//!     message: string;
//!     interrupt?: boolean;
//! declare type SDKControlCancelRequest = {
//!     type: 'control_cancel_request';
//!     /** The request_id of the control_request being withdrawn. */
//!     request_id: string;
//! export interface AskUserQuestionInput {
//!   questions: [{ question: string; header: string;
//!                 options: [{ label: string; description: string; preview?: string }, ...];
//!                 multiSelect: boolean }, ...];
//!   /** User answers collected by the permission component */
//!   answers?: { [k: string]: string };
//! export interface AskUserQuestionOutput {
//!   /** The answers provided by the user (question text -> answer string; multi-select
//!    *  answers are comma-separated) */
//! ```

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Claude;
use super::items::tool_kind;
use super::wire;
use crate::adapter::{Asked, Fact, HarnessRequest, Offer, Out, cannot_show, other};

/// What the answer to a request needs, kept by its number until its reply is written.
#[derive(Debug)]
pub(super) enum Kept {
    /// A tool's use: its input as it came, given back with an allow (s4 allowed only so).
    Tool { input: Value },
    /// A question: the questions as they came, given back with the answers (s4, s8).
    Question { questions: Vec<Value> },
}

/// What the model is told when the user declines or stops (the manager's decision; s4: the
/// model gets it as the tool's error result).
const DECLINED: &str = "The user declined this action.";

/// A `can_use_tool` by the fields the schema requires of it.
#[derive(Deserialize)]
struct ToolUse {
    tool_name: String,
    input: Map<String, Value>,
    tool_use_id: String,
    decision_reason: Option<String>,
    decision_reason_type: Option<String>,
}

/// One question of `AskUserQuestion`, by the fields the schema requires.
#[derive(Deserialize)]
struct Question {
    question: String,
    header: String,
    options: Vec<Choice>,
    #[serde(rename = "multiSelect")]
    multi_select: bool,
}

#[derive(Deserialize)]
struct Choice {
    label: String,
    description: String,
}

/// A `system/permission_denied` by the fields the schema gives it (`SDKPermissionDeniedMessage`:
/// "Emitted when a tool call is auto-denied without an interactive permission prompt (e.g.
/// auto-mode classifier, dontAsk mode, headless-agent auto-deny, or a deny rule)"; `tool_name`
/// and `message` required, `decision_reason` "Human-readable reason from the deciding
/// component, when available"; sa showed each).
#[derive(Deserialize)]
struct Denied {
    tool_name: String,
    message: String,
    decision_reason: Option<String>,
}

impl Claude {
    /// A denial the CLI reports: a shown notice in its words, the tool and its reason, else the
    /// message the model got. No request: nothing waits on it, and no operation allows a retry.
    /// One that does not read in is the frame, whole.
    pub(super) fn denied(&mut self, frame: &Value) -> Vec<Fact> {
        let Ok(d) = Denied::deserialize(frame) else { return vec![other(frame.clone())] };
        vec![Fact::Notice { text: format!("{}: {}", d.tool_name, d.decision_reason.unwrap_or(d.message)), level: "warning".into(), show: true }]
    }

    /// A `control_request` of the CLI: a `can_use_tool` opened, anything else refused at once.
    /// One with no string `request_id` (the schema's) cannot be answered: its frame, whole.
    pub(super) fn request(&mut self, frame: &Value, out: &mut Out) -> Vec<Fact> {
        let Some(id) = frame.get("request_id").and_then(Value::as_str) else { return vec![other(frame.clone())] };
        let r = frame.get("request").unwrap_or(&Value::Null);
        let subtype = r.get("subtype").and_then(Value::as_str);
        if subtype != Some("can_use_tool") {
            return refuse(id, subtype.unwrap_or("a control request"), frame, out);
        }
        let Ok(asked) = ToolUse::deserialize(r) else { return refuse(id, "can_use_tool", frame, out) };
        let turn = self.turns.open.as_ref();
        let item = turn.and_then(|t| t.items.item_of(&asked.tool_use_id));
        let turn = turn.map(|t| t.name.clone());
        let (kind, summary, options, form, kept) = if asked.tool_name == "AskUserQuestion" {
            let questions = asked.input.get("questions").and_then(Value::as_array).cloned().unwrap_or_default();
            let Ok(read) = questions.iter().map(Question::deserialize).collect::<Result<Vec<_>, _>>() else {
                return refuse(id, "AskUserQuestion", frame, out);
            };
            if read.is_empty() {
                return refuse(id, "AskUserQuestion", frame, out);
            }
            let summary = read.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join(" / ");
            ("question", summary, Vec::new(), Some(form(&read)), Kept::Question { questions })
        } else {
            let field = match tool_kind(&asked.tool_name) {
                "command" => "command",
                "file" => "file_path",
                _ => "",
            };
            let summary = asked.input.get(field).and_then(Value::as_str).unwrap_or(&asked.tool_name).to_owned();
            ("tool", summary, offers(), None, Kept::Tool { input: Value::Object(asked.input) })
        };
        let instance = self.requests.asked(json!(id), kept);
        vec![Fact::Request(Box::new(Asked {
            instance,
            id: Some(json!(id)),
            turn,
            kind: kind.into(),
            item,
            summary,
            why: asked.decision_reason,
            why_kind: asked.decision_reason_type,
            source: None,
            options,
            form,
            native: frame.clone(),
            // The CLI waits on every request it sends (s5, s8: one left open stays until an
            // interrupt cancels it).
            holds: true,
            expires: None,
        }))]
    }

    /// `control_cancel_request`, and our answer's echo: `Resolved` for the request it names,
    /// when exactly one of its id is owed that frame; else nothing (its frame row keeps it).
    pub(super) fn ended(&mut self, id: &str) -> Vec<Fact> {
        self.requests.resolved(&json!(id)).map(|instance| Fact::Resolved { instance }).into_iter().collect()
    }

    /// The answer to a request this adapter opened, a reply to the CLI's request, with none to
    /// come. Nothing when no one call can be named ([`Requests::reply`](crate::adapter::Requests::reply)).
    pub(super) fn reply_to(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool {
        let id = request.id.as_ref().and_then(Value::as_str).expect("every request this adapter opens has the CLI's id");
        let Some(kept) = self.requests.reply(request.instance) else { return false };
        let response = match kept {
            Kept::Tool { input } => {
                let mut r = payload.as_object().cloned().expect("an option's payload is this adapter's own object");
                if r.get("behavior") == Some(&json!("allow")) {
                    r.insert("updatedInput".into(), input);
                }
                // A deny with `interrupt` stops the turn (s4: it ends `error_during_execution`),
                // as our interrupt does.
                if r.get("interrupt") == Some(&json!(true)) {
                    self.interrupted();
                }
                Value::Object(r)
            }
            // `{<position>: [text, ...]}` as `answers: {<question text>: "<texts joined>"}`,
            // the questions given back as they came (s4, s8).
            Kept::Question { questions } => {
                let given = payload.as_object().expect("a question's answer is an object, checked when it was written");
                let answers: Map<String, Value> = questions
                    .iter()
                    .enumerate()
                    .map(|(n, q)| {
                        let texts = given.get(&(n + 1).to_string()).and_then(Value::as_array).expect("each question answered by a list, checked when it was written");
                        let texts: Vec<&str> = texts.iter().map(|t| t.as_str().expect("an answer's text, checked when it was written")).collect();
                        (q["question"].as_str().expect("a question read at its request").to_owned(), json!(texts.join(", ")))
                    })
                    .collect();
                json!({"behavior": "allow", "updatedInput": {"questions": questions, "answers": answers}})
            }
        };
        out.write(wire::reply(id, &response));
        false
    }
}

/// The three options of a tool's use, by workriver's ids (5.5), each payload the CLI's own
/// answer but for the input, which the reply adds to an allow.
fn offers() -> Vec<Offer> {
    vec![
        Offer { id: "accept".into(), label: None, payload: json!({"behavior": "allow"}) },
        Offer { id: "decline".into(), label: None, payload: json!({"behavior": "deny", "message": DECLINED}) },
        Offer { id: "cancel".into(), label: None, payload: json!({"behavior": "deny", "message": DECLINED, "interrupt": true}) },
    ]
}

/// The questions as workriver's flat form (5.5): each by its position from 1 (Claude gives no
/// id), its header, its text, its choices, a typed answer always allowed (the schema: "There
/// should be no 'Other' option, that will be provided automatically"; s8 took a free text), and
/// whether it takes several choices.
fn form(questions: &[Question]) -> Value {
    let qs: Vec<Value> = questions
        .iter()
        .enumerate()
        .map(|(n, q)| {
            let options: Vec<Value> = q.options.iter().map(|c| json!({"label": c.label, "description": c.description})).collect();
            json!({"id": (n + 1).to_string(), "header": q.header, "text": q.question, "options": options, "other": true, "multi": q.multi_select})
        })
        .collect();
    json!({"questions": qs})
}

/// A request refused by an error reply, written at once so the CLI goes its own way (s12: an
/// MCP server's form so refused reached its server as a cancel, and the turn completed).
fn refuse(id: &str, what: &str, frame: &Value, out: &mut Out) -> Vec<Fact> {
    out.write(wire::refusal(id, "workriver: not supported"));
    cannot_show(what, frame)
}
