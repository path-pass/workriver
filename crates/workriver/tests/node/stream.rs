use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// A change stream read as the page reads it: its events as they come.
pub struct Stream {
    pub reader: BufReader<TcpStream>,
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
        Ok(Stream { reader })
    }

    /// Other writes, including startup deliveries, can reach the stream first.
    pub fn change(&mut self, kind: &str) -> Value {
        let by = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(notice) = self.next_change(kind, by) { return notice }
        }
    }

    /// Check one event, leaving the caller to decide whether to read another.
    pub fn next_change(&mut self, kind: &str, by: Instant) -> Option<Value> {
        let (event, notice) = self.next_by(Some(by));
        assert_eq!(event, "change");
        notice["kinds"].as_array().unwrap().iter().any(|k| k == kind).then_some(notice)
    }

    /// The next event that is not a keep-alive: its name and data. The body is chunked: the
    /// size lines are passed over.
    pub fn next(&mut self) -> (String, Value) {
        self.next_by(None)
    }

    fn next_by(&mut self, by: Option<Instant>) -> (String, Value) {
        let (mut name, mut data) = (String::new(), String::new());
        loop {
            let mut line = String::new();
            if let Some(end) = by {
                let left = end.checked_duration_since(Instant::now()).expect("no change in time");
                self.reader.get_ref().set_read_timeout(Some(left)).unwrap();
            }
            assert_ne!(self.reader.read_line(&mut line).expect("an event in time"), 0, "stream ended before its event");
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(n) = line.strip_prefix("event:") {
                name = n.trim().to_string();
            } else if let Some(d) = line.strip_prefix("data:") {
                data.push_str(d.trim());
            } else if line.is_empty() && !name.is_empty() {
                return (name, serde_json::from_str(&data).unwrap());
            }
        }
    }
}
