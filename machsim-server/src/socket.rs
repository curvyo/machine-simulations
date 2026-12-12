//! The Unix socket the server listens on: default path, owner-only mode, removal at the end.

use std::io::ErrorKind;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rustix::fs::Mode;
use rustix::process::{getuid, umask};

/// `$XDG_RUNTIME_DIR/machsim.sock`, else `/tmp/machsim-<uid>.sock`.
pub fn default_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("machsim.sock"),
        _ => PathBuf::from(format!("/tmp/machsim-{}.sock", getuid().as_raw())),
    }
}

/// A bound listener that removes its socket file when dropped.
pub struct Bound {
    pub listener: UnixListener,
    path: PathBuf,
}

impl Drop for Bound {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.path));
    }
}

/// Binds `path` with mode 0600. A stale socket file of a dead server is replaced; a live server's
/// socket and any other kind of file are refused.
pub fn bind(path: &Path) -> Result<Bound> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_socket() => {
            bail!("{} exists and is not a socket", path.display())
        }
        Ok(_) => {
            if UnixStream::connect(path).is_ok() {
                bail!("{} is held by another machsim-server", path.display());
            }
            std::fs::remove_file(path)
                .with_context(|| format!("cannot remove the stale socket {}", path.display()))?;
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| format!("cannot use {}", path.display())),
    }
    // The file is created with mode 0600 from the start: no moment in which others could connect.
    let previous = umask(Mode::from_raw_mode(0o177));
    let listener = UnixListener::bind(path);
    umask(previous);
    let listener =
        listener.with_context(|| format!("cannot bind the socket {}", path.display()))?;
    listener
        .set_nonblocking(true)
        .context("cannot make the socket non-blocking")?;
    Ok(Bound {
        listener,
        path: path.to_path_buf(),
    })
}
