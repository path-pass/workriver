//! The one push channel (page.md 21.2): `GET /api/changes`, server-sent events the page reads
//! by `fetch` with its bearer token (R22: the user's alone).
//!
//! Every connection is a new subscription (rule 4): it is registered before its first event,
//! which names the stream, so a change committed after that event is noticed. A notice carries
//! no content, only the kinds of the owners' records that changed (services.md 4.3, U21):
//! `{"kinds": [...]}`. One pending notice a subscriber: while the page is slow, notices join
//! (kinds by union) and nothing queues. The subscribers are fed by the owners' `watch`,
//! connected once ([`Changes::connect`]).

use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::stream::{self, Stream};
use serde::Serialize;
use ts_rs::TS;
use tokio::sync::Notify;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Called, Refusal, blocking};
use crate::access::{self, Action, Target};
use crate::node::Parts;
use crate::{agents, ids, inputs, jobs, merges, projects, work};

/// How many streams one session (one token) holds open at once: a tab is a stream, and a
/// browser holds about six connections to one origin.
pub const MOST_PER_SESSION: usize = 8;
/// How many streams the daemon holds open at once, all sessions together.
pub const MOST_STREAMS: usize = 64;

/// One subscriber: its pending notice, the wake-up of its connection, the session it belongs
/// to, and whether the service ended this stream.
struct Sub {
    pending: Mutex<BTreeSet<&'static str>>,
    ready: Notify,
    session: String,
    ended: AtomicBool,
}

impl Sub {
    /// Only the first of sign-out, a session check and shutdown explains the end.
    fn end(&self) -> bool {
        if self.ended.swap(true, Ordering::SeqCst) { return false }
        self.ready.notify_one();
        true
    }
}

/// The subscribers of this daemon's change stream, by a number of their own.
#[derive(Default)]
pub struct Changes {
    #[cfg(feature = "stand-in")]
    pub output_notice: Arc<std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>>,
    subs: Mutex<HashMap<u64, Weak<Sub>>>,
    next: AtomicU64,
    /// A machine's or an agent's row changed, or what keeps failing: [`Changes::tell_falls_due`]
    /// looks at its next moment again.
    machines: Notify,
}

/// A subscription held by its connection: dropped (the connection ends), its entry is
/// removed at once, not at the next notice.
struct Held {
    sub: Arc<Sub>,
    n: u64,
    changes: Arc<Changes>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.changes.subs.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.n);
    }
}

impl Changes {
    #[cfg(feature = "stand-in")]
    #[inline(never)]
    fn trace_output_notice(&self) {
        if let Some(notice) = self.output_notice.get() { notice(); }
    }

    /// Joins `kind` into every live subscriber's pending notice and wakes it.
    pub fn publish(&self, kind: &'static str) {
        #[cfg(feature = "stand-in")]
        if kind == "output" { self.trace_output_notice(); }
        let subs = self.subs.lock().unwrap_or_else(PoisonError::into_inner);
        for s in subs.values().filter_map(Weak::upgrade) {
            s.pending.lock().unwrap_or_else(PoisonError::into_inner).insert(kind);
            s.ready.notify_one();
        }
    }

    /// The session `token` ended (signed out): its streams end, idle or not.
    pub fn end_session(&self, token: &str) {
        self.end_streams(Some(token), "session ended");
    }

    /// The runtime may drop the connection without polling its stream again.
    pub(crate) fn shutdown(&self) {
        self.end_streams(None, "service shutdown");
    }

    fn end_streams(&self, token: Option<&str>, why: &'static str) {
        let subs = self.subs.lock().unwrap_or_else(PoisonError::into_inner);
        for s in subs.values().filter_map(Weak::upgrade) {
            if token.is_none_or(|t| s.session == t) && s.end() {
                tracing::info!(why, "a change stream ended");
            }
        }
    }

