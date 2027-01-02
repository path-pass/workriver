//! What the core does with each fact an adapter reads (sidecar.md 4.4, 4.5, 5.2 to 5.5, 8.2),
//! in workriver's terms: no harness is known here.
//!
//! A request and the answer begun to it are two records (14.1.3, rule E): the request moves
//! by the adapter's word that names it by the adapter's number (`Resolved`), by its limit and
//! by the harness's death or a close; the answer by its write done (`Input::Written`) when no
//! reply is to come, by its request's `Resolved` when one is, by `AnswerRefused`, and by the
//! settling function. The end of a turn names neither, and the core infers nothing from it.

use base64::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Core, Harness, Open};
use crate::adapter::{Asked, Fact, HarnessEnd, UnusableOf};
use crate::file::{EntryResult, NotDone, PAGE_BYTES};
use crate::protocol::{Live, Settled};

/// A picture stays in its row's body while its base64 is no longer than this (4.1).
const PICTURE: usize = 4 * 1024;

/// Takes the `pictures` a tool returned out of the `body` of a row that keeps `raw` bytes of
/// frame (4.1): of each, `data` goes and the length and the SHA-256 of what it decodes to come,
/// and the body's `pictures` names its place, so none has to be told by its shape.
/// A `data` that is short or no base64 stays, and all of them where the row would still not fit
/// a page with its frame, as the reader counts it: no page would show the frame.
fn without_pictures(body: &mut Value, pictures: &[(usize, String)], raw: usize) {
    if pictures.is_empty() || raw > PAGE_BYTES {
        return;
    }
    let mut short = body.clone();
    let mut out = Vec::new();
    for (n, at) in pictures {
        let Some(picture) = short.pointer_mut(at).and_then(Value::as_object_mut) else { continue };
        let Some(bytes) = picture.get("data").and_then(Value::as_str).filter(|d| d.len() > PICTURE).and_then(|d| BASE64_STANDARD.decode(d).ok()) else { continue };
        picture.remove("data");
        picture.insert("bytes".into(), json!(bytes.len()));
        picture.insert("sha256".into(), json!(Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>()));
        out.push(n);
    }
    if out.is_empty() {
        return;
    }
    short["pictures"] = json!(out);
    if short.to_string().len() + raw <= PAGE_BYTES {
        *body = short;
    }
}

impl Core {
    pub(super) fn fact(&mut self, f: Fact) {
        match f {
            Fact::Log(text) => self.log(text),
            Fact::Up { session, model, version, guide } => self.up(session, model, version, guide),
            Fact::Model(model) => {
                if let Some(state) = self.state && self.model.as_ref() != Some(&model) {
                    self.model = Some(model);
                    self.row("state", json!({"state": state, "runs_model": self.model}));
                }
            }
            Fact::NoSession { reason } => {
                self.no_session = true;
                self.fact(Fact::Failed { reason });
            }
            Fact::Failed { reason } => {
                self.row("notice", json!({"text": reason, "level": "error"}));
                self.stop_reason.get_or_insert(reason);
                if matches!(self.harness, Harness::Starting | Harness::Up) {
                    self.harness = Harness::Ending;
                    self.effects.push(super::Effect::EndHarness { leave: Vec::new() });
                }
            }
            Fact::TurnStarted { turn } => {
                self.harness_turn(&turn);
                self.update_state();
            }
            Fact::TurnEnded { turn, how, usage, diff } => self.turn_ended(&turn, how, usage, diff),
            Fact::Reverted { turn } => {
                self.harness_turns.remove(&turn);
            }
            Fact::Accepted { entry, turn } => {
                self.message_named(&entry, &turn);
            }
            Fact::Echo { entry, turn } => {
                if let Some(m) = self.message_named(&entry, &turn) {
                    m.read = true;
                }
            }
            Fact::ModelOutput { turn } => self.model_output(&turn),
            Fact::Refused { entry, error } => {
                if self.message.as_ref().is_some_and(|m| m.id == entry) {
                    // An error reply to the write: the harness refused it outright (15.3), the
                    // error as a notice event (5.2).
                    self.row("notice", json!({"text": error, "level": "error"}));
                    self.end(&entry, EntryResult::NotDone(NotDone::Refused));
                    self.settled_something();
                } else {
                    self.log(format!("a refusal of {entry}, which is not the message begun"));
                }
            }
            Fact::Request(asked) => self.request(*asked),
            Fact::Resolved { instance } => self.resolved(instance),
            Fact::AnswerRefused { instance } => self.answer_refused(instance),
            Fact::Output(e) => {
                if e.kind == "delta" {
                    if self.join(&e) {
                        return;
                    }
                    self.delta_bytes = e.body.to_string().len();
                    self.delta_within = e.within;
                }
                self.batch(&e.kind, e.body);
                // Its own row, and only where that row took the line's frame (4.1, "one frame").
                if let Some(row) = self.batched.last_mut() && let Some(raw) = &row.raw {
                    without_pictures(&mut row.body, &e.pictures, raw.len());
                }
            }
            Fact::Unusable { reason, text, of } => self.unusable(reason, text, of),
            Fact::Usable => self.usable(),
            Fact::Background(b) => self.background = b,
            Fact::Notice { text, level, show } => {
                self.row("notice", json!({"text": text, "level": level, "show": show}));
            }
            Fact::Compacted => {
                self.row("compacted", json!({}));
            }
            // The line is a streamed delta: it keeps no frame (4.1, decision 99). The adapter
            // may hold its piece: the flush timer gives it out.
            Fact::Streamed => {
                self.raw = None;
                self.flush_soon();
            }
        }
    }

