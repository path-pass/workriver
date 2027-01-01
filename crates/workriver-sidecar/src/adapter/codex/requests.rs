//! Requests of the harness (sidecar.md 5.5; 14.1.3, commit 6): the three approvals with their
//! options as the request lists them, a model's question as a `form`, and every other kind
//! refused at once. The adapter's part of rule E: each answer here is a reply to Codex's
//! request, with none to come, so the core settles it at its write; `Resolved` at a
//! `serverRequest/resolved` that names one request ([`Requests`]). Nothing is said of a request
//! at an item's end or a turn's end. Per request the adapter keeps its number, Codex's id and
//! its [`Kind`] until its reply is written, and nothing of the item, turn or option.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::wire;
use super::Codex;
use crate::adapter::{Asked, Fact, HarnessRequest, Offer, Out, cannot_show};
use crate::protocol::FormAnswer;

/// The kinds of request this adapter opens (5.5). The adapter keeps each request's kind by its
/// number and answers by it; its name is only what the record says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Command,
    File,
    Permissions,
    Question,
}

impl Kind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Kind::Command => "command",
            Kind::File => "file",
            Kind::Permissions => "permissions",
            Kind::Question => "question",
        }
    }
}

/// Codex's payload and workriver's option id for a file approval or a command with no list.
const FOUR: [(&str, &str); 4] = [
    ("accept", "accept"),
    ("acceptForSession", "accept_session"),
    ("decline", "decline"),
    ("cancel", "cancel"),
];

fn fixed_offers() -> Vec<Offer> {
    FOUR.into_iter().map(|(payload, id)| Offer { id: id.into(), label: None, payload: json!(payload) }).collect()
}

/// The options of a request that lists `decisions`, each with its payload as parsed; one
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
        } else if name == "acceptWithExecpolicyAmendment" {
            Offer { id: "amend_exec_policy".into(), label: None, payload: d.clone() }
        } else if let Some((_, id)) = FOUR.iter().find(|(c, _)| *c == name) {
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

/// Read Codex's questions and write the flat form of 5.5. New fields remain in
/// the native request, not in the form.
#[derive(Deserialize, Serialize)]
struct Question<'a> {
    id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    header: Option<&'a str>,
    #[serde(rename(deserialize = "question"))]
    text: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<Vec<Choice<'a>>>,
    #[serde(default, rename(deserialize = "isOther"))]
    other: bool,
    #[serde(default, rename = "isSecret", skip_serializing)]
    secret: bool,
}

#[derive(Deserialize, Serialize)]
struct Choice<'a> {
    label: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a str>,
}

impl Codex {
    /// A request of Codex's (`id`, `method`): one of the four kinds opened, or refused at once.
    pub(super) fn request(&mut self, id: &Value, method: &str, params: &Value, native: &Value, out: &mut Out) -> Vec<Fact> {
        // Codex reports these model calls only as requests, even when we cannot
        // show the question. Commands and file changes have their own item/started (5.2).
        let mut facts = Vec::new();
        if matches!(method, "item/tool/requestUserInput" | "item/permissions/requestApproval")
            && let Some(turn) = text(params, "turnId").filter(|t| !t.is_empty())
        {
            facts.push(Fact::ModelOutput { turn });
        }
        facts.extend(self.open_or_refuse(id, method, params, native, out));
        facts
    }

