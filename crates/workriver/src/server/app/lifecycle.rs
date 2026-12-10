// The service's life, in today's order: what start-up recovers from a previous run, the
// background read of other machines' repositories, the branches it watches, its poll of the
// runtime (a tick's steps as they have always run), and the stop.
use super::*;
use crate::server::commands::{review, shell};

/// How often the runtime's agents are read.
pub(in crate::server) const POLL: Duration = Duration::from_secs(2);

/// The changes that can change what is shown: a work tree's files (its own lock files too),
/// and in a git folder a ref, HEAD, packed-refs or an index (a `git add` changes what is
/// uncommitted); not git's own lock files there, its logs or its objects.
// ponytail: node_modules and target are skipped by name, not by .gitignore; check ignores if a repo tracks such a folder.
pub(in crate::server) fn worth_a_look(path: &Path) -> bool {
    let parts: Vec<_> = path.components().map(|c| c.as_os_str().to_string_lossy()).collect();
    if parts.iter().any(|p| p == "node_modules" || p == "target") {
        return false;
    }
    let Some(k) = parts.iter().position(|p| p == ".git") else { return true };
    let inner = &parts[k + 1..];
    let Some(name) = inner.last() else { return false };
    if name.ends_with(".lock") || inner.iter().any(|p| p == "logs" || p == "objects") {
        return false;
    }
    matches!(name.as_ref(), "HEAD" | "index" | "packed-refs") || inner.iter().any(|p| p == "refs")
}

/// Takes what the watcher found changed: the paths that can change what is shown
/// (`worth_a_look`) and git does not ignore (asked once per work tree they are in, the
/// deepest; a path in a git folder is never ignored) go to `marks`, for the next build to
/// read the units they are in again (`Cache::take_marks`). Whether there was any: then the
/// page is told.
pub(in crate::server) fn noticed<'a>(marks: &Mutex<views::Marks>, paths: impl Iterator<Item = &'a Path>) -> bool {
    let paths: Vec<PathBuf> = paths.filter(|p| worth_a_look(p)).map(real).collect();
    if paths.is_empty() {
        return false;
    }
    let roots = marks.lock().unwrap().watched.clone();
    let mut by: std::collections::HashMap<PathBuf, Vec<PathBuf>> = Default::default();
    let mut kept = vec![];
    for p in paths {
        let in_git = p.components().any(|c| c.as_os_str() == ".git");
        match roots.iter().filter(|r| p.starts_with(r)).max_by_key(|r| r.as_os_str().len()) {
            Some(r) if !in_git => by.entry(r.clone()).or_default().push(p),
            _ => kept.push(p),
        }
    }
    for (root, paths) in by {
        // Where git cannot tell (no work tree there), none is taken as ignored.
        let ignored = scan::ignored(&scan::Runner::Local, &root, &paths).unwrap_or_default();
        kept.extend(paths.into_iter().filter(|p| !ignored.contains(p)));
    }
    if kept.is_empty() {
        return false;
    }
    marks.lock().unwrap().paths.extend(kept);
    true
}

/// A changed path as the file system names its folder (symlinks resolved there), its last
/// part as the event named it: a symlink is its own entry, never what it points to.
pub(in crate::server) fn real(p: &Path) -> PathBuf {
    (|| Some(p.parent()?.canonicalize().ok()?.join(p.file_name()?)))().unwrap_or_else(|| p.to_path_buf())
}

impl App {
    /// Watches a unit's repository: its work tree, the work tree of its branch, and the
    /// git folder where refs move (`views::register`; one already followed is not again).
    pub(in crate::server) fn watch(&self, repo: &Path, branch: &str) {
        let here = scan::Runner::Local;
        let mut paths = vec![repo.to_path_buf()];
        paths.extend(scan::common_dir(&here, repo).ok());
        paths.extend(scan::worktree_of(&here, repo, branch).ok().flatten());
        for p in paths {
            views::register(&self.watcher, &self.marks, &p);
        }
    }

