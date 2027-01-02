//! The phrases of a search (chat.md 10): what each matches in a text, and the line shown of where
//! it stands. Nothing here ranks, splits words or knows a language.

use regex::{Regex, escape};

use crate::text::{clean, shows_nothing};

/// The most phrases of one search, and the most characters of one.
const PHRASES: usize = 5;
const CHARACTERS: usize = 100;
/// The most characters of an excerpt.
const LINE: usize = 120;

/// The marks of a text that are skipped wherever they stand.
const MARKS: &str = "[*_~`]*";
/// The same and blanks, in any order.
const GAP: &str = r"[\t\p{Zs}*_~`]*";

/// The phrases of one search, each a pattern of which every character asked for is escaped.
pub struct Words(Vec<Regex>);

impl Words {
    /// One to five phrases of at most a hundred characters, each of which shows something; else none.
    pub fn of(phrases: &[String]) -> Option<Words> {
        // As a message's text is kept.
        let phrases: Vec<String> = phrases.iter().map(|p| clean(p)).collect();
        let fits = (1..=PHRASES).contains(&phrases.len()) && phrases.iter().all(|p| !shows_nothing(p) && p.chars().nth(CHARACTERS).is_none());
        fits.then(|| Words(phrases.iter().map(|p| Regex::new(&pattern(p)).expect("an escaped phrase of a hundred characters is a pattern")).collect()))
    }

    /// Whether every phrase stands in one of `parts`, which are texts of their own: a title, a
    /// text, an option. None reaches from one into the next.
    pub fn stand_in(&self, parts: &[&str]) -> bool {
        self.0.iter().all(|w| parts.iter().any(|p| w.is_match(p)))
    }

    /// The first place where the first phrase stands, with what is around it, as one line: `…`
    /// stands where it was cut. Of a place longer than that both ends are shown.
    pub fn excerpt(&self, parts: &[&str]) -> String {
        let Some((part, at)) = self.0.first().and_then(|w| parts.iter().find_map(|p| Some((*p, w.find(p)?)))) else { return String::new() };
        let (before, place, after) = (&part[..at.start()], at.as_str(), &part[at.end()..]);
        // Room for a cut on each side, and one within.
        const HALF: usize = (LINE - 3) / 2;
        let place = if place.chars().nth(2 * HALF).is_some() { format!("{}…{}", first(place, HALF), last(place, HALF)) } else { place.to_string() };
        let room = LINE - 2 - place.chars().count();
        let old = last(before, room / 2).chars().count();
        let new = first(after, room - old);
        let old = last(before, room - new.chars().count());
        let cut = |whole: &str, shown: &str| if shown.len() < whole.len() { "…" } else { "" };
        let line = format!("{}{old}{place}{new}{}", cut(before, old), cut(after, new));
        line.replace("\r\n", "\n").chars().map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect()
    }
}

/// The first `n` characters of `s`.
fn first(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(end, _)| &s[..end])
}

/// The last `n` characters of `s`.
fn last(s: &str, n: usize) -> &str {
    match n.checked_sub(1) {
        Some(n) => s.char_indices().rev().nth(n).map_or(s, |(start, _)| &s[start..]),
        None => "",
    }
}

/// A character of full width as the one of half width it is the same as.
fn narrow(c: char) -> char {
    match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).expect("a character of ASCII"),
        _ => c,
    }
}

