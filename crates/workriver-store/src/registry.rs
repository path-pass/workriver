//! The registry of synced tables, per schema version (data.md 5.5, code.md 4.1 rule 2).
//!
//! The domains own their tables and give the store their shapes; the store checks and syncs
//! from this and holds no business rule.

use rusqlite::Connection;

use crate::error::{Error, Result};
use crate::local::OWN_TABLES;
use crate::places::Places;

/// The writer-made id: a key or unique index of this column alone needs no owner.
pub(crate) const ID: &str = "id";
/// The column every synced table has for its row's owner (data.md section 1).
pub(crate) const OWNER: &str = "owner";

/// Which kind of stream a table's rows may be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Streams {
    /// The project stream only (`hub`, `project`, `intent`, the inputs ...).
    Project,
    /// Machine streams only (`team`, `task`, `agent` ...).
    Machine,
    /// Either, by record (data.md section 2: messages, attachments ...).
    Either,
}

/// The registered shape of one synced table. Its owner column is `owner`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: &'static str,
    /// Every column, in the order the table has them.
    pub columns: &'static [&'static str],
    /// The primary key, in its order.
    pub key: &'static [&'static str],
    pub streams: Streams,
    /// Where its rows are, for its owner's notices (code.md 4.5, "Notices that say where").
    pub places: Places,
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

    /// What the real schema cannot show: the names, and that the key and owner are columns.
    /// The rest (repeats, the key's scope) is checked against the database when it opens.
    fn validate(&self) -> Result<()> {
        let bad = |what: &str| Err(Error::Registry(format!("{}: {what}", self.name)));
        if !is_identifier(self.name) || OWN_TABLES.contains(&self.name) || self.name.starts_with("sqlite_") {
            return bad("not a name a synced table may have");
        }
        if !self.columns.iter().all(|c| is_identifier(c)) || !self.columns.contains(&OWNER) {
            return bad("a column is not an identifier, or there is no owner column");
        }
        if self.key.is_empty() || self.key.iter().any(|k| !self.columns.contains(k)) {
            return bad("the key is empty or not made of its columns");
        }
        let places = self.places.columns();
        if places.iter().any(|c| !self.columns.contains(c) || *c == OWNER) || places.iter().enumerate().any(|(i, c)| places[..i].contains(c)) {
            return bad("a place column is not one of its columns, is the owner, or is named twice");
        }
        if self.places != Places::Anywhere && places.is_empty() {
            return bad("places registered with no column");
        }
        if let Places::Shown(inner, shown) = self.places {
            let wraps = matches!(inner, Places::Columns(_) | Places::Lookup(..));
            let keeps = !matches!(inner, Places::Columns(c) if shown.keep >= c.len());
            if !wraps || !keeps || shown.columns.iter().any(|c| !self.columns.contains(c)) {
                return bad("a change shown elsewhere wraps no columns or lookup, keeps every value, or names a column it does not have");
            }
        }
        Ok(())
    }
}

/// A version's step: converts a database of the version before into it.
pub type Step = fn(&Connection) -> rusqlite::Result<()>;

/// One schema version: the synced tables as they are at it, and the step that converts a
/// database of the version before into it (version 1's step creates the tables).
///
/// A step is local and deterministic: it makes no ids, reads no clock, and converts each
/// row from that row alone (data.md 5.5). The store runs it in one transaction with the
/// version's change and the check of the real schema; it cannot see what the step reads.
pub struct Version {
    pub tables: Vec<Table>,
    pub step: Step,
}

/// One owner's share of the schema, handed over whole so that no piece of it can be left
/// out ([`Schema::with_part`]): its versions from 1, each with the synced tables it has at that
/// version and the step that converts them into it, its derived tables, and what it makes at
/// every open.
pub struct Part {
    pub versions: Vec<Version>,
    pub derived: &'static [&'static str],
    /// Run at every open, after the migrations and before the derived tables are checked, in
    /// one local transaction that is not captured (when the open migrates, the last
    /// migration's, before its commit): it makes what the part keeps locally (its derived
    /// tables, an index) when it is missing, so a store made before them is brought up to
    /// them and not refused. It must be idempotent and must change no synced row. None:
    /// nothing.
    pub at_open: Option<Step>,
    /// Brings the part's derived tables up to the synced rows. The store runs it inside every
    /// unit that changes synced rows, after the change: a local write that captured one, an
    /// increment, a whole content (after the derived tables are emptied, so it derives them
    /// anew); and at every open, after `at_open` in the same transaction. So a derived table is whole in every
    /// committed state and no read catches it up. It must change no synced row, and it should
    /// cost what the unit changed, not the history (a mark of how far it looked). None:
    /// nothing.
    pub derive: Option<Step>,
}

/// Every schema version, from 1, in order, and the derived tables of the newest one.
pub struct Schema {
    versions: Vec<Version>,
    /// The steps the parts add to each version, by index, run after the version's own.
    part_steps: Vec<Vec<Step>>,
    derived: Vec<&'static str>,
    /// The parts' steps run at every open, in the order the parts were added.
    at_open: Vec<Step>,
    /// The parts' derive steps ([`Part::derive`]), in the order the parts were added.
    derive: Vec<Step>,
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
        Ok(Schema { versions, part_steps, derived: Vec::new(), at_open: Vec::new(), derive: Vec::new() })
    }

    /// Adds an owner's whole share: its tables to each version (its version `i` to the
    /// schema's version `i`; the versions after its last keep its last tables, with no step),
    /// its steps after each version's own, and its derived tables. A part with more versions
    /// than the schema, or a table registered twice, is refused.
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
        self.derive.extend(part.derive);
        self.with_derived(part.derived)
    }

    /// The parts' steps run at every open ([`Part::at_open`]).
    pub(crate) fn at_open(&self) -> &[Step] {
        &self.at_open
    }

    /// The parts' derive steps ([`Part::derive`]).
    pub(crate) fn derive(&self) -> &[Step] {
        &self.derive
    }

    /// The steps the parts added to version `n`, after its own.
    pub(crate) fn part_steps(&self, n: i64) -> &[Step] {
        &self.part_steps[n as usize - 1]
    }

    /// Registers local, unsynced tables of the newest version as derived: each holds only
    /// what its owner computed from synced rows, so emptying it loses nothing but the time to
    /// compute it again. The store empties every one of them inside the transaction of every
    /// whole-content apply, whichever stream it replaces ([`crate::Store::apply_whole`]), and
    /// then runs the parts' derive steps in the same transaction ([`Part::derive`]). Each must exist when the store
    /// opens, with no trigger on it (its delete must empty it); none may be a synced table or
    /// one of the store's own. A later call adds to the tables an earlier one registered; a
    /// table registered twice is refused.
    pub fn with_derived(mut self, tables: &[&'static str]) -> Result<Schema> {
        for d in tables {
            let synced = self.versions.last().is_some_and(|v| v.tables.iter().any(|t| t.name.eq_ignore_ascii_case(d)));
            if !is_identifier(d) || OWN_TABLES.contains(d) || d.starts_with("sqlite_") || synced || self.derived.iter().any(|o| o.eq_ignore_ascii_case(d)) {
                return Err(Error::Registry(format!("{d}: not a name a derived table may have")));
            }
            self.derived.push(d);
        }
        Ok(self)
    }

    /// The derived tables of the newest version.
    pub(crate) fn derived(&self) -> &[&'static str] {
        &self.derived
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
