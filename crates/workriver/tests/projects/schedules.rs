//! A project's schedules (data.md 6.1; permissions.md W42, R28) over the real store: what the
//! table itself refuses, and an archived project.

use std::time::SystemTime;

use workriver::access::Error;
use workriver::agents::order_schedule;
use workriver::projects::{self, ScheduleOrder, ScheduleRule};
use workriver::views;
use workriver_unit::Backend;

use crate::node::world::World;

#[test]
fn the_table_holds_a_schedule_to_one_rule_and_to_what_its_state_has() {
    let w = World::new();
    let raw = w.n.raw();
    let put = |state: &str, rule: [&str; 3], counts_from: &str, next_at: &str, by: [&str; 2]| {
        let [daily_at, zone, every] = rule;
        let [agent, message] = by;
        raw.execute_batch(&format!(
            "INSERT INTO schedule(id, created_at, updated_at, project_id, text, state, daily_at, zone, every_minutes, counts_from, next_at, agent_id, message_id)
             VALUES (lower(hex(randomblob(16))), 't', 't', 'p', 'x', '{state}', {daily_at}, {zone}, {every}, {counts_from}, {next_at}, {agent}, {message})"
        ))
        .is_ok()
    };
    const NONE: [&str; 2] = ["NULL", "NULL"];
    const BY: [&str; 2] = ["'a'", "'m'"];
    let daily = ["'08:00'", "'UTC'", "NULL"];
    let every = |minutes| ["NULL", "NULL", minutes];
    for rule in [daily, every("30"), every("60"), every("1440")] {
        assert!(put("active", rule, "'t'", "'t'", NONE), "{rule:?}");
    }
    for rule in [every("NULL"), ["'08:00'", "NULL", "NULL"], ["NULL", "'UTC'", "NULL"], ["'08:00'", "'UTC'", "30"], ["'08:00'", "NULL", "30"], every("0"), every("-30"), every("29"), every("45"), every("1441"), every("1470")] {
        assert!(!put("active", rule, "'t'", "'t'", NONE), "{rule:?}");
    }
    // Its state, with the time it counts from and the next one.
    for (state, counts_from, next_at, held) in [
        ("active", "'t'", "NULL", false), ("active", "NULL", "'t'", false),
        ("paused", "'t'", "NULL", true), ("paused", "'t'", "'t'", false),
        ("deleted", "'t'", "NULL", true), ("deleted", "'t'", "'t'", false),
        ("proposed", "NULL", "NULL", true), ("proposed", "'t'", "NULL", false),
        ("declined", "NULL", "NULL", true), ("outdated", "NULL", "NULL", true),
        ("ended", "'t'", "NULL", false),
    ] {
        assert_eq!(put(state, daily, counts_from, next_at, BY), held, "{state} {counts_from} {next_at}");
    }
    // Who suggested it and the message: both or neither.
    for by in [["'a'", "NULL"], ["NULL", "'m'"]] {
        assert!(!put("proposed", daily, "NULL", "NULL", by), "{by:?}");
    }
}

#[test]
fn an_archived_projects_schedules_are_read_and_not_changed() {
    let w = World::new();
    let (b, now) = (w.n.b, SystemTime::now());
    let every = ScheduleRule::Every { minutes: 30 };
    let make = || projects::make_schedule(b, &w.user, &w.project, "look", every.clone(), now);
    let id = make().unwrap();
    projects::archive_project(b, &w.user, &w.project).unwrap();
    let refused = |r: Result<(), Error>| match r {
        Err(Error::Invalid(why)) => assert!(why.to_string().contains("not open"), "{why}"),
        other => panic!("{other:?}"),
    };
    refused(make().map(|_| ()));
    for order in [ScheduleOrder::Change { text: "x".into(), rule: every.clone() }, ScheduleOrder::Pause, ScheduleOrder::Resume, ScheduleOrder::RunNow { last: None }, ScheduleOrder::Delete] {
        refused(order_schedule(b, w.n.chat, &w.user, &id, &order, now).map(|_| ()));
    }
    let all = b.read(|v| views::schedules(b, v, w.n.chat, &w.user, &w.project)).unwrap();
    assert_eq!(all.iter().map(|s| (&s.schedule.id, s.last.is_none())).collect::<Vec<_>>(), [(&id, true)]);
}
