//! Requests of the CLI (sidecar.md 5B.7): a `can_use_tool` opened as a request, of kind `tool`
//! with three options, or of kind `question` with the flat form of 5.5 when the tool is
//! `AskUserQuestion`. A `can_use_tool` the schema's types do not read in gets a tool's measured
//! refusal, a deny (s4: not run, the turn goes on); any other `control_request` is refused at
//! once by an error reply (s12). The adapter's part of rule E: an answer is a reply to the
//! CLI's request, with none to come, so the core settles it at its write; `Resolved` at the
//! frame that ends the request, the CLI's `control_cancel_request` (s5, s8) or its success echo
//! of our answer (s4), when it names one request ([`Requests`](crate::adapter::Requests)). Per request the adapter keeps what the answer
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
//!   /** Questions to ask the user (1-4 questions) @minItems 1 @maxItems 4 */
//!   questions: [{ question: string; header: string;
//!                 /** ... Must have 2-4 options. ... @minItems 2 @maxItems 4 */
//!                 options: [{ label: string; description: string; preview?: string },
//!                           { ... }] | [3 of them] | [4 of them];
//!                 multiSelect: boolean }] | [2 of them] | [3 of them] | [4 of them];
//!   /** User answers collected by the permission component */
//!   answers?: { [k: string]: string };
//! export interface AskUserQuestionOutput {
//!   /** The answers provided by the user (question text -> answer string; multi-select
//!    *  answers are comma-separated) */
//! ```
//!
//! The answers are keyed by question text, so two questions of one text cannot both be
//! answered; the schema says nothing more of it. Inputs are given back as `serde_json` parsed
//! them, as Codex's are: an integer beyond 64 bits comes back as a float (`Value`, not the
//! crate's `arbitrary_precision`); no tool measured has one.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Claude;
use super::items::tool_kind;
use super::wire;
use crate::adapter::{Asked, Fact, HarnessRequest, Offer, Out, cannot_show, other};
use crate::protocol::FormAnswer;

/// What the answer to a request needs, kept by its number until its reply is written.
#[derive(Debug)]
pub(super) enum Kept {
    /// A tool's use: its input as parsed, given back with an allow (s4 allowed only so).
    Tool { input: Value },
    /// A question: the questions as parsed, given back with the answers (s4, s8), and their
    /// texts as decoded, which key the answers.
    Question { questions: Value, texts: Vec<String> },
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

/// `AskUserQuestion`'s input, by the schema's types.
#[derive(Deserialize)]
struct Asks {
    questions: Questions,
}

/// The schema's tuples of `MIN` to `MAX` (its `@minItems`, `@maxItems`).
#[derive(Deserialize)]
#[serde(try_from = "Vec<T>")]
struct Tuple<T, const MIN: usize, const MAX: usize>(Vec<T>);

impl<T, const MIN: usize, const MAX: usize> TryFrom<Vec<T>> for Tuple<T, MIN, MAX> {
    type Error = String;
    fn try_from(v: Vec<T>) -> Result<Self, String> {
        if (MIN..=MAX).contains(&v.len()) { Ok(Self(v)) } else { Err(format!("{} items, not {MIN} to {MAX}", v.len())) }
    }
}

/// The questions: one to four, of distinct texts, since the answers go back keyed by text.
#[derive(Deserialize)]
#[serde(try_from = "Tuple<Question, 1, 4>")]
struct Questions(Vec<Question>);

impl TryFrom<Tuple<Question, 1, 4>> for Questions {
    type Error = &'static str;
    fn try_from(Tuple(qs): Tuple<Question, 1, 4>) -> Result<Self, Self::Error> {
        let texts: HashSet<&str> = qs.iter().map(|q| q.question.as_str()).collect();
        if texts.len() == qs.len() { Ok(Self(qs)) } else { Err("two questions of one text") }
    }
}

/// One question of `AskUserQuestion`, by the fields the schema requires.
#[derive(Deserialize)]
struct Question {
    question: String,
    header: String,
    options: Tuple<Choice, 2, 4>,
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

