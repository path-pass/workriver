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
//! else.

use std::time::{Duration, UNIX_EPOCH};

use anyhow::anyhow;
use fastrand::Rng;
use workriver_chat::{Channel, Place};
use workriver_unit::{Backend, seeded};

use super::{BEGIN, Calling, Gen, m, words};
use crate::agents;
use crate::files::{self, Owner, Posted};
use crate::inputs::{self, Post};
use crate::ids::{FindingId, IntentId, LineId, TaskId};
use crate::work::{self, FindingState, Kind, NewTask, TaskState, Verdict};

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

    /// The files of records, on their own stream, after the failed checks: in each live intent,
    /// a picture and a log on the check that failed, a text on the first delivery and a picture
    /// on the first finding. Given with rows the kinds before wrote, so as to add none.
    pub(super) fn record_files(&mut self) -> anyhow::Result<()> {
        let mut r = Rng::with_seed(seeded::of(self.seed, "record files"));
        let dir = files::dir(&self.machines[0].data);
        seeded::kind("record files", || {
            seeded::set(UNIX_EPOCH + Duration::from_secs(BEGIN) + Duration::from_secs_f64(self.p.days as f64 * 86_400.0 * 0.996));
            let mut k = 0;
            for l in self.live_intents()? {
                let mx = &self.machines[l.x];
                let tl = mx.caller(&agents::reference(&l.lead))?;
                let tasks = mx.b.read(|v| m("tasks", work::tasks(mx.b, v, &tl, &l.intent.id)))?;
                let mut given: Vec<(Owner, &[Shown])> = Vec::new();
                for t in &tasks {
                    let t = mx.b.read(|v| m("a task", work::show_task(mx.b, v, mx.others, &tl, &t.task.id)))?;
                    if let Some(e) = t.evidence.iter().find(|e| e.outcome == Some(work::Outcome::Failed)) {
                        given.push((Owner::Evidence(e.id.clone()), &[Shown::Picture, Shown::Text]));
                        given.extend(t.task.delivery.clone().map(|d| (Owner::Message(d), &[Shown::Markdown][..])));
                    }
                    if let Some(f) = t.findings.first().filter(|_| !given.iter().any(|(o, _)| matches!(o, Owner::Finding(_)))) {
                        given.push((Owner::Finding(f.id.clone()), &[Shown::Picture]));
                    }
                }
                for (owner, shown) in given {
                    let mut sent = Vec::new();
                    for s in shown {
                        let (name, bytes) = file(&mut r, *s, k);
                        k += 1;
                        sent.push(Posted { name, stored: files::store(&dir, &bytes).map_err(|e| anyhow!("a file into {}: {e}", dir.display()))? });
                    }
                    mx.b.write(|u| files::attach(mx.b, u, &owner, &sent)).map_err(|e| anyhow!("the files of a record: {e}"))?;
                }
            }
            Ok(())
        })
    }

    /// What is added to findings, on its own stream, after the files of records: in each live
    /// intent, to the first finding decided, a line of its reviewer's and a picture of the teamlead's.
    pub(super) fn additions(&mut self) -> anyhow::Result<()> {
        let mut r = Rng::with_seed(seeded::of(self.seed, "additions"));
        let dir = files::dir(&self.machines[0].data);
        seeded::kind("additions", || {
            seeded::set(UNIX_EPOCH + Duration::from_secs(BEGIN) + Duration::from_secs_f64(self.p.days as f64 * 86_400.0 * 0.997));
            for (k, l) in self.live_intents()?.into_iter().enumerate() {
                let mx = &self.machines[l.x];
                let tl = mx.caller(&agents::reference(&l.lead))?;
                let mut decided = None;
                for t in mx.b.read(|v| m("tasks", work::tasks(mx.b, v, &tl, &l.intent.id)))? {
                    let t = mx.b.read(|v| m("a task", work::show_task(mx.b, v, mx.others, &tl, &t.task.id)))?;
                    decided = t.findings.into_iter().find(|f| f.state.leads_to_work()).zip(t.task.agent);
                    if decided.is_some() {
                        break;
                    }
                }
                let Some((f, by)) = decided else { continue };
                let reviewer = mx.b.read(|v| agents::agent(mx.b, v, &by))?.ok_or_else(|| anyhow!("the reviewer {by} is not here"))?;
                let on = work::NoteOn::Finding(&f.id);
                m("an addition", mx.work().add_note_with(&mx.caller(&agents::reference(&reviewer))?, &on, &words::sentence(&mut r, 14), &[]))?;
                let (name, bytes) = file(&mut r, Shown::Picture, k);
                let sent = [Posted { name, stored: files::store(&dir, &bytes).map_err(|e| anyhow!("a file into {}: {e}", dir.display()))? }];
                m("an addition", mx.work().add_note_with(&tl, &on, &words::sentence(&mut r, 14), &sent))?;
            }
            Ok(())
        })
    }

    /// What was given up and what the user added, on its own stream, after the additions: in the
    /// last live intent with a finding and a task at work, two tasks made, one dropped by the
    /// teamlead and one by the user, and a line of the user's on that task and on that finding.
    pub(super) fn drops(&mut self) -> anyhow::Result<()> {
        seeded::kind("drops", || {
            let mut at = UNIX_EPOCH + Duration::from_secs(BEGIN) + Duration::from_secs_f64(self.p.days as f64 * 86_400.0 * 0.998);
            let mut tick = || {
                at += Duration::from_secs(60);
                seeded::set(at);
            };
            tick();
            for l in self.live_intents()?.into_iter().rev() {
                let mx = &self.machines[l.x];
                let tl = mx.caller(&agents::reference(&l.lead))?;
                let tasks = mx.b.read(|v| m("tasks", work::tasks(mx.b, v, &tl, &l.intent.id)))?;
                let findings = mx.b.read(|v| m("findings", work::findings_in(mx.b, v, std::slice::from_ref(&l.intent.id), &[FindingState::Accepted, FindingState::Rejected])))?;
                let (Some(t), Some(f)) = (tasks.iter().find(|t| t.task.state == TaskState::Doing), findings.first()) else { continue };
                let new = |title: &str, text: &str| NewTask { kind: Kind::Implement, subkind: None, title: title.into(), text: text.into(), line: Some(l.line.clone()), blind: false, after: Vec::new(), reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: None };
                let one = m("task add", mx.work().add_task(&tl, &l.intent.id, &new("Cache the parsed settings", "Read the settings once and keep them.")))?;
                let two = m("task add", mx.work().add_task(&tl, &l.intent.id, &new("Export the list as CSV", "A button that saves the list as CSV.")))?;
                tick();
                m("a drop", mx.work().drop_task(&tl, &one, "Measured: reading them takes under a millisecond."))?;
                tick();
                m("the user's drop", mx.work().drop_task(&self.user, &two, "Nobody asked for the export any more."))?;
                tick();
                m("the user's addition", mx.work().add_note(&self.user, &t.task.id, "Keep the old name working for one release."))?;
                tick();
                m("the user's addition", mx.work().add_note_with(&self.user, &work::NoteOn::Finding(&f.id), "It happened to me with an empty list too.", &[]))?;
                return Ok(());
            }
            Ok(())
        })
    }

    /// Questions with options, on their own stream, after the drops: in the first live intent
    /// whose gate waits for the user, one answered with an option and its note, and one waiting.
    pub(super) fn questions(&mut self) -> anyhow::Result<()> {
        seeded::kind("questions", || {
            let mut at = UNIX_EPOCH + Duration::from_secs(BEGIN) + Duration::from_secs_f64(self.p.days as f64 * 86_400.0 * 0.9985);
            for l in self.live_intents()? {
                let mx = &self.machines[l.x];
                let tl = mx.caller(&agents::reference(&l.lead))?;
                if !mx.b.read(|v| m("tasks", work::tasks(mx.b, v, &tl, &l.intent.id)))?.iter().any(|t| t.task.state == TaskState::Waiting) {
                    continue;
                }
                let ask = |title: &str, text: &str, options: [(&str, &str); 3]| -> anyhow::Result<TaskId> {
                    let options = options.map(|(id, label)| work::GateOption { id: id.into(), label: label.into(), needs_note: id == "hold" }).into();
                    let new = NewTask { kind: Kind::Gate, subkind: Some("decide".into()), title: title.into(), text: text.into(), line: Some(l.line.clone()), blind: false, after: Vec::new(), reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options, blocks: None, commit: None };
                    let gate = m("gate add", mx.work().add_task(&tl, &l.intent.id, &new))?;
                    super::ran("gate waits", mx.work().make_gates_wait(&mx.me))?;
                    Ok(gate)
                };
                seeded::set(at);
                let first = ask("When does this go out?", "The change is reviewed and its checks passed.", [("now", "Now, with this build"), ("next", "With the next release"), ("hold", "Not yet")])?;
                at += Duration::from_secs(60);
                seeded::set(at);
                let pick = Verdict::Answered { option: "hold".into(), note: Some("Wait until the support team has read the notes.".into()) };
                m("gate answer", inputs::answer_gate(mx.b, &mx.work(), &self.user, &first, pick, Ok(&[])))?;
                at += Duration::from_secs(60);
                seeded::set(at);
                ask("Which export comes first?", "Both are asked for; one fits into this release.", [("csv", "CSV, for spreadsheets"), ("json", "JSON, for scripts"), ("hold", "Neither in this release")])?;
                return Ok(());
            }
            Ok(())
        })
    }

    /// The teamlead `tl` asks whether `commit` of `line` is to be merged, and the user says yes, now.
    pub(super) fn agree(&self, x: usize, tl: &Calling, intent: &IntentId, line: &LineId, commit: &str) -> anyhow::Result<()> {
        seeded::kind("merge gates", || {
            seeded::set(self.now);
            let mx = &self.machines[x];
            let new = NewTask { kind: Kind::Gate, subkind: Some("merge".into()), title: "Merge this change".into(), text: "What changes for you: the settings page saves as you type. Checked: the tests, and by hand in both themes. Could go wrong: a slow connection shows the old value for a moment. I recommend yes.".into(), line: Some(line.clone()), blind: false, after: Vec::new(), reviews: None, inputs: Vec::new(), revises: Vec::new(), causes: Vec::new(), options: Vec::new(), blocks: None, commit: Some(commit.into()) };
            let gate = m("merge gate add", mx.work().add_task(tl, intent, &new))?;
            super::ran("merge gate waits", mx.work().make_gates_wait(&mx.me))?;
            m("merge gate answer", inputs::answer_gate(mx.b, &mx.work(), &self.user, &gate, Verdict::Done(None), Ok(&[])))?;
            Ok(())
        })
    }

    /// The user has the first two findings put off in `intent` done together, now; the first of
    /// them is what the next task answers. None while there are fewer.
    pub(super) fn pick(&self, x: usize, intent: &IntentId) -> anyhow::Result<Option<Vec<FindingId>>> {
        seeded::kind("put off", || {
            seeded::set(self.now);
            let mx = &self.machines[x];
            let off = mx.b.read(|v| m("findings", work::findings_in(mx.b, v, std::slice::from_ref(intent), &[FindingState::Deferred])))?;
            let [one, two, ..] = &off[..] else { return Ok(None) };
            m("done together", mx.work().together(&self.user, &[one.id.clone(), two.id.clone()]))?;
            Ok(Some(vec![one.id.clone()]))
        })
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
            let text = words::message(&mut r, 0);
            let a = &self.machines[*x];
            m("a post with files", inputs::post(a.b, a.chat, *c, &Post { place: place.clone(), to: None, text, draft: None, files: sent, ask: None }))?;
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
