//! The one push channel (page.md 21.2): `GET /api/changes`, server-sent events the page reads
//! by `fetch` with its bearer token (R22: the user's alone).
//!
//! Every connection is a new subscription (rule 4): it is registered before its first event,
//! which names the stream and the page machine, so a change committed after that event is
//! noticed. A notice carries no content: which owners' records changed, and where; in A1
//! the place is always "everywhere" (A7 names places). One pending notice a subscriber:
//! while the page is slow, notices join (kinds by union) and nothing queues. The
//! subscribers are fed by the owners' `watch`, connected once ([`Changes::connect`]).

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::stream::{self, Stream};
use serde_json::json;
use tokio::sync::Notify;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Called, Refusal, blocking};
use crate::access::{self, Action, Target, chat};
use crate::node::Parts;
use crate::{agents, ids, merges, projects, work};

/// One subscriber: its pending notice, and the wake-up of its connection.
struct Sub {
    pending: Mutex<BTreeSet<&'static str>>,
    ready: Notify,
}

/// The subscribers of this daemon's change stream.
#[derive(Default)]
pub struct Changes {
    subs: Mutex<Vec<Weak<Sub>>>,
}

impl Changes {
    /// Joins `kind` into every live subscriber's pending notice and wakes it.
    pub fn publish(&self, kind: &'static str) {
        let mut subs = self.subs.lock().unwrap_or_else(PoisonError::into_inner);
        subs.retain(|w| match w.upgrade() {
            Some(s) => {
                s.pending.lock().unwrap_or_else(PoisonError::into_inner).insert(kind);
                s.ready.notify_one();
                true
            }
            None => false,
        });
    }

    fn subscribe(&self) -> Arc<Sub> {
        let s = Arc::new(Sub { pending: Mutex::default(), ready: Notify::new() });
        self.subs.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(&s));
        s
    }

    /// The subscribers fed by every owner's `watch`, once for the daemon.
    pub fn connect(self: &Arc<Changes>, parts: &Parts) {
        let b = parts.b;
        let to = |kind: &'static str| {
            let c = Arc::clone(self);
            move || c.publish(kind)
        };
        let f = to("work");
        work::watch(b, Box::new(move |_| f()));
        let f = to("merges");
        merges::watch(b, Box::new(move |_| f()));
        let f = to("agents");
        agents::watch(b, Box::new(move |_| f()));
        let f = to("chat");
        workriver_chat::watch(b, Box::new(move |_| f()));
        let f = to("deliveries");
        parts.deliveries.watch(Box::new(move |_| f()));
        let f = to("projects");
        projects::ProjectsStore::watch(b, Box::new(move |_| f()));
    }
}

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/changes", get(changes))
}

/// `GET /api/changes` (R22).
async fn changes(State(e): State<Arc<Entry>>, called: Called) -> Result<Response, Refusal> {
    let entry = Arc::clone(&e);
    let hub: Option<workriver_chat::Hub> = blocking(move || {
        let b = entry.parts.b;
        Ok(b.read(|v| {
            let p = called.caller.principal(v)?;
            access::authorize(&p, Action::ReadChanges, &Target::none())?;
            Ok::<_, Refusal>(chat::hub(b, v).ok())
        })?)
    })
    .await?;
    // Registered before the first event is sent.
    let sub = e.changes.subscribe();
    let mut name = [0u8; 16];
    ids::random(&mut name);
    let first = json!({"stream": ids::hex(&name), "page_machine": hub.map(|h| json!({"n": h.n, "machine": h.machine.as_str()}))});
    Ok(Sse::new(events(sub, first.to_string())).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))).into_response())
}

fn events(sub: Arc<Sub>, first: String) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((sub, Some(first)), |(sub, first)| async move {
        if let Some(first) = first {
            return Some((Ok(Event::default().event("stream").data(first)), (sub, None)));
        }
        loop {
            sub.ready.notified().await;
            let kinds = std::mem::take(&mut *sub.pending.lock().unwrap_or_else(PoisonError::into_inner));
            if !kinds.is_empty() {
                let data = json!({"kinds": kinds.into_iter().collect::<Vec<_>>(), "places": "everywhere"});
                return Some((Ok(Event::default().event("change").data(data.to_string())), (sub, None)));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;

    use super::*;

    /// Commits while the page does not read join into one notice: the kinds by union, and
    /// nothing queued behind it.
    #[tokio::test]
    async fn a_commit_reaches_the_stream_once_joined() {
        let changes = Changes::default();
        let sub = changes.subscribe();
        let mut events = Box::pin(events(Arc::clone(&sub), "{}".into()));
        assert!(events.next().await.is_some(), "the first event");
        changes.publish("work");
        changes.publish("projects");
        changes.publish("work");
        let notice = events.next().await.unwrap().unwrap();
        let text = format!("{notice:?}");
        assert!(text.contains("projects") && text.contains("work"), "{text}");
        assert!(sub.pending.lock().unwrap().is_empty());
        let next = tokio::time::timeout(std::time::Duration::from_millis(200), events.next()).await;
        assert!(next.is_err(), "a second notice for joined commits");
        // A subscriber gone is let go at the next notice.
        drop(events);
        drop(sub);
        changes.publish("work");
        assert!(changes.subs.lock().unwrap().is_empty());
    }
}
