//! The entries (sidecar.md 4.1, 4.2, 4.4; delivery.md R3 to R7, section 5): what a `give`
//! makes of each delivery, the look at the end of every step that begins what can be begun,
//! the settling function for a harness process that is gone, the results, and each change of
//! an entry, stated.
//!
//! "Begins" is always the same two steps (R5): the entry `begun` committed, then the bytes.

use serde_json::{Value, json};

use super::{Answering, Core, Effect, Harness, Link, MINUTE, Message, Timer};
use crate::adapter::{HarnessRequest, Out, Span};
use crate::file::{Entry as Kept, EntryKind, EntryResult, EntryState, EntryWrite, NotDone, What};
use crate::protocol::{self, Given, Settled};

/// The start what `e` asks names, while it holds it: none for a message and for an entry
/// ended.
fn start_of(e: &Kept) -> Option<u32> {
    e.what.as_ref().and_then(What::start)
}

/// Whether the file records a close of `generation`, in any state: a sidecar of that
/// generation read it before (section 1, rule 1), so a second one starts nothing.
pub fn a_close_of(entries: &[Kept], generation: u32) -> bool {
    entries.iter().any(|e| e.kind == EntryKind::Close && (e.generation == Some(generation) || start_of(e) == Some(generation)))
}

/// An entry as `entry` states it (3.3).
fn statement(e: &Kept) -> protocol::Entry {
    let state = match e.state {
        EntryState::Todo => protocol::EntryState::Todo,
        EntryState::Begun => protocol::EntryState::Begun,
        EntryState::Ended(r) => match r {
            EntryResult::Effect => protocol::EntryState::Ended { result: protocol::EntryResult::Effect, reason: None },
            EntryResult::NotDone(n) => protocol::EntryState::Ended { result: protocol::EntryResult::NotDone, reason: Some(n.text().to_owned()) },
            EntryResult::Unknown => protocol::EntryState::Ended { result: protocol::EntryResult::Unknown, reason: None },
            EntryResult::TakenBack => protocol::EntryState::Ended { result: protocol::EntryResult::TakenBack, reason: None },
        },
    };
    protocol::Entry { id: e.id.clone(), state, generation: e.generation, turn: e.turn }
}

impl Core {
    // ---- a `give` -----------------------------------------------------------------------

    /// A `give` (3.4; R2, R3). The first of a connection that sent its `hello` binds it: it is
    /// the data service's word that the connection is a binding. Each delivery is made an
    /// entry or kept, and stated; the entries made are durable before anything is decided
    /// about them (4.2 step 1).
    pub(super) fn give(&mut self, deliveries: Vec<Given>) {
        match self.link {
            Link::Hello => self.link = Link::Bound { cursor: None },
            Link::Bound { .. } => {}
            Link::Down | Link::Refused => return self.log("a give on a connection that is not to be bound: nothing is done".into()),
        }
        for d in deliveries {
            self.delivery(d);
        }
        self.commit();
        self.given = true;
    }

    fn delivery(&mut self, d: Given) {
        if let Some(e) = self.entries.get(&d.id) {
            // One it has keeps its entry: from a repeat it takes only `void` (R3). The look
            // ends it if it is to do.
            if d.void && !e.void {
                self.void(&d.id);
            }
            return self.state_entry(&d.id);
        }
        let Some(kind) = EntryKind::parse(&d.kind) else {
            // A kind this build does not have (the rule of reading, 3.4): nothing of it can be
            // carried out, and the file holds the four kinds it knows. It is stated ended,
            // `cannot_read`, each time it is given; nothing is written to the harness.
            self.log(format!("delivery {} is of a kind this sidecar does not know: {:?}", d.id, d.kind));
            return self.queue(protocol::Entry { id: d.id, state: protocol::EntryState::Ended { result: protocol::EntryResult::NotDone, reason: Some(NotDone::CannotRead.text().into()) }, generation: None, turn: None });
        };
        // Decoded here, once: the entry holds what it asks, typed (3.4).
        let what = What::of(kind, &d.what);
        let readable = what.is_some();
        let e = Kept { id: d.id.clone(), kind, what, order_no: d.order_no, no: d.no, void: d.void, state: EntryState::Todo, generation: None, turn: None, at: self.at.clone() };
        self.tx.entries.push(EntryWrite::Make { id: d.id.clone(), kind, what: d.what, order_no: d.order_no, no: d.no, void: d.void, at: self.at.clone() });
        self.live.insert((d.order_no, d.no, d.id.clone()));
        self.entries.insert(d.id.clone(), e);
        // Begun in a file that is gone (delivery.md section 6); what cannot be read. One taken
        // back before it came is to do and void: the look ends it.
        let ended = if d.begun {
            Some(EntryResult::Unknown)
        } else if !readable {
            Some(EntryResult::NotDone(NotDone::CannotRead))
        } else {
            None
        };
        match ended {
            Some(r) => self.end(&d.id, r),
            None => {
                self.state_entry(&d.id);
                // A message's arrival: while the note stands it is asked or tried at once (8.2).
                if kind == EntryKind::Prompt {
                    self.asking = true;
                }
            }
        }
    }

