//! The registry of the domains' tables, per schema version (code.md 4.1 rule 2).
//!
//! The domains own their tables and give the store their shapes; the store checks the real
//! tables against them when it opens, and holds no business rule.

use rusqlite::Connection;

use crate::error::{Error, Result};
use crate::local::OWN_TABLES;

/// The registered shape of one table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: &'static str,
    /// Every column, in the order the table has them.
    pub columns: &'static [&'static str],
    /// The primary key, in its order.
    pub key: &'static [&'static str],
}

impl Table {
    /// Whether a commit that changed the tables named `changed` (as [`crate::Sqlite::on_commit`]
    /// gives them) changed one of `tables`: an owner's notice, read from its registration.
    pub fn any_changed(tables: &[Table], changed: &[&str]) -> bool {
        changed.iter().any(|c| tables.iter().any(|t| t.name.eq_ignore_ascii_case(c)))
    }

    /// What the real schema cannot show: the names, and that the key is made of columns.
    fn validate(&self) -> Result<()> {
        let bad = |what: &str| Err(Error::Registry(format!("{}: {what}", self.name)));
        if !is_identifier(self.name) || OWN_TABLES.contains(&self.name) || self.name.starts_with("sqlite_") {
            return bad("not a name a registered table may have");
        }
        if !self.columns.iter().all(|c| is_identifier(c)) {
            return bad("a column is not an identifier");
        }
        if self.key.is_empty() || self.key.iter().any(|k| !self.columns.contains(k)) {
            return bad("the key is empty or not made of its columns");
        }
        Ok(())
    }
}

/// A version's step: converts a database of the version before into it.
pub type Step = fn(&Connection) -> rusqlite::Result<()>;

/// One schema version: the registered tables as they are at it, and the step that converts
/// a database of the version before into it (version 1's step creates the tables).
///
/// A step is local and deterministic: it makes no ids, reads no clock, and converts each
/// row from that row alone. The store runs it in one transaction with the version's change
/// and the check of the real schema; it cannot see what the step reads.
pub struct Version {
    pub tables: Vec<Table>,
    pub step: Step,
}

/// One owner's share of the schema, handed over whole so that no piece of it can be left
/// out ([`Schema::with_part`]): its versions from 1, each with the tables it has at that
/// version and the step that converts them into it, and what it makes at every open.
pub struct Part {
    pub versions: Vec<Version>,
    /// Run at every open, after the migrations, in one transaction (when the open migrates,
    /// the last migration's, before its commit): it makes what the part keeps (an index, a
    /// table) when it is missing, so a store made before them is brought up to them and not
    /// refused. It must be idempotent and must change no row. None: nothing.
    pub at_open: Option<Step>,
}

/// Every schema version, from 1, in order.
pub struct Schema {
    versions: Vec<Version>,
    /// The steps the parts add to each version, by index, run after the version's own.
    part_steps: Vec<Vec<Step>>,
    /// The parts' steps run at every open, in the order the parts were added.
    at_open: Vec<Step>,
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
        let part_steps = versions.iter().map(|_| Vec::new()).collect();
        Ok(Schema { versions, part_steps, at_open: Vec::new() })
    }

    /// Adds an owner's whole share: its tables to each version (its version `i` to the
    /// schema's version `i`; the versions after its last keep its last tables, with no step),
    /// and its steps after each version's own. A part with more versions than the schema, or
    /// a table registered twice, is refused.
    pub fn with_part(mut self, part: Part) -> Result<Schema> {
        if part.versions.is_empty() || part.versions.len() > self.versions.len() {
            return Err(Error::Registry(format!("a part of {} versions in a schema of {}", part.versions.len(), self.versions.len())));
        }
        let mut tables: Vec<Table> = Vec::new();
        for i in 0..self.versions.len() {
            if let Some(v) = part.versions.get(i) {
                tables = v.tables.clone();
                self.part_steps[i].push(v.step);
            }
            for t in &tables {
                t.validate()?;
                if self.versions[i].tables.iter().any(|o| o.name.eq_ignore_ascii_case(t.name)) {
                    return Err(Error::Registry(format!("{} is registered twice", t.name)));
                }
                self.versions[i].tables.push(*t);
            }
        }
        self.at_open.extend(part.at_open);
        Ok(self)
    }

    /// The parts' steps run at every open ([`Part::at_open`]).
    pub(crate) fn at_open(&self) -> &[Step] {
        &self.at_open
    }

    /// The steps the parts added to version `n`, after its own.
    pub(crate) fn part_steps(&self, n: i64) -> &[Step] {
        &self.part_steps[n as usize - 1]
    }

    /// The newest version this program knows.
    pub(crate) fn latest(&self) -> i64 {
        self.versions.len() as i64
    }

    /// Version `n`, from 1 to [`Schema::latest`].
    pub(crate) fn version(&self, n: i64) -> &Version {
        &self.versions[n as usize - 1]
    }
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
