//! The two kinds of stream (data.md section 1): the project stream, whose rows are owned by
//! `hub`, and one machine stream per machine, whose rows are owned by that machine's id.

use std::fmt;

use crate::error::{Error, label};

/// The owner value of the project stream's rows.
pub(crate) const HUB: &str = "hub";
/// The project stream's name in `packet.stream` and `stream_progress.stream`.
const PROJECT: &str = "P";

/// A machine's id in its one canonical spelling, a lower-case UUID, so that two different
/// owners are never equal as text (data.md section 1). Only [`MachineId::parse`] makes one.
///
/// ```compile_fail,E0603
/// let _ = workriver_store::MachineId(String::new());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MachineId(String);

impl MachineId {
    pub fn parse(id: &str) -> Result<MachineId, Error> {
        let canonical = id.len() == 36
            && id.bytes().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
            });
        if !canonical {
            return Err(Error::BadMachineId(label(id)));
        }
        Ok(MachineId(id.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A stream: who may write a row, and the sequence of packets those rows travel in. Its
/// identity cannot be forged: a machine stream holds a [`MachineId`], and only the
/// constructors below make one.
///
/// ```compile_fail
/// let forged = workriver_store::Stream::Machine(String::from("hub"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stream(Kind);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Kind {
    /// P: written by the current page machine.
    Project,
    /// M(machine): written by that machine, for ever.
    Machine(MachineId),
}

impl Stream {
    pub const PROJECT: Stream = Stream(Kind::Project);

    pub fn machine(id: &MachineId) -> Stream {
        Stream(Kind::Machine(id.clone()))
    }

    /// The stream a stored or received name stands for.
    pub fn from_name(name: &str) -> Result<Stream, Error> {
        if name == PROJECT { Ok(Stream::PROJECT) } else { Ok(Stream::machine(&MachineId::parse(name)?)) }
    }

    pub fn is_project(&self) -> bool {
        self.0 == Kind::Project
    }

    /// The name stored in `packet.stream` and `stream_progress.stream`.
    pub fn name(&self) -> &str {
        match &self.0 {
            Kind::Project => PROJECT,
            Kind::Machine(id) => id.as_str(),
        }
    }

    /// The value of the `owner` column of every row of this stream.
    pub fn owner(&self) -> &str {
        match &self.0 {
            Kind::Project => HUB,
            Kind::Machine(id) => id.as_str(),
        }
    }
}

impl fmt::Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