    fn up(&mut self, session: String, model: Option<String>, version: Option<String>, guide: Option<String>) {
        if self.harness != Harness::Starting {
            return self.log("the harness said it is up twice".into());
        }
        self.harness = Harness::Up;
        // The host gives the spawn before any line of the harness (2.3).
        let (pid, start, pgid, sid, boot) = self.spawned.clone().expect("the harness's spawn is observed before it is up");
        let resumed = self.launch.resume.as_deref() == Some(session.as_str());
        let mut body = json!({"harness": self.launch.harness, "version": version, "model": model, "session": session, "resumed": resumed, "pid": pid, "start": start, "pgid": pgid, "sid": sid});
        // Absent when it could not be read: then nothing this generation recorded ties anything.
        if let Some(boot) = boot {
            body["boot"] = json!(boot);
        }
        // The guide a new session was given; a resumed one holds what the file recorded of it.
        if let Some(g) = &guide {
            body["guide"] = json!(g);
        }
        self.guide = guide.or_else(|| if resumed { self.resumed_guide.clone() } else { None });
        self.row("launch", body);
        self.session = Some(session.clone());
        self.model = model.clone();
        self.version = version.clone();
        // The first `state` completes the launch even when the model is still unknown (X11).
        self.state = Some(Live::Idle);
        self.up_seq = Some(self.row("state", json!({"state": Live::Idle, "session": session, "runs_model": model, "runs_version": version})));
        self.commit();
    }

    /// The harness's turn `h` runs: in the open span, or in one that begins now.
    fn harness_turn(&mut self, h: &str) {
        if let Some(t) = self.harness_turns.get(h).copied()
            && self.span.as_ref().map(|s| s.turn) != Some(t)
        {
            // A word of a turn whose span already ended: nothing runs again.
            return;
        }
        if self.span.is_none() {
            self.begin_span();
        }
        let span = self.span.as_mut().expect("span");
        span.latest = Some(h.to_owned());
        let turn = span.turn;
        self.harness_turns.insert(h.to_owned(), turn);
        self.running = Some(h.to_owned());
    }

    /// The message begun, when it is in harness turn `h` (5.2).
    fn message_in(&self, h: &str) -> Option<super::Message> {
        self.message.clone().filter(|m| m.turn.as_deref() == Some(h))
    }

    /// The end of a harness turn. It names no request and no answer (rule E).
    fn turn_ended(&mut self, h: &str, how: HarnessEnd, usage: Option<Value>, diff: Option<Value>) {
        if self.running.as_deref() == Some(h) {
            self.running = None;
        }
        let Some(span_turn) = self.harness_turns.get(h).copied() else {
            return self.log(format!("the end of a harness turn never seen: {h:?}"));
        };
        let Some(span) = self.span.as_mut().filter(|s| s.turn == span_turn) else {
            return self.settled_something();
        };
        // Only the end of the span's latest harness turn says how the span's last turn ended;
        // an earlier one's end, said again, does not.
        if span.latest.as_deref().is_none_or(|l| l == h) {
            span.ended = Some(super::Ended { turn: h.to_owned(), how, usage, diff });
        }
        // The stops begun for this span are `effect` at the end of the harness turn its
        // interrupt named at the latest (4.5), never at another turn's of the same span.
        if span.interrupt.as_ref().is_some_and(|i| i.turn == h) {
            self.end_stops(span_turn);
        }
        // The turn the message is in ended and the model gave no output for it (4.4).
        if let Some(m) = self.message_in(h) {
            self.end(&m.id, EntryResult::NotDone(NotDone::NoOutput));
        }
        self.settled_something();
    }

