//! Requests of the harness (sidecar.md 5.5; 14.1.3, commit 6): the three approvals with their
//! options as the request lists them, a model's question as a `form`, and every other kind
//! refused at once. The adapter's part of rule E: each answer here is a reply to Codex's
//! request, with none to come, so the core settles it at its write; `Resolved` at a
//! `serverRequest/resolved` that names one request ([`Requests`]). Nothing is said of a request
//! at an item's end or a turn's end. Per request the adapter keeps its number, Codex's id and
//! whether a reply was written ([`Requests`]), its [`Kind`] by its number, and nothing of the
//! item, the turn or the option.

use serde_json::{Map, Value, json};

use super::wire;
use super::{Codex, other};
use crate::adapter::{Asked, Fact, HarnessRequest, Offer, Out};

/// The kinds of request this adapter opens (5.5). The adapter keeps each request's kind by its
/// number and answers by it; its name is only what the record says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Command,
    File,
    Permissions,
    Question,
    /// A denial by the automatic review ([`super::denied`]): answered by a call of ours.
    Denied,
}

impl Kind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Kind::Command => "command",
            Kind::File => "file",
            Kind::Permissions => "permissions",
            Kind::Question => "question",
            Kind::Denied => "denied",
        }
    }
}

/// workriver's ids of Codex's decisions (5.5), by the decision's name: its string, or the one key
/// of its object. A network amendment's id is its action's as well ([`offers`]).
const DECISIONS: &[(&str, &str)] = &[
    ("accept", "accept"),
    ("acceptForSession", "accept_session"),
    ("decline", "decline"),
    ("cancel", "cancel"),
    ("acceptWithExecpolicyAmendment", "amend_exec_policy"),
];

/// A file's four, and a command's when its request lists none (5.5: the schema's word alone).
const FOUR: [&str; 4] = ["accept", "acceptForSession", "decline", "cancel"];

/// The options of a request that lists `decisions`, each with its payload as it came; one
/// workriver has no id for is `other:<n>`, n from 1 in the order offered, labelled with
/// Codex's own name of it. An option's id says what its payload does, since the page words an
/// option by its id alone: a network amendment's is `amend_network_` and its action, `allow`
/// or `deny` (the schema's `NetworkPolicyRuleAction`). None, for a list the card cannot show
/// as it is: an amendment with no such action, or two options of one id.
fn offers(decisions: &[Value]) -> Option<Vec<Offer>> {
    let mut n = 0;
    let mut out: Vec<Offer> = Vec::new();
    for d in decisions {
        let name = d.as_str().map(str::to_owned).or_else(|| d.as_object().and_then(|o| o.keys().next().cloned())).unwrap_or_else(|| d.to_string());
        let offer = if name == "applyNetworkPolicyAmendment" {
            match d.pointer("/applyNetworkPolicyAmendment/network_policy_amendment/action").and_then(Value::as_str) {
                Some(action @ ("allow" | "deny")) => Offer { id: format!("amend_network_{action}"), label: None, payload: d.clone() },
                _ => return None,
            }
        } else if let Some((_, id)) = DECISIONS.iter().find(|(c, _)| *c == name) {
            Offer { id: (*id).into(), label: None, payload: d.clone() }
        } else {
            n += 1;
            Offer { id: format!("other:{n}"), label: Some(name), payload: d.clone() }
        };
        if out.iter().any(|o| o.id == offer.id) {
            return None;
        }
        out.push(offer);
    }
    Some(out)
}