    // ---- each change of an entry, written and stated ------------------------------------

    /// The statement of `e` on this binding, after the step's commit (3.3): the latest of an
    /// id replaces one not yet handed. With no binding, nothing: the next `give` names the
    /// delivery and it is stated then (R6).
    fn queue(&mut self, s: protocol::Entry) {
        if matches!(self.link, Link::Bound { .. }) {
            self.statements.put(s);
        }
    }

    fn state_entry(&mut self, id: &str) {
        let s = statement(&self.entries[id]);
        self.queue(s);
    }

    /// To do → begun, in start `generation` and its span `turn` (4.2 step 2).
    pub(super) fn begin(&mut self, id: &str, generation: u32, turn: u32) {
        let e = self.entries.get_mut(id).expect("an entry");
        e.state = EntryState::Begun;
        e.generation = Some(generation);
        e.turn = Some(turn);
        e.at = self.at.clone();
        self.tx.entries.push(EntryWrite::Begin { id: id.to_owned(), generation, turn, at: self.at.clone() });
        self.state_entry(id);
    }

    /// To do or begun → ended with `result`, its content cleared (4.2 step 4).
    pub(super) fn end(&mut self, id: &str, result: EntryResult) {
        let e = self.entries.get_mut(id).expect("an entry");
        self.live.remove(&(e.order_no, e.no, id.to_owned()));
        e.state = EntryState::Ended(result);
        e.what = None;
        e.at = self.at.clone();
        self.tx.entries.push(EntryWrite::End { id: id.to_owned(), result, at: self.at.clone() });
        if self.message.as_ref().is_some_and(|m| m.id == id) {
            self.message = None;
        }
        self.state_entry(id);
    }

    /// Ends `id` with `result` if it is begun: evidence that comes for an entry already ended
    /// changes nothing.
    pub(super) fn end_if_begun(&mut self, id: &str, result: EntryResult) {
        if self.entries.get(id).is_some_and(|e| e.state == EntryState::Begun) {
            self.end(id, result);
        }
    }

    /// Begun → to do again (8.2: the harness said it did not run it).
    pub(super) fn put_back(&mut self, id: &str) {
        let e = self.entries.get_mut(id).expect("an entry");
        e.state = EntryState::Todo;
        e.generation = None;
        e.turn = None;
        e.at = self.at.clone();
        self.tx.entries.push(EntryWrite::PutBack { id: id.to_owned(), at: self.at.clone() });
        if self.message.as_ref().is_some_and(|m| m.id == id) {
            self.message = None;
        }
        self.state_entry(id);
    }

    fn void(&mut self, id: &str) {
        let e = self.entries.get_mut(id).expect("an entry");
        e.void = true;
        e.at = self.at.clone();
        self.tx.entries.push(EntryWrite::Void { id: id.to_owned(), at: self.at.clone() });
    }

    // ---- the look -----------------------------------------------------------------------

