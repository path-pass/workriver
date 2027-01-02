//! `http` (code.md 4.3): the local listener's routes. A handler takes the parameters, calls
//! one module function and turns the result into an answer (page.md 21.2); what it calls
//! the modules on is what `node` put together ([`Entry`]).
//!
//! The table of routes is [`router`]: one line a file of routes, so that two slices add a
//! line each and never write the same function (page.md 21.3, the commit before the slices).
//! Every request passes [`answer::guard`] first.

pub mod answer;
pub(crate) mod response;
mod agent;
mod agents;
mod brief;
mod changes;
mod chat;
mod diff;
mod files;
mod head;
mod inputs;
mod intents;
mod jobs;
mod names;
mod needs;
mod outputs;
mod projects;
mod put_off;
mod rules;
mod schedules;
pub(crate) mod session;
mod shell;
pub(crate) mod sidecar;
mod team;
mod todos;
pub mod wire;

#[cfg(feature = "dev")]
pub(crate) use changes::Changes;

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::middleware::from_fn_with_state;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot, watch};

use crate::agents::sidecars::Attach;
use crate::node::Parts;

/// The routes share the assembled modules, subscribers and load samples.
pub struct Entry {
    pub parts: Parts,
    pub changes: Arc<changes::Changes>,
    /// Only the stand-in samples here. A linked machine has its own sampler.
    pub load: Arc<crate::metrics::Load>,
    /// Where the code of the lines is read.
    pub mirrors: Arc<crate::code::Disk>,
}

impl Entry {
    /// The entry over what `node` put together, made once per daemon; the change stream is
    /// fed by the owners' `watch` from here on.
    pub fn new(parts: Parts, load: Arc<crate::metrics::Load>, mirrors: Arc<crate::code::Disk>) -> Entry {
        let changes = Arc::new(changes::Changes::default());
        changes.connect(&parts);
        Entry { parts, changes, load, mirrors }
    }
}

/// How long a request's head may take to arrive, and how long a connection waits idle for
/// its next request.
pub const HEAD_WITHIN: Duration = Duration::from_secs(10);
/// How many connections are served at once (the page's, the command lines', the sidecars'),
/// each for its whole life, an upgraded one too ([`Admitted`]): past it a connection waits in
/// the system's backlog until one ends.
pub const MOST_CONNECTIONS: usize = 512;

/// Serves `listener` until `stop`: each connection under the budgets of the listener (its
/// heads within [`HEAD_WITHIN`], at most [`MOST_CONNECTIONS`] at once; [`answer::guard`] bounds
/// the bodies), then the connections are asked to end after the request they serve.
pub async fn serve(listener: tokio::net::TcpListener, entry: Arc<Entry>, runtime: Arc<dyn Attach>, stop: oneshot::Receiver<()>) {
    serve_within(listener, router(entry, runtime), stop, MOST_CONNECTIONS).await
}

/// The listener's stop covers upgraded machine sockets too. Their initial
/// deadline runs from accept, including the time spent on HTTP.
#[derive(Clone)]
pub(crate) struct Accepted {
    pub at: tokio::time::Instant,
    pub closed: watch::Receiver<()>,
}

pub(crate) trait Listener {
    type Stream: std::os::fd::AsFd + AsyncRead + AsyncWrite + Send + Unpin + 'static;
    fn accept(&self) -> impl Future<Output = std::io::Result<Self::Stream>> + Send;
}

impl Listener for tokio::net::TcpListener {
    type Stream = tokio::net::TcpStream;
    async fn accept(&self) -> std::io::Result<Self::Stream> { self.accept().await.map(|(io, _)| io) }
}

impl Listener for tokio::net::UnixListener {
    type Stream = tokio::net::UnixStream;
    async fn accept(&self) -> std::io::Result<Self::Stream> { self.accept().await.map(|(io, _)| io) }
}

