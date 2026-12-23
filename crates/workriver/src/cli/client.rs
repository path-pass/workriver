//! One direct connection to the machine on this computer.
use std::{io::{Read, Write}, net::TcpStream, time::{Duration, Instant}};
use anyhow::{Context, bail};
use crate::access::Secret;
use serde_json::Value;

/// How long the command line waits for each answer of the daemon, from sending its request to
/// the answer's last byte: one deadline, however the answer comes.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// A receipt wraps the saved answer, with one body budget for its other fields and file names.
const RECEIPT_MOST: usize = crate::link::client::COMMAND_ANSWER_MOST + crate::http::answer::BODY_MOST;

/// One plain HTTP/1.1 connection to 127.0.0.1:`port`, opened directly: no proxy, whatever the
/// environment says, and nothing of it logged at any level (rule 2: no log carries the
/// credential). One request at a time, each answered within `within`, framed one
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
    #[cfg(test)]
    fn ask(&mut self, head: &str, port: u16) -> anyhow::Result<(u16, Vec<u8>)> {
        self.exchange(head, port, &[], crate::http::response::SMALL, true)
    }

    fn exchange(&mut self, head: &str, port: u16, body: &[u8], most: usize, timed: bool) -> anyhow::Result<(u16, Vec<u8>)> {
        let until = Instant::now() + self.within;
        let text = format!("{head}\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\n\r\n", body.len());
        self.stream.set_write_timeout(Some(self.left(until)?))?;
        self.stream.write_all(text.as_bytes()).context("the request could not be sent")?;
        self.stream.write_all(body)?;
        let mut reader = crate::http::response::Reader::default();
        let mut buf = [0; 4096];
        loop {
            if timed { self.stream.set_read_timeout(Some(self.left(until)?))?; }
            let n = self.stream.read(&mut buf)?;
            if let Some(answer) = reader.push(&buf[..n], most)? { return Ok(answer) }
        }
    }
}

pub(super) type Failure = (u8, String);

pub(super) fn ended() -> Failure { (1, "refused (not_authenticated)\nyour token ended: stop.".into()) }

pub(super) fn failed() -> Failure { (5, "the machine service did not return an answer".into()) }

