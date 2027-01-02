//! A project's schedules (data.md 6.1; permissions.md W42 to W44 and R28): an instruction to the
//! project's manager and when it is due. Only the user puts one in force and changes it. The
//! manager suggests one, and the user answers it.
//!
//! Here are the record, its rule and its times. What sends a run and asks one back is in
//! `agents::schedules`, which knows the messages and their deliveries.

use std::fmt;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use jiff::civil::Time;
use jiff::tz::TimeZone;
use workriver_unit::{Backend, Fault};

use super::rules::normal;
use super::store::{Schedule, ScheduleRule, ScheduleState, Suggested};
use super::{O, ProjectState, ProjectsStore, found, nonempty, project_open};
use crate::access::chat::{self, Poster};
use crate::access::{Action, Caller, Error, Principal, Row, Target, Who, Why, authorize};
use crate::ids::{self, MessageId, ProjectId, ScheduleId};

/// The most bytes of an instruction, as UTF-8.
pub const INSTRUCTION_MOST: usize = 8 * 1024;

/// The most bytes of one the manager suggests: the user reads it whole before accepting.
pub const SUGGESTION_MOST: usize = 2 * 1024;

/// How many suggestions of a project wait for the user at the most.
pub const SUGGESTIONS_MOST: usize = 5;

/// What the user does to a schedule (W42).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleOrder {
    /// What of it is new; the rest stays as it is.
    Change { text: Option<String>, rule: Option<ScheduleRule> },
    Pause,
    Resume,
    /// Due at once. `last`: the last run the user knows of, or none.
    RunNow { last: Option<MessageId> },
    Delete,
}

/// As a run and a brief say it.
impl fmt::Display for ScheduleRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScheduleRule::Daily { at, zone } => write!(f, "daily at {at} {zone}"),
            ScheduleRule::Every { minutes: 60 } => f.write_str("every hour"),
            ScheduleRule::Every { minutes } => write!(f, "every {} hours", *minutes as f64 / 60.0),
        }
    }
}

impl ScheduleRule {
    /// The rule as it is stored, its zone by the name's own spelling; or why it is none.
    pub(crate) fn checked(self) -> Result<ScheduleRule, Error> {
        match self {
            ScheduleRule::Daily { at, zone } => {
                if !Time::strptime("%H:%M", &at).is_ok_and(|t| t.strftime("%H:%M").to_string() == at) {
                    return Err(Error::Invalid(Why::new("projects.schedule_time", format!("{at:?} is not a time of the day as HH:MM")).with("at", &at)));
                }
                let known = TimeZone::get(&zone).ok().filter(|z| !z.is_unknown()).and_then(|z| z.iana_name().map(String::from));
                let zone = known.ok_or_else(|| Error::Invalid(Why::new("projects.schedule_zone", format!("no time zone is named {zone:?}")).with("zone", &zone)))?;
                Ok(ScheduleRule::Daily { at, zone })
            }
            ScheduleRule::Every { minutes } if (30..=1440).contains(&minutes) && minutes % 30 == 0 => Ok(ScheduleRule::Every { minutes }),
            ScheduleRule::Every { minutes } => Err(Error::Invalid(Why::new("projects.schedule_every", format!("{minutes} minutes are not half hours from 0.5 to 24 hours")).with("minutes", &minutes))),
        }
    }

    /// The first time after `t` at which a checked rule is due, in force since `from`; or why it
    /// cannot be told.
    pub(crate) fn next(&self, from: SystemTime, t: SystemTime) -> Result<SystemTime, String> {
        match self {
            ScheduleRule::Daily { at, zone } => daily(at, zone, t).map_err(|e| e.to_string()),
            ScheduleRule::Every { minutes } => {
                let step = minutes.unsigned_abs() * 60;
                let passed = t.duration_since(from).map_or(0, |d| d.as_secs());
                from.checked_add(Duration::from_secs((passed / step + 1) * step)).ok_or_else(|| "the time is out of range".into())
            }
        }
    }
}

