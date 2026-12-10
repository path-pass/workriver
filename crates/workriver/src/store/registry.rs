//! The registry of the domains' tables, per schema version (code.md 4.1 rule 2).
//!
//! The domains own their tables and give the store their shapes; the store checks the real
//! tables against them when it opens, and holds no business rule.

use rusqlite::Connection;

use super::error::{Error, Result};
use super::local::OWN_TABLES;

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
    /// Whether a commit that changed the tables named `changed` (as [`super::Sqlite::on_commit`]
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
    pub(super) fn latest(&self) -> i64 {
        self.versions.len() as i64
    }

    /// Version `n`, from 1 to [`Schema::latest`].
    pub(super) fn version(&self, n: i64) -> &Version {
        &self.versions[n as usize - 1]
    }
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
