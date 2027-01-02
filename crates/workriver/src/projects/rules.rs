//! A project's rules (data.md 6.1; permissions.md W2b to W2d and R2b): three texts, each for
//! readers of its own, that workriver gives to the project's agents. Only the user puts one in
//! force. The project's manager suggests a change, and the user answers it.
//!
//! Each text is apart from the other two: its numbers, its version in force, its one open
//! suggestion. A number is asked of whoever writes, so that nobody puts an old text back
//! without knowing it.

use std::collections::BTreeSet;

use workriver_unit::{Backend, Fault};

use super::store::{Audience, Rules, RulesState, Suggested};
use super::{O, ProjectsStore, found, project_open};
use crate::access::chat::{self, Poster};
use crate::access::{Action, Caller, Error, Principal, Target, Who, Why, authorize};
use crate::ids::{MessageId, ProjectId, RulesId};

/// The most bytes of a text that a brief shows whole, as JSON with its quotes and escapes. A
/// text of rules is no longer: nobody is to work by rules that were cut.
pub const BRIEF_TEXT_MOST: usize = 16 * 1024;

/// One of a project's three texts of rules as it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRules {
    pub audience: Audience,
    /// None: this text was never in force.
    pub in_force: Option<Rules>,
    /// The suggestion that waits for the user.
    pub proposed: Option<Rules>,
}

impl TextRules {
    /// The number of the version in force; 0 when none ever was.
    pub fn version(&self) -> i64 {
        self.in_force.as_ref().map_or(0, |r| r.no)
    }

    pub fn text(&self) -> &str {
        self.in_force.as_ref().map_or("", |r| &r.text)
    }
}

/// What W2c made.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts", rename = "RulesProposed")]
pub struct Proposed {
    pub id: RulesId,
    /// The suggestion's number, its text's newest.
    pub no: i64,
    /// The manager's message to the user that carries it.
    #[ts(type = "string")]
    pub message: MessageId,
}