/// A local time the zone's clock leaves out is as much later as the clock jumps; of one it has
/// twice, the first.
fn daily(at: &str, zone: &str, t: SystemTime) -> Result<SystemTime, jiff::Error> {
    let (at, zone, t) = (Time::strptime("%H:%M", at)?, TimeZone::get(zone)?, Timestamp::try_from(t)?);
    // From the day before: a time left out around midnight is due on the day after its own.
    let mut day = zone.to_datetime(t).date().yesterday()?;
    loop {
        let due = zone.to_ambiguous_timestamp(day.to_datetime(at)).compatible()?;
        if due > t {
            return SystemTime::try_from(due);
        }
        day = day.tomorrow()?;
    }
}

/// An instruction of at most `most` bytes in the one form it is stored in, or why it is none.
fn instruction(text: &str, most: usize) -> Result<String, Error> {
    let text = normal(text);
    nonempty("the instruction", &text)?;
    if text.len() > most {
        return Err(Error::Invalid(Why::new("projects.schedule_too_long", format!("the instruction is longer than {most} bytes")).with("most", &most)));
    }
    Ok(text)
}

/// The first run of a rule put in force `now`, or the refusal of a rule that has none.
pub(crate) fn first(rule: &ScheduleRule, now: SystemTime) -> Result<SystemTime, Error> {
    rule.next(now, now).map_err(|why| Error::Invalid(Why::new("projects.schedule_no_next", format!("the next run of this schedule cannot be told: {why}")).with("why", &why)))
}

// --- W42 ---

/// W42: the user makes a schedule, in force from now.
pub fn make_schedule<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, project: &ProjectId, text: &str, rule: ScheduleRule) -> Result<ScheduleId, Error> {
    b.write(|unit| {
        let view = B::view(unit);
        let p = &caller.principal(view)?;
        found("project", project, b.project(O, view, project)?)?;
        let row = authorize(p, Action::ScheduleWrite, &Target::project(project))?;
        project_open(b, view, row, project)?;
        let (text, rule) = (instruction(text, INSTRUCTION_MOST)?, rule.clone().checked()?);
        let now = ids::now();
        let next_at = Some(first(&rule, now)?);
        let id = ScheduleId::new();
        b.insert_schedule(O, unit, &Schedule { id: id.clone(), project: project.clone(), text, rule, counts_from: Some(now), state: ScheduleState::Active, suggested: None, next_at, last: None })?;
        Ok(id)
    })
}

/// W42: the schedule the user is to change, its project open and itself in force or paused.
pub(crate) fn schedule_to_write<B: ProjectsStore>(b: &B, view: &B::View<'_>, p: &Principal<'_>, id: &ScheduleId) -> Result<(&'static Row, Schedule), Error> {
    // Before the row is looked for: nobody else learns whether there is one.
    let row = authorize(p, Action::ScheduleWrite, &Target::none())?;
    let s = found("schedule", id, b.schedule(O, view, id)?)?;
    project_open(b, view, row, &s.project)?;
    if !matches!(s.state, ScheduleState::Active | ScheduleState::Paused) {
        return Err(Error::Invalid(Why::new("projects.schedule_ended", format!("{row}: schedule {id} is neither active nor paused")).with("row", row.id)));
    }
    Ok((row, s))
}

/// W42: carries `order` out on the schedule [`schedule_to_write`] gave, in the same unit;
/// `running`, that its last run has not ended. False: it is so already, and nothing was written.
pub(crate) fn change_schedule<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, row: &Row, was: &Schedule, order: &ScheduleOrder, running: bool, now: SystemTime) -> Result<bool, Error> {
    let refused = |code, what: &str| Err(Error::Invalid(Why::new(code, format!("{row}: schedule {} {what}", was.id)).with("row", row.id)));
    let mut s = was.clone();
    let active = s.state == ScheduleState::Active;
    match order {
        ScheduleOrder::Change { text, rule } => {
            if let Some(text) = text {
                s.text = instruction(text, INSTRUCTION_MOST)?;
            }
            if let Some(rule) = rule {
                s.rule = rule.clone().checked()?;
            }
            // A new text alone keeps the time.
            if s.rule != was.rule {
                let next = first(&s.rule, now)?;
                (s.counts_from, s.next_at) = (Some(now), active.then_some(next));
            }
        }
        ScheduleOrder::Pause => (s.state, s.next_at) = (ScheduleState::Paused, None),
        ScheduleOrder::Resume if active => {}
        ScheduleOrder::Resume => (s.state, s.counts_from, s.next_at) = (ScheduleState::Active, Some(now), Some(first(&s.rule, now)?)),
        ScheduleOrder::RunNow { .. } if !active => return refused("projects.schedule_paused", "is paused"),
        ScheduleOrder::RunNow { last } if *last != s.last => return refused("projects.schedule_ran", "has a newer run"),
        ScheduleOrder::RunNow { .. } if running => return refused("projects.schedule_running", "has a run that has not ended"),
        ScheduleOrder::RunNow { .. } => s.next_at = s.next_at.map(|t| t.min(now)),
        ScheduleOrder::Delete => (s.state, s.next_at) = (ScheduleState::Deleted, None),
    }
    if s == *was {
        return Ok(false);
    }
    b.update_schedule(O, unit, &s)?;
    Ok(true)
}

