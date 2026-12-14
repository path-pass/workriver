//! The data service's listener (machines.md 3.1).
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use anyhow::{Context, bail};
use tokio::net::{UnixListener, UnixStream};

pub struct Listener {
    socket: UnixListener,
    _lock: File,
}

impl Listener {
    pub async fn bind(data: &Path) -> anyhow::Result<Self> {
        let lock = crate::node::serve_lock(data)?;
        let path = data.join("api.sock");
        // The system's sun_path must fit the whole name and its terminating zero.
        std::os::unix::net::SocketAddr::from_pathname(&path).context("invalid api.sock path")?;
        match fs::symlink_metadata(&path) {
            Ok(m) => {
                // SAFETY: geteuid takes no arguments and cannot fail.
                if !m.file_type().is_socket() || m.uid() != unsafe { libc::geteuid() } {
                    bail!("api.sock is not a socket of this account");
                }
                match UnixStream::connect(&path).await {
                    Err(e) if e.kind() == ErrorKind::ConnectionRefused => fs::remove_file(&path)?,
                    Err(e) => return Err(e.into()),
                    Ok(_) => bail!("api.sock already has a listener"),
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(Self { socket: UnixListener::bind(path)?, _lock: lock })
    }
}
