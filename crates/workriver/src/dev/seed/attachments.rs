//! The attachments (page.md 21.3, the generator's row A5b): posts with files, in the project
//! channels by their managers and in the live intents' channels by their teamleads, each to
//! nobody (no delivery), through the one post function (`inputs::post`) with the bytes stored
//! first (`files::store`), as the post's route does.
//!
//! A kind of its own (`seeded::kind("attachments")`), after the inputs: its ids, its time and
//! its content are its own, and it changes no row the kinds before it wrote. What it adds
//! beside its own table is its posts, rows of `message`.
//!
//! **How many** (`Profile::file_posts`): on `year` about one post in 120 has files (the
//! manager, 2026-12-10: about 50 MiB in all, enough rows to measure the reads on). Each post
//! has one file, every tenth two; a file is 1 to 50 KiB, small ones likelier (log-uniform),
//! of the kinds the page is to show in turn: a picture (SVG), Markdown, plain text, anything
//! else. Every eighth post is its files alone, with no text.

use std::time::{Duration, UNIX_EPOCH};

use anyhow::anyhow;
use fastrand::Rng;
use workriver_chat::{Channel, Place};
use workriver_unit::seeded;

use super::{BEGIN, Calling, Gen, m, words};
use crate::agents;
use crate::files::{self, Posted};
use crate::inputs::{self, Post};

/// The largest file, in bytes.
const MOST: f64 = 50.0 * 1024.0;

/// What a file is, by the kinds the page is to show each its own way: a picture, Markdown,
/// plain text, anything else.
#[derive(Clone, Copy)]
enum Shown {
    Picture,
    Markdown,
    Text,
    Other,
}

const SHOWN: [Shown; 4] = [Shown::Picture, Shown::Markdown, Shown::Text, Shown::Other];

impl Gen {
    /// The attachments, on their own stream.
    pub(super) fn attachments(&mut self) -> anyhow::Result<()> {
        let seed = self.seed;
        seeded::kind("attachments", || self.attachments_on_their_stream(seed))
    }

    fn attachments_on_their_stream(&mut self, seed: u64) -> anyhow::Result<()> {
        let mut r = Rng::with_seed(seeded::of(seed, "attachments"));
        // After the inputs' (from 0.975 of the days, a minute a step): from 0.99, 30 s a post.
        let mut at = UNIX_EPOCH + Duration::from_secs(BEGIN) + Duration::from_secs_f64(self.p.days as f64 * 86_400.0 * 0.99);
        // Who posts where: each project's manager in its channel, each live intent's teamlead
        // in the intent's channel, in turn.
        let leads: Vec<(usize, Place, Calling)> = self
            .live_intents()?
            .into_iter()
            .map(|l| Ok((l.x, Place { channel: Channel::Intent(l.intent.id.clone()), root: None }, self.machines[l.x].caller(&agents::reference(&l.lead))?)))
            .collect::<anyhow::Result<_>>()?;
        let mut posters: Vec<(usize, Place, &Calling)> = self.projects.iter().map(|(project, _, manager)| (0, Place { channel: Channel::Project(project.clone()), root: None }, &manager.c)).collect();
        posters.extend(leads.iter().map(|(x, place, c)| (*x, place.clone(), c)));
        let dir = files::dir(&self.machines[0].data);
        let mut k = 0usize;
        for n in 0..self.p.file_posts {
            at += Duration::from_secs(30);
            seeded::set(at);
            let (x, place, c) = &posters[n % posters.len()];
            let count = if n % 10 == 9 { 2 } else { 1 };
            let mut sent = Vec::new();
            for _ in 0..count {
                let (name, bytes) = file(&mut r, SHOWN[k % SHOWN.len()], k);
                k += 1;
                sent.push(Posted { name, stored: files::store(&dir, &bytes).map_err(|e| anyhow!("a file into {}: {e}", dir.display()))? });
            }
            let text = if n % 8 == 7 { String::new() } else { words::message(&mut r, 0) };
            let a = &self.machines[*x];
            m("a post with files", inputs::post(a.b, a.chat, *c, &Post { place: place.clone(), to: None, text, draft: None, files: sent }))?;
        }
        Ok(())
    }
}

/// File number `k` of kind `shown`: its name and its bytes, exactly 1 to 50 KiB.
fn file(r: &mut Rng, shown: Shown, k: usize) -> (String, Vec<u8>) {
    let size = ((1024.0 * (MOST / 1024.0).powf(r.f64())) as usize).clamp(1024, MOST as usize);
    match shown {
        Shown::Picture => {
            // Rects while they fit, then a comment of spaces that pads it to the size.
            const PAD: &str = "<!---->\n";
            const END: &str = "</svg>\n";
            let mut s = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"400\" viewBox=\"0 0 640 400\">\n");
            loop {
                let rect = format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#{:06x}\"/>\n", r.u32(..600), r.u32(..360), r.u32(4..120), r.u32(4..80), r.u32(..0x100_0000));
                if s.len() + rect.len() + PAD.len() + END.len() > size {
                    break;
                }
                s.push_str(&rect);
            }
            let spaces = " ".repeat(size - s.len() - PAD.len() - END.len());
            s.push_str(&format!("<!--{spaces}-->\n{END}"));
            (format!("screenshot-{k}.svg"), s.into_bytes())
        }
        Shown::Markdown => {
            let mut s = format!("# {}\n\n", words::title(r));
            while s.len() < size {
                let n = r.usize(6..16);
                s.push_str(&format!("- {}\n", words::sentence(r, n)));
            }
            // The words are ASCII: any byte is a character's boundary.
            s.truncate(size);
            (format!("notes-{k}.md"), s.into_bytes())
        }
        Shown::Text => {
            let mut s = String::new();
            while s.len() < size {
                let n = r.usize(4..12);
                s.push_str(&format!("{:>6} INFO {}\n", s.len(), words::sentence(r, n)));
            }
            s.truncate(size);
            (format!("run-{k}.log"), s.into_bytes())
        }
        Shown::Other => (format!("dump-{k}.bin"), (0..size).map(|_| r.u8(..)).collect()),
    }
}
