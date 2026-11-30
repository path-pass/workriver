//! The two kinds of stream (data.md section 1): the project stream, whose rows are owned by
//! `hub`, and one machine stream per machine, whose rows are owned by that machine's id.

use std::fmt;

use crate::error::Error;

/// The owner value of the project stream's rows.
pub const HUB: &str = "hub";
/// The project stream's name in `packet.stream` and `stream_progress.stream`.
const PROJECT: &str = "P";

/// A stream: who may write a row, and the sequence of packets those rows travel in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Stream {
    /// P: written by the current page machine.
    Project,
    /// M(machine): written by that machine, for ever.
    Machine(String),
}

impl Stream {
    /// A machine's stream. Its id is in its one canonical spelling, a lower-case UUID, so
    /// that two different owners are never equal as text (data.md section 1).
    pub fn machine(id: &str) -> Result<Stream, Error> {
        if !is_canonical_uuid(id) {
            return Err(Error::BadMachineId(id.to_string()));
        }
        Ok(Stream::Machine(id.to_string()))
    }

    /// The stream a stored or received name stands for.
    pub fn from_name(name: &str) -> Result<Stream, Error> {
        if name == PROJECT { Ok(Stream::Project) } else { Stream::machine(name) }
    }

    /// The name stored in `packet.stream` and `stream_progress.stream`.
    pub fn name(&self) -> &str {
        match self {
            Stream::Project => PROJECT,
            Stream::Machine(id) => id,
        }
    }

    /// The value of the `owner` column of every row of this stream.
    pub fn owner(&self) -> &str {
        match self {
            Stream::Project => HUB,
            Stream::Machine(id) => id,
        }
    }
}

impl fmt::Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

fn is_canonical_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}
