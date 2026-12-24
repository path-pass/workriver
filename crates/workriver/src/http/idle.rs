//! The HTTP timer can wake before the socket reactor after a pause. Drive
//! the timer on its own clock while the socket's runtime stays parked.
use super::*;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use tokio::runtime::Builder;

const FIRST: &[u8] = b"GET / HTTP/1.1\r\nHost: local\r\n\r\n";
const NEXT: &[u8] = b"GET / HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n";

#[test]
fn tcp_answers_a_request_already_queued_at_idle_expiry() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    client.set_nodelay(true).unwrap();
    let (server, _) = listener.accept().unwrap();
    client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    server.set_nonblocking(true).unwrap();
    client.write_all(FIRST).unwrap();
    let reactor = Builder::new_current_thread().enable_io().build().unwrap();
    let server = reactor.block_on(async {
        let s = tokio::net::TcpStream::from_std(server).unwrap();
        s.readable().await.unwrap();
        s.writable().await.unwrap();
        s
    });
    queued(client, server, NEXT, true);
}

#[test]
fn unix_answers_a_request_already_queued_at_idle_expiry() {
    unix(NEXT, true);
}

#[test]
fn one_read_can_span_several_parser_buffers_and_include_a_body() {
    let request = format!("POST / HTTP/1.1\r\nHost: local\r\nConnection: close\r\nX-Pad: {}\r\nContent-Length: 4\r\n\r\nbody", "x".repeat(12000));
    unix(request.as_bytes(), true);
}

#[test]
fn an_incomplete_head_in_the_kernel_is_cut_at_idle_expiry() {
    unix(&NEXT[..NEXT.len()-1], false);
}

fn unix(next: &[u8], complete: bool) {
    let (mut client, server) = std::os::unix::net::UnixStream::pair().unwrap();
    // A local socket can have only 8 KiB of space. Queue the entire test
    // head without needing the parked runtime to drain any of it.
    rustix::net::sockopt::set_socket_send_buffer_size(&client, 32768).unwrap();
    rustix::net::sockopt::set_socket_recv_buffer_size(&server, 32768).unwrap();
    client.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    server.set_nonblocking(true).unwrap();
    client.write_all(FIRST).unwrap();
    let reactor = Builder::new_current_thread().enable_io().build().unwrap();
    let server = reactor.block_on(async {
        let s = tokio::net::UnixStream::from_std(server).unwrap();
        s.readable().await.unwrap();
        s.writable().await.unwrap();
        s
    });
    queued(client, server, next, complete);
}

// Supply one real socket. The second accept proves the first permit was released.
struct One<S> {
    socket: std::sync::Mutex<Option<S>>,
    released: Arc<tokio::sync::Notify>,
}

impl<S: AsFd + AsyncRead + AsyncWrite + Send + Unpin + 'static> Listener for One<S> {
    type Stream = S;
    async fn accept(&self) -> std::io::Result<S> {
        if let Some(socket) = self.socket.lock().unwrap().take() { return Ok(socket) }
        self.released.notify_one();
        std::future::pending().await
    }
}

fn queued(mut client: impl Read + Write, server: impl AsyncRead + AsyncWrite + AsFd + Send + Unpin + 'static, next: &[u8], complete: bool) {
    let socket = server.as_fd().try_clone_to_owned().unwrap();
    let clock = Builder::new_current_thread().enable_time().start_paused(true).build().unwrap();
    clock.block_on(async {
        let first = Arc::new(tokio::sync::Notify::new());
        let started = first.clone();
        let app = Router::new().route("/", axum::routing::get(move || {
            started.notify_one();
            async { "ok" }
        }).post(|body: String| async move { if body == "body" { "ok" } else { "bad" } }));
        let (_stop, stopped) = oneshot::channel();
        let released = Arc::new(tokio::sync::Notify::new());
        let listener = One { socket: std::sync::Mutex::new(Some(server)), released: released.clone() };
        let _task = tokio::spawn(serve_within(listener, app, stopped, 1));
        let start = tokio::time::Instant::now();
        first.notified().await;
        let mut reply = Vec::new();
        while !reply.ends_with(b"\r\n\r\nok") {
            let mut chunk = [0; 1024];
            let n = client.read(&mut chunk).unwrap();
            assert!(n > 0);
            reply.extend_from_slice(&chunk[..n]);
        }

        // Prove the next bytes are in the kernel before the clock moves.
        use rustix::event::{poll, PollFd, PollFlags, Timespec};
        use rustix::net::{recv, RecvFlags};
        client.write_all(next).unwrap();
        let mut fds = [PollFd::new(&socket, PollFlags::IN)];
        let guard = Timespec { tv_sec: 5, tv_nsec: 0 };
        assert_eq!(poll(&mut fds, Some(&guard)).unwrap(), 1);
        let mut head = vec![0; next.len()];
        assert_eq!(recv(&socket, &mut head[..], RecvFlags::PEEK).unwrap().0, next.len());
        assert_eq!(head, next);
        drop(socket);
        tokio::time::timeout(HEAD_WITHIN * 2, released.notified()).await.unwrap();
        assert_eq!(start.elapsed(), HEAD_WITHIN);
        reply.clear();
        client.read_to_end(&mut reply).expect("the queued request was reset at idle expiry");
        if complete {
            assert!(reply.starts_with(b"HTTP/1.1 200") && reply.ends_with(b"\r\n\r\nok"), "the queued request got no answer");
        } else {
            assert!(reply.is_empty());
        }
    });
}