fn text(params: &Value, key: &str) -> Option<String> {
    params.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// A model's question as workriver's flat form (5.5): `{questions: [{id, header?, text,
/// options?, other}]}`.
fn form(questions: &[Value]) -> Value {
    let qs: Vec<Value> = questions
        .iter()
        .map(|q| {
            let mut f = json!({"id": q.get("id"), "text": q.get("question"), "other": q.get("isOther").and_then(Value::as_bool).unwrap_or(false)});
            if let Some(h) = q.get("header").filter(|h| !h.is_null()) {
                f["header"] = h.clone();
            }
            if let Some(o) = q.get("options").and_then(Value::as_array) {
                f["options"] = Value::Array(o.iter().map(|o| {
                    let mut c = json!({"label": o.get("label")});
                    if let Some(d) = o.get("description").filter(|d| !d.is_null()) {
                        c["description"] = d.clone();
                    }
                    c
                }).collect());
            }
            f
        })
        .collect();
    json!({"questions": qs})
}

impl Codex {
    /// A request of Codex's (`id`, `method`): one of the four kinds opened, or refused at once.
    pub(super) fn request(&mut self, id: &Value, method: &str, params: &Value, native: &Value, out: &mut Out) -> Vec<Fact> {
        let (kind, options, form, summary, why) = match method {
            "item/commandExecution/requestApproval" => {
                // Absent or null: the schema's four. There and not a list: malformed (5.5).
                let decisions = match params.get("availableDecisions") {
                    None | Some(Value::Null) => FOUR.iter().map(|d| json!(d)).collect(),
                    Some(Value::Array(listed)) => listed.clone(),
                    Some(_) => return refuse(id, method, native, "a list of decisions it cannot show", out),
                };
                let Some(options) = offers(&decisions) else { return refuse(id, method, native, "a list of decisions it cannot show", out) };
                (Kind::Command, options, None, text(params, "command").unwrap_or_default(), text(params, "reason"))
            }
            "item/fileChange/requestApproval" => {
                let decisions: Vec<Value> = FOUR.iter().map(|d| json!(d)).collect();
                let options = offers(&decisions).expect("the four have four ids");
                (Kind::File, options, None, text(params, "reason").unwrap_or_default(), text(params, "reason"))
            }
            "item/permissions/requestApproval" => {
                let asked = params.get("permissions").cloned().unwrap_or(Value::Null);
                let options = vec![
                    Offer { id: "grant_turn".into(), label: None, payload: json!({"permissions": asked, "scope": "turn"}) },
                    Offer { id: "grant_session".into(), label: None, payload: json!({"permissions": asked, "scope": "session"}) },
                    Offer { id: "deny".into(), label: None, payload: json!({"permissions": {}, "scope": "turn"}) },
                ];
                (Kind::Permissions, options, None, text(params, "reason").unwrap_or_else(|| asked.to_string()), text(params, "reason"))
            }
            "item/tool/requestUserInput" => {
                let questions = params.get("questions").and_then(Value::as_array).cloned().unwrap_or_default();
                // A question marked secret is refused: an answer is a stored row (5.5).
                if questions.iter().any(|q| q.get("isSecret") == Some(&Value::Bool(true))) {
                    return refuse(id, method, native, "a secret question cannot be answered through workriver", out);
                }
                let summary = questions.iter().filter_map(|q| q.get("question").and_then(Value::as_str)).collect::<Vec<_>>().join(" / ");
                (Kind::Question, Vec::new(), Some(form(&questions)), summary, None)
            }
            // An MCP server's form is declined in its own words (5.5, decision 91; M8).
            "mcpServer/elicitation/request" => {
                out.write(wire::line(&json!({"id": id, "result": {"action": "decline"}})));
                return refused(method, native);
            }
            // The other five of the schema, and any method not in it (5.5): an error at once.
            _ => return refuse(id, method, native, "not supported", out),
        };
        let instance = self.requests.asked(id.clone());
        self.kinds.insert(instance, kind);
        vec![Fact::Request(Box::new(Asked {
            instance,
            id: id.clone(),
            turn: text(params, "turnId"),
            kind: kind.name().into(),
            item: text(params, "itemId"),
            summary,
            why,
            why_kind: None,
            source: None,
            options,
            form,
            native: native.clone(),
            // Every request opened here is one the harness waits on; a question by the
            // adapter's cautious choice (14.1.3, rule C): `isBlocking` is not read.
            holds: true,
            expires: None,
        }))]
    }

    /// `serverRequest/resolved`: `Resolved` for the request it names, when exactly one of its id
    /// is owed one; else nothing (its frame row keeps it).
    pub(super) fn resolved(&mut self, params: &Value) -> Vec<Fact> {
        let Some(id) = params.get("requestId") else { return Vec::new() };
        self.requests.resolved(id).map(|instance| Fact::Resolved { instance }).into_iter().collect()
    }

    /// The answer to a request this adapter opened: a reply to Codex's request, when it can name
    /// one call, with none to come; for a `denied` card, a call of ours ([`super::denied`]).
    pub(super) fn reply_to(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool {
        // The core hands back only the numbers this adapter gave it (rule E).
        let result = match self.kinds[&request.instance] {
            Kind::Denied => return self.approve(request, payload, out),
            Kind::Command | Kind::File => json!({"decision": payload}),
            Kind::Permissions => payload.clone(),
            // `{<id>: [text, ...]}` as `{answers: {<id>: {answers: [...]}}}` (5.5).
            Kind::Question => {
                let answers: Map<String, Value> = payload.as_object().expect("a question's answer is an object, checked when it was written").iter().map(|(k, v)| (k.clone(), json!({"answers": v}))).collect();
                json!({"answers": answers})
            }
        };
        if !self.requests.reply(request.instance) {
            return false;
        }
        out.write(wire::line(&json!({"id": request.id, "result": result})));
        false
    }
}

/// A request refused by an error reply, written at once so Codex goes its own way (5.5).
fn refuse(id: &Value, method: &str, native: &Value, why: &str, out: &mut Out) -> Vec<Fact> {
    out.write(wire::line(&json!({"id": id, "error": {"code": -32601, "message": format!("workriver: {why}")}})));
    refused(method, native)
}

/// What a refused request leaves: its frame whole, and a notice the user sees. No request.
fn refused(method: &str, native: &Value) -> Vec<Fact> {
    vec![other(native.clone()), Fact::Notice { text: format!("the agent asked for something workriver cannot show: {method}"), level: "warning".into(), show: true }]
}
