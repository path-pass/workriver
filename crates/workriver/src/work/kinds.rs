//! The kinds of task and what each carries, as the present version has them (task-panel.md 8).
//! A review and a gate have a kind of their own, the sub-kind: kept as its name, a text checked
//! here when the task is made and nowhere else, so a longer list needs no change of what is
//! stored.

use super::store::Kind;

/// The gate that asks the user to decide. This sub-kind and the next carry rules.
pub(crate) const DECIDE: &str = "decide";
/// The gate that asks for the yes to a merge, of one full commit of its line.
pub(crate) const MERGE: &str = "merge";

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Implement, Kind::Review, Kind::Tests, Kind::Gate, Kind::Design, Kind::Research];

    /// The kinds of its own; none for one that has none.
    pub fn subkinds(self) -> &'static [&'static str] {
        match self {
            Kind::Review => &["code-review", "security-review", "architecture-review"],
            Kind::Gate => &["deploy", "test", DECIDE, MERGE],
            Kind::Implement | Kind::Tests | Kind::Design | Kind::Research => &[],
        }
    }

    /// It looks at work, so it may be done without being told of others'.
    pub fn may_be_blind(self) -> bool {
        matches!(self, Kind::Review | Kind::Tests | Kind::Design | Kind::Research)
    }

    /// It reports findings.
    pub fn finds(self) -> bool {
        matches!(self, Kind::Review | Kind::Tests)
    }

    /// The sub-kind of a new task that names `given`, or why it is refused: a review is a code
    /// review when none is said, and a gate must say.
    pub(super) fn subkind(self, given: Option<&str>) -> Result<Option<String>, String> {
        let list = |s: &[&str]| s.split_last().map(|(last, rest)| format!("{} or {last}", rest.join(", "))).unwrap_or_default();
        let known = self.subkinds();
        match (self, given) {
            (Kind::Review, None) => Ok(Some(known[0].to_string())),
            (Kind::Gate, None) => Err(format!("a gate needs its kind: {}", list(known))),
            (_, None) => Ok(None),
            (_, Some(_)) if known.is_empty() => Err("only a review or a gate has a kind of its own".into()),
            (_, Some(s)) if known.contains(&s) => Ok(Some(s.to_string())),
            (_, Some(s)) => Err(format!("a {}'s kind is {}, not {s:?}", if self == Kind::Gate { "gate" } else { "review" }, list(known))),
        }
    }
}
