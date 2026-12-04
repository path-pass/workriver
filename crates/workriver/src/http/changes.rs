//! The one push channel (page.md 21.2): `GET /api/changes`, server-sent events the page reads
//! by `fetch` with its bearer token (R22: the user's alone).
//!
//! Every connection is a new subscription (rule 4): it is registered before its first event,
//! which names the stream and the page machine, so a change committed after that event is
//! noticed. A notice carries no content: which owners' records changed, and where (code.md
//! 4.5, "Notices that say where"): `{"kinds": [...], "places": "everywhere" | [{"project",
//! "intent"?, "conversation"?, "agent"?}, ...]}`, a conversation by its thread's root. One
//! pending notice a subscriber: while the page is slow, notices join (kinds by union, places
//! by union, to "everywhere" past 32) and nothing queues. The subscribers are fed by the
//! owners' `watch`, connected once ([`Changes::connect`]).

use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::stream::{self, Stream};
use serde_json::{Map, Value, json};
use tokio::sync::Notify;
use workriver_unit::{Backend, Place, Where, Within};

use super::Entry;
use super::answer::{Called, Refusal, blocking};
use crate::access::{self, Action, Target, chat};
use crate::node::Parts;
use crate::{agents, ids, merges, projects, work};

/// How many streams one session (one token) holds open at once: a tab is a stream, and a
/// browser holds about six connections to one origin.
pub const MOST_PER_SESSION: usize = 8;
/// How many streams the daemon holds open at once, all sessions together.
pub const MOST_STREAMS: usize = 64;

/// One subscriber: its pending notice, the wake-up of its connection, the session it belongs
/// to, and whether that session ended (its stream ends at its next wake-up).
struct Sub {
    pending: Mutex<Pending>,
    ready: Notify,
    session: String,
    ended: AtomicBool,
}

/// The notices a subscriber has not been sent yet, joined: the kinds and the places of each.
#[derive(Default)]
struct Pending {
    kinds: BTreeSet<&'static str>,
    places: Where,
}

/// The subscribers of this daemon's change stream, by a number of their own.
#[derive(Default)]
pub struct Changes {
    subs: Mutex<HashMap<u64, Weak<Sub>>>,
    next: AtomicU64,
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
    /// Joins `kind` at `places` into every live subscriber's pending notice and wakes it. A
    /// kind with no place is everywhere before it joins, so another notice's places joined to
    /// it never narrow it (a notice says more, never fewer).
    pub fn publish(&self, kind: &'static str, places: &Where) {
        let places = if places.is_nowhere() { &Where::Everywhere } else { places };
        let subs = self.subs.lock().unwrap_or_else(PoisonError::into_inner);
        for s in subs.values().filter_map(Weak::upgrade) {
            let mut pending = s.pending.lock().unwrap_or_else(PoisonError::into_inner);
            pending.kinds.insert(kind);
            pending.places.join(places.clone());
            drop(pending);
            s.ready.notify_one();
        }
    }

    /// The session `token` ended (signed out): its streams end, idle or not.
    pub fn end_session(&self, token: &str) {
        let subs = self.subs.lock().unwrap_or_else(PoisonError::into_inner);
        for s in subs.values().filter_map(Weak::upgrade).filter(|s| s.session == token) {
            s.ended.store(true, Ordering::SeqCst);
            s.ready.notify_one();
        }
    }

