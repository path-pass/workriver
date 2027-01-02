//! A message's text: what is removed when it is posted, the beginning a list shows of a long
//! one, and the one form in which a message is given to an agent (chat.md 3.2).

use crate::model::{Author, Channel, Message, Role};

/// A text longer than this, in bytes, comes in a list with its beginning only (perf.md 3
/// item 4).
pub(crate) const LONG: usize = 4096;
/// The beginning of a long text: its first characters, then its first lines of those.
pub(crate) const BEGINNING_CHARS: usize = 1200;
pub(crate) const BEGINNING_LINES: usize = 12;
/// The bytes read of a long text: enough for its first characters, at four bytes at most each.
pub(crate) const PREFIX_BYTES: usize = BEGINNING_CHARS * 4;

/// Removes the characters that hide text or reverse its display order, so that the page and
/// the agent see the same text. Nothing else changes: no quoting, no folding of lines.
pub fn clean(text: &str) -> String {
    text.chars().filter(|c| !hides(*c)).collect()
}

/// Whether nothing of `text` is seen: spaces, control characters, what [`clean`] removes, and the
/// two joiners, which it keeps because they shape the letters and emoji beside them. The one
/// test of a text that has to say something.
pub fn shows_nothing(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || c.is_control() || hides(c) || matches!(c, '\u{200C}' | '\u{200D}'))
}

/// Whether `text` is one line of 1 to `most` characters that shows something: what a person reads
/// in one place, beside workriver's own words (a name).
pub fn one_line(text: &str, most: usize) -> bool {
    !shows_nothing(text) && text.chars().count() <= most && !text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

fn hides(c: char) -> bool {
    matches!(c,
        // Bidirectional embeddings, overrides, isolates and marks.
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
        // Characters with no width that carry or hide text: zero width space, word joiner,
        // the invisible operators, the byte order mark, the Mongolian vowel separator.
        | '\u{200B}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' | '\u{180E}'
        // Tags, which render as nothing and spell out text.
        | '\u{E0000}'..='\u{E007F}')
}

/// The beginning a list shows of a long text: its first 1,200 characters, and of those at
/// most the first 12 lines. Every character counts, a NUL too.
pub fn beginning(text: &str) -> String {
    let chars = text.char_indices().nth(BEGINNING_CHARS).map_or(text, |(end, _)| &text[..end]);
    match chars.match_indices('\n').nth(BEGINNING_LINES - 1) {
        Some((end, _)) => chars[..end].to_string(),
        None => chars.to_string(),
    }
}

impl Message {
    /// An agent gets a head line written by workriver from the records (who said it, with
    /// its role, the message's id, the record a notice is about, and the place and recipient
    /// to reply to as `chat post` takes them), a blank line, then the text as it is, line
    /// breaks kept. For an agent author, `role` comes from workriver's records, never from
    /// what the author claims. `said`: a line of workriver's own under the head, above the
    /// blank line, so that no text can pass for it.
    pub fn form(&self, role: Option<Role>, blind: bool, said: Option<&str>) -> String {
        let said = said.map(|s| format!("\n[workriver] {s}")).unwrap_or_default();
        format!("{}{said}\n\n{}", self.head(role, blind), self.text)
    }

    /// The same reply line in a delivery and in the recipient's brief.
    pub fn head(&self, role: Option<Role>, blind: bool) -> String {
        let (who, to) = match &self.author {
            Author::Human => ("the user".to_string(), " --to human".to_string()),
            Author::System => ("workriver".to_string(), String::new()),
            Author::Agent(id) => {
                let who = match role {
                    Some(r) => format!("agent {id} ({})", r.as_str()),
                    None => format!("agent {id}"),
                };
                (who, format!(" --to agent:{id}"))
            }
        };
        // A blind worker can only reply in this thread to its teamlead.
        let to = if blind && role != Some(Role::Teamlead) { " --to teamlead".to_string() } else { to };
        let channel = match &self.place.channel {
            Channel::Project(p) => format!("--project {p}"),
            Channel::Intent(i) => format!("--intent {i}"),
        };
        let thread = match (&self.place.root, &self.author) {
            (Some(root), _) => format!(" --thread {root}"),
            (None, Author::System) if !blind => String::new(),
            (None, _) => format!(" --thread {}", self.id),
        };
        let mut about = String::new();
        if let Some(record) = &self.record {
            // Task cards distinguish events on the page. Each names the same kind of record.
            let kind = match record.kind.as_str() {
                "assigned" | "delivered" | "gate" | "gate_answered" => "task",
                "finding_noted" | "finding_decided" => "finding",
                "task_noted" | "task_dropped" | "task_held" => "task",
                other => other,
            };
            about = format!(" · about {kind} {}", record.id);
        }
        format!("[workriver] from {who} · message {}{about} · reply: {channel}{thread}{to}", self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_hiding_characters_are_removed() {
        let text = "a\u{202E}b\u{2066}c\u{200B}d\u{E0041}e\n  \"quoted\" 'x' `y`\r\n日本\u{200D}👍";
        assert_eq!(clean(text), "abcde\n  \"quoted\" 'x' `y`\r\n日本\u{200D}👍");
    }

    #[test]
    fn the_beginning_keeps_twelve_lines() {
        let text: String = (1..=20).map(|i| format!("{i}\n")).collect();
        assert_eq!(beginning(&text), (1..=12).map(|i| i.to_string()).collect::<Vec<_>>().join("\n"));
        assert_eq!(beginning("one\ntwo"), "one\ntwo");
        let nul = format!("a\0{}", "b".repeat(5000));
        assert_eq!(beginning(&nul).chars().count(), 1200);
    }
}