    /// A new subscription of the session `token`, registered now, or the refusal past the
    /// bounds.
    fn subscribe(self: &Arc<Changes>, token: &str) -> Result<Held, Refusal> {
        let mut subs = self.subs.lock().unwrap_or_else(PoisonError::into_inner);
        let busy = |why: &'static str| {
            tracing::info!(why, "a change stream was refused");
            Refusal::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "http.too_many_streams", "too many change streams are open; close a tab and try again")
        };
        if subs.len() >= MOST_STREAMS {
            return Err(busy("service stream limit"));
        }
        if subs.values().filter_map(Weak::upgrade).filter(|s| s.session == token).count() >= MOST_PER_SESSION {
            return Err(busy("session stream limit"));
        }
        let sub = Arc::new(Sub { pending: Mutex::default(), ready: Notify::new(), session: token.to_string(), ended: AtomicBool::new(false) });
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        subs.insert(n, Arc::downgrade(&sub));
        Ok(Held { sub, n, changes: Arc::clone(self) })
    }

    /// A subscription of the session `token`, opened only if `live` (the read that finds the
    /// session live and authorizes the stream) passes **after** it is registered. A later
    /// sign-out wakes the subscription. A password change or expiry is seen before the
    /// next notice or at the next keepalive.
    fn open<T>(self: &Arc<Changes>, token: &str, live: impl FnOnce() -> Result<T, Refusal>) -> Result<(Held, T), Refusal> {
        let held = self.subscribe(token)?;
        let got = live()?;
        Ok((held, got))
    }

    /// The subscribers fed by every owner's `watch`, once for the daemon.
    pub fn connect(self: &Arc<Changes>, parts: &Parts) {
        let b = parts.b;
        let to = |kind: &'static str| {
            let c = Arc::clone(self);
            move || c.publish(kind)
        };
        work::watch(b, Box::new(to("work")));
        merges::watch(b, Box::new(to("merges")));
        inputs::watch(b, Box::new(to("inputs")));
        let c = Arc::clone(self);
        agents::watch(b, Box::new(move || {
            c.publish("agents");
            c.look_again();
        }));
        let f = to("chat");
        workriver_chat::watch(b, Box::new(move |_| f()));
        parts.deliveries.watch(Box::new(to("deliveries")));
        let c = Arc::clone(self);
        projects::watch(b, Box::new(move || {
            c.publish("projects");
            c.look_again();
        }));
        assert!(parts.output.changed.set(Box::new(to("output"))).is_ok());
        jobs::watch(b, Box::new(to("jobs")));
        assert!(parts.jobs.changed.set(Box::new(to("jobs"))).is_ok());
    }

    pub(crate) fn look_again(&self) {
        self.machines.notify_one();
    }

    /// Tells the page the moment a machine has been cut off, or an agent gone, long enough to be
    /// a row of "needs you" ([`views::needs`]), or what kept failing did not come again: time
    /// alone brings it, so no write does. One timer, for the nearest such moment. It is apart from
    /// the consumer, which does nothing while paused.
    pub(crate) async fn tell_falls_due(self: Arc<Changes>, b: &'static crate::store::Sqlite, failing: &'static agents::failing::Failing) {
        let mut told = ids::machine_now();
        loop {
            let read = blocking(move || Ok(b.read(|v| crate::views::needs::fall_due(b, v))?)).await;
            let read = read.map(|due: Vec<_>| due.into_iter().chain(failing.gone_at()).collect::<Vec<_>>());
            let now = ids::machine_now();
            let wait = match read {
                Ok(due) => {
                    if due.iter().any(|at| *at > told && *at <= now) { self.publish("projects"); }
                    told = now;
                    due.into_iter().filter_map(|at| at.duration_since(now).ok()).filter(|left| !left.is_zero()).min()
                }
                // `told` stays: the read that succeeds tells of what fell due meanwhile.
                Err(_) => Some(Duration::from_secs(5)),
            };
            let timer = async {
                match wait {
                    Some(left) => tokio::time::sleep(left).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = self.machines.notified() => {}
                _ = timer => {}
            }
        }
    }

    /// A look moved an agent’s line, or something keeps failing or no longer does: no record changed.
    pub fn on_consumer(self: &Arc<Changes>, handle: &crate::agents::Handle) {
        let c = Arc::clone(self);
        handle.on_notice(Box::new(move |kind| {
            c.publish(kind);
            if kind == "agents" { c.look_again() }
        }));
    }
}

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/changes", get(changes))
}