    /// A new subscription of the session `token`, registered now, or the refusal past the
    /// bounds.
    fn subscribe(self: &Arc<Changes>, token: &str) -> Result<Held, Refusal> {
        let mut subs = self.subs.lock().unwrap_or_else(PoisonError::into_inner);
        let busy = || Refusal::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "http.too_many_streams", "too many change streams are open; close a tab and try again");
        if subs.len() >= MOST_STREAMS {
            return Err(busy());
        }
        if subs.values().filter_map(Weak::upgrade).filter(|s| s.session == token).count() >= MOST_PER_SESSION {
            return Err(busy());
        }
        let sub = Arc::new(Sub { pending: Mutex::default(), ready: Notify::new(), session: token.to_string(), ended: AtomicBool::new(false) });
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        subs.insert(n, Arc::downgrade(&sub));
        Ok(Held { sub, n, changes: Arc::clone(self) })
    }

    /// A subscription of the session `token`, opened only if `live` (the read that finds the
    /// session live and authorizes the stream) passes **after** it is registered. So the
    /// subscription and its session's end cannot miss each other: an end committed before
    /// `live` reads is seen by it and refuses; one committed after finds the subscription
    /// registered and ends it ([`Changes::end_session`] runs after the token's end commits).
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
            move |places: &Where| c.publish(kind, places)
        };
        let f = to("work");
        work::watch(b, Box::new(move |n| f(&n.places)));
        let f = to("merges");
        merges::watch(b, Box::new(move |n| f(&n.places)));
        let f = to("agents");
        agents::watch(b, Box::new(move |n| f(&n.places)));
        let f = to("chat");
        workriver_chat::watch(b, Box::new(move |n| f(&n.places)));
        let f = to("deliveries");
        parts.deliveries.watch(Box::new(move |n| f(&n.places)));
        let f = to("projects");
        projects::ProjectsStore::watch(b, Box::new(move |n| f(&n.places)));
    }
}

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/changes", get(changes))
}

/// `GET /api/changes` (R22). The page machine is read in the view that authorizes the
/// stream: none only when there is none; a failed read fails the handshake (never a stream
/// whose first event says "no page machine").
async fn changes(State(e): State<Arc<Entry>>, called: Called) -> Result<Response, Refusal> {
    let entry = Arc::clone(&e);
    let token = called.token.clone();
    // Registered first, then the session read live and the stream authorized in one view: a
    // sign-out between the two cannot leave it open ([`Changes::open`]). A caller refused
    // here held its place in the registry for that one read only. Registered before the
    // first event, so a change committed after that event is noticed.
    let (held, hub): (Held, Option<workriver_chat::Hub>) = blocking(move || {
        let b = entry.parts.b;
        entry.changes.open(&token, || {
            b.read(|v| {
                let p = called.caller.principal(v)?;
                access::authorize(&p, Action::ReadChanges, &Target::none())?;
                Ok::<_, Refusal>(chat::hub(b, v).map(Some).or_else(|e| if e.code() == "chat.no_page_machine" { Ok(None) } else { Err(e) })?)
            })
        })
    })
    .await?;
    let mut name = [0u8; 16];
    ids::random(&mut name);
    let first = json!({"stream": ids::hex(&name), "page_machine": hub.map(|h| json!({"n": h.n, "machine": h.machine.as_str()}))});
    Ok(Sse::new(events(held, first.to_string())).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))).into_response())
}

/// The events of one subscription: the first, then a notice per wake-up with something
/// pending; it ends when its session ends.
fn events(held: Held, first: String) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((held, Some(first)), |(held, first)| async move {
        if let Some(first) = first {
            if held.sub.ended.load(Ordering::SeqCst) {
                return None;
            }
            return Some((Ok(Event::default().event("stream").data(first)), (held, None)));
        }
        loop {
            if held.sub.ended.load(Ordering::SeqCst) {
                return None;
            }
            held.sub.ready.notified().await;
            if held.sub.ended.load(Ordering::SeqCst) {
                return None;
            }
            let pending = std::mem::take(&mut *held.sub.pending.lock().unwrap_or_else(PoisonError::into_inner));
            if !pending.kinds.is_empty() {
                let data = notice(pending);
                return Some((Ok(Event::default().event("change").data(data.to_string())), (held, None)));
            }
        }
    })
}

/// A pending notice as it is sent (it has a kind, so a place or everywhere: [`Changes::publish`]).
fn notice(pending: Pending) -> Value {
    let places = match pending.places {
        Where::At(places) => Value::Array(places.iter().map(place).collect()),
        Where::Everywhere => json!("everywhere"),
    };
    json!({"kinds": pending.kinds.into_iter().collect::<Vec<_>>(), "places": places})
}

