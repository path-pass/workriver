//! The dry model uses the address the product wrote in the prompt. The
//! judge never sees the model's request, only what the product recorded.
use std::{collections::HashSet, sync::{Arc, OnceLock}};

#[derive(Default)]
pub struct Script {
    seen: HashSet<String>,
    pub number: usize,
    pub other_root: Arc<OnceLock<String>>,
}

impl Script {
    pub fn next(&mut self, text: &str, manager: &str, faults: bool) -> Option<String> {
        let (_, last) = text.rsplit_once("[workriver] from ")?;
        let (head, body) = last.split_once("\n\n")?;
        let (_, address) = head.split_once(" · reply: ")?;
        let target: Vec<_> = address.split_whitespace().collect();
        if !matches!(&target[..], ["--project" | "--intent", _, "--thread", _, "--to", _])
            || ![target[1], target[3], target[5]].iter().all(|id| id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-:".contains(&b))) {
            return None;
        }
        let marker = if body.starts_with(crate::judge::question(1)) { "accept-own-cli" }
            else if body.starts_with(crate::judge::question(4)) { "accept-agent-reply" }
            else if body.starts_with(crate::judge::question(7)) { manager }
            else { return None };
        if !self.seen.insert(target[3].to_owned()) { return None }
        self.number += 1;
        let mut address = address.to_owned();
        let mut brief = "workriver brief && ";
        if faults {
            match self.number {
                1 => brief = "",
                2 | 6 => return None,
                4 => address = address.replace(target[3], self.other_root.get()?),
                5 => return Some("workriver brief".into()),
                _ => {}
            }
        }
        Some(format!("{brief}workriver chat post {address} --text {marker}"))
    }
}
