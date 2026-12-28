//! An agent's own copies of the files it reads (machines.md section 6). The data service says
//! each time whether the agent may have the file; only then is a copy looked for here.
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use anyhow::Context;
use axum::{body::to_bytes, http::{HeaderName, StatusCode, Uri, header}, response::Response};
use sha2::{Digest, Sha256};
use workriver_sidecar::dir::{Policy, private};

use crate::{access::Secret, http::answer::POST_BUDGET, ids::{AgentId, hex}, link::client};

pub(crate) enum Failed {
    /// The data service's own answer.
    Answer(Response),
    /// No whole answer, or not the file it announced.
    Cut(anyhow::Error),
    /// This machine could not keep the copy.
    Kept(anyhow::Error),
}

/// The file `uri` names, as a copy that is `agent`'s alone. A copy that is here is used only
/// when it still is the file. Nothing is kept of one that did not arrive whole.
pub(crate) async fn fetch(socket: &Path, data: &Path, agent: &AgentId, uri: &Uri, token: &Secret) -> Result<PathBuf, Failed> {
    let answer = client::query(socket, uri, token).await.map_err(Failed::Cut)?;
    if answer.status() != StatusCode::OK { return Err(Failed::Answer(answer)) }
    let (its, body) = answer.into_parts();
    let head = |name: HeaderName| its.headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let sha256 = head(header::ETAG).trim_matches('"').to_owned();
    // It names the copy: nothing but a hash may.
    if sha256.len() != 64 || !sha256.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(Failed::Cut(anyhow::anyhow!("the file came without its hash")))
    }
    let size = head(header::CONTENT_LENGTH).parse().map_err(|_| Failed::Cut(anyhow::anyhow!("the file came without its size")))?;
    let name = format!("{sha256}.{}", extension(head(header::CONTENT_TYPE)));
    let at = data.join("agents").join(agent.as_str());
    let wanted = sha256.clone();
    let (path, here) = on_disk(move || {
        let path = directory(&at)?.join(name);
        let here = holds(&path, &wanted, size);
        Ok((path, here))
    }).await?;
    if here { return Ok(path) }
    let bytes = to_bytes(body, POST_BUDGET.0).await.map_err(|e| Failed::Cut(e.into()))?;
    on_disk(move || {
        if hex(&Sha256::digest(&bytes)) != sha256 { return Ok(Err(anyhow::anyhow!("the file that came is not the one announced"))) }
        keep(&path, &bytes)?;
        Ok(Ok(path))
    }).await?.map_err(Failed::Cut)
}

async fn on_disk<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, Failed> {
    tokio::task::spawn_blocking(f).await.map_err(anyhow::Error::from).and_then(|r| r).map_err(Failed::Kept)
}

/// `files` in the agent's directory `at`: each of the three a directory of this account that
/// only it may enter, never a link.
fn directory(at: &Path) -> anyhow::Result<PathBuf> {
    let files = at.join("files");
    for dir in [at.parent().context("an agent's directory has a parent")?, at, &files] {
        private(dir, Policy::Repair).map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(files)
}

/// Whether `path` is still the file: the agent can write there, so its name proves nothing. A
/// second name of the file (a hard link) would let a change elsewhere reach it.
fn holds(path: &Path, sha256: &str, size: u64) -> bool {
    let Ok(file) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) else { return false };
    let its = file.metadata().is_ok_and(|m| m.is_file() && m.len() == size && m.mode() & 0o777 == 0o600 && m.nlink() == 1);
    let mut bytes = Vec::new();
    its && file.take(size + 1).read_to_end(&mut bytes).is_ok() && hex(&Sha256::digest(&bytes)) == sha256
}

/// Written whole under a name of its own, for this account alone, then renamed: whatever stood
/// at `path` is replaced, a link itself and not what it leads to. A directory there refuses it.
fn keep(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let dir = path.parent().context("a copy has a directory")?;
    let mut file = tempfile::Builder::new().prefix(".tmp").tempfile_in(dir)?;
    file.write_all(bytes)?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// The ending an agent's tools know a type by. The type follows the name someone gave the file,
/// so it only chooses from these.
fn extension(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "application/pdf" => "pdf",
        "application/json" => "json",
        "text/markdown" => "md",
        "text/html" => "html",
        "text/csv" => "csv",
        m if m.starts_with("text/") => "txt",
        _ => "bin",
    }
}

#[cfg(test)]
mod tests;