    /// The look, at the end of every step, the one an exit is decided in too (delivery.md
    /// section 5; sidecar.md 4.4): every
    /// entry to do whose message is void ends `taken_back` (R3: however it came to be to do
    /// and void: made so, put back, or a take-back while to do), and every other entry to do
    /// whose condition holds is begun, in the order of R4. A close, a stop and an
    /// answer are held behind nothing (N5); a message is begun when the agent is free, or, one
    /// the agent asked for, in its running turn ([`Core::takes_asked_for`]), the first by the
    /// two numbers, one at a time. While the note stands, an ask or a try that
    /// is due is made (8.2). Then the harness is started, once, after the first `give` and
    /// unless a close was read.
    pub(super) fn look(&mut self) {
        let ids: Vec<String> = self.live.iter().map(|(_, _, id)| id.clone()).collect();
        for id in ids {
            let e = self.live_entry(&id);
            if e.state != EntryState::Todo {
                continue;
            }
            if e.void {
                self.end(&id, EntryResult::TakenBack);
                continue;
            }
            match *e.asks() {
                What::Close { generation } => self.close_entry(&id, generation),
                What::Stop { generation, turn } => self.stop(&id, generation, turn),
                What::Answer { generation, request, ref answer } => {
                    let answer = answer.clone();
                    self.answer(&id, generation, request, &answer)
                }
                // A message is begun below.
                What::Prompt { .. } => {}
            }
        }
        if std::mem::take(&mut self.asking)
            && let Some(reason) = self.unusable.clone()
        {
            self.ask_or_try(&reason);
        }
        let next = if self.free() {
            self.first_message(false)
        } else if self.takes_asked_for() {
            self.first_message(true)
        } else {
            None
        };
        if let Some((id, text)) = next {
            self.begin_message(&id, text);
        }
        if self.given && !self.closing && self.harness == Harness::NotStarted {
            self.harness = Harness::Starting;
            let command = self.adapter.command(&self.launch);
            self.effects.push(Effect::StartHarness(command));
        }
    }

    /// Free (delivery.md section 5, whole): the harness is up and its start recorded by the
    /// data service, no turn runs, no request it
    /// waits on is open, no message is begun, it is not known to be unusable now, and no
    /// close is begun.
    pub(super) fn free(&self) -> bool {
        self.free_but_note() && self.unusable.is_none()
    }

    /// Free but for the note "cannot be used now": what a try needs (8.2).
    fn free_but_note(&self) -> bool {
        self.harness == Harness::Up && self.recorded && !self.closing && !self.under_way()
    }

    /// The harness's turn runs and nothing but it holds a message back: one the agent asked for
    /// in this start goes into it (delivery.md section 5). Not once its interrupt is written.
    fn takes_asked_for(&self) -> bool {
        self.harness == Harness::Up
            && self.recorded
            && !self.closing
            && self.unusable.is_none()
            && self.running.is_some()
            && !self.waited_on()
            && self.message.is_none()
            && self.span.as_ref().is_some_and(|s| s.interrupt.is_none())
    }

    /// This start's harness process is gone, or a close is ending it.
    fn process_gone(&self) -> bool {
        self.closing || matches!(self.harness, Harness::Ending | Harness::Gone)
    }

    /// What names `start` cannot be done any more (R7): it is of a start that is over, or of
    /// this one once its process is gone.
    fn over(&self, start: Option<u32>) -> bool {
        start.is_none_or(|g| g != self.launch.generation || self.process_gone())
    }

    /// The entry `id` of the live index: every id in it is an entry's, which an end takes
    /// out of it.
    fn live_entry(&self, id: &str) -> &Kept {
        self.entries.get(id).expect("an id of the live index is an entry's")
    }

    /// The first to-do message by the two numbers (R4), or the first of those the agent asked
    /// for in this start, and its text.
    fn first_message(&self, asked: bool) -> Option<(String, String)> {
        self.live.iter().map(|(_, _, id)| self.live_entry(id)).filter(|e| e.state == EntryState::Todo).find_map(|e| match e.asks() {
            What::Prompt { text, asked_for } => (!asked || *asked_for == Some(self.launch.generation)).then(|| (e.id.clone(), text.clone())),
            What::Stop { .. } | What::Answer { .. } | What::Close { .. } => None,
        })
    }

    /// A close entry to do: of a start that is over, or of this one once it is closed, what it
    /// asks is so; of this start it is begun at once, and the close is carried out (6.1).
    fn close_entry(&mut self, id: &str, generation: u32) {
        if self.closed || generation != self.launch.generation {
            return self.end(id, EntryResult::Effect);
        }
        self.close(Some(id));
    }

