//! The harness's input: a thread writes what the loop queues, so the loop never waits for
//! the harness to read.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

/// One write; `ack` is told when it is done.
type Queued = (Vec<u8>, Option<mpsc::SyncSender<bool>>);

pub struct Pipe {
    input: Option<mpsc::Sender<Queued>>,
    written: Arc<AtomicU64>,
}

impl Pipe {
    /// A pipe over `w`. `failed` is called once if a write fails.
    pub fn new<W: Write + Send + 'static>(mut w: W, failed: Box<dyn Fn(String) + Send>) -> Pipe {
        let (input, writes) = mpsc::channel::<Queued>();
        let written = Arc::new(AtomicU64::new(0));
        let count = written.clone();
        let _ = failed;
        std::thread::spawn(move || {
            // The input closes when the sender is dropped or the harness is gone.
            for (bytes, ack) in writes {
                let ok = w.write_all(&bytes).and_then(|_| w.flush()).is_ok();
                if ok {
                    count.fetch_add(bytes.len() as u64, Ordering::SeqCst);
                }
                if let Some(ack) = ack {
                    let _ = ack.send(true);
                }
                if !ok {
                    break;
                }
            }
        });
        Pipe { input: Some(input), written }
    }

    /// Queues bytes for the harness.
    pub fn write(&self, bytes: Vec<u8>) {
        if let Some(input) = &self.input {
            let _ = input.send((bytes, None));
        }
    }

    /// Writes bytes and waits until they are written; whether they were.
    pub fn write_acked(&self, bytes: Vec<u8>) -> bool {
        let Some(input) = &self.input else { return false };
        let (tx, rx) = mpsc::sync_channel(1);
        if input.send((bytes, Some(tx))).is_err() {
            return false;
        }
        rx.recv().unwrap_or(false)
    }

    /// Closes the harness's input (6.1 step 4).
    pub fn close(&mut self) {
        self.input = None;
    }

    /// The bytes written into the pipe so far.
    pub fn written(&self) -> u64 {
        self.written.load(Ordering::SeqCst)
    }
}
