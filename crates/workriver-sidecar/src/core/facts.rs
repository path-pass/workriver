//! What the core does with each fact an adapter reads (sidecar.md 4.4, 4.5, 5.2 to 5.5, 8.2),
//! in workriver's terms: no harness is known here.
//!
//! A request and the answer written to it are two records, each moved only by the adapter's
//! word that names it by the adapter's number (14.1.3, rule E): `Resolved` of the request;
//! `Proved`, `AnswerRefused` and `Unproved` of the answer; and the harness's death or a
//! close. The end of a turn names neither, and the core infers nothing from it.

use serde_json::{Value, json};

use super::{Core, Harness, Open};
use crate::adapter::{Asked, Fact, HarnessEnd};
use crate::protocol::{Doubt, Done, How, Live, QuotaMark, Settled, Then};

/// What the answer's table is told (14.1.3).
#[derive(Clone, Copy, Debug)]
enum Word {
    Proved,
    AnswerRefused,
    Unproved,
}

impl Core {
    pub(super) fn fact(&mut self, f: Fact) {
        match f {
            Fact::Up { session, model, version, guide } => self.up(session, model, version, guide),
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
            Fact::Echo { action, turn } => self.echo(&action, &turn),
            Fact::ModelOutput { turn } => self.model_output(&turn),
            Fact::Refused { action, error } => {
                if let Some(i) = self.prompts_out.iter().position(|p| *p == action) {
                    // An error reply to the write: the harness refused it outright (15.3), the
                    // error as a notice event (5.2).
                    self.prompts_out.remove(i);
                    self.row("notice", json!({"text": error, "level": "error"}));
                    self.outcome(&action, How::Refused);
                    self.settled_something();
                } else {
                    self.log(format!("a refusal of {action}, which is not a prompt written and waiting for its echo"));
                }
            }
            // Either reply is the same: it proves the write (5.2).
            Fact::Interrupted { turn } | Fact::NothingToInterrupt { turn } => self.interrupt_reply(&turn),
            Fact::Request(asked) => self.request(*asked),
            Fact::Resolved { instance } => self.resolved(instance),
            Fact::Proved { instance } => self.word(instance, Word::Proved),
            Fact::AnswerRefused { instance } => self.word(instance, Word::AnswerRefused),
            Fact::Unproved { instance } => self.word(instance, Word::Unproved),
            Fact::Output(e) => self.batch(&e.kind, e.body),
            Fact::Quota { until } => {
                // `quota`, then the turn's end (8.2).
                let seq = self.row("quota", json!({"until": until}));
                self.quota = Some(QuotaMark { seq, until });
            }
            Fact::QuotaBack => {
                if self.quota.take().is_some() {
                    // The daemon saw the quota used up: the state is said again even if it
                    // is the one the sidecar last wrote (8.2).
                    if !self.under_way() {
                        self.state = None;
                    }
                    self.update_state();
                }
            }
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
        let (pid, start, pgid, sid, boot) = self.spawned.clone().unwrap_or_default();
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
        // The first `state` after "up" carries the three (X11).
        self.state = Some(Live::Idle);
        self.row("state", json!({"state": Live::Idle, "session": session, "runs_model": model, "runs_version": version}));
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

    /// The end of a harness turn. It names no request and no answer (rule E).
    fn turn_ended(&mut self, h: &str, how: HarnessEnd, usage: Option<Value>, diff: Option<Value>) {
        if self.running.as_deref() == Some(h) {
            self.running = None;
        }
        let Some(span_turn) = self.harness_turns.get(h).copied() else {
            return self.log(format!("the end of a harness turn never seen: {h}"));
        };
        if let Some(span) = self.span.as_mut().filter(|s| s.turn == span_turn) {
            // Only the end of the span's latest harness turn says how the span's last turn
            // ended; an earlier one's end, said again, does not.
            if span.latest.as_deref().is_none_or(|l| l == h) {
                span.ended = Some(super::Ended { turn: h.to_owned(), how, usage, diff });
            }
            // Output after the harness turn's end is not that turn's: an echo of it waits no
            // more.
            span.awaiting.retain(|(_, t)| t != h);
            // A stop written for this span is settled by the end of the harness turn its
            // interrupt named (4.4), never by another turn's of the same span. Its interrupt
            // was written, whatever ended the turn: the span's end says whether the stop
            // ended it (`stopped_by`, decision 120).
            if span.interrupt_turn.as_deref().is_none_or(|t| t == h) {
                let span = span.clone();
                self.interrupt_written(&span);
            }
        }
        self.settled_something();
    }

    fn echo(&mut self, action: &str, h: &str) {
        let Some(a) = self.actions.get(action).filter(|a| a.kind == "prompt").cloned() else {
            return self.log(format!("an echo of {action}, which this sidecar did not write"));
        };
        let current = self.prompts_out.iter().position(|p| p == action);
        let doubt = matches!(self.outcome_of(action), Some(How::InDoubt(_)));
        if current.is_none() && !doubt {
            // Already confirmed, or never written: nothing to do.
            if a.state != crate::file::Step::Done {
                self.log(format!("an echo of {action} in state {:?}", a.state));
            }
            return;
        }
        if let Some(i) = current {
            self.prompts_out.remove(i);
        }
        // A prompt that carried the guide, confirmed: the session holds it from now on.
        if let Some(i) = self.guided.iter().position(|p| p == action) {
            self.guided.remove(i);
            self.guide = self.launch.guide.as_ref().map(|g| g.hash.clone());
        }
        // The turn it names: a span already ended, the open span, or one it opens (4.5).
        let span_turn = match self.harness_turns.get(h).copied() {
            Some(t) => t,
            None => {
                self.harness_turn(h);
                self.span.as_ref().expect("span").turn
            }
        };
        self.outcome(action, How::Done(Done::Prompted { turn: span_turn }));
        // The model's first output of this harness turn after the echo is its `used`, while
        // the span runs; an ended span holds nothing, and its end was reported once.
        if let Some(span) = self.span.as_mut().filter(|s| s.turn == span_turn) {
            span.awaiting.push((action.to_owned(), h.to_owned()));
        }
        self.settled_something();
    }

    fn interrupt_reply(&mut self, h: &str) {
        // A reply settles only the interrupt written for that harness turn, in the open span:
        // a late reply to an older one changes nothing (5.2).
        let Some(span) = self.span.clone().filter(|s| s.interrupt.is_some() && s.interrupt_turn.as_deref() == Some(h)) else {
            return self.log(format!("a reply to an interrupt of {h}, which is not the open span's"));
        };
        // Either reply proves the write, and only that, of the stop or of a prompt: the span's
        // end says whether it ended the turn (decision 120), and a prompt of the span that is
        // still unconfirmed stays so (decision 137; 5.2).
        self.interrupt_written(&span);
        self.settled_something();
    }

    /// The model began an item of output in harness turn `h`: each prompt echoed in it and
    /// without its `used` gets it, once (decision 107), in the transaction of the output.
    fn model_output(&mut self, h: &str) {
        let Some(span) = self.span.as_mut() else { return };
        let turn = span.turn;
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut span.awaiting).into_iter().partition(|(_, t)| t == h);
        span.awaiting = later;
        for (action, _) in now {
            let saved = self.turn;
            self.turn = turn;
            self.row("used", json!({"action": action, "turn": turn}));
            self.turn = saved;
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
            "kind": asked.kind, "item": asked.item, "summary": asked.summary, "why": asked.why,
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
        if self.closing.is_some() {
            // A request that comes while the close is under way is recorded and is gone at
            // once: nothing will answer it, and nothing is written to the harness (6.1).
            self.row("settled", json!({"request": seq, "how": Settled::Gone}));
            return;
        }
        let row = self.tx.rows.last().expect("the request's row").clone();
        let pending = super::pending_of(&row).expect("a request row reads back");
        self.open.insert(seq, Open { instance: asked.instance, harness_id: asked.id, kind: asked.kind, options: asked.options, pending, answer: None, holds: asked.holds, expires });
        // The timer wakes the core at the instant: it counts from this input's time.
        if let (Some(d), Some(_)) = (limit, expires) {
            self.effects.push(super::Effect::SetTimer(super::Timer::Request(seq), d));
        }
        self.update_state();
        if asked.holds && self.refused == Some(Then::AfterTurn) {
            // A request the harness waits on opens while it waits to close after the turn: it
            // closes at once (3.2).
            self.close(None);
        }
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

    /// The request's table (14.1.3): `Resolved` settles a request with no answer written; one
    /// with an answer written is not settled here, and the harness waits on it no more: how
    /// it ended is what becomes of its answer. A number no open request has: nothing.
    fn resolved(&mut self, instance: u64) {
        let Some(seq) = self.open_by(instance) else {
            return self.log(format!("resolved: no open request is number {instance}"));
        };
        let o = self.open.get_mut(&seq).expect("open");
        if o.answer.is_some() {
            o.holds = false;
        } else {
            self.settle(seq, Settled::Withdrawn);
        }
        self.settled_something();
    }

    /// The answer's table (14.1.3): a word about the answer written to request `instance`.
    /// A word that gives the answer an outcome settles its open request in the same step; of
    /// an answer "in doubt" whose request was settled, only `Proved` moves anything (`done`,
    /// as a late confirmation), and nothing of the request. Anything else is logged.
    fn word(&mut self, instance: u64, word: Word) {
        if let Some(seq) = self.open_by(instance) {
            let Some(a) = self.open[&seq].answer.clone() else {
                return self.log(format!("{word:?} of request number {instance}, to which no answer was written"));
            };
            match word {
                Word::Proved => {
                    self.outcome(&a, How::Done(Done::Answered));
                    self.settle(seq, Settled::Answered);
                }
                Word::AnswerRefused => {
                    self.outcome(&a, How::Refused);
                    self.settle(seq, Settled::Withdrawn);
                }
                Word::Unproved => {
                    self.outcome(&a, How::InDoubt(Doubt::NoEcho));
                    self.settle(seq, Settled::Withdrawn);
                    self.doubted.insert(instance, (seq, a));
                }
            }
            return self.settled_something();
        }
        match (word, self.doubted.get(&instance).cloned()) {
            (Word::Proved, Some((_, a))) => {
                self.doubted.remove(&instance);
                self.outcome(&a, How::Done(Done::Answered));
                self.settled_something();
            }
            // "In doubt" has no way to "known not true" (delivery.md B3): a late refusal is
            // logged and moves nothing.
            (Word::AnswerRefused, Some((_, a))) => self.log(format!("AnswerRefused of request number {instance}, whose answer {a} is in doubt: logged, nothing moves")),
            // Nor back to itself.
            (Word::Unproved, Some(_)) => {}
            (_, None) => self.log(format!("{word:?} of request number {instance}, which has no answer written and without its outcome")),
        }
    }

    fn settle(&mut self, seq: u64, how: Settled) {
        if self.open.remove(&seq).is_some() {
            self.row("settled", json!({"request": seq, "how": how}));
        }
    }
}
