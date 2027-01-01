//! A single final HTTP/1.1 answer. The caller chooses the body's limit.
use anyhow::{anyhow, bail, ensure};

pub(crate) const SMALL: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
#[error("the answer's body is too long")]
pub(crate) struct TooLong;

#[derive(Default)]
pub(crate) struct Reader(Vec<u8>);

impl Reader {
    pub(crate) fn push(&mut self, part: &[u8], most: usize) -> anyhow::Result<Option<(u16, Vec<u8>)>> {
        let Some((status,at,length,..)) = self.head(part)? else { return Ok(None) };
        let bytes = &mut self.0;
        ensure!(length <= most, TooLong);
        if bytes.len() < at + length {
            return Ok(None);
        }
        ensure!(bytes.len() == at + length, "the daemon sent more than its answer");
        Ok(Some((status, bytes.split_off(at))))
    }

    fn head(&mut self, part: &[u8]) -> anyhow::Result<Option<(u16,usize,usize,Option<&[u8]>,Option<&[u8]>)>> {
        ensure!(!part.is_empty(), "the daemon closed the connection before it answered");
        let bytes = &mut self.0;
        bytes.extend_from_slice(part);
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut answer = httparse::Response::new(&mut headers);
        let httparse::Status::Complete(at) = answer.parse(bytes)? else {
            ensure!(bytes.len() < SMALL, "the answer's head is too long");
            return Ok(None);
        };
        ensure!(at <= SMALL, "the answer's head is too long");
        let head = &bytes[..at];
        ensure!(head.starts_with(b"HTTP/1.1 ") && head.split_inclusive(|&b| b == b'\n').all(|line| line.ends_with(b"\r\n")), "invalid HTTP head");
        let status = answer.code.unwrap_or_default();
        ensure!(answer.version == Some(1) && (200..=599).contains(&status), "invalid HTTP version or status");
        let mut length = None;
        let (mut media, mut tag) = (None, None);
        for h in answer.headers.iter() {
            if h.name.eq_ignore_ascii_case("content-type") { media = Some(h.value); }
            if h.name.eq_ignore_ascii_case("etag") { tag = Some(h.value); }
            if h.name.eq_ignore_ascii_case("transfer-encoding") {
                bail!("unexpected transfer encoding");
            }
            if h.name.eq_ignore_ascii_case("content-length") {
                ensure!(length.is_none() && !h.value.is_empty() && h.value.iter().all(u8::is_ascii_digit), "invalid length");
                length = Some(std::str::from_utf8(h.value)?.parse::<usize>()?);
            }
        }
        let length = length.ok_or_else(|| anyhow!("missing length"))?;
        Ok(Some((status,at,length,media,tag)))
    }
}

// Deliver the bytes read with the head first. The stream, not the
// header reader, owns the socket and checks the very last byte.
pub(crate) async fn stream(mut socket: tokio::net::UnixStream) -> anyhow::Result<axum::response::Response> {
    use tokio::io::AsyncReadExt;
    use axum::{body::Body, response::Response};
    let mut reader = Reader::default();
    let mut buf = [0; 4096];
    let (status,at,length,media,tag) = loop {
        let n = socket.read(&mut buf).await?;
        if let Some(h) = reader.head(&buf[..n])? { break h }
    };
    let mut response = Response::builder().status(status).header("content-length",length).header("cache-control","no-store");
    if let Some(value) = media { response = response.header("content-type",value); }
    if let Some(value) = tag { response = response.header("etag",value); }
    let parts = futures_util::stream::try_unfold((socket,reader.0.split_off(at),length),
        |(mut socket,mut bytes,left)| async move {
            if bytes.is_empty() {
                bytes.resize(16384,0);
                let n = tokio::time::timeout(super::answer::POST_BUDGET.1,socket.read(&mut bytes)).await??;
                if n == 0 {
                    ensure!(left == 0, "short answer");
                    return Ok::<_,anyhow::Error>(None)
                }
                bytes.truncate(n);
            }
            ensure!(bytes.len() <= left, "extra answer bytes");
            let left = left - bytes.len();
            Ok(Some((bytes,(socket,Vec::new(),left))))
        });
    Ok(response.body(Body::from_stream(parts))?)
}
