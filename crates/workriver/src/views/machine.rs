//! What a machine shows of its processes (page.md 5.3 and 6.2): an agent's, read when its
//! output view opens; a machine's, by agent and leftovers, with its output files and its
//! sweeps not final. Read from the named machine, never stored.

use std::collections::{BTreeMap, HashMap};

use crate::store::Sqlite;
use workriver_unit::Backend;

use super::part;
use crate::access::{Action, Caller, Error, Target, Who, authorize};
use crate::agents::{self, Agent, Agents, Listed, reads};
use crate::ids::{AgentId, MachineId};
use crate::inputs::{self, Sweep};
use crate::projects;

/// A listing as a caller is shown it: the entries R19 lets it read, and whether the read was
/// complete; what it could not read, line by line, for the user alone. On a machine the
/// lines of known agents are carried separately in `incomplete_by_agent`.
pub struct Shown {
    pub entries: Vec<Listed>,
    pub complete: bool,
    pub incomplete: Option<Vec<String>>,
}

/// `agents/{id}/processes` (R19): the live processes of the agent, as its machine lists them
/// now; that the list could not read something is said.
pub fn of_agent(ag: &Agents<'_, Sqlite>, c: &Caller<'_, Sqlite>, id: &AgentId) -> Result<Shown, Error> {
    let b = ag.b;
    let (a, who) = b.read(|v| {
        let a = agents::show_agent(b, v, c, id)?;
        let p = c.principal(v)?;
        authorize(&p, Action::ReadLeftovers, &Target::agent(agents::reference(&a)))?;
        Ok::<_, Error>((a, p.who()))
    })?;
    let Some(machine) = a.machine.as_ref() else {
        return Ok(Shown { entries: vec![], complete: true, incomplete: (who == Who::User).then(Vec::new) })
    };
    let (mut all, ..) = ag.on_machine(machine, false)?;
    let entries = all.entries.into_iter().filter(|l| &l.entry.agent == id).collect();
    let mut incomplete = all.incomplete_by_agent.remove(id).unwrap_or_default();
    incomplete.extend(all.incomplete.iter().filter(|(owner, _)| owner.as_ref() == Some(id)).map(|(_, why)| why.clone()));
    let complete = incomplete.is_empty() && all.incomplete.iter().all(|(owner, _)| owner.is_some());
    Ok(Shown { entries, complete, incomplete: (who == Who::User).then_some(incomplete) })
}

/// `machines/{id}/processes`: R19, its agents' processes and leftovers, each by the row of
/// its agent (a teamlead: those of its intent's agents; a process of an agent that is not
/// there, the user's alone); R13 per agent, its output file's size; R24, its sweeps not final.
pub struct MachineProcesses {
    pub listing: Shown,
    pub incomplete_by_agent: Option<BTreeMap<AgentId, Vec<String>>>,
    pub files: Vec<(AgentId, u64)>,
    pub total: u64,
    pub sweeps: Option<Vec<Sweep>>,
    /// The name of each agent the listing and the files show, from the rows this read reads
    /// (page.md 6.2: whose processes are picked).
    pub names: Vec<(AgentId, String)>,
    /// The user's alone, as what the copies take is: of the machine, not of an agent.
    pub git: Option<crate::code::Git>,
    /// The machine is the one the data service is on, where the copies of the code are, and the
    /// reader is the user.
    pub shows_copies: bool,
}

pub fn of_machine(ag: &Agents<'_, Sqlite>, c: &Caller<'_, Sqlite>, machine: &MachineId) -> Result<MachineProcesses, Error> {
    let b = ag.b;
    b.read(|v| {
        projects::show_machine(b, v, c, machine)?;
        // R19 of anything: the user; a teamlead, of its own intent's agents.
        let p = c.principal(v)?;
        authorize(&p, Action::ReadLeftovers, &p.agent().cloned().map_or_else(Target::none, Target::agent))?;
        Ok::<_, Error>(())
    })?;
    let (all, files, git) = ag.on_machine(machine, true)?;
    b.read(|v| {
        let p = c.principal(v)?;
        let user = p.who() == Who::User;
        let incomplete_by_agent = user.then(|| all.incomplete_by_agent.clone());
        // An agent may have no listed processes precisely because the read failed.
        let owners = all.incomplete_by_agent.keys().chain(all.incomplete.iter().filter_map(|(owner, _)| owner.as_ref()));
        let mut ids: Vec<AgentId> = all.entries.iter().map(|l| &l.entry.agent).chain(files.iter().map(|(a, _)| a)).chain(owners.clone()).cloned().collect();
        ids.sort();
        ids.dedup();
        let rows: HashMap<AgentId, Agent> = agents::agents_in(b, v, &ids)?.into_iter().map(|a| (a.id.clone(), a)).collect();
        let may = |action: Action, agent: &AgentId| -> Result<bool, Error> { Ok(part(authorize(&p, action, &target(&rows, agent)).map(|_| ()))?.is_some()) };
        let mut complete = all.incomplete.iter().all(|(owner, _)| owner.is_some());
        for owner in owners {
            if user || may(Action::ReadLeftovers, owner)? {
                complete = false;
                break;
            }
        }
        let mut entries = Vec::new();
        for l in &all.entries {
            if may(Action::ReadLeftovers, &l.entry.agent)? {
                entries.push(l.clone());
            }
        }
        let mut shown = Vec::new();
        for (agent, size) in &files {
            if may(Action::ReadOutput, agent)? {
                shown.push((agent.clone(), *size));
            }
        }
        let total = shown.iter().try_fold(0u64, |n, (_, size)| n.checked_add(*size)).ok_or_else(reads::failed)?;
        let sweeps = part(inputs::open_sweeps(b, v, c, machine))?;
        let named = incomplete_by_agent.iter().flat_map(|m| m.keys());
        let mut listed: Vec<&AgentId> = entries.iter().map(|l| &l.entry.agent).chain(shown.iter().map(|(a, _)| a)).chain(named).collect();
        listed.sort();
        listed.dedup();
        let names = listed.into_iter().filter_map(|a| rows.get(a).map(|r| (a.clone(), r.name.clone()))).collect();
        let listing = Shown { entries, complete, incomplete: user.then(|| all.incomplete.iter().map(|(_, why)| why.clone()).collect()) };
        Ok(MachineProcesses { listing, incomplete_by_agent, files: shown, total, sweeps, names, git: git.clone().filter(|_| user), shows_copies: user && machine == ag.me() })
    })
}

/// `machines/{id}/load` (R20: the user, a manager): this machine's samples of the last hour,
/// and why its last reading failed when it did.
pub fn load(ag: &Agents<'_, Sqlite>, c: &Caller<'_, Sqlite>, machine: &MachineId, load: &crate::metrics::Load) -> Result<(Vec<crate::metrics::Sample>, Option<String>), Error> {
    let b = ag.b;
    b.read(|v| {
        projects::show_machine(b, v, c, machine)?;
        authorize(&c.principal(v)?, Action::ReadLoad, &Target::none())?;
        Ok::<_, Error>(())
    })?;
    match ag.ask(machine, reads::Ask::Load, Some(load))? {
        reads::Answer::Load { samples, error } => Ok((samples, error)),
        _ => Err(reads::failed()),
    }
}

/// The target of what is read of `agent`: its row; none for an agent that is not there.
fn target(rows: &HashMap<AgentId, Agent>, agent: &AgentId) -> Target {
    rows.get(agent).map_or_else(Target::none, |a| Target::agent(agents::reference(a)))
}