// --- W43, W44 ---

/// What W43 made.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct ScheduleProposed {
    pub id: ScheduleId,
    /// The manager's message to the user that carries it.
    #[ts(type = "string")]
    pub message: MessageId,
}

/// What the writes of a suggestion post, in `projects`' own unit: `node` gives it. Each message
/// shows the record `schedule_suggestion`.
pub trait SchedulePosts<B: Backend>: Send + Sync {
    /// The suggestion: `by`'s own message to the user, in the project's channel.
    fn suggested(&self, unit: &mut B::Unit<'_>, by: &Poster, project: &ProjectId, schedule: &ScheduleId, why: &str) -> Result<MessageId, Error>;
    /// What became of it, to the project's manager: in the thread of `under`.
    fn answered(&self, unit: &mut B::Unit<'_>, project: &ProjectId, under: &MessageId, schedule: &ScheduleId, text: &str) -> Result<(), Error>;
}

/// W43 `schedule propose`: the project's manager suggests a schedule, in the place of the waiting
/// suggestion `replaces` if it names one.
#[allow(clippy::too_many_arguments)]
pub fn propose_schedule<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, project: &ProjectId, text: &str, rule: ScheduleRule, why: &str, replaces: Option<&ScheduleId>, posts: &dyn SchedulePosts<B>) -> Result<ScheduleProposed, Error> {
    caller.write(b, |unit| {
        let view = B::view(unit);
        let p = &caller.principal(view)?;
        found("project", project, b.project(O, view, project)?)?;
        let row = authorize(p, Action::SchedulePropose, &Target::project(project))?;
        project_open(b, view, row, project)?;
        let (text, rule) = (instruction(text, SUGGESTION_MOST)?, rule.clone().checked()?);
        first(&rule, ids::now())?;
        let agent = p.agent_id().cloned().ok_or_else(|| Error::Invalid("only an agent suggests".into()))?;
        let by = Poster { scope: chat::scope(p)? };
        let mut waiting = b.schedules(O, view, project)?;
        waiting.retain(|s| s.state == ScheduleState::Proposed);
        if let Some(id) = replaces {
            let at = waiting.iter().position(|s| s.id == *id);
            let old = waiting.remove(at.ok_or_else(|| Error::Invalid(Why::new("projects.schedule_not_waiting", format!("{row}: {id} is no suggested schedule of this project that waits for the user. Run `workriver brief`: it names those that wait")).with("row", row.id)))?);
            b.update_schedule(O, unit, &Schedule { state: ScheduleState::Outdated, ..old })?;
        }
        if waiting.len() >= SUGGESTIONS_MOST {
            return Err(Error::Invalid(Why::new("projects.schedules_waiting", format!("{row}: {SUGGESTIONS_MOST} suggested schedules of this project wait for the user already, and no more may. Wait for an answer, or correct one of them with --replaces")).with("most", &SUGGESTIONS_MOST)));
        }
        let id = ScheduleId::new();
        let message = posts.suggested(unit, &by, project, &id, why)?;
        let suggested = Some(Suggested { agent, message: message.clone() });
        b.insert_schedule(O, unit, &Schedule { id: id.clone(), project: project.clone(), text, rule, counts_from: None, state: ScheduleState::Proposed, suggested, next_at: None, last: None })?;
        Ok(ScheduleProposed { id, message })
    })
}

/// W44: the user accepts suggestion `id`, which is in force from now; or declines it. Returns the
/// project.
pub fn answer_schedule<B: ProjectsStore>(b: &B, caller: &Caller<'_, B>, id: &ScheduleId, accept: bool, posts: &dyn SchedulePosts<B>) -> Result<ProjectId, Error> {
    b.write(|unit| {
        let view = B::view(unit);
        // Before the row is looked for: nobody else learns whether there is one.
        let row = authorize(&caller.principal(view)?, Action::ScheduleAnswer, &Target::none())?;
        let (mut s, message) = found("suggestion", id, suggestion(b.schedule(O, view, id)?))?;
        project_open(b, view, row, &s.project)?;
        match s.state {
            ScheduleState::Proposed => {}
            ScheduleState::Outdated => return Err(Error::Invalid(Why::new("projects.schedule_outdated", format!("{row}: suggestion {id} no longer stands: another took its place")).with("row", row.id))),
            _ => return Err(Error::Invalid(Why::new("projects.schedule_answered", format!("{row}: suggestion {id} was answered")).with("row", row.id))),
        }
        let text = if accept {
            let now = ids::now();
            (s.state, s.counts_from, s.next_at) = (ScheduleState::Active, Some(now), Some(first(&s.rule, now)?));
            "The user accepted your suggested schedule."
        } else {
            s.state = ScheduleState::Declined;
            "The user declined your suggested schedule."
        };
        b.update_schedule(O, unit, &s)?;
        posts.answered(unit, &s.project, &message, id, text)?;
        Ok(s.project)
    })
}

/// A schedule the manager suggested, in any state, with the message that carried it.
fn suggestion(s: Option<Schedule>) -> Option<(Schedule, MessageId)> {
    s.and_then(|s| s.suggested.clone().map(|by| (s, by.message)))
}

// --- R18, the manager's own brief ---

/// The schedules in the brief of `p`, for its project's manager alone: the active, the paused,
/// then the suggestions that wait, each by age.
pub(crate) fn brief_schedules<B: ProjectsStore>(b: &B, view: &B::View<'_>, p: &Principal<'_>) -> Result<Vec<Schedule>, Fault> {
    let Some(project) = p.project().filter(|_| p.who() == Who::Manager) else { return Ok(Vec::new()) };
    let mut all = b.schedules(O, view, project)?;
    all.sort_by_key(|s| match s.state { ScheduleState::Active => 0, ScheduleState::Paused => 1, _ => 2 });
    Ok(all)
}

// --- R28 ---

/// R28: a project's schedules, active and paused, and the suggestions that wait.
pub(crate) fn project_schedules<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<Schedule>, Error> {
    readable(b, view, caller, project)?;
    Ok(b.schedules(O, view, project)?)
}

/// R28: what became of a suggestion of this project, in any state.
pub(crate) fn project_suggestion<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId, id: &ScheduleId) -> Result<Schedule, Error> {
    readable(b, view, caller, project)?;
    let s = suggestion(b.schedule(O, view, id)?).filter(|(s, _)| s.project == *project);
    Ok(found("suggestion", id, s)?.0)
}