/// What the writes of the rules post, in `projects`' own unit: `node` gives it (`work` knows the
/// teamleads at work, and posts through chat). Each message shows the record `rules`.
pub trait RulesPosts<B: Backend>: Send + Sync {
    /// A suggestion: `by`'s own message to the user, in the project's channel.
    fn suggested(&self, unit: &mut B::Unit<'_>, by: &Poster, project: &ProjectId, rules: &RulesId, why: &str) -> Result<MessageId, Error>;
    /// To the project's manager: in the thread of `under`, or in the project's channel.
    fn manager_told(&self, unit: &mut B::Unit<'_>, project: &ProjectId, under: Option<&MessageId>, rules: &RulesId, text: &str) -> Result<(), Error>;
    /// To each teamlead of the project whose intent takes work, on a machine that is not
    /// removed: in its intent's channel.
    fn teamleads_told(&self, unit: &mut B::Unit<'_>, project: &ProjectId, rules: &RulesId, text: &str) -> Result<(), Error>;
}

impl Audience {
    /// In the order the page and a brief show them.
    pub const ALL: [Audience; 3] = [Audience::Everyone, Audience::Leads, Audience::Manager];

    /// Its text, as the notices name it.
    fn words(self) -> &'static str {
        match self {
            Audience::Everyone => "rules for everyone",
            Audience::Leads => "rules for running the work",
            Audience::Manager => "rules for the manager",
        }
    }
}

/// The one form in which a text is stored, compared and measured, so that the user and the
/// agents read the same: every line end and separator is `\n`; no other control character but
/// the tab; none of the characters chat takes out of a message; no white space at the end. A
/// text that shows nothing is the empty one.
pub(super) fn normal(text: &str) -> String {
    let text: String = workriver_chat::clean(text).chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t' | '\u{85}')).collect();
    let text = text.replace("\r\n", "\n").replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
    if workriver_chat::shows_nothing(&text) { String::new() } else { text.trim_end().to_string() }
}

fn fits(text: &str) -> Result<(), Error> {
    if serde_json::to_string(text).map_or(usize::MAX, |json| json.len()) > BRIEF_TEXT_MOST {
        return Err(Error::Invalid(Why::new("projects.rules_too_long", format!("the rules are longer than an agent's brief can show whole ({BRIEF_TEXT_MOST} bytes as JSON)")).with("most", &BRIEF_TEXT_MOST)));
    }
    Ok(())
}

/// The refusal of a number that is no more the one the writer has to know.
fn changed(no: i64, text: String) -> Error {
    Error::Invalid(Why::new("projects.rules_changed", text).with("no", &no))
}

fn standing<B: ProjectsStore>(b: &B, view: &B::View<'_>, project: &ProjectId) -> Result<[TextRules; 3], Fault> {
    let rows = b.standing_rules(O, view, project)?;
    Ok(Audience::ALL.map(|audience| {
        let of = |state| rows.iter().find(|r| r.audience == audience && r.state == state).cloned();
        TextRules { audience, in_force: of(RulesState::InForce), proposed: of(RulesState::Proposed) }
    }))
}

fn standing_of<B: ProjectsStore>(b: &B, view: &B::View<'_>, project: &ProjectId, audience: Audience) -> Result<TextRules, Fault> {
    Ok(standing(b, view, project)?.into_iter().find(|t| t.audience == audience).expect("each audience is among them"))
}

/// W2b: the user puts a text in force. `on`: the version the user started from, which is still
/// the one in force. The text that is in force already changes nothing and tells nobody.
pub fn save_rules<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, project: &ProjectId, audience: Audience, on: i64, text: &str, posts: &dyn RulesPosts<B>) -> Result<(), Error> {
    let text = normal(text);
    b.write(|unit| {
        let view = B::view(unit);
        let p = &caller.principal(view)?;
        found("project", project, b.project(O, view, project)?)?;
        let row = authorize(p, Action::RulesSave, &Target::project(project))?;
        project_open(b, view, row, project)?;
        let now = standing_of(b, view, project, audience)?;
        if on != now.version() {
            return Err(changed(now.version(), format!("the {} are version {} now, not {on}", audience.words(), now.version())));
        }
        fits(&text)?;
        if text == now.text() {
            return Ok(());
        }
        let no = b.last_rules(O, view, project, audience)? + 1;
        end(b, unit, now.proposed.as_ref(), RulesState::Outdated)?;
        end(b, unit, now.in_force.as_ref(), RulesState::Past)?;
        let rules = Rules { id: RulesId::new(), project: project.clone(), audience, no, text: text.clone(), state: RulesState::InForce, suggested: None, updated_at: String::new() };
        b.insert_rules(O, unit, &rules)?;
        let mut more = told_too(audience).to_string();
        if now.proposed.is_some() {
            more += " Your suggestion was not answered and no longer stands.";
        }
        posts.manager_told(unit, project, None, &rules.id, &format!("{}{more}", the_user_changed(&rules)))?;
        tell_teamleads(unit, posts, &rules)
    })
}

/// W2c `rules propose`: the project's manager suggests a whole new text. `after`: the newest
/// number of that text it knows of, suggestions too. An open suggestion for the same text no
/// longer stands.
#[allow(clippy::too_many_arguments)]
pub fn propose_rules<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, project: &ProjectId, audience: Audience, after: i64, text: &str, why: &str, posts: &dyn RulesPosts<B>) -> Result<Proposed, Error> {
    let text = normal(text);
    caller.write(b, |unit| {
        let view = B::view(unit);
        let p = &caller.principal(view)?;
        found("project", project, b.project(O, view, project)?)?;
        let row = authorize(p, Action::RulesPropose, &Target::project(project))?;
        project_open(b, view, row, project)?;
        let newest = b.last_rules(O, view, project, audience)?;
        if after != newest {
            return Err(changed(newest, format!("{row}: the newest text of the {} is number {newest}, not {after}. Run `workriver brief` first: it shows the one in force", audience.words())));
        }
        fits(&text)?;
        let now = standing_of(b, view, project, audience)?;
        if text == now.text() {
            return Err(Error::Invalid(Why::new("projects.rules_same", format!("{row}: this text is the one in force")).with("row", row.id)));
        }
        let agent = p.agent_id().cloned().ok_or_else(|| Error::Invalid("only an agent suggests".into()))?;
        let by = Poster { scope: chat::scope(p)? };
        end(b, unit, now.proposed.as_ref(), RulesState::Outdated)?;
        let (id, no) = (RulesId::new(), newest + 1);
        let message = posts.suggested(unit, &by, project, &id, why)?;
        let suggested = Some(Suggested { agent, message: message.clone() });
        b.insert_rules(O, unit, &Rules { id: id.clone(), project: project.clone(), audience, no, text: text.clone(), state: RulesState::Proposed, suggested, updated_at: String::new() })?;
        Ok(Proposed { id, no, message })
    })
}

/// W2d: the user accepts suggestion `id`, and its text is in force; or declines it. Returns the
/// project.
pub fn answer_rules<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &RulesId, accept: bool, posts: &dyn RulesPosts<B>) -> Result<ProjectId, Error> {
    b.write(|unit| {
        let view = B::view(unit);
        // Before the row is looked for: nobody else learns whether there is one.
        let row = authorize(&caller.principal(view)?, Action::RulesAnswer, &Target::none())?;
        let (rules, message) = found("suggestion", id, b.rules(O, view, id)?.and_then(|r| r.suggested.clone().map(|s| (r, s.message))))?;
        project_open(b, view, row, &rules.project)?;
        match rules.state {
            RulesState::Proposed => {}
            RulesState::Outdated => return Err(Error::Invalid(Why::new("projects.rules_outdated", format!("{row}: suggestion {id} no longer stands: another text took its place")).with("row", row.id))),
            _ => return Err(Error::Invalid(Why::new("projects.rules_answered", format!("{row}: suggestion {id} was answered")).with("row", row.id))),
        }
        let words = rules.audience.words();
        if !accept {
            b.set_rules_state(O, unit, id, RulesState::Declined)?;
            posts.manager_told(unit, &rules.project, Some(&message), id, &format!("The user declined your change. This project's {words} stay as they were."))?;
            return Ok(rules.project);
        }
        let now = standing_of(b, view, &rules.project, rules.audience)?;
        end(b, unit, now.in_force.as_ref(), RulesState::Past)?;
        b.set_rules_state(O, unit, id, RulesState::InForce)?;
        let text = format!("The user accepted your change: this project's {words} are version {} now. {READ}{}", rules.no, told_too(rules.audience));
        posts.manager_told(unit, &rules.project, Some(&message), id, &text)?;
        tell_teamleads(unit, posts, &rules)?;
        Ok(rules.project)
    })
}

