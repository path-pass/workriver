//! A keeper of deliveries as docs/design/next/delivery.md says it (sections 2 to 6), small
//! and written from that text, not from the sidecar's code: the daemon's side of delivery,
//! which this slice does not build and its tests play. It makes every transition under the
//! row of delivery.md section 4 it is, logs it, and refuses (an `Err`) a report that fits no
//! row. Roles, take-back, arrival from other machines and the system messages of B7 are the
//! daemon's alone and are not modelled: nothing the sidecar says reaches them.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;
use workriver_sidecar::file::{Evidence, Reader};
use workriver_sidecar::protocol::{Carries, Done, How, Request, ToDaemon, TurnHow, Unwritten, What};

/// The four kinds (B1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Message,
    Answer,
    Stop,
    Close,
}

impl Kind {
    pub fn of(what: &What) -> Kind {
        match what {
            What::Prompt { .. } => Kind::Message,
            What::Answer { .. } => Kind::Answer,
            What::Stop { .. } => Kind::Stop,
            What::Close => Kind::Close,
            What::Unsupported(_) => panic!("the keeper hands only what it knows"),
        }
    }

    /// As `hello.carries` names it.
    fn name(self) -> &'static str {
        match self {
            Kind::Message => "prompt",
            Kind::Answer => "answer",
            Kind::Stop => "stop",
            Kind::Close => "close",
        }
    }
}

/// The states of B2 (`unclaimed` is a role's and not modelled).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    Handed,
    Taken,
    Effect,
    NoEffect(&'static str),
    Unknown,
    TakenBack,
    Moot(&'static str),
}

impl State {
    pub fn is_end(&self) -> bool {
        matches!(self, State::Effect | State::NoEffect(_) | State::Unknown | State::TakenBack | State::Moot(_))
    }

    /// In progress: an attempt is recorded (B5's exclusion).
    pub fn in_progress(&self) -> bool {
        matches!(self, State::Handed | State::Taken)
    }
}

/// The order numbers of section 6.
pub const CLOSE: u32 = 100;
pub const STOP: u32 = 200;
pub const ANSWER: u32 = 300;
pub fn message(level: u32) -> u32 {
    1000 * level
}

/// The object a delivery asks a fact of (B1), as the keeper names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    Agent,
    Request(u64),
    Turn(u32, u32),
    Generation(u32),
}

#[derive(Clone, Debug)]
pub struct Delivery {
    pub id: String,
    pub what: What,
    pub kind: Kind,
    pub order: u32,
    pub arrival: u64,
    pub state: State,
    pub handed_to: Option<u32>,
    /// The generations that reported an attempt recorded and not made (row 14a).
    pub not_made: Vec<u32>,
    /// For an answer, a stop and a close: the generation it is of.
    pub of: Option<u32>,
    /// A message: the turn its echo named (row 11), the turn its output must be in.
    pub turn: Option<u32>,
}

impl Delivery {
    pub fn object(&self) -> Object {
        match &self.what {
            What::Prompt { .. } => Object::Agent,
            What::Answer { request, .. } => Object::Request(*request),
            What::Stop { turn } => Object::Turn(self.of.unwrap_or(0), *turn),
            _ => Object::Generation(self.of.unwrap_or(0)),
        }
    }
}

/// One transition, as the keeper made it: the row of section 4, the delivery, from what
/// (none: it was not there) to what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub row: &'static str,
    pub id: String,
    pub from: Option<State>,
    pub to: State,
}

/// The situation as a `take` states it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Situation {
    pub free: bool,
    pub turn: Option<u32>,
    pub open: Vec<u64>,
}