    /// A stop to do (4.5): begun when the turn it names runs and the harness has named it;
    /// `not_done`, `turn_ended`, when the turn is not running; else it stays to do. A turn
    /// has one interrupt: a stop of a turn whose interrupt is under way joins it, begun with
    /// no second write, and is settled by the same evidence ([`Core::end_stops`]); once that
    /// evidence came, a stop of the turn is `effect` at once.
    fn stop(&mut self, id: &str, generation: u32, turn: u32) {
        let named = if self.over(Some(generation)) { None } else { self.span.as_ref().filter(|s| s.turn == turn).map(|s| s.interrupt.as_ref().map(|i| self.entries[&i.stop].state)) };
        match named {
            None => self.end(id, EntryResult::NotDone(NotDone::TurnEnded)),
            Some(Some(EntryState::Ended(_))) => self.end(id, EntryResult::Effect),
            Some(Some(EntryState::Begun)) => self.begin(id, generation, turn),
            Some(Some(EntryState::Todo)) => unreachable!("a span's interrupt is of a stop begun"),
            Some(None) => {
                let Some(running) = self.running.clone() else { return };
                let mut out = Out::default();
                self.adapter.stop(&Span { turn, harness_turn: Some(running.clone()) }, &mut out);
                let s = self.span.as_mut().expect("the running span");
                s.interrupt = Some(super::Interrupt { stop: id.to_owned(), turn: running });
                self.begin(id, generation, turn);
                self.commit();
                self.out(out, Some(id));
            }
        }
    }

    /// An answer to do (5.5): begun when its request is open and has no answer begun, in the
    /// middle of a turn too; else `not_done`, `request_ended`. One the request cannot take as
    /// written, or the adapter cannot address, is `not_done`, `cannot_read`.
    fn answer(&mut self, id: &str, generation: u32, request: u64, answer: &Value) {
        let open = if self.over(Some(generation)) { None } else { self.open.get(&request).filter(|o| o.answer.is_none()).cloned() };
        let Some(open) = open else { return self.end(id, EntryResult::NotDone(NotDone::RequestEnded)) };
        // A request with a form takes its answer whole, unparsed: the core reads nothing of
        // it. A request with options takes `{"option": <id>}` of an option it offers.
        let payload = if matches!(open.pending.offer, crate::protocol::Offer::Form(_)) {
            Some(answer.clone())
        } else {
            answer.get("option").and_then(Value::as_str).and_then(|o| open.options.iter().find(|x| x.id == o)).map(|x| x.payload.clone())
        };
        let Some(payload) = payload else { return self.end(id, EntryResult::NotDone(NotDone::CannotRead)) };
        // The adapter is asked for the write before the entry is begun: nothing of `out` has
        // reached the harness. No write is no attempt (a reply that cannot name one call).
        let mut out = Out::default();
        let reply = self.adapter.answer(&HarnessRequest { instance: open.instance, id: open.harness_id.clone() }, &payload, &mut out);
        if out.writes.is_empty() {
            self.log(format!("the adapter wrote nothing for answer {id} to request {request}: a reply of its id cannot name one call"));
            return self.end(id, EntryResult::NotDone(NotDone::CannotRead));
        }
        self.open.get_mut(&request).expect("open").answer = Some(Answering { entry: id.to_owned(), reply });
        self.begin(id, generation, open.pending.turn);
        self.commit();
        self.out(out, Some(id));
    }

    /// The to-do message `id`, whose text is `text`, is begun (4.4): its prompt row, the span
    /// it begins, `begun`, committed, then its bytes. The binary's guide goes first while the
    /// session holds another (5.1).
    fn begin_message(&mut self, id: &str, text: String) {
        if self.span.is_none() {
            self.begin_span();
        }
        let guide = self.launch.guide.clone().filter(|g| self.guide.as_deref() != Some(g.hash.as_str()));
        let mut body = json!({"id": id, "text": text});
        if let Some(g) = &guide {
            body["guide"] = json!(g.hash);
        }
        self.row("prompt", body);
        self.message = Some(Message { id: id.to_owned(), guided: guide.is_some(), turn: None, read: self.running.is_none() });
        self.update_state();
        let turn = self.span.as_ref().expect("the span").turn;
        let generation = self.launch.generation;
        self.begin(id, generation, turn);
        self.commit();
        let mut out = Out::default();
        self.adapter.prompt(id, &text, guide.as_ref(), &mut out);
        self.out(out, Some(id));
    }

    /// While the note stands, for its `reason`, and a message is to do (8.2): the adapter's
    /// read for the reason, where it has one; else the first to-do message is tried, when the
    /// agent is free but for the note. Nothing is asked while no message is to do.
    fn ask_or_try(&mut self, reason: &str) {
        let Some((first, text)) = self.first_message(false) else { return };
        if self.harness != Harness::Up {
            return;
        }
        let mut out = Out::default();
        let asked = self.adapter.ask(reason, &mut out);
        self.out(out, None);
        if !asked && self.free_but_note() {
            self.begin_message(&first, text);
        }
    }

