//! The agent's task (runtime.md 12.1 item 4): the one writer of what its sidecar says is so.
//!
//! [`Task::handle`] takes one event and handles it in one unit that reads the agent's row and
//! writes by runtime.md 12.3's table (and, for a notice that settles a delivery receipted on
//! another side, a unit of that side after it). It calls the runtime only after its unit
//! returned. It waits for nothing. The task's memory (the binding, the child it spawned) is
//! no record: a daemon that restarts makes new tasks, which observe first.

use std::time::SystemTime;

use workriver_chat::{Reason, Turn};

use super::*;

/// The daemon's memory of one agent: which connection is bound, which child it spawned.
#[derive(Debug)]
pub struct Task {
    agent: AgentId,
    /// The connection bound by the last `hello` it took, and that sidecar's generation.
    bound: Option<(Conn, u32)>,
    /// The sidecar child this daemon spawned and holds, and its generation.
    child: Option<(ChildId, u32)>,
    /// The generation this task spawned, whether or not its child still runs.
    spawned: Option<u32>,
    /// The generation that was `starting` when this daemon started: an earlier daemon may
    /// have spawned it, so it is observed before anything is spawned (runtime.md 12.2).
    unsure: Option<u32>,
    /// The child it spawned for this generation exited before its harness was reported up,
    /// with why, while the machine did not show that generation dead yet: kept until it does,
    /// and then the launch fails with it (runtime.md 12.1 item 5, X11).
    exited: Option<(u32, String)>,
}

/// What a handling leaves for the task's loop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Handled {
    /// It observed "not known": observe again at [`OBSERVE_AGAIN`] (runtime.md 12.2).
    pub observe_again: bool,
}

const QUIET: Handled = Handled { observe_again: false };
const AGAIN: Handled = Handled { observe_again: true };

/// What an in-progress delivery owed to the sidecar turned out to be when it was read.
enum Owed {
    Request(Request),
    /// Its message left P: chat ends it `input_lost` (chat.md 3.2).
    Lost(Side, DeliveryKey),
}

impl Task {
    /// The task of an agent first met while this daemon runs: every `starting` generation it
    /// sees was claimed after this daemon started, so none was spawned yet.
    pub fn new(agent: AgentId) -> Task {
        Task { agent, bound: None, child: None, spawned: None, unsure: None, exited: None }
    }

    /// The task of an agent found at the daemon's start; `starting` is the generation its row
    /// was `starting` at then, if it was.
    pub fn at_start(agent: AgentId, starting: Option<u32>) -> Task {
        Task { unsure: starting, ..Task::new(agent) }
    }

    pub fn agent(&self) -> &AgentId {
        &self.agent
    }

    /// The connection bound now, and its generation.
    pub fn bound(&self) -> Option<(Conn, u32)> {
        self.bound
    }

    /// Handles one event (runtime.md 12.1 item 4). A failure of any unit ends the binding
    /// the task holds (runtime.md 12.3: the sidecar says `hello` again and `owed` recovers
    /// what was owed) and is returned; the task's loop then observes again at
    /// [`OBSERVE_AGAIN`], so no failure is left with no event to wake it.
    pub fn handle<B>(&mut self, ag: &Agents<'_, B>, event: Event) -> Result<Handled, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let r = self.handle_one(ag, event);
        if r.is_err()
            && let Some((conn, _)) = self.bound.take()
        {
            ag.runtime.hang_up(conn);
        }
        r
    }