/// [`serve`] of `app` with at most `most` connections at once.
pub(crate) async fn serve_within(listener: impl Listener, app: Router, stop: oneshot::Receiver<()>, most: usize) {
    let admit = Arc::new(Semaphore::new(most));
    let (closing, closed) = watch::channel(());
    tokio::pin!(stop);
    loop {
        let permit = tokio::select! {
            p = Arc::clone(&admit).acquire_owned() => p.expect("the admission is never closed"),
            _ = &mut stop => break,
        };
        let io = tokio::select! {
            a = listener.accept() => match a {
                Ok(io) => io,
                Err(e) => {
                    tracing::warn!(error = %e, "a connection could not be accepted");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
            _ = &mut stop => break,
        };
        let accepted = Accepted { at: tokio::time::Instant::now(), closed: closed.clone() };
        let router = TowerToHyperService::new(app.clone());
        let head = head::Head::default();
        let reading = head.clone();
        let service = hyper::service::service_fn(move |mut request: hyper::Request<hyper::body::Incoming>| {
            use hyper::service::Service;
            reading.accepted();
            request.extensions_mut().insert(accepted.clone());
            router.call(request)
        });
        let mut closed = closed.clone();
        tokio::spawn(async move {
            let mut b = hyper::server::conn::http1::Builder::new();
            b.timer(head.clone()).header_read_timeout(HEAD_WITHIN).max_buf_size(head::MAX_BUFFER);
            let socket = Admitted { io, head, queued: Default::default(), _permit: permit };
            let conn = b.serve_connection(TokioIo::new(socket), service).with_upgrades();
            tokio::pin!(conn);
            tokio::select! {
                _ = conn.as_mut() => {}
                _ = closed.changed() => {
                    conn.as_mut().graceful_shutdown();
                    let _ = conn.await;
                }
            }
        });
    }
    drop(closing);
}

/// A connection's socket with its place in the budget: the place goes with the socket, so a
/// connection upgraded to a WebSocket (a sidecar's), which hyper hands on with its socket and
/// stops serving, holds it until the socket closes, as every other connection does.
struct Admitted<S> {
    io: S,
    head: head::Head,
    queued: axum::body::Bytes,
    _permit: OwnedSemaphorePermit,
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Admitted<S> {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_shutdown(cx)
    }

    fn poll_write_vectored(self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[std::io::IoSlice<'_>]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }
}

/// The local listener's routes, one line a file of them.
pub fn router(entry: Arc<Entry>, runtime: Arc<dyn Attach>) -> Router {
    routes(sidecar::routes().layer(axum::Extension(runtime)).merge(reads(base_queries())), entry)
}

pub(crate) fn data_router(entry: Arc<Entry>, link: Arc<crate::link::server::Server>) -> Router {
    routes(projects::harnesses(link.clone()).merge(reads(queries())), entry).layer(axum::Extension(link))
}

pub(crate) fn commands(entry: Arc<Entry>) -> Router {
    // Share only the operations a machine may submit. No user or session routes.
    guarded(writes(), entry)
}

type Operation = (&'static str, axum::routing::MethodRouter<Arc<Entry>>);
type Operations = Vec<Operation>;

fn operations() -> impl Iterator<Item = Operation> {
    chat::posts().into_iter().chain(team::routes()).chain(intents::writes()).chain(todos::writes()).chain(rules::writes()).chain(schedules::writes())
}

fn base_queries() -> impl Iterator<Item = Operation> {
    intents::reads().into_iter().chain(projects::reads()).chain(todos::reads()).chain(agents::reads()).chain(chat::reads()).chain(outputs::reads())
}

// Only the data service can answer the brief, directly or through a machine.
fn queries() -> impl Iterator<Item = Operation> {
    base_queries().chain([("/api/brief", axum::routing::get(brief::read))])
}

fn reads(paths: impl Iterator<Item = Operation>) -> Router<Arc<Entry>> {
    paths.fold(Router::new(), |r,(path,method)| r.route(path,method))
}

#[derive(Clone)]
struct AgentRead;

pub(crate) fn agent_reads(entry: Arc<Entry>) -> Router {
    let files = reads(queries()).route(outputs::FILE, axum::routing::get(outputs::file)).route(files::FILE, axum::routing::get(files::attachment));
    guarded(files.layer(axum::Extension(AgentRead)), entry)
}

fn writes() -> Router<Arc<Entry>> {
    operations().fold(Router::new(), |r,(path,method)| r.route(path,method))
}

fn routes(router: Router<Arc<Entry>>, entry: Arc<Entry>) -> Router {
    let router = router
        .merge(session::routes())
        .merge(projects::routes())
        .merge(rules::routes())
        .merge(schedules::routes())
        .merge(jobs::routes())
        .merge(inputs::routes())
        .merge(agents::routes())
        .merge(chat::routes())
        .merge(changes::routes())
        .merge(diff::routes())
        .merge(files::routes())
        .merge(writes())
        .merge(names::routes())
        .merge(needs::routes())
        .merge(put_off::routes())
        .merge(shell::routes());
    guarded(router, entry)
}

fn guarded(router: Router<Arc<Entry>>, entry: Arc<Entry>) -> Router {
    router
        .layer(from_fn_with_state(Arc::clone(&entry), answer::guard))
        .with_state(entry)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use axum::extract::ws::WebSocketUpgrade;
    use axum::response::IntoResponse;
    use axum::routing::get;

    use super::*;

    /// Whether `c` gets an answer's first bytes within `within`.
    fn answered(c: &mut TcpStream, within: Duration) -> bool {
        c.set_read_timeout(Some(within)).unwrap();
        let mut b = [0u8; 64];
        matches!(c.read(&mut b), Ok(n) if n > 0)
    }

    /// A connection counts against the budget for its whole life, one upgraded to a WebSocket
    /// (a sidecar's) included: with a budget of one, an upgraded socket holds it until it
    /// closes, and only then is the next connection served.
    #[test]
    fn an_upgraded_connection_holds_its_place_until_it_closes() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = Router::new()
            .route(
                "/up",
                get(|u: WebSocketUpgrade| async move {
                    u.on_upgrade(|mut socket| async move {
                        while let Some(Ok(_)) = socket.recv().await {}
                    })
                    .into_response()
                }),
            )
            .route("/plain", get(|| async { "ok" }));
        let (stop, stopped) = oneshot::channel();
        let served = rt.spawn(serve_within(listener, app, stopped, 1));
        let mut up = TcpStream::connect(("127.0.0.1", port)).unwrap();
        up.write_all(b"GET /up HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").unwrap();
        up.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut head = [0u8; 12];
        up.read_exact(&mut head).unwrap();
        assert_eq!(&head, b"HTTP/1.1 101", "upgraded");
        let mut next = TcpStream::connect(("127.0.0.1", port)).unwrap();
        next.write_all(b"GET /plain HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
        assert!(!answered(&mut next, Duration::from_millis(700)), "a connection was served past the budget while an upgraded one is open");
        drop(up);
        assert!(answered(&mut next, Duration::from_secs(5)), "the place came back when the upgraded socket closed");
        let _ = stop.send(());
        rt.block_on(served).unwrap();
    }
}

#[cfg(test)]
mod idle;
