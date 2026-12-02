//! What the core does with each fact an adapter reads (sidecar.md 4.4, 4.5, 5.2 to 5.5, 8.2),
//! in workriver's terms: no harness is known here.
//!
//! **For N2.4 (its named first step, sidecar.md 5.5):** which evidence proves an answer is
//! the adapter's, by kind and option; the core should keep only `Proved`, `Resolved`,
//! `Withdrawn` and the harness's death. Until then the core still takes "`resolved`, then
//! the request's turn goes on" (an item of it, or its end `completed` or `failed`, after the
//! `resolved`) as proof, for every kind; a turn that ended before the `resolved` proves
//! nothing.

use serde_json::{Value, json};

use super::{Core, Harness, Open};
use crate::adapter::{Asked, Fact, HarnessEnd};
use crate::protocol::{Doubt, Done, How, Live, QuotaMark, Settled, Then};

impl Core {
    pub(super) fn fact(&mut self, f: Fact) {
        match f {
            Fact::Up { session, model, version } => self.up(session, model, version),
            Fact::Failed { reason } => {
                self.row("notice", json!({"text": reason, "level": "error"}));
                self.stop_reason.get_or_insert(reason);
                if matches!(self.harness, Harness::Starting | Harness::Up) {
                    self.harness = Harness::Ending;
                    self.effects.push(super::Effect::EndHarness);
                }
            }
            Fact::TurnStarted { turn } => {
                self.harness_turn(&turn);
                self.update_state();
            }
            Fact::TurnEnded { turn, how, usage } => self.turn_ended(&turn, how, usage),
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
            Fact::Interrupted { turn } => self.interrupt_reply(&turn, true),
            Fact::NothingToInterrupt { turn } => self.interrupt_reply(&turn, false),
            Fact::ItemStarted { turn } => {
                // The request's harness turn goes on: an answer written to a request that
                // was resolved is proven (5.5, the second row).
                let proven: Vec<u64> = self.open.iter().filter(|(_, o)| o.answer.is_some() && o.resolved && o.harness_turn.as_deref() == Some(turn.as_str())).map(|(s, _)| *s).collect();
                for seq in proven {
                    self.answered(seq);
                }
                self.settled_something();
            }
            Fact::Request(asked) => self.request(*asked),
            Fact::Proved { id } => {
                if let Some(seq) = self.open_by(&id).filter(|s| self.open[s].answer.is_some()) {
                    self.answered(seq);
                    self.settled_something();
                }
            }
            Fact::Resolved { id } => self.resolved(&id),
            Fact::Withdrawn { id } => {
                // The harness refused the answer outright (delivery.md 5.1); the request ended.
                if let Some(seq) = self.open_by(&id).filter(|s| self.open[s].answer.is_some()) {
                    if let Some(a) = self.open[&seq].answer.clone()
                        && self.outcome_of(&a).is_none()
                    {
                        self.outcome(&a, How::Refused);
                    }
                    self.settle(seq, Settled::Withdrawn);
                    self.settled_something();
                }
            }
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

    fn up(&mut self, session: String, model: Option<String>, version: Option<String>) {
        if self.harness != Harness::Starting {
            return self.log("the harness said it is up twice".into());
        }
        self.harness = Harness::Up;
        let (pid, start, pgid, sid) = self.spawned.unwrap_or_default();
        let resumed = self.launch.resume.as_deref() == Some(session.as_str());
        self.row("launch", json!({"harness": self.launch.harness, "version": version, "model": model, "session": session, "resumed": resumed, "pid": pid, "start": start, "pgid": pgid, "sid": sid}));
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

    fn turn_ended(&mut self, h: &str, how: HarnessEnd, usage: Option<Value>) {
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
                span.last = Some(how);
                span.usage = usage;
            }
            // A stop written for this span is settled by the end of the harness turn its
            // interrupt named (4.4), never by another turn's of the same span.
            // Its interrupt was written, whatever ended the turn: the span's end says whether
            // the stop ended it (`stopped_by`, decision 120).
            if span.interrupt_turn.as_deref().is_none_or(|t| t == h) {
                let waiting = std::mem::take(&mut span.waiting);
                for w in waiting {
                    if self.outcome_of(&w).is_none() {
                        self.outcome(&w, How::Done(Done::Interrupted { turn: span_turn }));
                    }
                }
            }
        }
        // Output after the turn's end is not that turn's: an echo of it waits no more.
        self.awaiting_use.retain(|(_, t, _)| t != h);
        // The answers written to requests of that harness turn (5.5): the turn going on after
        // `resolved` proves one; an interrupted end leaves it in doubt. An end before the
        // `resolved` proves nothing: the request stays open until its `resolved`.
        let of_turn: Vec<u64> = self.open.iter().filter(|(_, o)| o.answer.is_some() && o.harness_turn.as_deref() == Some(h)).map(|(s, _)| *s).collect();
        for seq in of_turn {
            match how {
                HarnessEnd::Interrupted => self.withdrawn(seq),
                HarnessEnd::Completed | HarnessEnd::Failed if self.open[&seq].resolved => self.answered(seq),
                HarnessEnd::Completed | HarnessEnd::Failed => {}
            }
        }
        self.settled_something();
    }

    fn echo(&mut self, action: &str, h: &str) {
        let Some(a) = self.actions.get(action).filter(|a| a.kind == "prompt" && a.generation == self.launch.generation).cloned() else {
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
        // The turn it names: a span already ended, the open span, or one it opens (4.5).
        let span_turn = match self.harness_turns.get(h).copied() {
            Some(t) => t,
            None => {
                self.harness_turn(h);
                self.span.as_ref().expect("span").turn
            }
        };
        self.outcome(action, How::Done(Done::Prompted { turn: span_turn }));
        // The model's first output of this harness turn after the echo is its `used`.
        self.awaiting_use.push((action.to_owned(), h.to_owned(), span_turn));
        match self.span.as_mut().filter(|s| s.turn == span_turn) {
            Some(span) => span.by_action = Some(action.to_owned()),
            None => {
                // Its end was already reported: report the same end with the confirmed
                // action, so the promoted delivery settles (4.5).
                if let Some(end) = self.ended.get(&span_turn).cloned() {
                    self.report_end(span_turn, &end, Some(action.to_owned()));
                }
            }
        }
        self.settled_something();
    }

    fn interrupt_reply(&mut self, h: &str, interrupted: bool) {
        // A reply settles only the interrupt written for that harness turn, in the open span:
        // a late reply to an older one changes nothing (5.2).
        let Some(span) = self.span.as_mut().filter(|s| s.interrupt.is_some() && s.interrupt_turn.as_deref() == Some(h)) else {
            return self.log(format!("a reply to an interrupt of {h}, which is not the open span's"));
        };
        let turn = span.turn;
        let waiting = std::mem::take(&mut span.waiting);
        // Either reply says the interrupt was written; the span's end says whether it ended
        // the turn (decision 120).
        for w in waiting {
            if self.outcome_of(&w).is_none() {
                self.outcome(&w, How::Done(Done::Interrupted { turn }));
            }
        }
        if !interrupted {
            // Nothing of the span's prompts was there to interrupt (4.4).
            self.no_echo();
        }
        self.settled_something();
    }

    /// The model began an item of output in harness turn `h`: each prompt echoed in it and
    /// without its `used` gets it, once (decision 107), in the transaction of the output.
    fn model_output(&mut self, h: &str) {
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.awaiting_use).into_iter().partition(|(_, t, _)| t == h);
        self.awaiting_use = later;
        for (action, _, turn) in now {
            let saved = self.turn;
            self.turn = turn;
            self.row("used", json!({"action": action, "turn": turn}));
            self.turn = saved;
        }
    }

    fn request(&mut self, asked: Asked) {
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
        let options: Vec<Value> = asked.options.iter().map(|o| json!({"id": o.id, "label": o.label, "payload": o.payload})).collect();
        let body = json!({
            "kind": asked.kind, "item": asked.item, "summary": asked.summary, "why": asked.why,
            "why_kind": asked.why_kind, "source": asked.source,
            "options": if asked.form.is_some() { Value::Null } else { Value::Array(options) },
            "form": asked.form, "native": asked.native,
        });
        let mut body = body;
        // The request's id in workriver is its event's `seq` (5.5, D7).
        body["request"] = json!(self.seq + 1);
        let seq = self.row("request", body);
        if self.closing.is_some() {
            // A request that comes while the close is under way is recorded and is gone at
            // once: nothing will answer it, and nothing is written to the harness (6.1).
            self.row("settled", json!({"request": seq, "how": Settled::Gone}));
            return;
        }
        let row = self.tx.rows.last().expect("the request's row").clone();
        let pending = super::pending_of(&row).expect("a request row reads back");
        self.open.insert(seq, Open { harness_id: asked.id, kind: asked.kind, harness_turn: asked.turn, options: asked.options, pending, answer: None, resolved: false });
        self.update_state();
        if self.refused == Some(Then::AfterTurn) {
            // A request opens while it waits to close after the turn: it closes at once (3.2).
            self.close(None);
        }
    }

    fn open_by(&self, id: &Value) -> Option<u64> {
        self.open.iter().find(|(_, o)| &o.harness_id == id).map(|(s, _)| *s)
    }

    fn resolved(&mut self, id: &Value) {
        let Some(seq) = self.open_by(id) else { return };
        let o = self.open.get_mut(&seq).expect("open");
        o.resolved = true;
        let (answer, h) = (o.answer.clone(), o.harness_turn.clone());
        match answer {
            // No answer written: the request ended (5.5).
            None => self.settle(seq, Settled::Withdrawn),
            // The turn may still go on and prove it.
            Some(_) if h.is_some() && self.running == h => {}
            // Resolved with no turn of it left to go on (it ended, or there was none):
            // nothing can prove the answer any more.
            Some(_) => self.withdrawn(seq),
        }
        self.settled_something();
    }

    fn answered(&mut self, seq: u64) {
        if let Some(a) = self.open.get(&seq).and_then(|o| o.answer.clone())
            && !matches!(self.outcome_of(&a), Some(How::Done(_)))
        {
            self.outcome(&a, How::Done(Done::Answered));
        }
        self.settle(seq, Settled::Answered);
    }

    fn withdrawn(&mut self, seq: u64) {
        if let Some(a) = self.open.get(&seq).and_then(|o| o.answer.clone())
            && self.outcome_of(&a).is_none()
        {
            self.outcome(&a, How::InDoubt(Doubt::NoEcho));
        }
        self.settle(seq, Settled::Withdrawn);
    }

    fn settle(&mut self, seq: u64, how: Settled) {
        if self.open.remove(&seq).is_some() {
            self.row("settled", json!({"request": seq, "how": how}));
        }
    }
}