    /// Reads the runtime's agents; says "changed" when they differ, and marks delivered
    /// messages picked up when their receiver starts working.
    pub(in crate::server) fn poll(&self) {
        let mut now = self.runtime.agents().ok();
        // Where each seat is, against this read: before anything reads a screen.
        self.see_roots(now.as_deref());
        // A held question's new agent still not ready after its window waits for the user
        // (e.g. on a first-run prompt the runtime does not report): shown blocked.
        if let Some(now) = now.as_mut() {
            let at = std::time::Instant::now();
            let late: Vec<String> = self.held.lock().unwrap().iter().filter(|h| h.not_ready.is_some_and(|end| end <= at)).flat_map(|h| delivery::named(now, &h.to).into_iter().map(|a| a.session.clone())).collect();
            for a in now.iter_mut().filter(|a| a.state == AgentState::Unknown && late.contains(&a.session)) {
                a.state = AgentState::Blocked;
            }
        }
        // What the runtime misses, the screen may show: such an agent is counted as blocked.
        if let Some(now) = now.as_mut() {
            self.look_at_screens(now);
        }
        {
            let mut blocked = self.blocked.lock().unwrap();
            let still: Vec<&RuntimeAgent> = now.iter().flatten().filter(|a| a.state == AgentState::Blocked).collect();
            blocked.retain(|s, _| still.iter().any(|a| &a.session == s));
            for a in still {
                blocked.entry(a.session.clone()).or_insert_with(core::now);
            }
            let mut idle = self.idle_since.lock().unwrap();
            let still: Vec<&RuntimeAgent> = now.iter().flatten().filter(|a| matches!(a.state, AgentState::Idle | AgentState::Done)).collect();
            idle.retain(|s, _| still.iter().any(|a| &a.session == s));
            for a in still {
                idle.entry(a.session.clone()).or_insert_with(|| (core::now(), std::time::Instant::now()));
            }
        }
        let stalled = now.as_deref().is_some_and(|live| self.find_stalls(live));
        if let Some(live) = now.as_deref() {
            self.merge_reminders(live);
            self.idle_reminders(live);
        }
        let differs = {
            let mut live = self.live.lock().unwrap();
            let differs = *live != now;
            *live = now.clone();
            differs
        };
        let tunnels: Vec<(String, bool)> = self.machines.iter().flat_map(|m| m.states()).map(|m| (m.label, m.tunnel)).collect();
        let differs = differs || std::mem::replace(&mut *self.tunnels.lock().unwrap(), tunnels.clone()) != tunnels;
        let mut picked = vec![];
        self.pending.lock().unwrap().retain_mut(|p| {
            let to = p.delivery.to.as_deref();
            match now.as_ref().and_then(|l| l.iter().find(|a| Some(a.session.as_str()) == to)) {
                None => p.sent.elapsed() < WATCH,
                Some(a) if a.state == AgentState::Working && p.armed => {
                    picked.push(Body::DeliveryUpdated {
                        unit: p.unit.clone(),
                        task: p.task,
                        finding: p.finding.clone(),
                        chore: p.chore.clone(),
                        delivery: Delivery { step: DeliveryStep::Picked, ..p.delivery.clone() },
                    });
                    false
                }
                Some(a) => {
                    p.armed |= a.state != AgentState::Working;
                    p.sent.elapsed() < WATCH
                }
            }
        });
        let recorded = !picked.is_empty();
        for body in picked {
            if let Err(e) = self.store.lock().unwrap().record(&Principal::Service, body) {
                tracing::warn!("cannot record a pick-up: {e}");
            }
        }
        // Everything held is tried again against this read (`give`).
        if let Some(agents) = &now {
            let held = std::mem::take(&mut *self.held.lock().unwrap());
            for h in held {
                self.give(h, Ok(agents));
            }
            let gone = crate::server::conversations::gone_from(&mut self.seen_on.lock().unwrap(), agents, &self.readable(agents));
            *self.gone.lock().unwrap() = gone.clone();
            self.discussions_gone(&gone);
            self.discussions_over();
        }
        // Questions whose temporary agent has not answered in time.
        let now = std::time::Instant::now();
        let late: Vec<String> = self.deadlines.lock().unwrap().iter().filter(|(_, at)| *at <= now).map(|(id, _)| id.clone()).collect();
        for id in &late {
            let held = self.held.lock().unwrap().iter().find(|h| &h.question == id).map(|h| (h.name.clone(), h.not_ready.is_some()));
            let secs = self.waits.answer.as_secs();
            match held {
                // Its terminal stays: the user may be about to answer what it waits on.
                Some((name, true)) => self.drop_question(id, ReasonCode::NotReady, &format!("{name} never became ready for a prompt in {secs} seconds; the question never reached it, and its terminal was left open for you")),
                Some((name, false)) => self.fail_question(id, ReasonCode::Blocked, &format!("{name} waited for an answer in its terminal for {secs} seconds; the question never reached it")),
                None => self.fail_question(id, ReasonCode::Timeout, &format!("no answer within {secs} seconds")),
            }
        }
        let recorded = recorded || !late.is_empty();
        // Reviews of commands not given in time: their agents go.
        let late: Vec<String> = self.runs.lock().unwrap().iter().filter(|(_, r)| r.review.pending() && r.review.until.is_some_and(|u| u <= now)).map(|(id, _)| id.clone()).collect();
        for id in late {
            self.review_failed(&id, &format!("no review within {} seconds", self.waits.answer.as_secs()));
        }
        // Threads idle for too long: their temporary agent goes; the thread stays open.
        let gone: Vec<String> = {
            let mut idle = self.idle.lock().unwrap();
            let gone = idle.iter().filter(|(_, _, at)| *at <= now).map(|(_, name, _)| name.clone()).collect();
            idle.retain(|(_, _, at)| *at > now);
            gone
        };
        for name in gone {
            if let Err(e) = self.runtime.close(&name) {
                tracing::warn!("cannot close {name}: {e}");
            }
        }
        if differs || recorded || stalled {
            let _ = self.changed.send(());
        }
    }