    /// A frame of the message's own names the harness turn it is in, the first that names one,
    /// and ends nothing (4.4, 5.2). The message, when it is the one begun.
    fn message_named(&mut self, entry: &str, h: &str) -> Option<&mut super::Message> {
        if self.message.as_ref().is_none_or(|m| m.id != entry) {
            self.log(format!("a turn named for {entry:?}, which is not the message begun"));
            return None;
        }
        if !self.harness_turns.contains_key(h) {
            self.harness_turn(h);
        }
        let m = self.message.as_mut().expect("the message begun");
        m.turn.get_or_insert_with(|| h.to_owned());
        Some(m)
    }

    /// The model began an item of output in harness turn `h`: the message begun without a
    /// result in that turn takes effect (5.2, decision 180), in the transaction of the output,
    /// and a guide it carried is the session's from now on; the model's first output in a try
    /// ends the note (8.2). Output of another harness turn is no message's evidence, nor is
    /// what a running turn says before it echoes the message put into it (5.3).
    fn model_output(&mut self, h: &str) {
        let Some(m) = self.message_in(h).filter(|m| m.read) else { return };
        if m.guided {
            self.guide = self.launch.guide.as_ref().map(|g| g.hash.clone());
        }
        self.end(&m.id, EntryResult::Effect);
        self.usable();
        self.settled_something();
    }

    /// The note "the harness cannot be used now" (8.2): `unusable`, before the turn's end; the
    /// message begun without output whose write was answered so, or whose harness turn failed
    /// so, is to do again (the harness said it did not run it); the minute is set while the
    /// note stands. The same reason again while it stands is no news; another takes its place
    /// and is stated.
    fn unusable(&mut self, reason: String, text: Option<String>, of: UnusableOf) {
        if self.unusable.as_deref() != Some(reason.as_str()) {
            self.row("unusable", json!({"reason": reason, "text": text}));
        }
        self.unusable = Some(reason);
        let ours = match of {
            UnusableOf::Turn { turn } => self.message_in(&turn),
            UnusableOf::Write { entry } => self.message.clone().filter(|m| m.id == entry),
        };
        if let Some(m) = ours {
            self.put_back(&m.id);
        }
        self.set_minute();
        self.settled_something();
    }

    /// The note ends (8.2).
    fn usable(&mut self) {
        if self.unusable.take().is_some() {
            self.row("usable", json!({}));
            // The daemon saw the note: the state is said again even if it is the one the
            // sidecar last wrote (8.2).
            if !self.under_way() {
                self.state = None;
            }
            self.update_state();
        }
    }

    fn request(&mut self, asked: Asked) {
        // One that holds nothing opens no span and names no harness turn: its `turn` is the
        // span it came in, or the last one (4.5).
        if asked.holds {
            if let Some(h) = &asked.turn
                && self.running.as_deref() != Some(h.as_str())
                && !self.harness_turns.contains_key(h)
            {
                self.harness_turn(h);
            }
            if self.span.is_none() {
                // A request outside any span opens one (4.5; N0: an approval after `result`).
                self.begin_span();
            }
        }
        let options: Vec<Value> = asked.options.iter().map(|o| json!({"id": o.id, "label": o.label, "payload": o.payload})).collect();
        let mut body = json!({
            "kind": asked.kind, "item": asked.item, "summary": asked.summary, "cwd": asked.cwd, "why": asked.why,
            "why_kind": asked.why_kind, "source": asked.source,
            "options": if asked.form.is_some() { Value::Null } else { Value::Array(options) },
            "form": asked.form, "native": asked.native,
        });
        // The request's id in workriver is its event's `seq` (5.5, D7).
        body["request"] = json!(self.seq + 1);
        // A limit, of a request that holds nothing alone: the row's time plus the limit (4.5).
        // With no time to add it to, there is no instant and so no limit.
        let limit = asked.expires.filter(|_| !asked.holds);
        let mut expires = None;
        if let Some(d) = limit {
            match humantime::parse_rfc3339(&self.at) {
                Ok(at) => {
                    expires = Some(at + d);
                    body["expires"] = json!(humantime::format_rfc3339_millis(at + d).to_string());
                }
                Err(e) => self.log(format!("the time {} does not read ({e}): the request's expires is not written, and it has no limit", self.at)),
            }
        }
        let seq = self.row("request", body);
        if self.closing {
            // A request that comes while the close is under way is recorded and is gone at
            // once: nothing will answer it, and nothing is written to the harness (6.1).
            self.row("settled", json!({"request": seq, "how": Settled::Gone}));
            return;
        }
        let row = self.tx.rows.last().expect("the request's row").clone();
        let pending = super::pending_of(&row).expect("a request row reads back");
        self.open.insert(seq, Open { instance: asked.instance, harness_id: asked.id, options: asked.options, pending, answer: None, holds: asked.holds, expires });
        // The timer wakes the core at the instant: it counts from this input's time.
        if let (Some(d), Some(_)) = (limit, expires) {
            self.effects.push(super::Effect::SetTimer(super::Timer::Request(seq), d));
        }
        self.update_state();
    }

