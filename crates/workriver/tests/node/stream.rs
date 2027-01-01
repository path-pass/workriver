use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// A change stream read as the page reads it: its events as they come.
pub struct Stream {
    pub reader: BufReader<TcpStream>,
    // A short read can split even a UTF-8 character within a line.
    line: Vec<u8>,
    name: String,
    data: String,
}

impl Stream {
    pub fn open(port: u16, token: &str) -> Result<Stream, Vec<u8>> {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(s, "GET /api/changes HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nAccept: text/event-stream\r\n\r\n").unwrap();
        let mut reader = BufReader::new(s);
        let mut head = Vec::new();
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0, "stream ended before its headers");
            if line == "\r\n" {
                break;
            }
            head.push(line);
        }
        let status: u16 = head[0].split_whitespace().nth(1).unwrap().parse().unwrap();
        if status != 200 {
            let mut rest = Vec::new();
            let _ = reader.read_to_end(&mut rest);
            let raw = [head.concat().into_bytes(), b"\r\n".to_vec(), rest].concat();
            return Err(raw);
        }
        Ok(Stream { reader, line: Vec::new(), name: String::new(), data: String::new() })
    }

    /// Other writes, including startup deliveries, can reach the stream first.
    pub fn change(&mut self, kind: &str) -> Value {
        self.change_by(kind, Instant::now() + Duration::from_secs(10))
    }

    pub fn change_by(&mut self, kind: &str, by: Instant) -> Value {
        loop {
            let event = self.next_by(Some(by)).expect("an event in time");
            if let Some(notice) = Self::changed(event, kind) { return notice }
        }
    }

    fn changed((event, notice): (String, Value), kind: &str) -> Option<Value> {
        assert_eq!(event, "change");
        notice["kinds"].as_array().unwrap().iter().any(|k| k == kind).then_some(notice)
    }

    pub fn try_next_change(&mut self, kind: &str) -> Option<Value> {
        Self::changed(self.try_next()?, kind)
    }

    pub fn try_next(&mut self) -> Option<(String, Value)> {
        self.next_by(Some(Instant::now() + Duration::from_millis(20)))
    }

    /// The next event that is not a keep-alive: its name and data. The body is chunked: the
    /// size lines are passed over.
    pub fn next(&mut self) -> (String, Value) {
        self.next_by(None).expect("an event in time")
    }

    fn next_by(&mut self, by: Option<Instant>) -> Option<(String, Value)> {
        use std::io::ErrorKind;
        if by.is_none() { self.reader.get_ref().set_read_timeout(Some(Duration::from_secs(20))).unwrap(); }
        loop {
            if let Some(end) = by {
                let left = end.checked_duration_since(Instant::now())?;
                if left.is_zero() { return None }
                self.reader.get_ref().set_read_timeout(Some(left)).unwrap();
            }
            match self.reader.read_until(b'\n', &mut self.line) {
                Ok(0) => panic!("stream ended before its event"),
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return None,
                Err(e) => panic!("reading the stream: {e}"),
            }
            let line = std::str::from_utf8(&self.line).unwrap().trim_end_matches(['\r', '\n']);
            if let Some(n) = line.strip_prefix("event:") {
                self.name = n.trim().to_string();
            } else if let Some(d) = line.strip_prefix("data:") {
                self.data.push_str(d.trim());
            } else if line.is_empty() && !self.name.is_empty() {
                self.line.clear();
                let data = serde_json::from_str(&self.data).unwrap();
                self.data.clear();
                return Some((std::mem::take(&mut self.name), data));
            }
            self.line.clear();
        }
    }
}