    /// Repositories on other machines, read in the background (start-up; `kicked`: whenever
    /// a record touches one of their units).
    pub(in crate::server) fn read_remote(self: &Arc<Self>, shared: Arc<Mutex<views::Shared>>, kicked: std::sync::mpsc::Receiver<()>) {
        let app = self;
        // Repositories on other machines cannot be watched: they are read in the background,
        // every `REMOTE` and whenever a record touches one of their units, never while a request
        // waits; the page hears when something there changed.
        let remote = app.clone();
        let mut bg = Cache::following(app.machines.clone()).sharing(shared).remembering(app.home.join(crate::common::home::SCAN_CACHE).join(crate::common::home::SCAN_CACHE_REMOTE));
        bg.remote_reads = true;
        std::thread::spawn(move || {
            let mut wait = views::REMOTE;
            loop {
                match kicked.recv_timeout(wait) {
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    _ => while kicked.try_recv().is_ok() {},
                }
                if *remote.stopping.borrow() {
                    break;
                }
                let Ok(Some(state)) = got(remote.store.lock().unwrap().recorded()) else { continue };
                if !state.units.iter().any(|u| u.machine.is_some()) {
                    continue;
                }
                let started = std::time::Instant::now();
                let calls = workriver_scan::calls();
                let (changed, skipped) = views::refresh_remote(&state, &mut bg);
                // A machine not reachable yet (just started, reconnecting): looked at again soon.
                wait = if skipped { Duration::from_secs(1) } else { views::REMOTE };
                bg.save();
                let found = std::mem::take(&mut bg.merged_now);
                remote.record_merges(found);
                let ms = started.elapsed().as_millis() as u64;
                tracing::info!(target: "perf", kind = "remote_read", ms, recomputed = bg.recomputed, reused = bg.reused, git = workriver_scan::calls() - calls, changed, slow = ms >= crate::common::config::defaults::SLOW_MS);
                if changed {
                    let _ = remote.changed.send(());
                }
            }
        });
        let _ = app.remote_kick.send(());
    }

