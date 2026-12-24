//! Hyper arms its HTTP/1 timer for each head, including the idle wait.
//! It tries the parser before polling the timer. After a pause the timer
//! can wake the task before Tokio reports socket readiness. Give that same
//! parser one nonblocking read at the deadline, independent of readiness.
use super::*;
use hyper::rt::{Sleep, Timer};
use std::os::fd::AsFd;
use std::sync::Mutex;
use std::time::Instant;

// Hyper's default HTTP/1 buffer (proto/h1/io.rs). Its first read may ask
// for only 8 KiB, so keep the rest of this one read for subsequent polls.
pub(super) const MAX_BUFFER: usize = 8192 + 4096 * 100;

#[derive(Default)]
enum State {
    #[default]
    Off,
    Until(Instant),
    Checked,
}

#[derive(Clone, Default)]
pub(super) struct Head(Arc<Mutex<State>>);

impl Timer for Head {
    fn now(&self) -> Instant { TokioTimer::new().now() }

    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Sleep>> {
        self.sleep_until(self.now() + duration)
    }

    fn sleep_until(&self, deadline: Instant) -> Pin<Box<dyn Sleep>> {
        *self.0.lock().unwrap() = State::Until(deadline);
        TokioTimer::new().sleep_until(deadline)
    }
}

impl Head {
    // Hyper has accepted the head. Bodies and upgraded sockets have their own rules.
    pub(super) fn accepted(&self) {
        *self.0.lock().unwrap() = State::Off;
    }
}

impl<S: AsyncRead + AsFd + Unpin> AsyncRead for Admitted<S> {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.queued.is_empty() {
            let mut state = this.head.0.lock().unwrap();
            match *state {
                // Hyper polls its original timer as soon as the parser needs more.
                State::Checked => return Poll::Pending,
                State::Until(at) if this.head.now() >= at => *state = State::Checked,
                _ => return Pin::new(&mut this.io).poll_read(cx, buf),
            }
            drop(state);
            let mut bytes = Vec::with_capacity(MAX_BUFFER);
            match rustix::io::read(&this.io, rustix::buffer::spare_capacity(&mut bytes)) {
                Ok(_) => this.queued = bytes.into(),
                Err(rustix::io::Errno::AGAIN) => return Poll::Pending,
                Err(e) => return Poll::Ready(Err(e.into())),
            }
        }
        let n = buf.remaining().min(this.queued.len());
        buf.put_slice(&this.queued.split_to(n));
        Poll::Ready(Ok(()))
    }
}
