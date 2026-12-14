//! A single final HTTP/1.1 answer. Both the head and body are bounded
//! at 64 KiB. The caller gives every read the remainder of one deadline.
use anyhow::{Context, anyhow, bail, ensure};

pub(crate) fn read(mut receive: impl FnMut(&mut [u8]) -> anyhow::Result<usize>) -> anyhow::Result<(u16, Vec<u8>)> {
    const LIMIT: usize = 64 * 1024;
    let mut bytes = Vec::new();
    let mut fill = |bytes: &mut Vec<u8>| -> anyhow::Result<()> {
        let mut buf = [0; 4096];
        let n = receive(&mut buf).context("the daemon's answer did not come")?;
        ensure!(n != 0, "the daemon closed the connection before it answered");
        bytes.extend_from_slice(&buf[..n]);
        Ok(())
    };
    loop {
        fill(&mut bytes)?;
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut answer = httparse::Response::new(&mut headers);
        let httparse::Status::Complete(at) = answer.parse(&bytes)? else {
            ensure!(bytes.len() < LIMIT, "the answer's head is too long");
            continue;
        };
        ensure!(at <= LIMIT, "the answer's head is too long");
        let head = &bytes[..at];
        ensure!(head.starts_with(b"HTTP/1.1 ") && head.split_inclusive(|&b| b == b'\n').all(|line| line.ends_with(b"\r\n")), "invalid HTTP head");
        let status = answer.code.unwrap_or_default();
        ensure!(answer.version == Some(1) && (200..=599).contains(&status), "invalid HTTP version or status");
        let mut length = None;
        for h in answer.headers.iter() {
            if h.name.eq_ignore_ascii_case("transfer-encoding") {
                bail!("unexpected transfer encoding");
            }
            if h.name.eq_ignore_ascii_case("content-length") {
                ensure!(length.is_none() && !h.value.is_empty() && h.value.iter().all(u8::is_ascii_digit), "invalid length");
                length = Some(std::str::from_utf8(h.value)?.parse::<usize>()?);
            }
        }
        let length = length.ok_or_else(|| anyhow!("missing length"))?;
        ensure!(length <= LIMIT, "the answer's body is too long");
        while bytes.len() < at + length {
            fill(&mut bytes)?;
        }
        ensure!(bytes.len() == at + length, "the daemon sent more than its answer");
        return Ok((status, bytes.split_off(at)));
    }
}