    /// What a previous run left: deliveries to watch again, questions and messages that lost
    /// their wait, temporary agents nobody will hear (start-up, in this order).
    pub(in crate::server) fn recover(self: &Arc<Self>) {
        let app = self;
        // A manager's start a previous run waited on has lost its wait: ended, never seated.
        app.end_left_starts();
        // Messages delivered before a restart are watched again; whether their receiver was seen
        // idle since is lost, so it must be seen not working first.
        let now = std::time::Instant::now();
        let pending: Vec<Pending> = got(app.store.lock().unwrap().delivered()).ok().flatten().unwrap_or_default().into_iter().map(|d| Pending { unit: d.unit, task: d.task, finding: d.finding, chore: d.chore, delivery: d.delivery, armed: false, sent: now }).collect();
        app.pending.lock().unwrap().extend(pending);
        // Questions left open by a previous run have lost their wait; close them. Not those of
        // a discussion: their answerer is the task's own agent, which goes on; one never given
        // is given now.
        let open = got(app.store.lock().unwrap().open_questions()).ok().flatten().unwrap_or_default();
        for id in open {
            app.fail_question(&id, ReasonCode::Restarted, "the service restarted while the question was open");
        }
        app.discussions_again();
        // Messages to a manager held by a previous run (its manager was waiting in its terminal) are lost.
        let held = got(app.store.lock().unwrap().held_messages()).ok().flatten().unwrap_or_default();
        for (id, copy) in held {
            app.message_not_delivered(&id, &copy, None, ReasonCode::Restarted, "the service restarted while the message waited for its manager");
        }
        // So are deliveries a previous run held for a receiver on a blind task: recorded as not
        // delivered, so the page says so and the user can send it again.
        let held = got(app.store.lock().unwrap().held_deliveries()).ok().flatten().unwrap_or_default();
        for d in held {
            let delivery = Delivery { step: DeliveryStep::NotDelivered, reason_code: Some(ReasonCode::Restarted), reason: Some("the service restarted while it was held for its receiver".into()), ..d.delivery };
            let body = Body::DeliveryUpdated { unit: d.unit, task: d.task, finding: d.finding, chore: d.chore, delivery };
            if let Err(e) = app.store.lock().unwrap().record(&Principal::Service, body) {
                tracing::warn!("cannot record a delivery: {e}");
            }
        }
        // ponytail: a thread's temporary agent from a previous run is closed rather than adopted;
        // the next question starts a new one with the thread so far.
        let left = got(app.store.lock().unwrap().thread_agents()).ok().flatten().unwrap_or_default();
        for name in left {
            let _ = app.runtime.close(&name);
        }
        // So is an agent a previous run started to review a command: what it would say is lost.
        let left: Vec<String> = app.runtime.agents().unwrap_or_default().into_iter().filter(|a| a.name.starts_with(&review::reviewer("")) && a.group.as_ref().is_some_and(|g| g.label == shell::GROUP)).map(|a| a.name).collect();
        for name in left {
            let _ = app.runtime.close(&name);
        }
    }

    /// Waits for the stop signal, then tells every part to stop.
    pub(in crate::server) async fn stop(self: Arc<Self>) {
        let app = self;
        stop_signal().await;
        tracing::info!("stopping: open requests get {} s", GRACE.as_secs());
        let _ = app.stopping.send(true);
        app.metrics.stop();
        if let Some(m) = &app.machines {
            m.stop_all();
        }
    }
}

/// How long open requests may finish once the service is told to stop.
pub(in crate::server) const GRACE: Duration = Duration::from_secs(2);

/// Returns at the first Ctrl-C or SIGTERM; a second one ends the process at once.
async fn stop_signal() {
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term => {}
    }
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            std::process::exit(130);
        }
    });
}
