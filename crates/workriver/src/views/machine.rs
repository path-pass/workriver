//! What a machine shows of its processes (page.md 5.3 and 6.2): an agent's, read when its
//! output view opens; a machine's, by agent and leftovers, with its output files and its
//! sweeps not final. Read from this machine only (another is N5's), never stored.

use std::collections::HashMap;

use crate::store::Sqlite;
use workriver_unit::Backend;

use super::part;
use crate::access::{Action, Caller, Error, Target, Who, authorize};
use crate::agents::{self, Agent, Agents, Listed, output};
use crate::ids::{AgentId, MachineId};
use crate::inputs::{self, Sweep};
use crate::projects;

/// A listing as a caller is shown it: the entries R19 lets it read, and whether the read was
/// complete; what it could not read, line by line, for the user alone (a line names any agent
/// of the machine, and pids).
pub struct Shown {
    pub entries: Vec<Listed>,
    pub complete: bool,
    pub incomplete: Option<Vec<String>>,
}

impl Shown {
    fn of(who: Who, entries: Vec<Listed>, incomplete: Vec<String>) -> Shown {
        Shown { entries, complete: incomplete.is_empty(), incomplete: (who == Who::User).then_some(incomplete) }
    }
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
    output::here(&a, ag.me())?;
    let all = ag.processes()?;
    Ok(Shown::of(who, all.entries.into_iter().filter(|l| &l.entry.agent == id).collect(), all.incomplete))
}

/// `machines/{id}/processes`: R19, its agents' processes and leftovers, each by the row of
/// its agent (a teamlead: those of its intent's agents; a process of an agent that is not
/// there, the user's alone); R13 per agent, its output file's size; R24, its sweeps not final.
pub struct MachineProcesses {
    pub listing: Shown,
    pub files: Vec<(AgentId, u64)>,
    pub sweeps: Option<Vec<Sweep>>,
    /// The name of each agent the listing and the files show, from the rows this read reads
    /// (page.md 6.2: whose processes are picked).
    pub names: Vec<(AgentId, String)>,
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
    if machine != ag.me() {
        return Err(output::elsewhere(machine));
    }
    let all = ag.processes()?;
    let files = output::files(ag.data)?;
    b.read(|v| {
        let p = c.principal(v)?;
        let mut ids: Vec<AgentId> = all.entries.iter().map(|l| l.entry.agent.clone()).chain(files.iter().map(|(a, _)| a.clone())).collect();
        ids.sort();
        ids.dedup();
        let rows: HashMap<AgentId, Agent> = agents::agents_in(b, v, &ids)?.into_iter().map(|a| (a.id.clone(), a)).collect();
        let may = |action: Action, agent: &AgentId| -> Result<bool, Error> { Ok(part(authorize(&p, action, &target(&rows, agent)).map(|_| ()))?.is_some()) };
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
        let sweeps = part(inputs::open_sweeps(b, v, c, machine))?;
        let mut listed: Vec<&AgentId> = entries.iter().map(|l| &l.entry.agent).chain(shown.iter().map(|(a, _)| a)).collect();
        listed.sort();
        listed.dedup();
        let names = listed.into_iter().filter_map(|a| rows.get(a).map(|r| (a.clone(), r.name.clone()))).collect();
        Ok(MachineProcesses { listing: Shown::of(p.who(), entries, all.incomplete.clone()), files: shown, sweeps, names })
    })
}

/// `machines/{id}/load` (R20: the user, a manager): this machine's samples of the last hour,
/// and why its last reading failed when it did.
pub fn load(b: &Sqlite, c: &Caller<'_, Sqlite>, me: &MachineId, machine: &MachineId, load: &crate::metrics::Load) -> Result<(Vec<crate::metrics::Sample>, Option<String>), Error> {
    b.read(|v| {
        projects::show_machine(b, v, c, machine)?;
        authorize(&c.principal(v)?, Action::ReadLoad, &Target::none())?;
        Ok::<_, Error>(())
    })?;
    if machine != me {
        return Err(output::elsewhere(machine));
    }
    Ok(load.samples())
}

/// The target of what is read of `agent`: its row; none for an agent that is not there.
fn target(rows: &HashMap<AgentId, Agent>, agent: &AgentId) -> Target {
    rows.get(agent).map_or_else(Target::none, |a| Target::agent(agents::reference(a)))
}
