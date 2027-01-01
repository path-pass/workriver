//! One outstanding answer. The queue itself lives in the execution record.
use super::{Machine, oneshot};
use crate::{link::client, store::machine::Command};
use serde_json::{Value, json};

pub(super) enum Attempt { Saved, Retry, Blocked }

#[derive(Default)]
pub(super) struct Commands {
    last: Option<i64>,
    waiting: Option<oneshot::Sender<Value>>,
    blocked: Option<String>,
}

impl Commands {
    pub fn new(last: Option<i64>) -> Self { Self { last, ..Self::default() } }
}

#[derive(Debug)]
pub(crate) enum Unkept { Removed, Storage(String) }

impl From<String> for Unkept {
    fn from(why: String) -> Self { Self::Storage(why) }
}

pub(crate) struct Receipt(i64, Option<oneshot::Receiver<Value>>);

impl Receipt {
    pub async fn answer(self) -> Value {
        if let Some(rx) = self.1 && let Ok(value) = rx.await { return value }
        json!({"kept":self.0})
    }
}

impl Machine {
    // Called inside the child's identity check. The scheduler takes the
    // same lock before reading the head, never across an exchange.
    pub(crate) fn keep(&self, command: &Command) -> Result<Receipt,Unkept> {
        let mut q = self.commands.lock().unwrap();
        if self.is_removed() { return Err(Unkept::Removed) }
        let n = self.sidecars.record()?.keep(command)?;
        #[cfg(feature = "stand-in")]
        self.tap("kept");
        let wait = if q.last.replace(n).is_none() && self.link.borrow().is_some() {
            let (tx,rx) = oneshot::channel();
            q.waiting = Some(tx);
            Some(rx)
        } else { None };
        self.output.ready.notify_waiters();
        Ok(Receipt(n,wait))
    }

    /// An explicit 410 of the data service, on whichever entry. Under the lock `keep` checks
    /// it in, so nothing is kept after it.
    pub(crate) fn was_removed(&self) {
        let mut q = self.commands.lock().unwrap();
        q.waiting = None;
        self.code.removed();
        if !self.removed.send_replace(true) { tracing::warn!("this machine was removed: it takes no new work"); }
    }

    pub(crate) fn blocked(&self) -> Option<String> {
        self.commands.lock().unwrap().blocked.clone()
    }

    pub(super) fn command_ready(&self) -> bool {
        self.commands.lock().unwrap().last.is_some()
    }

    // Serialize the cut with both local commits. Closing the one-shot
    // answers with the number, including before the first turn is taken.
    pub(super) fn cut(&self) {
        let mut q = self.commands.lock().unwrap();
        self.link.send_replace(None);
        self.code.cut();
        q.waiting = None;
    }

    pub(super) async fn send_command(&self, table: &str) -> Attempt {
        let kept = self.commands.lock().unwrap().waiting.as_ref().is_none_or(oneshot::Sender::is_closed);
        let result: anyhow::Result<_> = async {
            let record = self.sidecars.record().map_err(anyhow::Error::msg)?;
            let row = record.pending().map_err(anyhow::Error::msg)?.expect("the queue has a head");
            #[cfg(feature = "stand-in")]
            self.tap(&format!("command {}",row.0));
            let socket = &self.socket;
            #[cfg(feature = "stand-in")]
            let relay = self.sidecars.gates().command_socket;
            #[cfg(feature = "stand-in")]
            let socket = relay.as_ref().unwrap_or(socket);
            let mut value = client::command(socket,&self.id,table,&row,kept).await?;
            value.as_object_mut().unwrap().remove("mark");
            Ok((record,row.0,value))
        }.await;
        #[cfg(feature = "stand-in")]
        self.tap("answered");
        if result.as_ref().is_err_and(|e| e.is::<client::Removed>()) {
            self.was_removed();
            return Attempt::Blocked
        }
        let mut q = self.commands.lock().unwrap();
        let waiter = q.waiting.take();
        // No notice went with a direct refusal. Replay it as kept if the
        // caller left or a cut already gave it the number.
        if !kept && let Ok((_,_,value)) = &result && value["refused"].is_string()
            && waiter.as_ref().is_none_or(oneshot::Sender::is_closed) { return Attempt::Retry }
        let saved = result.and_then(|(record,n,value)| {
            record.answer(n,&value.to_string()).map_err(anyhow::Error::msg)?;
            #[cfg(feature = "stand-in")]
            self.tap("stored-answer");
            if q.last == Some(n) { q.last = None; }
            q.blocked = None;
            if let Some(tx) = waiter { let _ = tx.send(value); }
            Ok(n)
        });
        let attempt = if let Err(error) = &saved {
            tracing::warn!(%error,"cannot send kept command");
            if error.is::<client::OrderError>() {
                q.blocked = Some(error.to_string());
                Attempt::Blocked
            } else { Attempt::Retry }
        } else { Attempt::Saved };
        drop(q);
        #[cfg(feature = "stand-in")]
        match &saved {
            Ok(n) => self.tap(&format!("saved {n}")),
            Err(e) => self.tap(&format!("unsaved {e}")),
        }
        attempt
    }
}