/// `GET /api/changes` (R22).
async fn changes(State(e): State<Arc<Entry>>, called: Called) -> Result<Response, Refusal> {
    let entry = Arc::clone(&e);
    let token = called.token.clone();
    // Registered first, then the session read live and the stream authorized in one view: a
    // sign-out between the two cannot leave it open ([`Changes::open`]). A caller refused
    // here held its place in the registry for that one read only. Registered before the
    // first event, so a change committed after that event is noticed.
    let (held, ()) = blocking(move || {
        let b = entry.parts.b;
        entry.changes.open(&token, || {
            b.read(|v| {
                let p = called.caller.principal(v)?;
                access::authorize(&p, Action::ReadChanges, &Target::none())?;
                Ok::<_, Refusal>(())
            })
        })
    })
    .await?;
    let mut name = [0u8; 16];
    ids::random(&mut name);
    let first = serde_json::to_string(&Opened { stream: ids::hex(&name), build: super::shell::build().to_string() }).expect("a stream's name is text");
    let b = e.parts.b;
    let live = move |secret: &str| b.read(|v| access::live_token::<crate::store::Sqlite>(v, secret));
    Ok(Sse::new(events(held, first, live)).into_response())
}

/// The events of one subscription: the first, then a notice per wake-up with something
/// pending; it ends when its session ends.
fn events(
    held: Held,
    first: String,
    live: impl Fn(&str) -> Result<bool, workriver_unit::Fault> + Copy + Send + 'static,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let every = Duration::from_secs(15);
    let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    stream::unfold((held, Some(first), ticks), move |(held, first, mut ticks)| async move {
        let sub = &held.sub;
        if sub.ended.load(Ordering::SeqCst) { return None }
        if let Some(first) = first {
            return Some((Ok(Event::default().event("stream").data(first)), (held, None, ticks)));
        }
        let event = loop {
            tokio::select! {
                biased;
                _ = sub.ready.notified() => {
                    if sub.ended.load(Ordering::SeqCst) { return None }
                    let pending = std::mem::take(&mut *sub.pending.lock().unwrap_or_else(PoisonError::into_inner));
                    if pending.is_empty() { continue }
                    let data = serde_json::to_string(&notice(pending)).expect("a notice is names");
                    break Event::default().event("change").data(data)
                }
                _ = ticks.tick() => break Event::default().comment(""),
            }
        };
        let checking = sub.clone();
        // Keep the usual fault diagnostic even if shutdown already ended the stream.
        let current = blocking(move || Ok(live(&checking.session))).await
            .and_then(|read| read.map_err(Refusal::from));
        if !matches!(current, Ok(true)) && sub.end() {
            let why = if current.is_err() { "session read failed" } else { "session no longer valid" };
            tracing::info!(why, "a change stream ended");
        }
        if sub.ended.load(Ordering::SeqCst) { return None }
        Some((Ok(event), (held, None, ticks)))
    })
}

/// The first event of a stream (`stream`): its name, and the page build this service holds
/// (wire.md 3: a page of another build stops).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Opened {
    stream: String,
    build: String,
}

/// A notice as it is sent (`change`): its kinds, and nothing of where.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Notice {
    kinds: Vec<String>,
}

