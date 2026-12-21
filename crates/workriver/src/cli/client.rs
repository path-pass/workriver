//! One direct connection to the machine on this computer.
use std::{io::{Read, Write}, net::TcpStream, time::{Duration, Instant}};
use anyhow::{Context, bail};
use crate::access::Secret;

/// How long the command line waits for each answer of the daemon, from sending its request to
/// the answer's last byte: one deadline, however the answer comes.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// One plain HTTP/1.1 connection to 127.0.0.1:`port`, opened directly: no proxy, whatever the
/// environment says, and nothing of it logged at any level (rule 2: no log carries the
/// credential or the code). One request at a time, each answered within `within`, framed one
/// way; any other answer ends the connection (it is dropped with the error).
pub(crate) struct Direct {
    stream: TcpStream,
    within: Duration,
}

impl Direct {
    pub(crate) fn open(port: u16) -> anyhow::Result<Direct> {
        Direct::with(port, ANSWER_WITHIN)
    }

    pub(crate) fn with(port: u16, within: Duration) -> anyhow::Result<Direct> {
        let stream = TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), within).with_context(|| format!("nothing answers on 127.0.0.1:{port}"))?;
        Ok(Direct { stream, within })
    }

    /// What is left of the exchange's time at `until`, or the error that it is spent.
    fn left(&self, until: Instant) -> anyhow::Result<Duration> {
        match until.checked_duration_since(Instant::now()) {
            Some(d) if !d.is_zero() => Ok(d),
            _ => bail!("the daemon did not answer within {} s", self.within.as_secs_f32()),
        }
    }

    /// Sends `head` (the request line and its headers, without the blank line) and reads one
    /// answer: its status and its body. The answer is HTTP/1.1, final (not 1xx), framed by one
    /// `Content-Length` of digits alone and no `Transfer-Encoding`, and nothing follows it.
    #[cfg(feature = "dev")]
    pub(crate) fn ask(&mut self, head: &str, port: u16) -> anyhow::Result<(u16, Vec<u8>)> {
        self.exchange(head, port, &[], crate::http::response::SMALL)
    }

    fn exchange(&mut self, head: &str, port: u16, body: &[u8], most: usize) -> anyhow::Result<(u16, Vec<u8>)> {
        let until = Instant::now() + self.within;
        let text = format!("{head}\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\n\r\n", body.len());
        self.stream.set_write_timeout(Some(self.left(until)?))?;
        self.stream.write_all(text.as_bytes()).context("the request could not be sent")?;
        self.stream.write_all(body)?;
        let mut reader = crate::http::response::Reader::default();
        let mut buf = [0; 4096];
        loop {
            self.stream.set_read_timeout(Some(self.left(until)?))?;
            let n = self.stream.read(&mut buf)?;
            if let Some(answer) = reader.push(&buf[..n], most)? { return Ok(answer) }
        }
    }
}

pub(super) fn get(port: u16, token: &Secret, path: &str) -> anyhow::Result<serde_json::Value> {
    let head = format!("GET {path} HTTP/1.1\r\nAuthorization: Bearer {}\r\nConnection: close",token.expose());
    let (status, bytes) = Direct::open(port)?.exchange(&head,port,&[],5 * crate::http::answer::BODY_MOST)?;
    anyhow::ensure!(status==200,"request refused");
    Ok(serde_json::from_slice(&bytes)?)
}
