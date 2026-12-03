//! What is tied to this launch when its processes are ended (sidecar.md 6.1 step 3; 2.8;
//! 6.0, rule A): one read of the table, taken with the ties that are certain at that moment,
//! and the daemon's identity as `<data>/lock` names it. The set it gives is ended one process
//! a signal by the ending machine (`ending.rs`); no group is a target.

use crate::launch::Launch;
use crate::process::{Identity, System};
use crate::process::set::{Held, Look, Set};

/// The moment the snapshot is taken at, and so which ties it asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A close (6.1 step 3), or a start that failed, which is ended as a close is (2.4): the
    /// parent chain while the leader lives, its session while it is held, this generation's
    /// marker and the second marker.
    Close { leader_lives: bool },
    /// The harness died and no close was asked (2.8): the members of its group alone, each
    /// by a signal of its own; no marker sweep.
    Died,
}

/// What a set of this launch is looked for by, the daemon read from `<data>/lock`.
pub fn look(launch: &Launch, leader: Option<(u32, Option<u64>)>, moment: Moment, second: Option<(String, String)>) -> Look {
    let lock = launch.home.join("lock");
    let daemon = crate::host::lock::Holder::read(&lock).map(|h| h.identity()).map_err(|why| format!("{}: {why}", lock.display()));
    look_for(std::process::id(), daemon, &launch.marker, leader, moment, second)
}

/// What a set is looked for by: `me`, the sidecar; `leader`, the harness, held unreaped, and
/// its start, none once it is reaped (or never started), when only the markers can tie
/// anything; `marker`, this generation's.
pub fn look_for(me: u32, daemon: Result<Identity, String>, marker: &str, leader: Option<(u32, Option<u64>)>, moment: Moment, second: Option<(String, String)>) -> Look {
    let held = leader.map(|(pid, start)| match moment {
        Moment::Close { leader_lives } => Held { pid, start, tree: leader_lives, session: true, group: false },
        Moment::Died => Held { pid, start, tree: false, session: false, group: true },
    });
    let close = matches!(moment, Moment::Close { .. });
    Look {
        me,
        daemon,
        within: std::iter::once(me).chain(leader.map(|(p, _)| p)).collect(),
        held,
        markers: vec![marker.to_string()],
        by_marker: close,
        second: second.filter(|_| close),
        sessions: Vec::new(),
    }
}

/// The set of one read of the real table: a table that cannot be read gives the held leader
/// alone, and why (6.0, A4).
pub fn snapshot(look: Look) -> Set {
    Set::read(&System, look.clone()).unwrap_or_else(|why| Set::held_only(look, why))
}