/// A pending notice as it is sent.
fn notice(kinds: BTreeSet<&'static str>) -> Notice {
    Notice { kinds: kinds.into_iter().map(str::to_string).collect() }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;
    use serde_json::{Value, json};

    use super::*;

    /// The next notice of `events`, as the page reads it.
    async fn next_notice(events: &mut (impl Stream<Item = Result<Event, Infallible>> + Unpin)) -> Value {
        let event = tokio::time::timeout(Duration::from_secs(5), events.next()).await.expect("a notice").unwrap().unwrap();
        let text = format!("{event:?}");
        // The event's debug form escapes its bytes: its data line ends at an escaped newline.
        let data = text.split("data: ").nth(1).expect("the data").split("\\n").next().unwrap();
        serde_json::from_str(&data.replace("\\\"", "\"")).unwrap_or_else(|e| panic!("{e}: {text}"))
    }

    /// Commits while the page does not read join into one notice: the kinds by union, and
    /// nothing queued behind it. On the wire a notice is its kinds alone.
    #[tokio::test]
    async fn a_commit_reaches_the_stream_once_joined() {
        let changes = Arc::new(Changes::default());
        let held = changes.subscribe("s").unwrap();
        let sub = Arc::clone(&held.sub);
        let mut events = Box::pin(events(held, "{}".into(), |_| Ok(true)));
        assert!(events.next().await.is_some(), "the first event");
        changes.publish("work");
        changes.publish("projects");
        changes.publish("work");
        assert_eq!(next_notice(&mut events).await, json!({"kinds": ["projects", "work"]}));
        assert!(sub.pending.lock().unwrap().is_empty());
        let next = tokio::time::timeout(std::time::Duration::from_millis(200), events.next()).await;
        assert!(next.is_err(), "a second notice for joined commits");
    }

    /// Of the notices with no write, only the one of what keeps failing wakes the timer; the page
    /// is told of each.
    #[tokio::test]
    async fn a_notice_of_another_kind_leaves_the_timer_asleep() {
        use futures_util::FutureExt;
        let (changes, handle) = (Arc::new(Changes::default()), crate::agents::Handle::new());
        changes.on_consumer(&handle);
        let mut events = Box::pin(events(changes.subscribe("s").unwrap(), "{}".into(), |_| Ok(true)));
        assert!(events.next().await.is_some(), "the first event");
        for (kind, woken) in [("code", false), ("projects", false), ("agents", true)] {
            handle.notice(kind);
            assert_eq!(changes.machines.notified().now_or_never().is_some(), woken, "{kind}");
            assert_eq!(next_notice(&mut events).await, json!({"kinds": [kind]}));
        }
    }

    /// What keeps failing and does not come again went by with no event and no write: the timer
    /// tells of it.
    #[tokio::test]
    async fn what_does_not_come_again_is_told_as_it_goes_by() {
        use crate::agents::{Event as Told, failing::{Failing, GONE, KEEPS, Same}};
        let dir = tempfile::tempdir().unwrap();
        let b: &'static crate::store::Sqlite = Box::leak(Box::new(crate::store::Sqlite::open_main(dir.path()).unwrap()));
        let failing: &'static Failing = Box::leak(Box::default());
        for _ in 0..KEEPS {
            failing.tried(Same::of(&Told::Changed, |_| None), false, ids::machine_now() - GONE + Duration::from_secs(1));
        }
        let changes = Arc::new(Changes::default());
        let mut events = Box::pin(events(changes.subscribe("s").unwrap(), "{}".into(), |_| Ok(true)));
        assert!(events.next().await.is_some(), "the first event");
        tokio::spawn(Arc::clone(&changes).tell_falls_due(b, failing));
        assert_eq!(next_notice(&mut events).await, json!({"kinds": ["projects"]}));
        assert_eq!(failing.since(ids::machine_now()), None);
    }

    /// A subscriber whose connection ended is removed then, with nothing published since.
    #[test]
    fn a_dead_subscriber_is_removed_when_it_dies() {
        let changes = Arc::new(Changes::default());
        for _ in 0..100 {
            let held = changes.subscribe("s").unwrap();
            drop(held);
        }
        assert!(changes.subs.lock().unwrap().is_empty());
    }

    /// Streams are bounded per session and in all.
    #[test]
    fn streams_are_bounded_per_session_and_in_all() {
        let changes = Arc::new(Changes::default());
        let mine: Vec<Held> = (0..MOST_PER_SESSION).map(|_| changes.subscribe("a").unwrap()).collect();
        assert_eq!(changes.subscribe("a").err().unwrap().status(), StatusCode::SERVICE_UNAVAILABLE);
        let others: Vec<Held> = (0..MOST_STREAMS - MOST_PER_SESSION).map(|n| changes.subscribe(&format!("s{}", n % 7)).unwrap()).collect();
        assert!(changes.subscribe("b").is_err(), "past the bound in all");
        drop(mine);
        assert!(changes.subscribe("a").is_ok());
        drop(others);
    }

    /// The service explains each end once. A tab closing its own stream is silent.
    #[tokio::test]
    async fn change_stream_end_reasons() {
        use std::io::{Read, Seek};

        let mut log = tempfile::tempfile().unwrap();
        let subscriber = tracing_subscriber::fmt().without_time().with_target(false).with_ansi(false)
            .with_max_level(tracing::Level::INFO).with_writer(log.try_clone().unwrap()).finish();
        // Other tests hit these same sites without a subscriber. Keep both
        // dispatchers registered so tracing checks interest per thread.
        let _silent = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
        let _guard = tracing::subscriber::set_default(subscriber);
        let changes = Arc::new(Changes::default());
        drop(changes.subscribe("private-tab").unwrap());

        let _signed_out = changes.subscribe("private-session").unwrap();
        changes.end_session("private-session");
        changes.end_session("private-session");
        for failed in [false, true] {
            let held = changes.subscribe("private-token").unwrap();
            let mut stream = Box::pin(events(held, "{}".into(), move |_| {
                if failed { Err(workriver_unit::Fault::new(workriver_unit::FaultKind::Unavailable, "database busy")) }
                else { Ok(false) }
            }));
            assert!(stream.next().await.is_some());
            changes.publish("work");
            assert!(stream.next().await.is_none());
        }

        streams_are_bounded_per_session_and_in_all();
        let _one = changes.subscribe("private-one").unwrap();
        let _two = changes.subscribe("private-two").unwrap();
        changes.shutdown();

        log.rewind().unwrap();
        let mut text = String::new();
        log.read_to_string(&mut text).unwrap();
        assert!(!text.contains("private"));
        assert_eq!(text.lines().filter(|line| line.contains("WARN") && line.contains("unavailable: database busy")).count(), 1, "{text}");
        let lines: Vec<_> = text.lines().filter(|line| line.contains("change stream")).collect();
        assert_eq!(lines.len(), 7, "{text}");
        for (line, why) in lines.iter().zip([
            "session ended", "session no longer valid", "session read failed",
            "session stream limit", "service stream limit", "service shutdown", "service shutdown",
        ]) {
            assert!(line.contains(why), "{line}");
            assert!(line.contains("INFO"), "{line}");
        }
    }

    /// A subscription and its session's end never miss each other: raced many times, every
    /// subscription that opened is one its session's end reached.
    #[test]
    fn a_subscription_never_misses_its_sessions_end() {
        use std::sync::Barrier;
        let mut missed = 0;
        for round in 0..400 {
            let changes = Arc::new(Changes::default());
            let alive = Arc::new(AtomicBool::new(true));
            let start = Arc::new(Barrier::new(2));
            let ending = {
                let (changes, alive, start) = (Arc::clone(&changes), Arc::clone(&alive), Arc::clone(&start));
                std::thread::spawn(move || {
                    start.wait();
                    std::thread::sleep(Duration::from_micros(round % 400));
                    // A sign-out: the session's token ends, then its streams.
                    alive.store(false, Ordering::SeqCst);
                    changes.end_session("s");
                })
            };
            start.wait();
            std::thread::sleep(Duration::from_micros(200));
            let opened = changes.open("s", || {
                let live = alive.load(Ordering::SeqCst);
                // The rest of the read that authorizes the stream.
                std::thread::sleep(Duration::from_micros(300));
                if live { Ok(()) } else { Err(Refusal::not_authenticated("access.ended", "signed out")) }
            });
            ending.join().unwrap();
            if let Ok((held, ())) = opened
                && !held.sub.ended.load(Ordering::SeqCst)
            {
                missed += 1;
            }
        }
        assert_eq!(missed, 0, "subscriptions that outlived their session's end");
    }

    #[test]
    fn sign_out_between_subscribe_and_read() {
        let changes = Arc::new(Changes::default());
        // Even if the read still sees its earlier snapshot, the post-commit
        // wake must reach the subscription before the first event.
        let (held, ()) = changes.open("s", || {
            changes.end_session("s");
            Ok(())
        }).unwrap();
        assert!(held.sub.ended.load(Ordering::SeqCst));
    }

    /// An ended subscription sends nothing, not even its first event.
    #[tokio::test]
    async fn an_ended_subscription_sends_no_first_event() {
        let changes = Arc::new(Changes::default());
        let held = changes.subscribe("a").unwrap();
        changes.end_session("a");
        let mut events = Box::pin(events(held, "{}".into(), |_| Ok(true)));
        assert!(events.next().await.is_none());
    }

    /// Signing out ends the session's streams, an idle one too; another session's stays.
    #[tokio::test]
    async fn a_session_that_ends_ends_its_streams() {
        let changes = Arc::new(Changes::default());
        let mut mine = Box::pin(events(changes.subscribe("a").unwrap(), "{}".into(), |_| Ok(true)));
        let mut other = Box::pin(events(changes.subscribe("b").unwrap(), "{}".into(), |_| Ok(true)));
        assert!(mine.next().await.is_some() && other.next().await.is_some());
        changes.end_session("a");
        let ended = tokio::time::timeout(std::time::Duration::from_secs(2), mine.next()).await.expect("ended in time");
        assert!(ended.is_none(), "the stream ended");
        changes.publish("work");
        assert!(tokio::time::timeout(std::time::Duration::from_secs(2), other.next()).await.unwrap().is_some());
        drop(mine);
        assert_eq!(changes.subs.lock().unwrap().len(), 1);
    }
}