/// R28, of a message that shows suggestion `id`: its state now.
pub(crate) fn suggestion_state<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &ScheduleId) -> Result<ScheduleState, Error> {
    authorize(&caller.principal(view)?, Action::ReadSchedules, &Target::none())?;
    Ok(found("suggestion", id, b.schedule(O, view, id)?)?.state)
}

/// R28: when the first run would be due, were `rule` put in force `now`.
pub fn first_run<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId, rule: ScheduleRule, now: SystemTime) -> Result<SystemTime, Error> {
    readable(b, view, caller, project)?;
    first(&rule.checked()?, now)
}

fn readable<B: ProjectsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, project: &ProjectId) -> Result<(), Error> {
    let p = caller.principal(view)?;
    found("project", project, b.project(O, view, project)?)?;
    authorize(&p, Action::ReadSchedules, &Target::project(project)).map(|_| ())
}

// --- the time rule (runtime.md 6.1) ---

/// The active schedules of the open projects, by their next time.
pub(crate) fn active_schedules<B: ProjectsStore>(b: &B, view: &B::View<'_>) -> Result<Vec<Schedule>, Fault> {
    b.active_schedules(O, view)
}

/// Schedule `id`, if it is active and its project open.
pub(crate) fn active_schedule<B: ProjectsStore>(b: &B, view: &B::View<'_>, id: &ScheduleId) -> Result<Option<Schedule>, Fault> {
    let Some(s) = b.schedule(O, view, id)?.filter(|s| s.state == ScheduleState::Active) else { return Ok(None) };
    Ok(b.project(O, view, &s.project)?.is_some_and(|p| p.state == ProjectState::Open).then_some(s))
}