/// A place on the wire: its project, its intent when it has one, and the one thread or agent
/// in it when it names one.
fn place(p: &Place) -> Value {
    let mut o = Map::new();
    o.insert("project".into(), json!(p.project.as_str()));
    if let Some(i) = &p.intent {
        o.insert("intent".into(), json!(i.as_str()));
    }
    match &p.within {
        Some(Within::Conversation(root)) => o.insert("conversation".into(), json!(root.as_str())),
        Some(Within::Agent(a)) => o.insert("agent".into(), json!(a.as_str())),
        None => None,
    };
    Value::Object(o)
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;

    use super::*;

    /// Commits while the page does not read join into one notice: the kinds by union, and
    /// nothing queued behind it.
    #[tokio::test]
    async fn a_commit_reaches_the_stream_once_joined() {
        let changes = Arc::new(Changes::default());
        let held = changes.subscribe("s").unwrap();
        let sub = Arc::clone(&held.sub);
        let mut events = Box::pin(events(held, "{}".into()));
        assert!(events.next().await.is_some(), "the first event");
        changes.publish("work", &Where::Everywhere);
        changes.publish("projects", &Where::Everywhere);
        changes.publish("work", &Where::Everywhere);
        let notice = events.next().await.unwrap().unwrap();
        let text = format!("{notice:?}");
        assert!(text.contains("projects") && text.contains("work"), "{text}");
        assert!(sub.pending.lock().unwrap().kinds.is_empty());
        let next = tokio::time::timeout(std::time::Duration::from_millis(200), events.next()).await;
        assert!(next.is_err(), "a second notice for joined commits");
    }

    fn project(n: u32) -> workriver_unit::ProjectId {
        workriver_unit::ProjectId::parse(&format!("0193a000-0000-7000-8000-{n:012}")).unwrap()
    }

    /// The next notice of `events`, as the page reads it.
    async fn next_notice(events: &mut (impl Stream<Item = Result<Event, Infallible>> + Unpin)) -> Value {
        let event = tokio::time::timeout(Duration::from_secs(5), events.next()).await.expect("a notice").unwrap().unwrap();
        let text = format!("{event:?}");
        // The event's debug form escapes its bytes: its data line ends at an escaped newline.
        let data = text.split("data: ").nth(1).expect("the data").split("\\n").next().unwrap();
        serde_json::from_str(&data.replace("\\\"", "\"")).unwrap_or_else(|e| panic!("{e}: {text}"))
    }

    /// Notices that join while the page does not read keep every place of each, the kinds of
    /// each, and say a place once; a thread and an agent go on the wire by their keys.
    #[tokio::test]
    async fn joined_notices_never_lose_a_place() {
        use workriver_unit::{AgentId, IntentId, MessageId};
        let changes = Arc::new(Changes::default());
        let mut events = Box::pin(events(changes.subscribe("s").unwrap(), "{}".into()));
        let _first = events.next().await.unwrap().unwrap();
        let (p, q) = (project(1), project(2));
        let i = IntentId::parse("0193a000-0000-7000-8000-000000000003").unwrap();
        let root = MessageId::parse("0193a000-0000-7000-8000-000000000004").unwrap();
        let agent = AgentId::parse("0193a000-0000-7000-8000-000000000005").unwrap();
        let in_i = Place::intent(p.clone(), Some(i.clone()));
        changes.publish("work", &Where::At([in_i.clone()].into()));
        changes.publish("chat", &Where::At([in_i.clone().with(Within::Conversation(root.clone())), Place::project(q.clone())].into()));
        changes.publish("agents", &Where::At([in_i.clone(), in_i.clone().with(Within::Agent(agent.clone()))].into()));
        let n = next_notice(&mut events).await;
        assert_eq!(n["kinds"], json!(["agents", "chat", "work"]));
        let places: BTreeSet<String> = n["places"].as_array().unwrap().iter().map(|p| p.to_string()).collect();
        let want: BTreeSet<String> = [
            json!({"project": p.as_str(), "intent": i.as_str()}),
            json!({"project": p.as_str(), "intent": i.as_str(), "conversation": root.as_str()}),
            json!({"project": p.as_str(), "intent": i.as_str(), "agent": agent.as_str()}),
            json!({"project": q.as_str()}),
        ]
        .iter()
        .map(|p| p.to_string())
        .collect();
        assert_eq!(places, want);
        // "Everywhere" joined into places is everywhere.
        changes.publish("work", &Where::At([in_i].into()));
        changes.publish("projects", &Where::Everywhere);
        assert_eq!(next_notice(&mut events).await["places"], json!("everywhere"));
    }

    /// A notice of a kind with no place says everywhere, also when another notice joins it
    /// before the page reads: the place it did not give is not lost to the other's.
    #[tokio::test]
    async fn a_notice_with_no_place_stays_everywhere_when_joined() {
        let changes = Arc::new(Changes::default());
        let mut events = Box::pin(events(changes.subscribe("s").unwrap(), "{}".into()));
        let _first = events.next().await.unwrap().unwrap();
        changes.publish("work", &Where::default());
        assert_eq!(next_notice(&mut events).await["places"], json!("everywhere"));
        changes.publish("work", &Where::default());
        changes.publish("chat", &Where::At([Place::project(project(1))].into()));
        let n = next_notice(&mut events).await;
        assert_eq!(n["kinds"], json!(["chat", "work"]));
        assert_eq!(n["places"], json!("everywhere"));
    }

    /// Past 32 places, joined over several notices, the notice says everywhere.
    #[tokio::test]
    async fn past_the_bound_it_says_everywhere() {
        let changes = Arc::new(Changes::default());
        let mut events = Box::pin(events(changes.subscribe("s").unwrap(), "{}".into()));
        let _first = events.next().await.unwrap().unwrap();
        let some = |from: u32, to: u32| Where::At((from..to).map(|n| Place::project(project(n))).collect());
        changes.publish("projects", &some(0, 20));
        changes.publish("work", &some(10, workriver_unit::MOST_PLACES as u32));
        assert_eq!(next_notice(&mut events).await["places"].as_array().map(Vec::len), Some(workriver_unit::MOST_PLACES));
        changes.publish("projects", &some(0, 20));
        changes.publish("work", &some(20, workriver_unit::MOST_PLACES as u32 + 1));
        assert_eq!(next_notice(&mut events).await["places"], json!("everywhere"));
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
                // The rest of the read that authorizes the stream (the page machine).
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

    /// An ended subscription sends nothing, not even its first event.
    #[tokio::test]
    async fn an_ended_subscription_sends_no_first_event() {
        let changes = Arc::new(Changes::default());
        let held = changes.subscribe("a").unwrap();
        changes.end_session("a");
        let mut events = Box::pin(events(held, "{}".into()));
        assert!(events.next().await.is_none());
    }

    /// Signing out ends the session's streams, an idle one too; another session's stays.
    #[tokio::test]
    async fn a_session_that_ends_ends_its_streams() {
        let changes = Arc::new(Changes::default());
        let mut mine = Box::pin(events(changes.subscribe("a").unwrap(), "{}".into()));
        let mut other = Box::pin(events(changes.subscribe("b").unwrap(), "{}".into()));
        assert!(mine.next().await.is_some() && other.next().await.is_some());
        changes.end_session("a");
        let ended = tokio::time::timeout(std::time::Duration::from_secs(2), mine.next()).await.expect("ended in time");
        assert!(ended.is_none(), "the stream ended");
        changes.publish("work", &Where::Everywhere);
        assert!(tokio::time::timeout(std::time::Duration::from_secs(2), other.next()).await.unwrap().is_some());
        drop(mine);
        assert_eq!(changes.subs.lock().unwrap().len(), 1);
    }
}