    /// A `control_request` of the CLI: a `can_use_tool` the schema's types read in opened, one
    /// they do not denied, anything else refused at once. One with no string `request_id` (the
    /// schema's) cannot be answered: its frame, whole.
    pub(super) fn request(&mut self, frame: &Value, out: &mut Out) -> Vec<Fact> {
        let Some(id) = frame.get("request_id").and_then(Value::as_str) else { return vec![other(frame.clone())] };
        let r = frame.get("request").unwrap_or(&Value::Null);
        let subtype = r.get("subtype").and_then(Value::as_str);
        if subtype != Some("can_use_tool") {
            return refuse(id, subtype.unwrap_or("a control request"), frame, out);
        }
        let Some((asked, asks)) = read(r) else { return deny(id, frame, out) };
        let turn = self.turns.open.as_ref();
        let item = turn.and_then(|t| t.items.item_of(&asked.tool_use_id));
        let turn = turn.map(|t| t.name.clone());
        let (kind, summary, options, form, kept) = if let Some(Questions(read)) = asks {
            let questions = r["input"]["questions"].clone();
            let texts: Vec<String> = read.iter().map(|q| q.question.clone()).collect();
            ("question", texts.join(" / "), Vec::new(), Some(form(&read)), Kept::Question { questions, texts })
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
            // A `can_use_tool` names no directory (the SDK's `SDKControlPermissionRequest`; s4).
            cwd: None,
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
        // A question's answer is read before the reply is taken: one that does not read writes
        // nothing (`cannot_read`), and the question stays open.
        let answers = match self.requests.peek(request.instance) {
            Some(Kept::Question { texts, .. }) => match by_text(texts, payload) {
                Some(a) => Some(a),
                None => return false,
            },
            _ => None,
        };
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
            Kept::Question { questions, .. } => {
                let answers = answers.expect("read above, against the request taken");
                json!({"behavior": "allow", "updatedInput": {"questions": questions, "answers": answers}})
            }
        };
        out.write(wire::reply(id, &response));
        false
    }
}

/// A form's answer `{<position>: [text, ...]}` as `{<question text>: "<texts joined>"}`, keyed
/// by the texts as decoded (s4, s8); none when it does not read as a form's answer or leaves a
/// question out.
fn by_text(texts: &[String], payload: &Value) -> Option<Map<String, Value>> {
    let given: FormAnswer = serde_json::from_value(payload.clone()).ok()?;
    texts.iter().enumerate().map(|(n, text)| Some((text.clone(), json!(given.get(&(n + 1).to_string())?.join(", "))))).collect()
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
            let options: Vec<Value> = q.options.0.iter().map(|c| json!({"label": c.label, "description": c.description})).collect();
            json!({"id": (n + 1).to_string(), "header": q.header, "text": q.question, "options": options, "other": true, "multi": q.multi_select})
        })
        .collect();
    json!({"questions": qs})
}

/// A `can_use_tool` by the schema's types, in one place: the tool's use, and the questions when
/// the tool is `AskUserQuestion`. None when either does not read in.
fn read(r: &Value) -> Option<(ToolUse, Option<Questions>)> {
    let asked = ToolUse::deserialize(r).ok()?;
    let asks = match asked.tool_name.as_str() {
        "AskUserQuestion" => Some(Asks::deserialize(&r["input"]).ok()?.questions),
        _ => None,
    };
    Some((asked, asks))
}

/// What a request refused at once says to the CLI and to the model.
const NOT_SUPPORTED: &str = "workriver: not supported";

/// A `can_use_tool` that does not read in, refused as s4 measured a tool refused: a deny, the
/// tool not run and the turn going on; written at once, with its frame and a shown notice.
fn deny(id: &str, frame: &Value, out: &mut Out) -> Vec<Fact> {
    out.write(wire::reply(id, &json!({"behavior": "deny", "message": NOT_SUPPORTED})));
    cannot_show("can_use_tool", frame)
}

/// Any other request, refused by an error reply, written at once so the CLI goes its own way
/// (s12: an MCP server's form so refused reached its server as a cancel, and the turn
/// completed).
fn refuse(id: &str, what: &str, frame: &Value, out: &mut Out) -> Vec<Fact> {
    out.write(wire::refusal(id, NOT_SUPPORTED));
    cannot_show(what, frame)
}