/// Only failure to connect proves nothing was sent. Once connected the
/// machine may have committed the write even if no answer comes back.
pub(super) fn request(port: u16, token: &Secret, path: &str, media: &str, body: Option<&[u8]>) -> Result<Value,Failure> {
    let mut connection = Direct::open(port).map_err(|_| (3, "not reached: nothing was sent. If your shell is sandboxed, run workriver commands outside the sandbox.".to_string()))?;
    let method = if body.is_some() { "POST" } else { "GET" };
    let head = format!("{method} {path} HTTP/1.1\r\nAuthorization: Bearer {}\r\nContent-Type: {media}\r\nConnection: close",token.expose());
    let lost = || if body.is_some() { (5, "result unknown. Check workriver kept before sending another command.".into()) } else { failed() };
    // The machine has its own deadlines for the exchange with the data service.
    let (status, bytes) = connection.exchange(&head,port,body.unwrap_or_default(),RECEIPT_MOST,false)
        .map_err(|e| if body.is_none() && e.is::<crate::http::response::TooLong>() {
            (5,format!("the answer is larger than {} MiB: read it in parts", RECEIPT_MOST >> 20))
        } else { lost() })?;
    let reply: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let refusal = &reply["refused"];
    if status == 401 { return Err(ended()) }
    if status >= 500 {
        return Err((5, refusal["message"].as_str().unwrap_or("the machine service is unavailable").into()))
    }
    if status >= 400 {
        let text = match (refusal["kind"].as_str(),refusal["code"].as_str(),refusal["message"].as_str()) {
            (Some(k),Some(c),Some(m)) => format!("refused ({k}, {c}): {m}"),
            _ => format!("refused ({status})"),
        };
        return Err((1,text))
    }
    if status != 200 || reply.is_null() { return Err(lost()) }
    if body.is_some() {
        if let Some(n) = reply["kept"].as_i64() {
            return Err((4,format!("kept on this machine as number {n}; result not confirmed. Do not repeat it: workriver kept {n}")))
        }
        if let Some(reason) = refusal.as_str() { return Err((1,format!("refused: {reason}"))) }
        if reply.get("recorded").is_none() { return Err(lost()) }
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(status: u16, body: &str, write: bool) -> Result<serde_json::Value,(u8,String)> {
        let l = std::net::TcpListener::bind(("127.0.0.1",0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let token = Secret::sample();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut s = l.accept().unwrap().0;
                let mut sent = Vec::new();
                let mut buf = [0;1024];
                while !sent.ends_with(if write { b"\r\n\r\n{}" } else { b"\r\n\r\n" }) {
                    let n = s.read(&mut buf).unwrap();
                    assert_ne!(n,0);
                    sent.extend_from_slice(&buf[..n]);
                }
                assert!(sent.starts_with(if write { b"POST " } else { b"GET " }));
                if status != 0 {
                    write!(s,"HTTP/1.1 {status} reply\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
                }
            });
            request(port,&token,"/api/chat","application/json",write.then_some(b"{}"))
        })
    }

    #[test]
    fn kept_is_not_a_confirmed_write() {
        let (code,text) = send(200,r#"{"kept":42}"#,true).unwrap_err();
        assert_eq!(code,4);
        assert!(text.contains("Do not repeat it: workriver kept 42"));
    }

    #[test]
    fn losing_the_answer_after_sending_is_not_a_failed_connection() {
        let (code,text) = send(0,"",true).unwrap_err();
        assert_eq!(code,5);
        assert!(text.contains("unknown") && text.contains("workriver kept"));
    }

    #[test]
    fn recorded_refused_and_unavailable_are_distinct() {
        assert_eq!(send(200,r#"{"recorded":"id","seq":1}"#,true).unwrap()["recorded"],"id");
        assert_eq!(send(200,r#"{"refused":"closed","seq":2}"#,true).unwrap_err().0,1);
        assert_eq!(send(422,r#"{"refused":{"kind":"invalid","code":"work.state","message":"done"}}"#,false).unwrap_err(),
            (1,"refused (invalid, work.state): done".into()));
        assert_eq!(send(503,"",false).unwrap_err().0,5);
        assert_eq!(send(500,r#"{"refused":{"message":"failed"}}"#,false).unwrap_err(),(5,"failed".into()));
    }
}

#[cfg(test)]
mod framing {
    use std::{io::Read, net::TcpListener, time::{Duration,Instant}};

    use super::Direct;
    use std::io::Write;

    /// A listener on a free port that answers one request on one connection with `answer`,
    /// a piece at a time with `gap` between pieces.
    fn answering(answer: Vec<Vec<u8>>, gap: Duration) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut got = Vec::new();
            let mut b = [0u8; 1024];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = c.read(&mut b).unwrap();
                if n == 0 {
                    return;
                }
                got.extend_from_slice(&b[..n]);
            }
            for piece in answer {
                if c.write_all(&piece).is_err() {
                    return;
                }
                std::thread::sleep(gap);
            }
            std::thread::sleep(Duration::from_millis(300));
        });
        port
    }

    fn ask(answer: &[u8]) -> anyhow::Result<(u16, Vec<u8>)> {
        let port = answering(vec![answer.to_vec()], Duration::ZERO);
        Direct::with(port, Duration::from_secs(5))?.ask("GET / HTTP/1.1", port)
    }

    /// One answer, framed one way: a single `Content-Length`. Anything else is refused, so
    /// that the command line and the sender never disagree where an answer ends.
    #[test]
    fn an_answer_framed_more_than_one_way_is_refused() {
        assert_eq!(ask(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap(), (200, b"ok".to_vec()));
        for bad in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nok"[..],
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: +2\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nContent-Length: 2, 2\r\n\r\nok",
            b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok",
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nokHTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
        ] {
            assert!(ask(bad).is_err(), "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn a_complete_head_over_the_limit_or_a_short_body_is_refused() {
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nX: ";
        let limit = format!("{head}{}\r\n\r\n", "a".repeat(65536 - head.len() - 4));
        assert_eq!(ask(limit.as_bytes()).unwrap(), (200, vec![]));
        assert!(ask(limit.replacen("X: ", "X: b", 1).as_bytes()).is_err());
        assert!(ask(b"HTTP/1.1 200 OK\r\nContent-Length: 65537\r\n\r\n").is_err());
        assert!(ask(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\no").is_err());
        assert!(ask(b"HTTP/1.1 200 OK\nContent-Length: 0\n\n").is_err());
    }

    /// One deadline for the whole answer: an answer that keeps coming a byte at a time does
    /// not hold the command line past it.
    #[test]
    fn a_slow_answer_ends_at_one_deadline() {
        let mut pieces = vec![b"HTTP/1.1 200 OK\r\n".to_vec()];
        pieces.extend((0..30).map(|_| b"X".to_vec()));
        pieces.push(b": y\r\nContent-Length: 0\r\n\r\n".to_vec());
        let port = answering(pieces, Duration::from_millis(100));
        let t = Instant::now();
        let got = Direct::with(port, Duration::from_secs(1)).unwrap().ask("GET / HTTP/1.1", port);
        assert!(got.is_err(), "answered past its deadline: {got:?}");
        assert!(t.elapsed() < Duration::from_millis(1800), "{:?}", t.elapsed());
    }

}