    fn handle_one<B>(&mut self, ag: &Agents<'_, B>, event: Event) -> Result<Handled, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        match event {
            Event::Connected { conn, generation, hello } => self.connected(ag, conn, generation, &hello),
            Event::Notice { conn, generation, notice } => {
                if self.bound != Some((conn, generation)) {
                    tracing::info!(agent = %self.agent, generation, ?conn, "a notice of a connection that is not bound now is dropped");
                    return Ok(QUIET);
                }
                // 12.3: a unit that fails ends the binding before another notice of it is
                // applied (`handle`); `hello` and `owed` recover what it carried.
                ag.apply(&self.agent, generation, &notice).map(|()| QUIET)
            }
            Event::Disconnected { conn } => {
                if self.bound.map(|(c, _)| c) != Some(conn) {
                    return Ok(QUIET);
                }
                self.bound = None;
                self.look(ag)
            }
            Event::ChildExited { child, error } => {
                // The exit of a child other than the one it holds changes nothing (12.1 item 4).
                let Some((_, generation)) = self.child.filter(|(c, _)| *c == child) else { return Ok(QUIET) };
                self.child = None;
                self.exited(ag, generation, error)
            }
            Event::Changed | Event::Deadline => self.changed(ag),
        }
    }

    /// S1: a `hello` binds its connection, in one unit with what it carries; then `owed`.
    fn connected<B>(&mut self, ag: &Agents<'_, B>, conn: Conn, generation: u32, hello: &Hello) -> Result<Handled, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let id = &self.agent;
        let taken = ag.b.write(&ag.mine(), |unit| {
            let Some(mut a) = ag.b.agent(O, B::view(unit), id)? else { return Ok(Err(format!("no agent {id} here"))) };
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation {
                return Ok(Err(format!("generation {generation} of agent {id} is not its present one")));
            }
            if a.accounted() {
                return Ok(Err(format!("the close of generation {generation} of agent {id} is accounted for")));
            }
            if a.state == AgentState::Stopped {
                return Ok(Err(format!("generation {generation} of agent {id} is known dead")));
            }
            let was = a.clone();
            if hello.session.is_some() {
                a.session = hello.session.clone();
            }
            if hello.runs_model.is_some() {
                a.runs_model = hello.runs_model.clone();
            }
            if hello.runs_version.is_some() {
                a.runs_version = hello.runs_version.clone();
            }
            // A row `starting` stays so: the launch completes on the first report that the
            // harness is up, after `owed` (12.1 item 5).
            if running(&a)
                && let Some(state) = hello.state
            {
                s2(&mut a, state, hello.turn);
            }
            if a != was {
                ag.b.update_agent(O, unit, &a)?;
            }
            Ok::<_, Error>(Ok(()))
        });
        match taken {
            Ok(Ok(())) => {
                self.bound = Some((conn, generation));
                self.publish(ag)?;
                Ok(QUIET)
            }
            Ok(Err(why)) => {
                tracing::info!(agent = %id, generation, why, "a hello is refused");
                ag.runtime.hang_up(conn);
                Ok(QUIET)
            }
            Err(e) => {
                ag.runtime.hang_up(conn);
                Err(e)
            }
        }
    }

    /// "A row that concerns this agent changed", or the task's deadline: with a sidecar bound,
    /// what is owed is published; without one, what the machine shows is observed. Either way
    /// what is left of a dead generation is settled from its file.
    fn changed<B>(&mut self, ag: &Agents<'_, B>) -> Result<Handled, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        if self.bound.is_some() {
            self.publish(ag)?;
            self.settle_gone(ag)?;
            return Ok(QUIET);
        }
        self.look(ag)
    }

    /// Publishes the whole set of what is owed to the bound sidecar, close first (12.1 item
    /// 2), read from the rows now. A delivery whose message left P is ended `input_lost`
    /// first, so the set the sidecar gets drops it.
    fn publish<B>(&mut self, ag: &Agents<'_, B>) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let Some((conn, generation)) = self.bound else { return Ok(()) };
        let owed = ag.owed(&self.agent, generation)?;
        let mut requests = Vec::new();
        for o in owed {
            match o {
                Owed::Request(r) => requests.push(r),
                Owed::Lost(side, key) => ag.b.write(&side, |unit| Ok::<_, Error>(ag.chat.reconciling(unit, key.clone())?))?,
            }
        }
        if !ag.runtime.publish(conn, &requests) {
            // The connection is gone: its end comes as an event and is observed then.
            tracing::info!(agent = %self.agent, ?conn, "what is owed could not be published");
        }
        Ok(())
    }

    /// With no sidecar bound (12.2): what the row says is owed of the daemon itself (a
    /// spawn), or what the machine shows of a generation that may have run.
    fn look<B>(&mut self, ag: &Agents<'_, B>) -> Result<Handled, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let Some(a) = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, &self.agent)?))? else { return Ok(QUIET) };
        if &a.machine != ag.me() {
            return Ok(QUIET);
        }
        let g = a.generation;
        let handled = match a.state {
            _ if a.accounted() => QUIET,
            AgentState::Starting => {
                if self.child.is_some_and(|(_, c)| c == g) {
                    // Its child runs: its `hello`, or its exit, comes as an event.
                    return Ok(QUIET);
                }
                if self.unsure != Some(g) && self.spawned != Some(g) {
                    // Claimed while this daemon ran and never spawned: nothing of it ran.
                    if a.fenced() {
                        ag.account(&self.agent, g, &CloseOutcome::default())?;
                    } else {
                        self.spawn(ag, &a)?;
                    }
                    return Ok(QUIET);
                }
                match ag.runtime.observe(&self.agent, g) {
                    Observed::NotKnown => AGAIN,
                    Observed::Dead if a.close_owed() => {
                        ag.account(&self.agent, g, &ag.dead_close(&self.agent, g))?;
                        QUIET
                    }
                    // The child this task spawned exited before its harness came up, and the
                    // generation is now known dead: the launch fails with that exit (X11).
                    Observed::Dead if self.exited.as_ref().is_some_and(|(e, _)| *e == g) => {
                        let why = self.exited.take().map(|(_, why)| why).unwrap_or_default();
                        ag.fail_launch(&self.agent, g, &why, false)?;
                        QUIET
                    }
                    Observed::Dead => {
                        // A launch that replaces a spawn known dead (12.4): a new generation,
                        // then its spawn, as for any claim.
                        if ag.reclaim(&self.agent, g)? {
                            return self.look(ag);
                        }
                        QUIET
                    }
                }
            }
            AgentState::Idle | AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota | AgentState::Lost => match ag.runtime.observe(&self.agent, g) {
                Observed::Dead => {
                    // With a close owed, the close finds it dead: its outcome is read before
                    // the unit, which records it only if the close is still owed there.
                    let outcome = a.close_owed().then(|| ag.dead_close(&self.agent, g));
                    ag.dead(&self.agent, g, outcome.as_ref())?;
                    QUIET
                }
                Observed::NotKnown => {
                    ag.lost(&self.agent, g)?;
                    AGAIN
                }
            },
            // Known dead: a close owed finds it dead.
            AgentState::Stopped if a.close_owed() => {
                ag.account(&self.agent, g, &ag.dead_close(&self.agent, g))?;
                QUIET
            }
            AgentState::Stopped | AgentState::Closed => QUIET,
        };
        self.settle_gone(ag)?;
        Ok(handled)
    }

    /// X25: the spawn of a claimed launch, from the unit that issues the generation's tokens,
    /// the last before it (12.1 item 5); then the child, outside the unit.
    fn spawn<B>(&mut self, ag: &Agents<'_, B>, a: &Agent) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let (id, g) = (&self.agent, a.generation);
        let launch = ag.b.write(&ag.mine(), |unit| {
            let view = B::view(unit);
            let now = ag.row(view, id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != g || now.fenced() || ag.team_stopped(view, &now)? {
                return Ok(None);
            }
            let approvals = projects::approvals_for(ag.b, view, &now.project, ag.me())?;
            // One live pair per generation: issuing ends any earlier pair of it.
            access::end(ag.b, unit, id, End::Reissued(g))?;
            let agent_token = access::issue(ag.b, unit, &access::Bound::Agent { agent: id.clone(), generation: g })?;
            let sidecar_token = access::issue(ag.b, unit, &access::Bound::Sidecar { agent: id.clone(), generation: g })?;
            Ok::<_, Error>(Some(Launch {
                agent: id.clone(),
                generation: g,
                role: now.role,
                project: now.project.clone(),
                intent: now.intent.clone(),
                name: now.name.clone(),
                harness: now.harness.clone(),
                model: now.model.clone(),
                dir: now.dir.clone(),
                approvals,
                resume: now.session.clone(),
                agent_token: agent_token.expose().to_string(),
                sidecar_token: sidecar_token.expose().to_string(),
            }))
        })?;
        let Some(launch) = launch else { return Ok(()) };
        self.spawned = Some(g);
        match ag.runtime.spawn(&launch) {
            Ok(child) => {
                self.child = Some((child, g));
                Ok(())
            }
            Err(f) => ag.fail_launch(id, g, &f.to_string(), f == Fail::HarnessMissing),
        }
    }

    /// The child this task spawned exited: before its harness was reported up the launch
    /// fails (X11), once the machine shows that generation dead; else what the machine shows is
    /// observed, unless a sidecar is still bound. OPEN: runtime.md 12.1 item 5 fails the launch
    /// on the child's exit alone; a harness the sidecar started may outlive it, and 12.2 lets
    /// nothing irreversible follow from "not known", so the generation is observed first and
    /// stays `starting` while it is not known dead. The exit and its error are kept until the
    /// generation is seen dead (`look`): the launch then fails with them, and never starts a
    /// new generation in its place.
    fn exited<B>(&mut self, ag: &Agents<'_, B>, generation: u32, error: Option<String>) -> Result<Handled, Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let a = ag.b.read(|view| Ok::<_, Error>(ag.b.agent(O, view, &self.agent)?))?;
        if let Some(a) = a
            && a.generation == generation
            && a.state == AgentState::Starting
            && !a.fenced()
        {
            let why = error.unwrap_or_else(|| "the sidecar exited before its harness came up".to_string());
            if ag.runtime.observe(&self.agent, generation) == Observed::NotKnown {
                self.exited = Some((generation, why));
                return Ok(AGAIN);
            }
            ag.fail_launch(&self.agent, generation, &why, false)?;
            return Ok(QUIET);
        }
        if self.bound.is_some() {
            return Ok(QUIET);
        }
        self.look(ag)
    }

    /// Deliveries of a generation known dead, still in progress, are settled from its file by
    /// the "gone" branch of inputs.md 1.4 (12.2): never while its sidecar is bound, and an
    /// unreadable file decides nothing.
    fn settle_gone<B>(&mut self, ag: &Agents<'_, B>) -> Result<(), Error>
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore,
    {
        let id = &self.agent;
        let bound = self.bound.map(|(_, g)| g);
        let gone = ag.b.read(|view| {
            let Some(a) = ag.b.agent(O, view, id)? else { return Ok(Vec::new()) };
            let dead = |g: u32| g < a.generation || (g == a.generation && (a.state == AgentState::Stopped || a.accounted()));
            let mut out = Vec::new();
            for side in ag.sides(view)? {
                for d in ag.chat.in_progress(view, &side)? {
                    if let Some((who, g)) = &d.receipt.target
                        && who == id
                        && dead(*g)
                        && bound != Some(*g)
                    {
                        out.push((side.clone(), d.key.clone(), *g));
                    }
                }
            }
            Ok::<_, Error>(out)
        })?;
        for (side, key, g) in gone {
            let t = Turn { agent: id.clone(), generation: g, n: 0 };
            match ag.runtime.recorded(id, g, &ActionId::delivery(&key)) {
                RecordRead::Unreadable => {}
                RecordRead::Found(Recorded::Done(How::Done(Done::Prompted { turn }))) => {
                    let t = Turn { n: turn, ..t };
                    ag.b.write(&side, |unit| ag.confirmed(ag.chat.confirm(unit, key.clone(), t.clone(), workriver_chat::Confirm::Handed)))?;
                }
                RecordRead::Found(Recorded::PossiblyIssued | Recorded::Done(How::InDoubt { .. })) => ag.end_delivery(&side, &key, Reason::AgentGone)?,
                RecordRead::Found(Recorded::Accepted | Recorded::Done(_) | Recorded::Closed(_)) | RecordRead::Absent => ag.end_delivery(&side, &key, Reason::NotIssued)?,
            }
        }
        Ok(())
    }
}

/// A process of it is believed to run, or its connection is gone and it is not known dead.
fn running(a: &Agent) -> bool {
    a.state.running() || a.state == AgentState::Lost
}

impl<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore> Agents<'_, B> {
    /// What is owed to `agent`'s sidecar of `generation`, read from the rows in one view:
    /// the close first, then its deliveries in progress, then `inputs`' stops and answers.
    fn owed(&self, agent: &AgentId, generation: u32) -> Result<Vec<Owed>, Error> {
        self.b.read(|view| {
            let Some(a) = self.b.agent(O, view, agent)? else { return Ok(Vec::new()) };
            if a.generation != generation || a.accounted() {
                return Ok(Vec::new());
            }
            let mut out = Vec::new();
            if a.close_owed() {
                out.push(Owed::Request(Request { action: ActionId::close(agent, generation), generation, what: Asked::Close }));
            }
            // The recipient's scope was asked once, when the delivery was accepted (chat.md 3.2
            // and 5): publication does not ask it again, and reads the message as workriver.
            let scope = access_chat::scope(self.b, view, &Principal::workriver())?;
            for side in self.sides(view)? {
                for d in self.chat.in_progress(view, &side)? {
                    if d.receipt.target.as_ref() != Some(&(agent.clone(), generation)) {
                        continue;
                    }
                    if !d.message_here {
                        out.push(Owed::Lost(side.clone(), d.key));
                        continue;
                    }
                    let m = self.chat.full(view, &scope, d.key.message.clone())?;
                    let role = match &m.author {
                        workriver_chat::Author::Agent(by) => self.b.agent(O, view, by)?.map(|r| r.role),
                        _ => None,
                    };
                    out.push(Owed::Request(Request { action: ActionId::delivery(&d.key), generation, what: Asked::Prompt { text: m.form(role) } }));
                }
            }
            out.extend(self.others.owed(view, agent, generation)?.into_iter().map(Owed::Request));
            Ok(out)
        })
    }

    /// Applies one notice of `generation`'s bound sidecar: runtime.md 12.3's table in one
    /// unit of the agent's machine, then the delivery it settles in that delivery's side.
    fn apply(&self, agent: &AgentId, generation: u32, notice: &Notice) -> Result<(), Error> {
        let applied = self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), agent)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            // permissions.md 7.1, in the writing unit: its generation the present one, its
            // close not accounted for.
            if a.generation != generation || a.accounted() {
                return Ok(false);
            }
            self.rule(unit, a, notice)?;
            Ok::<_, Error>(true)
        })?;
        if !applied {
            tracing::info!(agent = %agent, generation, "a notice of a generation left, or closed, is dropped");
            return Ok(());
        }
        match notice {
            Notice::Outcome { action, how } => {
                let Some(key) = action.delivery_key() else { return Ok(()) };
                let side = self.delivery_side(agent, &key)?;
                // The receipt must name this agent and generation.
                if !self.receipt_targets(&side, &key, agent, generation)? {
                    tracing::info!(agent = %agent, %action, "an outcome settles no receipt of this agent's");
                    return Ok(());
                }
                match how {
                    How::Done(Done::Prompted { turn }) => {
                        let t = Turn { agent: agent.clone(), generation, n: *turn };
                        self.b.write(&side, |unit| self.confirmed(self.chat.confirm(unit, key.clone(), t.clone(), workriver_chat::Confirm::Handed)))?;
                    }
                    How::Done(other) => tracing::warn!(agent = %agent, %action, ?other, "a delivery's outcome that is not a prompt's"),
                    How::NotWritten(_) => self.end_delivery(&side, &key, Reason::NotIssued)?,
                    How::InDoubt { gone } => self.end_delivery(&side, &key, if *gone { Reason::AgentGone } else { Reason::NoEcho })?,
                }
            }
            Notice::TurnEnded { turn, by_action, posts, .. } => {
                if let Some(key) = by_action.as_ref().and_then(ActionId::delivery_key) {
                    let side = self.delivery_side(agent, &key)?;
                    let t = Turn { agent: agent.clone(), generation, n: *turn };
                    self.b.write(&side, |unit| Ok::<_, Error>(self.chat.turn_ended(unit, t.clone(), Some(key.clone()), *posts)?))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// runtime.md 12.3's table, in the notice's writing unit, for a row of the notice's
    /// generation whose close is not accounted for.
    fn rule(&self, unit: &mut B::Unit<'_>, mut a: Agent, notice: &Notice) -> Result<(), Error> {
        use AgentState as S;
        match notice {
            // S2, the first report that the harness is up: X11 completes the launch, unless a
            // close is owed (a fenced launch is never completed). Then S2 as for any state.
            Notice::State { state, turn, session, runs_model, runs_version } => {
                if a.state == S::Starting {
                    if a.close_owed() {
                        return Ok(());
                    }
                    a.session = session.clone().or(a.session.take());
                    a.runs_model = runs_model.clone().or(a.runs_model.take());
                    a.runs_version = runs_version.clone().or(a.runs_version.take());
                    self.settle_launch(unit, a.clone(), Ok(()))?;
                    a = self.row(B::view(unit), &a.id)?;
                }
                if running(&a) && s2(&mut a, *state, *turn) {
                    self.b.update_agent(O, unit, &a)?;
                }
            }
            // S2 `stopped`: with a close owed the close finds it dead; a row `starting`: X11
            // fails the launch; a running row becomes `stopped`.
            Notice::Stopped { reason } => {
                let g = a.generation;
                if a.close_owed() {
                    self.closed_in(unit, a, g, &CloseOutcome::default())?;
                } else if a.state == S::Starting {
                    let why = reason.clone().unwrap_or_else(|| "the harness did not come up".to_string());
                    self.settle_launch(unit, a, Err(why))?;
                } else if running(&a) {
                    a.state = S::Stopped;
                    a.state_since = SystemTime::now();
                    self.b.update_agent(O, unit, &a)?;
                    self.tell(unit, &a, &format!("Agent {} ({}) stopped: its harness exited.", a.name, a.id))?;
                }
            }
            // S2 `quota`: a row idle, working or blocked becomes `waiting_quota` and one
            // message goes; a row already `waiting_quota` takes `quota_until` and the harness
            // columns from the later notice and posts nothing.
            Notice::Quota { until } => {
                let entering = matches!(a.state, S::Idle | S::Working | S::Blocked);
                if !entering && a.state != S::WaitingQuota {
                    return Ok(());
                }
                if entering {
                    a.state = S::WaitingQuota;
                    a.state_since = SystemTime::now();
                }
                if until.is_some() || entering {
                    a.quota_until = until.clone().or(a.quota_until.take());
                }
                self.b.update_agent(O, unit, &a)?;
                if let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| h.harness == a.harness) {
                    self.b.put_harness(O, unit, &Harness { quota: Quota::Exhausted, quota_until: a.quota_until.clone(), quota_seen_at: Some(SystemTime::now()), ..h })?;
                }
                if entering {
                    let text = match &a.quota_until {
                        Some(t) => format!("Agent {} ({}) is waiting for quota until {t}.", a.name, a.id),
                        None => format!("Agent {} ({}) is waiting for quota.", a.name, a.id),
                    };
                    self.tell(unit, &a, &text)?;
                }
            }
            // S5 `busy`: nothing; the sidecar keeps the prompt.
            Notice::Busy { .. } => {}
            // S5 `outcome`: the row's `turn` and `working`, only when a prompt's outcome names
            // a turn above the row's; the receipt is X7's (after this unit). Another action's
            // outcome is `inputs`' evidence.
            Notice::Outcome { action, how } => {
                if action.delivery_key().is_none() {
                    let g = a.generation;
                    self.others.evidence(unit, &a.id, g, notice)?;
                }
                if let How::Done(Done::Prompted { turn }) = how
                    && a.state.running()
                    && *turn > a.turn
                {
                    a.turn = *turn;
                    a.state = S::Working;
                    a.state_since = SystemTime::now();
                    self.b.update_agent(O, unit, &a)?;
                }
            }
            // S6 `turn_ended`: `turn` upward only; `idle` only when that turn is not below the
            // row's and the row is working or blocked. Its evidence goes on whatever the row.
            Notice::TurnEnded { turn, .. } => {
                let g = a.generation;
                self.others.evidence(unit, &a.id, g, notice)?;
                if running(&a) && *turn >= a.turn {
                    let was = (a.state, a.turn);
                    a.turn = *turn;
                    if matches!(a.state, S::Working | S::Blocked) {
                        a.state = S::Idle;
                        a.state_since = SystemTime::now();
                    }
                    if (a.state, a.turn) != was {
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
            }
            // S7 `closed`: recorded once per generation.
            Notice::Closed { outcome } => {
                let g = a.generation;
                self.closed_in(unit, a, g, outcome)?;
            }
        }
        Ok(())
    }

    /// Whether the receipt of `key` on `side` names this agent and generation.
    fn receipt_targets(&self, side: &Side, key: &DeliveryKey, agent: &AgentId, generation: u32) -> Result<bool, Error> {
        self.b.read(|view| Ok::<_, Error>(self.chat.in_progress(view, side)?.into_iter().find(|d| &d.key == key).is_none_or(|d| d.receipt.target == Some((agent.clone(), generation)))))
    }

    /// A confirmation chat refused (the receipt is another turn's, or final) is logged: it is
    /// evidence the receipt does not take. A fault of the store is a fault.
    fn confirmed(&self, r: Result<(), workriver_chat::Error>) -> Result<(), Error> {
        match r {
            Ok(()) => Ok(()),
            Err(workriver_chat::Error::Refused(why)) => {
                tracing::info!(%why, "an echo confirms nothing");
                Ok(())
            }
            Err(workriver_chat::Error::Fault(f)) => Err(f.into()),
        }
    }

    /// A delivery in progress ends without a confirmation, in its side's unit.
    fn end_delivery(&self, side: &Side, key: &DeliveryKey, reason: Reason) -> Result<(), Error> {
        self.b.write(side, |unit| {
            if matches!(reason, Reason::NoEcho | Reason::AgentGone) {
                self.chat.reconciling(unit, key.clone())?;
            }
            Ok::<_, Error>(self.chat.end_unconfirmed(unit, key.clone(), reason)?)
        })
    }

    /// X11 in the caller's unit, for a row `starting`: on success the agent is idle with what
    /// its harness reported (already in `a`); on failure `stopped`, with the error as it is,
    /// and its teamlead or manager is told. A teamlead's team follows (`work::launched`).
    fn settle_launch(&self, unit: &mut B::Unit<'_>, mut a: Agent, outcome: Result<(), String>) -> Result<(), Error> {
        let me = self.me();
        a.state_since = SystemTime::now();
        match &outcome {
            Ok(()) => {
                a.state = AgentState::Idle;
                a.start_error = None;
                self.b.update_agent(O, unit, &a)?;
            }
            Err(why) => {
                a.state = AgentState::Stopped;
                a.start_error = Some(why.clone());
                self.b.update_agent(O, unit, &a)?;
                self.tell(unit, &a, &format!("Agent {} ({}) could not start: {why}", a.name, a.id))?;
            }
        }
        if a.role == Role::Teamlead
            && let Some(i) = &a.intent
        {
            work::launched(self.b, unit, &Principal::workriver(), me, i, outcome.as_ref().map(|_| ()).map_err(String::as_str))?;
        }
        Ok(())
    }

    /// X11's failure, in its own unit, while the row is still `starting` for that generation
    /// with no close owed: a spawn that could not start, or a child that exited first. A
    /// missing harness's row is updated with it.
    fn fail_launch(&self, id: &AgentId, generation: u32, why: &str, missing: bool) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::CompleteLaunch, &Target::agent(reference(&a)))?;
            if a.state != AgentState::Starting || a.generation != generation || a.fenced() {
                return Ok(());
            }
            if missing && let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| h.harness == a.harness) {
                self.b.put_harness(O, unit, &Harness { path: None, version: None, seen_at: SystemTime::now(), ..h })?;
            }
            self.settle_launch(unit, a, Err(why.to_string()))
        })
    }

    /// A `starting` generation observed dead with no close owed: a new generation is claimed,
    /// in a unit that finds the row still that claim (12.4). Whether it was claimed.
    fn reclaim(&self, id: &AgentId, generation: u32) -> Result<bool, Error> {
        self.b.write(&self.mine(), |unit| {
            let mut now = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != generation || now.fenced() {
                return Ok(false);
            }
            // Known dead: claimable as a stopped row is.
            now.state = AgentState::Stopped;
            new_generation(self.b, unit, now)?;
            Ok::<_, Error>(true)
        })
    }

    /// Observed dead (12.2): a running or lost row of that generation becomes `stopped`, or,
    /// with a close owed and its outcome read (`dead_close`), the close finds it dead and
    /// records `closed`. A close owed with no outcome read leaves it `stopped`: the fence's
    /// own change makes the task account for it from there.
    fn dead(&self, id: &AgentId, generation: u32, close: Option<&CloseOutcome>) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation || !running(&a) || a.accounted() {
                return Ok(());
            }
            if a.close_owed()
                && let Some(outcome) = close
            {
                return self.closed_in(unit, a, generation, outcome).map(drop);
            }
            a.state = AgentState::Stopped;
            a.state_since = SystemTime::now();
            self.b.update_agent(O, unit, &a)?;
            self.tell(unit, &a, &format!("Agent {} ({}) stopped: its process is gone.", a.name, a.id))
        })
    }

    /// Observed "not known" (12.2): a running row of that generation becomes `lost`; a row
    /// already `lost` stays. Never `idle` or `working`.
    fn lost(&self, id: &AgentId, generation: u32) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation || !a.state.running() || a.accounted() {
                return Ok(());
            }
            a.state = AgentState::Lost;
            a.state_since = SystemTime::now();
            self.b.update_agent(O, unit, &a)?;
            Ok::<_, Error>(())
        })
    }

    /// What the close of a generation known dead found (12.2): the outcome its sidecar
    /// recorded, if it recorded one before it died, and what the sweep of the generation's
    /// marker finds now. Read and swept before the unit that records it.
    fn dead_close(&self, id: &AgentId, generation: u32) -> CloseOutcome {
        let mut outcome = match self.runtime.recorded(id, generation, &ActionId::close(id, generation)) {
            RecordRead::Found(Recorded::Closed(o)) => o,
            _ => CloseOutcome::default(),
        };
        let left = self.runtime.reap(id, generation);
        outcome.ended.extend(left.ended);
        outcome.alive.extend(left.alive);
        outcome.unverifiable.extend(left.unverifiable);
        outcome
    }

    /// A close of `generation` known done (the generation never ran, or it is known dead):
    /// `closed` with its outcome, in its own unit.
    fn account(&self, id: &AgentId, generation: u32, outcome: &CloseOutcome) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            self.closed_in(unit, a, generation, outcome).map(drop)
        })
    }

    /// S7 in the caller's unit: `closed`, its outcome, its tokens ended, once per generation
    /// (an earlier generation's outcome in the row does not count). A close nobody accepted
    /// (the sidecar's own `closed`) is written as workriver's, its fence with it (N2 confirms a
    /// close by hand).
    fn closed_in(&self, unit: &mut B::Unit<'_>, mut a: Agent, generation: u32, outcome: &CloseOutcome) -> Result<bool, Error> {
        if a.generation != generation || a.accounted() {
            return Ok(false);
        }
        if !a.fenced() {
            a.closed_try = start_try(self.b, B::view(unit), &a)?;
            a.closed_by = Some(By::Workriver);
            a.closed_generation = Some(generation);
        }
        if a.state != AgentState::Closed {
            a.state = AgentState::Closed;
            a.state_since = SystemTime::now();
        }
        a.close_outcome = Some(outcome.json());
        self.b.update_agent(O, unit, &a)?;
        access::end(self.b, unit, &a.id, End::Closed)?;
        let left = outcome.alive.iter().chain(&outcome.unverifiable).map(|p| p.pid.to_string()).collect::<Vec<_>>();
        let text = if left.is_empty() { format!("Agent {} ({}) was closed.", a.name, a.id) } else { format!("Agent {} ({}) was closed; still there: {}.", a.name, a.id, left.join(", ")) };
        self.tell(unit, &a, &text)?;
        Ok(true)
    }

    /// The tasks a daemon starts with (runtime.md 12.7): one for each agent of this machine
    /// whose close is not accounted for, each knowing whether its row was `starting` then.
    pub fn tasks_at_start(&self) -> Result<Vec<Task>, Error> {
        let rows = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &AgentState::ALL)?))?;
        Ok(rows.into_iter().filter(|a| !a.accounted()).map(|a| Task::at_start(a.id.clone(), (a.state == AgentState::Starting).then_some(a.generation))).collect())
    }
}