impl Situation {
    pub fn of(f: &ToDaemon) -> Option<Situation> {
        match f {
            ToDaemon::Take { free, turn, open } => Some(Situation { free: *free, turn: *turn, open: open.clone() }),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Keeper {
    pub deliveries: Vec<Delivery>,
    arrivals: u64,
    /// The generation a close arrived for: the fence (row 6).
    pub fence: Option<u32>,
    pub log: Vec<Moved>,
    /// What was applied of each generation (sidecar.md 3.5).
    pub position: HashMap<u32, u64>,
}

impl Keeper {
    pub fn get(&self, id: &str) -> &Delivery {
        self.deliveries.iter().find(|d| d.id == id).unwrap_or_else(|| panic!("no delivery {id}"))
    }

    pub fn state(&self, id: &str) -> State {
        self.get(id).state.clone()
    }

    fn set(&mut self, i: usize, row: &'static str, to: State) {
        let d = &mut self.deliveries[i];
        let from = d.state.clone();
        d.state = to.clone();
        self.log.push(Moved { row, id: d.id.clone(), from: Some(from), to });
    }

    /// The thing arrives on its side (rows 6, 6a): `present` is the agent's present generation.
    pub fn arrive(&mut self, id: &str, what: What, order: u32, present: u32) {
        self.arrivals += 1;
        let kind = Kind::of(&what);
        let of = (kind != Kind::Message).then_some(present);
        let fenced = self.fence == Some(present) && kind != Kind::Close;
        let state = if fenced { State::Moot("agent_closed") } else { State::Waiting };
        self.deliveries.push(Delivery { id: id.into(), what, kind, order, arrival: self.arrivals, state: state.clone(), handed_to: None, not_made: Vec::new(), of, turn: None });
        self.log.push(Moved { row: if fenced { "6a" } else { "6" }, id: id.into(), from: None, to: state });
        if kind == Kind::Close && !fenced {
            // The fence: every other waiting delivery of the agent has lost its object (row 9).
            self.fence = Some(present);
            for i in 0..self.deliveries.len() {
                if self.deliveries[i].state == State::Waiting && self.deliveries[i].kind != Kind::Close {
                    self.set(i, "9", State::Moot("agent_closed"));
                }
            }
        }
    }

    /// Row 7: what a `take` of `generation`'s bound sidecar is handed, if anything. `handed`
    /// is committed (the state set) before the request is returned for its `ask`.
    pub fn take(&mut self, generation: u32, carries: &Carries, s: &Situation) -> Option<Request> {
        let i = self.first(generation, carries, s)?;
        self.deliveries[i].handed_to = Some(generation);
        self.set(i, "7", State::Handed);
        let d = &self.deliveries[i];
        Some(Request { action: d.id.clone(), generation, what: d.what.clone() })
    }

    /// The first by B6 among those row 7 may hand.
    pub fn first(&self, generation: u32, carries: &Carries, s: &Situation) -> Option<usize> {
        (0..self.deliveries.len()).filter(|i| self.may_hand(*i, generation, carries, s)).min_by_key(|i| (self.deliveries[*i].order, self.deliveries[*i].arrival))
    }

    pub fn may_hand(&self, i: usize, generation: u32, carries: &Carries, s: &Situation) -> bool {
        let d = &self.deliveries[i];
        let stated = carries.what.iter().any(|w| w == d.kind.name())
            && match &d.what {
                What::Answer { answer, .. } => carries.answers.iter().any(|a| a == if answer.get("option").is_some() { "option" } else { "form" }),
                _ => true,
            };
        let busy = self.deliveries.iter().any(|o| o.id != d.id && o.kind == d.kind && o.object() == d.object() && o.state.in_progress());
        let fits = match &d.what {
            What::Prompt { .. } => s.free,
            What::Answer { request, .. } => d.of == Some(generation) && s.open.contains(request),
            What::Stop { turn } => d.of == Some(generation) && s.turn == Some(*turn),
            _ => d.of == Some(generation),
        };
        d.state == State::Waiting && stated && !busy && fits && !d.not_made.contains(&generation)
    }

    /// The deliveries handed to `generation` that have not ended: its `owed` (row 12).
    pub fn owed(&self, generation: u32) -> Vec<Request> {
        let mut out: Vec<&Delivery> = self.deliveries.iter().filter(|d| d.handed_to == Some(generation) && d.state.in_progress()).collect();
        out.sort_by_key(|d| (d.order, d.arrival));
        out.into_iter().map(|d| Request { action: d.id.clone(), generation, what: d.what.clone() }).collect()
    }

    /// A report of `generation`'s sidecar (section 5.1).
    pub fn report(&mut self, generation: u32, f: &ToDaemon) -> Result<(), String> {
        // Each report is read once, by its `seq`: one at or below the position was read
        // (an outcome given again is one of those, 3.5).
        if let Some(seq) = f.seq() {
            let pos = self.position.entry(generation).or_default();
            if seq <= *pos {
                return Ok(());
            }
            *pos = seq;
        }
        match f {
            ToDaemon::Outcome { action, how, .. } => {
                let Some(i) = self.mine(generation, action)? else { return Ok(()) };
                self.outcome(i, generation, *how)
            }
            ToDaemon::Used { action, turn, .. } => {
                let Some(i) = self.mine(generation, action)? else { return Ok(()) };
                // Output counts only in the turn of the echo (decision 107).
                if self.deliveries[i].turn != Some(*turn) {
                    return Err(format!("used of {action} in turn {turn}, its echo named {:?}", self.deliveries[i].turn));
                }
                match self.deliveries[i].state {
                    State::Taken => self.set(i, "21", State::Effect),
                    State::Unknown => self.set(i, "25", State::Effect),
                    State::Effect => {}
                    ref s => return Err(format!("used of {action} in {s:?}")),
                }
                Ok(())
            }
            ToDaemon::TurnEnded { turn, how, stopped_by, .. } => {
                // A turn's end is evidence for every delivery taken in that turn (B3): a
                // message whose echo named it, a stop whose interrupt was written for it. A
                // delivery still handed is not touched: its own outcome, or its dead
                // generation's file, decides. A waiting stop of that turn lost its object.
                for i in 0..self.deliveries.len() {
                    let d = &self.deliveries[i];
                    if d.handed_to == Some(generation) && d.state == State::Taken {
                        match d.kind {
                            Kind::Message if d.turn == Some(*turn) => match how {
                                TurnHow::Finished => self.set(i, "22", State::NoEffect("no_output")),
                                TurnHow::Interrupted => self.set(i, "22", State::NoEffect("stopped")),
                                TurnHow::Unknown => self.set(i, "23", State::Unknown),
                            },
                            Kind::Stop if d.object() == Object::Turn(generation, *turn) => match how {
                                TurnHow::Interrupted if stopped_by.as_deref() == Some(d.id.as_str()) => self.set(i, "21", State::Effect),
                                TurnHow::Unknown => self.set(i, "23", State::Unknown),
                                TurnHow::Finished | TurnHow::Interrupted => self.set(i, "22", State::NoEffect("ended_otherwise")),
                            },
                            _ => {}
                        }
                    } else if d.kind == Kind::Stop && d.state == State::Waiting && d.object() == Object::Turn(generation, *turn) {
                        self.set(i, "9", State::Moot("turn_ended"));
                    }
                }
                Ok(())
            }
            ToDaemon::PendingSettled { request, .. } => {
                for i in 0..self.deliveries.len() {
                    if self.deliveries[i].state == State::Waiting && self.deliveries[i].object() == Object::Request(*request) {
                        self.set(i, "9", State::Moot("request_ended"));
                    }
                }
                Ok(())
            }
            ToDaemon::Stopped { .. } => {
                self.harness_gone(generation);
                Ok(())
            }
            ToDaemon::Closed { .. } => {
                for i in 0..self.deliveries.len() {
                    let d = &self.deliveries[i];
                    if d.kind == Kind::Close && d.of == Some(generation) {
                        match d.state {
                            State::Handed => self.set(i, "13", State::Effect),
                            State::Waiting => self.set(i, "6c", State::Effect),
                            _ => {}
                        }
                    }
                }
                self.harness_gone(generation);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The delivery a report names, if it was handed to that generation: a report of another
    /// generation settles nothing (S5). An id the keeper never had is no row.
    fn mine(&self, generation: u32, action: &str) -> Result<Option<usize>, String> {
        match self.deliveries.iter().position(|d| d.id == action) {
            None => Err(format!("a report names {action}, which the keeper never had")),
            Some(i) if self.deliveries[i].handed_to == Some(generation) => Ok(Some(i)),
            Some(_) => Ok(None),
        }
    }

    fn outcome(&mut self, i: usize, generation: u32, how: How) -> Result<(), String> {
        let d = &self.deliveries[i];
        let (kind, state) = (d.kind, d.state.clone());
        match (&state, how) {
            (State::Handed, How::Done(Done::Prompted { turn })) if kind == Kind::Message => {
                self.deliveries[i].turn = Some(turn);
                self.set(i, "11", State::Taken);
            }
            // A late echo moves nothing (row 25); it names the turn a later `used` must be in.
            (State::Unknown, How::Done(Done::Prompted { turn })) if kind == Kind::Message => self.deliveries[i].turn = Some(turn),
            (State::Handed, How::Done(Done::Answered)) if kind == Kind::Answer => self.set(i, "13", State::Effect),
            (State::Unknown, How::Done(Done::Answered)) if kind == Kind::Answer => self.set(i, "25", State::Effect),
            // The interrupt was written: the first step of a stop's evidence; the turn's end
            // decides (row 11).
            (State::Handed, How::Done(Done::Interrupted { .. })) if kind == Kind::Stop => self.set(i, "11", State::Taken),
            (State::Handed, How::Done(Done::AlreadyEnded)) if kind == Kind::Stop => self.set(i, "16", State::Moot("turn_ended")),
            (State::Handed, How::Refused) if kind != Kind::Close => self.set(i, "14", State::NoEffect("refused")),
            (State::Handed, How::NotWritten(Unwritten::Closed)) if kind != Kind::Close => self.set(i, "16", State::Moot("agent_closed")),
            (State::Handed, How::NotWritten(Unwritten::HarnessGone)) => match kind {
                Kind::Message => self.back(i, generation, "14a"),
                Kind::Answer => self.set(i, "16", State::Moot("request_ended")),
                Kind::Stop => self.set(i, "16", State::Moot("turn_ended")),
                Kind::Close => return Err("a close not written for a harness gone".into()),
            },
            (State::Handed, How::NotWritten(Unwritten::RequestEnded)) if kind == Kind::Answer => self.set(i, "16", State::Moot("request_ended")),
            // No attempt was made, and the object is not gone (B4).
            (State::Handed, How::NotWritten(Unwritten::CannotRead | Unwritten::InProgress)) => self.back(i, generation, "14a"),
            (State::Handed, How::InDoubt(_)) if kind != Kind::Close => self.set(i, "15", State::Unknown),
            (s, how) => return Err(format!("no row for the outcome {how:?} of a {kind:?} that is {s:?}")),
        }
        Ok(())
    }

    /// Row 14a: no attempt was made; it waits for a later generation.
    fn back(&mut self, i: usize, generation: u32, row: &'static str) {
        self.deliveries[i].not_made.push(generation);
        self.set(i, row, State::Waiting);
    }

    /// The harness of `generation` is gone: what waits for its requests and turns has lost
    /// its object (row 9).
    fn harness_gone(&mut self, generation: u32) {
        for i in 0..self.deliveries.len() {
            let d = &self.deliveries[i];
            if d.state == State::Waiting && matches!(d.kind, Kind::Answer | Kind::Stop) && d.of == Some(generation) {
                let why = if d.kind == Kind::Answer { "request_ended" } else { "turn_ended" };
                self.set(i, "9", State::Moot(why));
            }
        }
    }

    /// Row 17 (section 5.2): `generation` is known dead; its file at `path` decides.
    pub fn dead(&mut self, generation: u32, path: &Path) -> Result<(), String> {
        // Step 1: the reports the file holds above the position. A `used` is joined to its
        // echo by the action row, the one reader of what the file proves (B3), never by an
        // echo notice held in memory: that notice may be the one row that could not be read.
        if let Ok(r) = Reader::open(path) {
            let mut after = self.position.get(&generation).copied().unwrap_or(0);
            loop {
                let Ok(page) = r.notices(generation, after, 100) else { break };
                for n in &page.notices {
                    match n {
                        ToDaemon::Used { seq, action, turn } => self.used_in_file(generation, *seq, action, *turn, &r)?,
                        n => self.report(generation, n)?,
                    }
                }
                // The position is the last row read, whether or not it gave a notice.
                match page.last {
                    Some(l) if l > after => {
                        after = l;
                        let pos = self.position.entry(generation).or_default();
                        *pos = (*pos).max(l);
                    }
                    _ => break,
                }
            }
        }
        // Step 2: what is still in progress, by its evidence.
        for i in 0..self.deliveries.len() {
            let d = &self.deliveries[i];
            if d.handed_to != Some(generation) || !d.state.in_progress() {
                continue;
            }
            let (kind, id, state) = (d.kind, d.id.clone(), d.state.clone());
            if kind == Kind::Close {
                // Rows 18 and 18a: the daemon's sweep ends what the generation left.
                self.set(i, "18a", State::Effect);
                continue;
            }
            match (kind, Reader::evidence_at(path, generation, &id)) {
                (_, Evidence::Unreadable) => self.set(i, "17", State::Unknown),
                (Kind::Message, Evidence::NoMark(_)) if state == State::Handed => self.back(i, generation, "17"),
                (Kind::Answer, Evidence::NoMark(_)) => self.set(i, "17", State::Moot("request_ended")),
                (Kind::Stop, Evidence::NoMark(_)) => self.set(i, "17", State::Moot("turn_ended")),
                // The file joined the output to its echo (`Reader::evidence`). What it proves
                // goes by the rows of the reports it proves, as a live report's (delivery.md 5.2).
                (Kind::Message, Evidence::Output { .. }) => self.proved_output(i),
                (Kind::Answer, Evidence::Done(How::Done(Done::Answered))) => self.set(i, "13", State::Effect),
                (_, Evidence::Marked | Evidence::Echo { .. } | Evidence::Done(_)) => self.set(i, "17", State::Unknown),
                (k, e) => return Err(format!("row 17: a {k:?} that is {state:?} with the evidence {e:?}")),
            }
        }
        self.harness_gone(generation);
        Ok(())
    }

    /// A `used` row of a dead generation's file. Its evidence is the rows that match the
    /// whole identity: a delivery handed to that generation, of that action, whose echo (on
    /// the action row) names that turn. A row that matches none is evidence of nothing: it
    /// contributes nothing, that delivery is left to step 2, and the replay goes on. (A live
    /// report that names an action the keeper never had is still an error: `report`.)
    fn used_in_file(&mut self, generation: u32, seq: u64, action: &str, turn: u32, r: &Reader) -> Result<(), String> {
        // Read once, by its `seq`, as every report.
        let pos = self.position.entry(generation).or_default();
        if seq <= *pos {
            return Ok(());
        }
        *pos = seq;
        let Some(i) = self.deliveries.iter().position(|d| d.id == action && d.handed_to == Some(generation)) else { return Ok(()) };
        if r.evidence(generation, action) != (Evidence::Output { turn }) {
            return Ok(());
        }
        self.deliveries[i].turn = Some(turn);
        match self.deliveries[i].state {
            State::Taken => self.set(i, "21", State::Effect),
            State::Unknown => self.set(i, "25", State::Effect),
            // Its echo's own report was not read: the file shows the echo and the output.
            State::Handed => self.proved_output(i),
            _ => {}
        }
        Ok(())
    }

    /// The echo and the output a dead generation's file proves of a message, by their own
    /// rows: the echo makes it taken (11), the output in that turn makes it effect (21).
    fn proved_output(&mut self, i: usize) {
        if self.deliveries[i].state == State::Handed {
            self.set(i, "11", State::Taken);
        }
        self.set(i, "21", State::Effect);
    }

    /// B5's exclusion as the keeper holds it: among same-kind deliveries on one object, at
    /// most one is handed or taken.
    pub fn check(&self) -> Result<(), String> {
        let mut seen: HashMap<(Kind, Object), &str> = HashMap::new();
        for d in self.deliveries.iter().filter(|d| d.state.in_progress()) {
            if let Some(other) = seen.insert((d.kind, d.object()), &d.id) {
                return Err(format!("{other} and {} are both in progress on {:?}", d.id, d.object()));
            }
        }
        Ok(())
    }
}

/// Whether one move is an arrow of section 4 (the B2 states and the rows that change them):
/// what is known only grows, an end changes only from unknown to effect, and back to waiting
/// is only from handed.
pub fn allowed(m: &Moved) -> bool {
    use State::*;
    match (&m.from, &m.to) {
        (None, Waiting | Moot(_) | TakenBack | Effect) => true,
        (Some(Waiting), Handed | Moot(_) | TakenBack | Effect) => true,
        (Some(Handed), Waiting) => matches!(m.row, "14a" | "17"),
        (Some(Handed), Taken | Effect | NoEffect(_) | Unknown | Moot(_)) => true,
        (Some(Taken), Effect | NoEffect(_) | Unknown) => true,
        (Some(Unknown), Effect) => true,
        _ => false,
    }
}

/// An option's answer, as the daemon writes it.
pub fn option(id: &str) -> Value {
    serde_json::json!({"option": id})
}