// Keep a place occupied until hyper cuts an empty head or a trickle. Count
// bytes consumed by the server, so advancing time cannot skip a delivery.
#[tokio::test(start_paused = true)]
async fn idle_releases_the_place_at_the_deadline() {
    deadline(b"").await;
}

#[tokio::test(start_paused = true)]
async fn trickling_does_not_restart_the_deadline() {
    deadline(b"GET / HTT").await;
}

async fn deadline(bytes: &[u8]) {
    assert_eq!(MOST_CONNECTIONS, 512);
    assert_eq!(HEAD_WITHIN, Duration::from_secs(10));
    let (mut client, server) = tokio::net::UnixStream::pair().unwrap();
    let fd = server.as_fd().try_clone_to_owned().unwrap();
    let released = Arc::new(tokio::sync::Notify::new());
    let listener = One { socket: std::sync::Mutex::new(Some(server)), released: released.clone() };
    let (_stop, stopped) = oneshot::channel();
    let _task = tokio::spawn(serve_within(listener, Router::new(), stopped, 1));
    let start = tokio::time::Instant::now();
    for (i, byte) in bytes.iter().enumerate() {
        // Let the runtime arm the head timer before the first byte. Send one
        // byte at each virtual second from 1 through 9.
        tokio::time::sleep_until(start + Duration::from_secs(i as u64 + 1)).await;
        tokio::io::AsyncWriteExt::write_all(&mut client, &[*byte]).await.unwrap();
        while rustix::io::ioctl_fionread(&fd).unwrap() != 0 {
            assert!(start.elapsed() < HEAD_WITHIN);
            tokio::time::advance(Duration::from_millis(1)).await;
        }
    }
    tokio::time::timeout(HEAD_WITHIN * 2, released.notified()).await.unwrap();
    assert_eq!(start.elapsed(), HEAD_WITHIN);
}

#[tokio::test(start_paused = true)]
async fn expiry_reads_once_even_if_more_bytes_become_ready() {
    use futures_util::FutureExt;
    use hyper::rt::Timer;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::time::timeout;

    let (mut client, io) = tokio::net::UnixStream::pair().unwrap();
    let permit = Arc::new(Semaphore::new(1)).acquire_owned().await.unwrap();
    let head = head::Head::default();
    let mut alarm = head.sleep(HEAD_WITHIN);
    let mut stream = Admitted { io, head: head.clone(), queued: Default::default(), _permit: permit };
    // Hyper polls the timer just after a pending read. Pause between
    // those two polls with the bytes in the kernel before expiry.
    let mut part = [0; 2];
    assert!(stream.read(&mut part).now_or_never().is_none());
    client.write_all(NEXT).await.unwrap();
    assert_eq!(rustix::io::ioctl_fionread(&stream.io).unwrap(), NEXT.len() as u64);
    // Let the paused runtime fire the registered timer before the next poll.
    tokio::time::sleep(HEAD_WITHIN).await;
    assert!(alarm.as_mut().now_or_never().is_none(), "timer closed before the final read");
    timeout(HEAD_WITHIN, stream.read_exact(&mut part)).await
        .expect("the expiry read did not return the start of the queued head").unwrap();
    assert_eq!(&part, &NEXT[..2]);
    client.write_all(b"de").await.unwrap();
    stream.io.readable().await.unwrap();
    let mut rest = [0; NEXT.len() - 2];
    timeout(HEAD_WITHIN, stream.read_exact(&mut rest)).await
        .expect("the expiry read did not keep the rest of the queued head").unwrap();
    assert_eq!(rest, &NEXT[2..]);
    assert!(stream.read(&mut part).now_or_never().is_none());
    assert!(alarm.as_mut().now_or_never().is_some());
    // Only a parsed head lets the body or an upgrade read again.
    head.accepted();
    timeout(HEAD_WITHIN, stream.read_exact(&mut part)).await
        .expect("accepting the head did not resume socket reads").unwrap();
    assert_eq!(&part, b"de");
}