    /// The limits (4.5): the limit is the instant the request's row records, and each input
    /// is compared with it before it is handled. Every open request with no answer written
    /// whose instant is not after this input's time is settled `withdrawn`, and nothing is
    /// written to the harness. With an answer written, that answer's word settles it.
    pub(super) fn expire(&mut self) {
        let Ok(now) = humantime::parse_rfc3339(&self.at) else { return };
        let due: Vec<u64> = self.open.iter().filter(|(_, o)| o.answer.is_none() && o.expires.is_some_and(|e| e <= now)).map(|(s, _)| *s).collect();
        if due.is_empty() {
            return;
        }
        for seq in due {
            self.settle(seq, Settled::Withdrawn);
        }
        self.settled_something();
    }

    /// A request's timer: it only wakes the core, which compared this input's time with
    /// every limit first ([`Core::expire`]). One that came before its instant (the loop's
    /// clock and the time it gives are two) asks again for what is left; anything else:
    /// nothing.
    pub(super) fn limit(&mut self, seq: u64) {
        let Ok(now) = humantime::parse_rfc3339(&self.at) else { return };
        if let Some(left) = self.open.get(&seq).filter(|o| o.answer.is_none()).and_then(|o| o.expires).and_then(|e| e.duration_since(now).ok()) {
            self.effects.push(super::Effect::SetTimer(super::Timer::Request(seq), left));
        }
    }

    /// The open request the adapter numbered `instance`.
    fn open_by(&self, instance: u64) -> Option<u64> {
        self.open.iter().find(|(_, o)| o.instance == instance).map(|(s, _)| *s)
    }

    /// The request's table (14.1.3): `Resolved` settles the request; an answer begun to it
    /// takes effect in the same step and the request is `answered`, else it is `withdrawn`. A
    /// number no open request has: nothing.
    fn resolved(&mut self, instance: u64) {
        let Some(seq) = self.open_by(instance) else {
            return self.log(format!("resolved: no open request is number {instance}"));
        };
        match self.open[&seq].answer.clone() {
            Some(a) => {
                self.end_if_begun(&a.entry, EntryResult::Effect);
                self.settle(seq, Settled::Answered);
            }
            None => self.settle(seq, Settled::Withdrawn),
        }
        self.settled_something();
    }

    /// The harness refused the answer begun to request `instance` outright: the answer is
    /// `not_done`, `refused`, and its request `withdrawn`. Otherwise a log line.
    fn answer_refused(&mut self, instance: u64) {
        let Some((seq, a)) = self.open_by(instance).and_then(|seq| self.open[&seq].answer.clone().map(|a| (seq, a))) else {
            return self.log(format!("AnswerRefused of request number {instance}, which has no answer begun"));
        };
        self.end_if_begun(&a.entry, EntryResult::NotDone(NotDone::Refused));
        self.settle(seq, Settled::Withdrawn);
        self.settled_something();
    }

    pub(super) fn settle(&mut self, seq: u64, how: Settled) {
        if self.open.remove(&seq).is_some() {
            self.row("settled", json!({"request": seq, "how": how}));
        }
    }
}