fn end<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, rules: Option<&Rules>, state: RulesState) -> Result<(), Fault> {
    rules.map_or(Ok(()), |r| b.set_rules_state(O, unit, &r.id, state))
}

// --- who is told ---

const READ: &str = "Run `workriver brief` to read them.";

fn the_user_changed(r: &Rules) -> String {
    format!("The user changed this project's {}: they are version {} now. {READ}", r.audience.words(), r.no)
}

/// What the manager is told of the teamleads, who do not read its own text.
fn told_too(audience: Audience) -> &'static str {
    if audience == Audience::Manager { "" } else { " The teamleads at work are told too." }
}

fn tell_teamleads<B: ProjectsStore>(unit: &mut B::Unit<'_>, posts: &dyn RulesPosts<B>, r: &Rules) -> Result<(), Error> {
    let more = match r.audience {
        Audience::Everyone => "Tell your workers at work, by a note on the task, to run it too. A blind worker does not see them: note what changes for its task.",
        Audience::Leads => "Your workers do not see them: note on a task what changes for it.",
        Audience::Manager => return Ok(()),
    };
    posts.teamleads_told(unit, &r.project, &r.id, &format!("{} They hold for what you do from now on. {more}", the_user_changed(r)))
}

// --- R18, an agent's own brief ---

/// One of the texts in the brief of an agent that reads it. It is never cut.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct BriefRules {
    pub audience: Audience,
    /// The number of the version in force; 0 when none ever was.
    pub version: i64,
    /// Empty: the user took the text away, or there never was one.
    pub text: String,
    /// The manager's alone: the newest number of this text, a suggestion's too, which the next
    /// suggestion has to name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after: Option<i64>,
    /// The manager's alone: the message of the suggestion that waits for the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(as = "Option<String>", optional)]
    pub suggestion: Option<MessageId>,
}

/// The rules in the brief of `p`. **Which texts an agent reads is decided here alone, by its
/// role**: its project's manager reads the three, a teamlead the first two, an ordinary worker
/// the first, a blind worker none. Nobody is given the text of a suggestion, and only the
/// manager hears of a text that was never in force.
pub(crate) fn brief_rules<B: ProjectsStore>(b: &B, view: &B::View<'_>, p: &Principal<'_>) -> Result<Vec<BriefRules>, Fault> {
    let reads: &[Audience] = match p.who() {
        Who::Manager => &Audience::ALL,
        Who::Teamlead => &[Audience::Everyone, Audience::Leads],
        Who::Worker => &[Audience::Everyone],
        Who::BlindWorker | Who::User | Who::Sidecar | Who::Workriver => &[],
    };
    let Some(project) = p.project().filter(|_| !reads.is_empty()) else { return Ok(Vec::new()) };
    let manager = p.who() == Who::Manager;
    let mut told = Vec::new();
    for t in standing(b, view, project)? {
        if !reads.contains(&t.audience) || (t.in_force.is_none() && !manager) {
            continue;
        }
        let after = if manager { Some(b.last_rules(O, view, project, t.audience)?) } else { None };
        let suggestion = t.proposed.as_ref().filter(|_| manager).and_then(|r| r.suggested.as_ref()).map(|s| s.message.clone());
        told.push(BriefRules { audience: t.audience, version: t.version(), text: t.text().to_string(), after, suggestion });
    }
    Ok(told)
}

// --- R2b ---

/// R2b: a project's three texts, each with the version in force and the open suggestion.
pub fn project_rules<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<[TextRules; 3], Error> {
    let p = caller.principal(view)?;
    found("project", project, b.project(O, view, project)?)?;
    authorize(&p, Action::ReadRules, &Target::project(project))?;
    Ok(standing(b, view, project)?)
}

/// The suggestions not answered in the projects `open`, oldest first, for a caller `views`
/// authorized (R1).
pub(crate) fn suggestions<B: ProjectsStore>(b: &B, view: &B::View<'_>, open: &BTreeSet<ProjectId>) -> Result<Vec<Rules>, Fault> {
    Ok(b.suggestions(O, view)?.into_iter().filter(|r| open.contains(&r.project)).collect())
}

/// R2b, of a message that shows version or suggestion `id`, past ones too: which text it is of.
pub(crate) fn rules_audience<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &RulesId) -> Result<Audience, Error> {
    authorize(&caller.principal(view)?, Action::ReadRules, &Target::none())?;
    Ok(found("rules", id, b.rules(O, view, id)?)?.audience)
}