    /// The minute's timer (8.2): an ask or a try is due while the note stands, and the next
    /// minute is set.
    pub(super) fn minute(&mut self) {
        self.minute_set = false;
        if self.unusable.is_some() {
            let mut out = Out::default();
            let facts = self.adapter.minute(&mut out);
            self.out(out, None);
            for fact in facts {
                self.fact(fact);
            }
            self.asking = true;
            self.set_minute();
        }
    }

    /// The minute's timer, one at a time, while the note stands.
    pub(super) fn set_minute(&mut self) {
        if !self.minute_set {
            self.minute_set = true;
            self.effects.push(Effect::SetTimer(Timer::Minute, MINUTE));
        }
    }

    // ---- results ------------------------------------------------------------------------

    /// A write of `id` is done (4.5; rule E): a stop begun is `effect`; an answer begun with
    /// no reply to come is `effect`, and its request `answered`. Anything else: nothing.
    pub(super) fn written(&mut self, id: &str) {
        let Some((kind, turn)) = self.entries.get(id).filter(|e| e.state == EntryState::Begun).map(|e| (e.kind, e.turn)) else { return };
        match kind {
            EntryKind::Stop => self.end_stops(turn.expect("a begun entry has its span")),
            EntryKind::Answer => {
                let Some(seq) = self.open.iter().find(|(_, o)| o.answer.as_ref().is_some_and(|a| a.entry == id && !a.reply)).map(|(s, _)| *s) else { return };
                self.end(id, EntryResult::Effect);
                self.settle(seq, Settled::Answered);
            }
            EntryKind::Prompt | EntryKind::Close => return,
        }
        self.settled_something();
    }

    /// The evidence of span `turn`'s interrupt came (4.5): every stop of it that is begun,
    /// the one that wrote the interrupt and those that joined it, ends `effect`.
    pub(super) fn end_stops(&mut self, turn: u32) {
        let this = Some(self.launch.generation);
        let ids: Vec<String> = self.live.iter().map(|(_, _, id)| self.live_entry(id)).filter(|e| e.kind == EntryKind::Stop && e.state == EntryState::Begun && e.generation == this && e.turn == Some(turn)).map(|e| e.id.clone()).collect();
        for id in ids {
            self.end(&id, EntryResult::Effect);
        }
    }

    /// Every close entry of this start, to do or begun, ends `effect` with its `closed` row:
    /// what it asks is so (section 5).
    pub(super) fn end_closes(&mut self) {
        let this = self.launch.generation;
        let ids: Vec<String> = self.live.iter().map(|(_, _, id)| id.clone()).filter(|id| self.live_entry(id).kind == EntryKind::Close).collect();
        for id in ids {
            let e = self.live_entry(&id);
            if e.generation == Some(this) || start_of(e) == Some(this) {
                self.end(&id, EntryResult::Effect);
            }
        }
    }

    /// The settling function (delivery.md section 5), one for every way a harness process
    /// goes: at the start, for the processes of the starts before; at the harness's death
    /// and in a close, for this start's too. It settles what was begun, which the look does
    /// not see: a begun message or answer ends `unknown` (R5); a begun stop `effect`, its
    /// turn having ended; a begun close of a start that is over `effect`. What is to do is
    /// the look's, at the end of the same step ([`Core::over`]).
    pub(super) fn settle_entries(&mut self) {
        let this = self.launch.generation;
        let ids: Vec<String> = self.live.iter().map(|(_, _, id)| id.clone()).collect();
        for id in ids {
            let e = self.live_entry(&id);
            let start = start_of(e);
            let result = match (e.kind, e.state) {
                (EntryKind::Prompt | EntryKind::Answer, EntryState::Begun) => Some(EntryResult::Unknown),
                (EntryKind::Stop, EntryState::Begun) => Some(EntryResult::Effect),
                (EntryKind::Close, EntryState::Begun) if start != Some(this) => Some(EntryResult::Effect),
                // This start's close ends with its `closed` row (section 5).
                (EntryKind::Close, EntryState::Begun) => None,
                // The look's.
                (_, EntryState::Todo) => None,
                (_, EntryState::Ended(_)) => unreachable!("the live index holds no entry ended"),
            };
            if let Some(r) = result {
                self.end(&id, r);
            }
        }
    }
}
