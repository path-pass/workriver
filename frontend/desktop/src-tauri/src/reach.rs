//! Whether the page service's URL answers (client.md 2): the client asks it itself, by the
//! system's own loader (`NSURLSession`), which goes through the proxies and trusts the
//! certificates the page's view does. Each ask has a session of its own, with nothing kept: no
//! cookie, no cache, and no connection of an earlier one, which could have died in the meantime.
//! It asks for the headers alone (`HEAD`): they are the answer, and a body, of any length, is not
//! taken.

use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSData, NSError, NSMutableURLRequest, NSString, NSURL, NSURLResponse, NSURLSession, NSURLSessionConfiguration};

/// Asks `url` once. Any answer is one, whatever its status: the view shows it as a browser does.
/// An error says why none came `within` the time.
pub fn ask(url: &str, within: Duration) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    autoreleasepool(|_| {
        let url = NSURL::URLWithString(&NSString::from_str(url)).ok_or("not an address")?;
        let request = NSMutableURLRequest::requestWithURL(&url);
        request.setHTTPMethod(&NSString::from_str("HEAD"));
        let config = NSURLSessionConfiguration::ephemeralSessionConfiguration();
        config.setTimeoutIntervalForRequest(within.as_secs_f64());
        config.setTimeoutIntervalForResource(within.as_secs_f64());
        let session = NSURLSession::sessionWithConfiguration(&config);
        let done = RcBlock::new(move |_: *mut NSData, answer: *mut NSURLResponse, error: *mut NSError| {
            // SAFETY: the loader's own objects, alive while it calls this, or null.
            let said = match (answer.is_null(), unsafe { error.as_ref() }) {
                (false, _) => Ok(()),
                (true, Some(e)) => Err(format!("{} ({} {})", e.localizedDescription(), e.domain(), e.code())),
                (true, None) => Err("no answer".to_string()),
            };
            let _ = tx.send(said);
        });
        // SAFETY: the block holds a channel's sender alone, which may be used on any thread.
        unsafe { session.dataTaskWithRequest_completionHandler(&request, &done) }.resume();
        // The session ends with its one ask.
        session.finishTasksAndInvalidate();
        Ok::<_, String>(())
    })?;
    // The loader keeps to the time itself; a little more is given to its word.
    rx.recv_timeout(within + Duration::from_secs(1)).unwrap_or_else(|_| Err("no answer in time".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    const WITHIN: Duration = Duration::from_secs(2);

    /// A server that gives each connection `answer`, and the requests it had.
    fn server(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = vec![0; 4096];
            let n = s.read(&mut got).unwrap();
            s.write_all(answer.as_bytes()).unwrap();
            String::from_utf8_lossy(&got[..n]).into_owned()
        });
        (url, t)
    }

    #[test]
    fn any_answer_is_one() {
        for answer in ["HTTP/1.1 200 OK\r\ncontent-length: 2\r\nset-cookie: a=b\r\n\r\nhi", "HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\n\r\n", "HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n"] {
            let (url, t) = server(answer);
            assert_eq!(ask(&url, WITHIN), Ok(()), "{answer}");
            let asked = t.join().unwrap().to_lowercase();
            assert!(asked.starts_with("head / http/1.1\r\n"), "{asked}");
            assert!(!asked.contains("\r\ncookie:"), "nothing of an earlier ask: {asked}");
        }
    }

    /// The headers are the answer: a body, however long, is neither waited for nor kept.
    #[test]
    fn a_body_without_an_end_is_not_read() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        let sent = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            assert!(s.read(&mut [0; 4096]).unwrap() > 0);
            s.set_write_timeout(Some(WITHIN * 2)).unwrap();
            s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\nconnection: close\r\n\r\n").unwrap();
            let some = vec![b'x'; 1 << 20];
            (0..1024).take_while(|_| s.write_all(&some).is_ok()).count()
        });
        let t = Instant::now();
        assert_eq!(ask(&url, WITHIN), Ok(()));
        assert!(t.elapsed() < WITHIN, "{:?}", t.elapsed());
        assert!(sent.join().unwrap() < 16, "MiB taken of it");
    }

    #[test]
    fn nothing_there_a_closed_connection_and_silence_are_no_answer() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        // Silence (the end of an ssh forward whose other end is gone): within its time.
        let t = Instant::now();
        assert!(ask(&format!("http://{addr}/"), WITHIN).is_err());
        assert!(t.elapsed() >= Duration::from_millis(1500) && t.elapsed() < WITHIN + Duration::from_secs(2), "{:?}", t.elapsed());
        drop(l);
        assert!(ask(&format!("http://{addr}/"), WITHIN).is_err(), "nothing listens");
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for s in l.incoming() {
                drop(s);
            }
        });
        assert!(ask(&format!("http://{addr}/"), WITHIN).is_err(), "accepted and closed, as ssh does");
        assert!(ask("not a url", WITHIN).is_err());
    }
}
