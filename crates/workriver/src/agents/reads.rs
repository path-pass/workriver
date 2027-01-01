//! O6/M9. Caller checks and grouping stay with the data service. A machine
//! can only be asked about its own table, samples and fixed output files.
use serde::{Deserialize, Serialize};
use std::path::Path;
use super::{Runtime, Seen, output::{self, At, OutputPage, Where}};
use crate::access::{Error, Why};
use crate::code::{CARD_WITHIN, Git};
use crate::ids::{AgentId, MachineId};
use crate::metrics::{Load, Sample};
use workriver_sidecar::file::Item;

pub type Files = Vec<(AgentId, u64)>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Ask {
    Processes,
    Card,
    Load,
    Page { agent: AgentId, from: Where, limit: usize, file: Option<String> },
    Row { agent: AgentId, seq: u64 },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Answer {
    Processes(Seen),
    Card { seen: Seen, files: Files },
    Load { samples: Vec<Sample>, error: Option<String> },
    Page { page: OutputPage },
    Row { row: Option<(At, Item)> },
    Missing { unavailable: bool },
}

pub trait Machines {
    fn order_on(&self, machine: &MachineId, order: super::MachineOrder);
    fn ask(&self, machine: &MachineId, ask: Ask) -> Result<Answer, Error>;
    fn data(&self, machine: &MachineId) -> Option<std::path::PathBuf>;
    fn connected(&self) -> Vec<MachineId>;
}

pub fn away(machine: &MachineId) -> Error {
    Error::Invalid(Why::new("machine.cut_off", "The machine is cut off.").with("machine", machine))
}

pub fn never(machine: &MachineId) -> Error {
    Error::Invalid(Why::new("machine.not_connected", "The machine has not connected yet.").with("machine", machine))
}

pub fn failed() -> Error {
    Error::Fault(workriver_unit::Fault::unavailable(Why::new("machine.read_failed", "The requested data cannot be listed or read on the machine.")))
}

impl Ask {
    pub(crate) fn run(&self, runtime: &dyn Runtime, data: &Path, load: Option<&Load>) -> Result<Answer, Error> {
        let processes = || runtime.processes().map_err(|why| Error::Fault(workriver_unit::Fault::new(
            workriver_unit::FaultKind::Unavailable, format!("the processes cannot be listed: {why}"))));
        Ok(match self {
            Ask::Processes => Answer::Processes(processes()?),
            // Git is asked beside the rest: agents that change during a read have it made again.
            Ask::Card => std::thread::scope(|s| {
                let git = s.spawn(|| Git::here(CARD_WITHIN));
                let (seen, files) = (processes()?, output::files(data)?);
                Ok::<_, Error>(Answer::Card { seen: Seen { git: git.join().ok().flatten(), ..seen }, files })
            })?,
            Ask::Load => {
                let (samples, error) = load.ok_or_else(failed)?.samples();
                Answer::Load { samples, error }
            }
            Ask::Page { agent, from, limit, file } => Answer::Page { page: output::raw(data, agent, from, *limit, file.as_deref())? },
            Ask::Row { agent, seq } => Answer::Row { row: output::row(data, agent, *seq)? },
        })
    }
}