/// The pattern of a phrase (chat.md 10). Between two characters of which one is Chinese, Japanese or
/// Korean: blanks, marks and one line end, or nothing. Between two others: marks, and where the
/// phrase has a space a blank or the line end at least.
fn pattern(phrase: &str) -> String {
    let wide = |c: char| c >= '\u{2E80}';
    let end = format!(r"\r?\n{GAP}(?:>{GAP})*");
    let mut out = String::from("(?i)");
    let (mut before, mut space) = (None, false);
    for c in phrase.trim().chars().map(narrow) {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        match before {
            Some(b) if wide(b) || wide(c) => out += &format!("{GAP}(?:{end})?"),
            Some(_) if space => out += &format!(r"{MARKS}(?:[\t\p{{Zs}}]{GAP}(?:{end})?|{end})"),
            Some(_) => out += MARKS,
            None => {}
        }
        let asked = escape(c.encode_utf8(&mut [0; 4]));
        out += &if c.is_ascii_graphic() { format!("(?:{asked}|{})", char::from_u32(c as u32 + 0xFEE0).expect("the same of full width")) } else { asked };
        (before, space) = (Some(c), false);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(phrases: &[&str]) -> Words {
        Words::of(&phrases.iter().map(|p| p.to_string()).collect::<Vec<_>>()).expect("phrases to search by")
    }

    /// chat.md 10's table: as asked, and the text it stands in, or does not.
    #[test]
    fn a_phrase_is_found_as_it_reads_and_not_as_it_is_marked_up() {
        for (asked, text) in [
            ("备份", "以后每天备份一次"),
            ("备份", "先做**备**份"),
            ("备份", "这里要备\n份一下"),
            ("备份", "备\r\n份"),
            ("备份", "备\u{a0}\u{3000}份"),
            ("不要备份", "我**不要**备份，别再提"),
            ("不要备份", "我不要\n> 备份"),
            ("不要备份", "- **不要**\n  备份"),
            ("不要\t备份", "不要　备份"),
            ("份", "保留七份"),
            ("备份计划", "看看备份计划"),
            ("ui", "改一下UI的颜色"),
            ("UI", "改一下ｕｉ的颜色"),
            ("ＰＲ", "开 pr 之前"),
            ("Backup Plan", "the backup\nplan is"),
            ("backup plan", "backup\r\nplan"),
            ("backup plan", "the **backup** plan"),
            ("backup plan", "> the `backup`\n> > plan"),
            ("备份", "备 ** 份"),
            ("备份", "备 **\n> 份"),
            ("备份", "备\n> ** 份"),
            ("a b", "a ** b"),
            ("a b", "a ** \n> _b"),
            ("store/chat.rs", "see `store/chat.rs`:12"),
            ("i14", "在i14里"),
            ("用manager", "先用 manager 说"),
            ("用 manager", "先用manager说"),
            ("100%", "做到 100%"),
            ("a.*b", "the pattern a.*b"),
            ("备\u{200b}份", "备份"),
        ] {
            assert!(words(&[asked]).stand_in(&[text]), "{asked:?} in {text:?}");
        }
        for (asked, text) in [
            ("备份", "备齐两份"),
            ("备份", "備份"),
            ("备份", "备\r\r份"),
            ("备份", "备\u{2029}份"),
            ("is it", "i sit"),
            ("backupplan", "backup plan"),
            ("不合并", "| 不 | 合并 |"),
            ("不要备份", "不要\n\n备份"),
            ("不要备份", "不要「备份」"),
            ("backup plan", "the backup\n\nplan"),
            ("backup plan", "the backup\n>\n> plan"),
            ("备份", "备 **\n ** \n份"),
            ("a b", "a**b"),
            ("a.*b", "a and b"),
        ] {
            assert!(!words(&[asked]).stand_in(&[text]), "{asked:?} in {text:?}");
        }
    }

    /// Every phrase stands in one of the parts, whichever; none reaches from one into the next.
    #[test]
    fn all_phrases_stand_in_the_same_parts_and_none_across_two() {
        let parts = ["How many backups", "备份放在哪里", "云端"];
        assert!(words(&["云端", "backups"]).stand_in(&parts));
        assert!(!words(&["云端", "本地"]).stand_in(&parts));
        assert!(!words(&["哪里云端"]).stand_in(&parts));
        assert_eq!(words(&["云端", "backups"]).excerpt(&parts), "云端", "where the first phrase stands");
    }

    #[test]
    fn one_to_five_phrases_of_at_most_a_hundred_characters_that_show_something() {
        let of = |phrases: &[&str]| Words::of(&phrases.iter().map(|p| p.to_string()).collect::<Vec<_>>()).is_some();
        let (longest, longer) = ("备".repeat(100), "a".repeat(101));
        assert!(of(&[longest.as_str(); 5]), "the most there may be makes its patterns");
        assert!(words(&[&longest]).stand_in(&[&format!("x{longest}")]));
        for bad in [&[][..], &["a"; 6], &[longer.as_str()], &[""], &["a", " \n"], &["\u{200b}"]] {
            assert!(!of(bad), "{bad:?}");
        }
    }

    #[test]
    fn an_excerpt_is_one_line_of_at_most_120_characters_around_the_phrase() {
        let of = |text: &str| words(&["备份"]).excerpt(&[text]);
        assert_eq!(of("先做\n备份\r\n再说\u{2028}好"), "先做 备份 再说 好");
        assert_eq!(of(&format!("备份{}", "后".repeat(400))), format!("备份{}…", "后".repeat(116)));
        assert_eq!(of(&format!("{}备份", "前".repeat(400))), format!("…{}备份", "前".repeat(116)));
        let both = of(&format!("{}备份{}", "前".repeat(400), "后".repeat(400)));
        assert_eq!(both, format!("…{}备份{}…", "前".repeat(58), "后".repeat(58)));
        assert_eq!(both.chars().count(), 120);
    }

    /// A place longer than the line, which only a long row of blanks or marks makes.
    #[test]
    fn both_ends_are_shown_of_a_place_longer_than_the_line() {
        let of = |text: &str| words(&["备份"]).excerpt(&[text]);
        assert_eq!(of(&format!("备{}份", " ".repeat(600_000))), format!("备{0}…{0}份", " ".repeat(57)));
        let line = of(&format!("前面备{}份后面", "*".repeat(600_000)));
        assert_eq!(line, format!("…备{0}…{0}份后…", "*".repeat(57)));
        assert_eq!(line.chars().count(), 120);
    }
}
