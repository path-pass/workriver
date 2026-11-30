//! The registry of synced tables, per schema version (data.md 5.5, code.md 4.1 rule 2).
//!
//! The domains own their tables and give the store their shapes; the store checks and syncs
//! from this and holds no business rule.

use rusqlite::Connection;

use crate::error::{Error, Result};

/// The writer-made id: a key or unique index of this column alone needs no owner.
pub const ID: &str = "id";

/// Names the store keeps for its own local tables.
const OWN_TABLES: [&str; 3] = ["meta", "packet", "stream_progress"];

/// The registered shape of one synced table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: &'static str,
    /// Every column, in the order the table has them.
    pub columns: &'static [&'static str],
    /// The primary key, in its order.
    pub key: &'static [&'static str],
    /// The column that holds the row's owner.
    pub owner: &'static str,
}

impl Table {
    pub(crate) fn column(&self, name: &str) -> usize {
        self.columns.iter().position(|c| *c == name).expect("a registered column")
    }

    /// Each column's place in the key (1, 2, ...), or 0: what SQLite reports for a table and
    /// what a changeset's header holds.
    pub(crate) fn key_places(&self) -> Vec<u8> {
        self.columns.iter().map(|c| self.key.iter().position(|k| k == c).map_or(0, |i| i as u8 + 1)).collect()
    }

    fn validate(&self) -> Result<()> {
        let bad = |what: &str| Err(Error::Registry(format!("{}: {what}", self.name)));
        if !is_identifier(self.name) || OWN_TABLES.contains(&self.name) || self.name.starts_with("sqlite_") {
            return bad("not a name a synced table may have");
        }
        for (i, c) in self.columns.iter().enumerate() {
            if !is_identifier(c) || self.columns[..i].contains(c) {
                return bad("a column name is not an identifier or repeats");
            }
        }
        if !self.columns.contains(&self.owner) {
            return bad("the owner is not a column");
        }
        if self.key.is_empty() || self.key.iter().any(|k| !self.columns.contains(k)) {
            return bad("the key is empty or not made of its columns");
        }
        if (1..self.key.len()).any(|i| self.key[..i].contains(&self.key[i])) {
            return bad("a key column repeats");
        }
        if self.key != [ID] && !self.key.contains(&self.owner) {
            return bad("the key is neither the id alone nor contains the owner");
        }
        Ok(())
    }
}

/// One schema version: the synced tables as they are at it, and the step that converts a
/// database of the version before into it (version 1's step creates the tables).
///
/// A step is local and deterministic: it makes no ids, reads no clock, and converts each
/// row from that row alone (data.md 5.5). The store runs it in one transaction with the
/// version's change and the check of the real schema; it cannot see what the step reads.
pub struct Version {
    pub tables: Vec<Table>,
    pub step: fn(&Connection) -> rusqlite::Result<()>,
}

/// Every schema version, from 1, in order.
pub struct Schema {
    versions: Vec<Version>,
}

impl Schema {
    pub fn new(versions: Vec<Version>) -> Result<Schema> {
        if versions.is_empty() {
            return Err(Error::Registry("no schema version".into()));
        }
        for v in &versions {
            for (i, t) in v.tables.iter().enumerate() {
                t.validate()?;
                if v.tables[..i].iter().any(|o| o.name.eq_ignore_ascii_case(t.name)) {
                    return Err(Error::Registry(format!("{} is registered twice", t.name)));
                }
            }
        }
        Ok(Schema { versions })
    }

    /// The newest version this program knows.
    pub fn latest(&self) -> i64 {
        self.versions.len() as i64
    }

    pub(crate) fn version(&self, n: i64) -> &Version {
        &self.versions[n as usize - 1]
    }
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
