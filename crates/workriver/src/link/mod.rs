//! The machine service's connection to the data service (services.md 4.1).
pub mod client;
pub(crate) mod harnesses;
pub mod server;
pub(crate) mod ssh;
pub mod wire;

#[cfg(feature = "stand-in")]
pub const SILENCE: std::time::Duration = wire::SILENCE;
pub const RETRY_FIRST: std::time::Duration = std::time::Duration::from_secs(1);

/// On macOS and Linux sun_path occupies the rest of sockaddr_un.
pub(crate) fn check_path(path: &std::path::Path) -> anyhow::Result<()> {
    let limit = size_of::<libc::sockaddr_un>() - std::mem::offset_of!(libc::sockaddr_un, sun_path);
    anyhow::ensure!(path.as_os_str().len() < limit, "{} exceeds the socket path limit of {limit} bytes including the terminator", path.display());
    std::os::unix::net::SocketAddr::from_pathname(path)?;
    Ok(())
}

#[cfg(test)]
mod tests;