    fn open_or_refuse(&mut self, id: &Value, method: &str, params: &Value, native: &Value, out: &mut Out) -> Vec<Fact> {
        // `cwd` where the frame has it: a command's (M1, M13), a permissions request's (M15). A
        // file approval's (M14) and a question's name none.
        let (kind, options, form, summary, why, cwd) = match method {
            "item/commandExecution/requestApproval" => {
                // Absent or null: the schema's four. There and not a list: malformed (5.5).
                let options = match params.get("availableDecisions") {
                    None | Some(Value::Null) => Some(fixed_offers()),
                    Some(Value::Array(listed)) => offers(listed),
                    Some(_) => None,
                };
                let Some(options) = options else { return refuse(id, method, native, "a list of decisions it cannot show", out) };
                // No command (absent, not a string, or empty): a card would show an empty box
                // that accept is enabled on; refused the same way.
                let Some(command) = text(params, "command").filter(|c| !c.is_empty()) else { return refuse(id, method, native, "a command it cannot show", out) };
                (Kind::Command, options, None, command, text(params, "reason"), text(params, "cwd"))
            }
            "item/fileChange/requestApproval" => {
                (Kind::File, fixed_offers(), None, text(params, "reason").unwrap_or_default(), text(params, "reason"), None)
            }
            "item/permissions/requestApproval" => {
                let asked = params.get("permissions").cloned().unwrap_or(Value::Null);
                let options = vec![
                    Offer { id: "grant_turn".into(), label: None, payload: json!({"permissions": asked, "scope": "turn"}) },
                    Offer { id: "grant_session".into(), label: None, payload: json!({"permissions": asked, "scope": "session"}) },
                    Offer { id: "deny".into(), label: None, payload: json!({"permissions": {}, "scope": "turn"}) },
                ];
                (Kind::Permissions, options, None, text(params, "reason").unwrap_or_else(|| asked.to_string()), text(params, "reason"), text(params, "cwd"))
            }
            "item/tool/requestUserInput" => {
                let Ok(questions) = Vec::<Question>::deserialize(&params["questions"]) else {
                    return refuse(id, method, native, "a form it cannot read", out);
                };
                // Answers are keyed by id. Each question needs a choice or a free text.
                let mut ids = HashSet::new();
                if questions.is_empty() || questions.iter().any(|q| !ids.insert(q.id) || (!q.other && q.options.as_deref().unwrap_or_default().is_empty())) {
                    return refuse(id, method, native, "a form it cannot answer", out);
                }
                if questions.iter().any(|q| q.secret) {
                    return refuse(id, method, native, "a secret question cannot be answered through workriver", out);
                }
                let summary = questions.iter().map(|q| q.text).collect::<Vec<_>>().join(" / ");
                (Kind::Question, Vec::new(), Some(json!({"questions": questions})), summary, None, None)
            }
            // An MCP server's form is declined in its own words (5.5, decision 91; M8).
            "mcpServer/elicitation/request" => {
                out.write(wire::line(&json!({"id": id, "result": {"action": "decline"}})));
                return cannot_show(method, native);
            }
            // The other five of the schema, and any method not in it (5.5): an error at once.
            _ => return refuse(id, method, native, "not supported", out),
        };
        let instance = self.requests.asked(id.clone(), kind);
        vec![Fact::Request(Box::new(Asked {
            instance,
            id: Some(id.clone()),
            turn: text(params, "turnId"),
            kind: kind.name().into(),
            item: text(params, "itemId"),
            summary,
            cwd,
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
        let Some(id) = &request.id else { return self.approve(request, payload, out) };
        // A question's answer is read before the reply is taken: one that does not read writes
        // nothing (`cannot_read`), and the question stays open.
        let form = match self.requests.peek(request.instance) {
            Some(Kind::Question) => match serde_json::from_value::<FormAnswer>(payload.clone()) {
                Ok(f) => Some(f),
                Err(_) => return false,
            },
            _ => None,
        };
        let Some(kind) = self.requests.reply(request.instance) else { return false };
        let result = match kind {
            Kind::Command | Kind::File => json!({"decision": payload}),
            Kind::Permissions => payload.clone(),
            // `{<id>: [text, ...]}` as `{answers: {<id>: {answers: [...]}}}` (5.5).
            Kind::Question => {
                let answers: Map<String, Value> = form.expect("read above, against the request taken").into_iter().map(|(k, v)| (k, json!({"answers": v}))).collect();
                json!({"answers": answers})
            }
        };
        out.write(wire::line(&json!({"id": id, "result": result})));
        false
    }
}

/// A request refused by an error reply, written at once so Codex goes its own way (5.5).
fn refuse(id: &Value, method: &str, native: &Value, why: &str, out: &mut Out) -> Vec<Fact> {
    out.write(wire::line(&json!({"id": id, "error": {"code": -32601, "message": format!("workriver: {why}")}})));
    cannot_show(method, native)
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use super::*;
    use crate::adapter::Environment;
    use std::path::Path;

    fn adapter() -> Codex {
        let launch = crate::testing::launch(1, Path::new("/codex"), "", Path::new("/work"));
        Codex::new(&launch, &Environment::new(Vec::new()))
    }

    #[test]
    fn a_reply_releases_the_kind_while_its_resolution_is_owed() {
        let mut codex = adapter();
        let mut out = Out::default();
        let facts = codex.request(&json!(3), "item/fileChange/requestApproval", &json!({}), &Value::Null, &mut out);
        let Fact::Request(asked) = &facts[0] else { panic!("expected a request") };
        let request = HarnessRequest { instance: asked.instance, id: asked.id.clone() };
        codex.reply_to(&request, &json!("accept"), &mut out);
        assert!(matches!(codex.requests.owed.as_slice(), [owed] if owed.reply.is_none()));
        assert_eq!(codex.resolved(&json!({"requestId": 3})), [Fact::Resolved { instance: request.instance }]);
        assert!(codex.requests.owed.is_empty());
    }

    #[test]
    fn a_command_request_with_no_command_is_refused_like_a_malformed_list() {
        for params in [json!({"itemId": "i", "availableDecisions": ["accept"]}), json!({"command": null}), json!({"command": ""}), json!({"command": ["ls"]})] {
            let mut codex = adapter();
            let mut out = Out::default();
            let facts = codex.request(&json!(4), "item/commandExecution/requestApproval", &params, &Value::Null, &mut out);
            assert!(!facts.iter().any(|f| matches!(f, Fact::Request(_))), "{params}: no card");
            assert!(facts.iter().any(|f| matches!(f, Fact::Notice { .. })), "{params}: a notice");
            let reply: Value = serde_json::from_slice(&out.writes.concat()).unwrap();
            assert_eq!(reply, json!({"id": 4, "error": {"code": -32601, "message": "workriver: a command it cannot show"}}), "{params}");
            assert!(codex.requests.owed.is_empty());
        }
        let facts = adapter().request(&json!(4), "item/commandExecution/requestApproval", &json!({"command": "ls"}), &Value::Null, &mut Out::default());
        assert!(matches!(&facts[..], [Fact::Request(asked)] if asked.summary == "ls"));
    }

    #[test]
    fn resolution_without_an_answer_releases_the_request() {
        let mut codex = adapter();
        codex.request(&json!(3), "item/fileChange/requestApproval", &json!({}), &Value::Null, &mut Out::default());
        assert_eq!(codex.resolved(&json!({"requestId": 3})), [Fact::Resolved { instance: 1 }]);
        assert!(codex.requests.owed.is_empty());
    }

    #[test]
    fn a_denied_card_leaves_nothing_in_the_adapter_to_outlive_its_limit() {
        let mut codex = adapter();
        let facts = codex.reviewed(&json!({"review": {"status": "denied"}}), &Value::Null);
        let Fact::Request(asked) = &facts[0] else { panic!("expected a denied card") };
        assert!(asked.expires.is_some());
        assert!(codex.requests.owed.is_empty());
    }
}