/// A run of `s` is to be written `now`: the schedule's next time after it. None: that cannot be
/// told, so the schedule is paused, and no run is written.
pub(crate) fn schedule_next<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, s: &Schedule, now: SystemTime) -> Result<Option<SystemTime>, Fault> {
    let next = s.counts_from.ok_or_else(|| "it is not said since when it is in force".to_string()).and_then(|from| s.rule.next(from, now));
    match next {
        Ok(next) => Ok(Some(next)),
        Err(why) => {
            tracing::warn!(schedule = %s.id, %why, "the next run of a schedule cannot be told; the schedule is paused");
            b.update_schedule(O, unit, &Schedule { state: ScheduleState::Paused, next_at: None, ..s.clone() })?;
            Ok(None)
        }
    }
}

/// The run `run` of `s` was written, and the schedule is due `next`.
pub(crate) fn schedule_sent<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, s: &Schedule, run: &MessageId, next: SystemTime) -> Result<(), Fault> {
    b.update_schedule(O, unit, &Schedule { next_at: Some(next), last: Some(run.clone()), ..s.clone() })
}

/// A run of `id` began `now`: it covers the time that passed while it waited. A schedule that is
/// not active has none.
pub(crate) fn schedule_begun<B: ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, id: &ScheduleId, now: SystemTime) -> Result<(), Fault> {
    let Some(s) = b.schedule(O, B::view(unit), id)?.filter(|s| s.next_at.is_some_and(|due| due <= now)) else { return Ok(()) };
    match schedule_next(b, unit, &s, now)? {
        Some(next) => b.update_schedule(O, unit, &Schedule { next_at: Some(next), ..s }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: &str) -> SystemTime {
        humantime::parse_rfc3339(t).unwrap()
    }

    fn daily(at: &str, zone: &str) -> ScheduleRule {
        ScheduleRule::Daily { at: at.into(), zone: zone.into() }
    }

    /// The times at which `rule`, in force since `from`, is due after `from`, one after the other.
    fn due(rule: &ScheduleRule, from: &str, times: usize) -> Vec<String> {
        let (from, mut t) = (at(from), at(from));
        (0..times).map(|_| { t = rule.next(from, t).unwrap(); humantime::format_rfc3339(t).to_string() }).collect()
    }

    #[test]
    fn a_daily_rule_is_due_at_its_time_in_its_zone() {
        // POSIX's sign: `Etc/GMT+4` is four hours behind UTC.
        assert_eq!(due(&daily("08:00", "Etc/GMT+4"), "2027-01-04T07:00:00Z", 2), ["2027-01-04T12:00:00Z", "2027-01-05T12:00:00Z"]);
        // Its own time is not after itself; the instant before it is.
        let eight = at("2027-01-04T12:00:00Z");
        assert_eq!(daily("08:00", "Etc/GMT+4").next(eight, eight).unwrap(), at("2027-01-05T12:00:00Z"));
        assert_eq!(daily("08:00", "Etc/GMT+4").next(eight, eight - Duration::from_micros(1)).unwrap(), eight);
        // Another day there than here.
        assert_eq!(due(&daily("00:30", "Asia/Tokyo"), "2027-01-04T15:31:00Z", 1), ["2027-01-05T15:30:00Z"]);
    }

    #[test]
    fn a_daily_time_the_clock_leaves_out_moves_and_one_it_has_twice_is_due_once() {
        // 2027-03-14 in New York has no 02:30: the clock goes from 02:00 EST to 03:00 EDT.
        assert_eq!(due(&daily("02:30", "America/New_York"), "2027-03-13T00:00:00Z", 3), ["2027-03-13T07:30:00Z", "2027-03-14T07:30:00Z", "2027-03-15T06:30:00Z"]);
        // 2027-11-07 has 01:30 twice, in EDT and an hour later in EST: due at the first.
        assert_eq!(due(&daily("01:30", "America/New_York"), "2027-11-06T00:00:00Z", 3), ["2027-11-06T05:30:00Z", "2027-11-07T05:30:00Z", "2027-11-08T06:30:00Z"]);
        // Between the two, the next is the day after.
        let between = at("2027-11-07T06:00:00Z");
        assert_eq!(daily("01:30", "America/New_York").next(between, between).unwrap(), at("2027-11-08T06:30:00Z"));
        // A time left out at midnight is due on the day after its own, and is not lost:
        // Santiago's clock goes from 00:00 to 01:00 on 2027-09-05.
        assert_eq!(due(&daily("00:30", "America/Santiago"), "2027-09-04T12:00:00Z", 2), ["2027-09-05T04:30:00Z", "2027-09-06T03:30:00Z"]);
    }

    #[test]
    fn a_rule_of_hours_counts_real_time_from_when_it_was_put_in_force() {
        let half = ScheduleRule::Every { minutes: 30 };
        assert_eq!(due(&half, "2027-01-04T08:40:00Z", 2), ["2027-01-04T09:10:00Z", "2027-01-04T09:40:00Z"]);
        // Times that passed are one: the next is the first after now.
        let from = at("2027-01-04T08:00:00Z");
        assert_eq!(ScheduleRule::Every { minutes: 60 }.next(from, at("2027-01-04T10:05:00Z")).unwrap(), at("2027-01-04T11:00:00Z"));
        // A clock before it: nothing earlier than the first.
        assert_eq!(half.next(from, at("2027-01-01T00:00:00Z")).unwrap(), at("2027-01-04T08:30:00Z"));
        assert_eq!(due(&ScheduleRule::Every { minutes: 1440 }, "2027-03-13T12:00:00Z", 2), ["2027-03-14T12:00:00Z", "2027-03-15T12:00:00Z"]);
    }

    #[test]
    fn a_rule_that_is_none_is_refused_with_the_reason() {
        let refused = |rule: ScheduleRule| match rule.clone().checked() {
            Err(Error::Invalid(why)) => why.code().to_string(),
            other => panic!("{rule:?}: {other:?}"),
        };
        for time in ["8:00", "24:00", "08:60", "08:00:00", " 08:00", "", "noon"] {
            assert_eq!(refused(daily(time, "UTC")), "projects.schedule_time", "{time}");
        }
        for zone in ["", "Nowhere/Land", "Etc/Unknown", "+09:00", "local"] {
            assert_eq!(refused(daily("08:00", zone)), "projects.schedule_zone", "{zone}");
        }
        for minutes in [0, -30, 29, 45, 1441, 1470, i64::MIN] {
            assert_eq!(refused(ScheduleRule::Every { minutes }), "projects.schedule_every", "{minutes}");
        }
        for minutes in [30, 60, 210, 1440] {
            assert!(ScheduleRule::Every { minutes }.checked().is_ok());
        }
        assert_eq!(daily("23:59", "asia/tokyo").checked().unwrap(), daily("23:59", "Asia/Tokyo"), "by the zone's own spelling");
        // A zone that an earlier version knew: no time is made up.
        assert!(daily("08:00", "Nowhere/Land").next(SystemTime::UNIX_EPOCH, SystemTime::UNIX_EPOCH).is_err());
    }

    #[test]
    fn a_rule_in_words() {
        let said = |minutes| ScheduleRule::Every { minutes }.to_string();
        assert_eq!([said(30), said(60), said(210), said(1440)], ["every 0.5 hours", "every hour", "every 3.5 hours", "every 24 hours"]);
        assert_eq!(daily("08:00", "Asia/Tokyo").to_string(), "daily at 08:00 Asia/Tokyo");
    }
}
