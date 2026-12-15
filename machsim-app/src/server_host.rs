//! The server the app started: its start, its readiness, its end and its log, as one value without Bevy.

use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use crate::server_child::{self, Started};
use crate::server_log::Tail;
use crate::server_state::ServerNote;

/// How long a started server may take to answer.
pub const READY_WITHIN: Duration = Duration::from_secs(15);

/// How to start the server.
#[derive(Clone, Debug)]
pub struct Spec {
    /// The binary.
    pub bin: PathBuf,
    /// The flags after `--`, as given.
    pub flags: Vec<String>,
    /// The private folder; its `server.sock` is the server's socket.
    pub dir: PathBuf,
    /// Where the log files go.
    pub log_dir: PathBuf,
    /// How long the server may take to answer.
    pub ready_within: Duration,
}

impl Spec {
    /// The spec for this process: the binary next to the app's executable unless `server_bin` names one, the private
    /// folder under `$XDG_RUNTIME_DIR` (else `/tmp`), the logs under `$XDG_STATE_HOME`.
    #[must_use]
    pub fn for_this_process(flags: Vec<String>, server_bin: Option<&Path>) -> Spec {
        let own_exe = std::env::current_exe().ok();
        Spec {
            bin: server_child::server_binary(server_bin, own_exe.as_deref()),
            flags,
            dir: server_child::private_dir(
                std::env::var_os("XDG_RUNTIME_DIR"),
                server_child::current_uid(),
                std::process::id(),
            ),
            log_dir: crate::server_log::default_log_dir(),
            ready_within: READY_WITHIN,
        }
    }

    /// The socket of the owned server.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.dir.join("server.sock")
    }
}

/// The owned server: not started, or a child, or its end.
pub struct Host {
    spec: Spec,
    child: Option<Started>,
    started_at: Instant,
    /// What the app shows about it.
    pub note: ServerNote,
    /// The last lines of the log.
    pub tail: Tail,
    /// The log file of the child that ran last.
    pub log_path: Option<PathBuf>,
}

impl Host {
    /// A host that has not started anything.
    #[must_use]
    pub fn new(spec: Spec) -> Host {
        let note = match server_child::check_binary(&spec.bin) {
            Ok(()) => ServerNote::NotStarted,
            Err(text) => ServerNote::Missing(text),
        };
        Host {
            spec,
            child: None,
            started_at: Instant::now(),
            note,
            tail: Tail::default(),
            log_path: None,
        }
    }

    /// The server binary.
    #[must_use]
    pub fn bin(&self) -> &Path {
        &self.spec.bin
    }

    /// The socket the child listens on.
    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.spec.socket()
    }

    /// The child's pid, while there is one.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Started::pid)
    }

    /// Starts the child (nothing when its binary is missing). A start that fails is a stopped server with the reason.
    pub fn start(&mut self) {
        if let Err(text) = server_child::check_binary(&self.spec.bin) {
            self.note = ServerNote::Missing(text);
            return;
        }
        self.tail.clear();
        let made = if self.spec.dir.exists() {
            Ok(())
        } else {
            server_child::create_private_dir(&self.spec.dir)
        };
        let args = server_child::server_args(&self.spec.socket(), &self.spec.flags);
        let started = made.and_then(|()| Started::spawn(&self.spec.bin, &args, &self.spec.log_dir));
        match started {
            Ok(child) => {
                self.log_path = Some(child.log_path.clone());
                self.child = Some(child);
                self.started_at = Instant::now();
                self.note = ServerNote::Starting;
            }
            Err(error) => {
                self.note = ServerNote::Stopped {
                    how: format!("could not start: {error}"),
                    last_line: None,
                };
            }
        }
    }

    /// Takes the child's new lines, notices its end, and moves Starting to Running once `connected`.
    pub fn poll(&mut self, connected: bool) {
        let Some(child) = &mut self.child else { return };
        while let Ok(line) = child.lines.try_recv() {
            self.tail.push(line);
        }
        if let Some(exit) = child.exited() {
            // What it wrote just before it ended is still in the pipes; both pumps end at their end, a grandchild that
            // kept a pipe open is waited for one second at most.
            let end = Instant::now() + Duration::from_secs(1);
            loop {
                match child.lines.recv_timeout(Duration::from_millis(20)) {
                    Ok(line) => self.tail.push(line),
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) if Instant::now() > end => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            self.child = None;
            self.note = ServerNote::Stopped {
                how: exit.short(),
                last_line: self.tail.last().map(str::to_owned),
            };
        } else if self.note == ServerNote::Starting {
            if connected {
                self.note = ServerNote::Running;
            } else if self.started_at.elapsed() > self.spec.ready_within {
                self.note = ServerNote::Stopped {
                    how: format!(
                        "did not start within {} s",
                        self.spec.ready_within.as_secs()
                    ),
                    last_line: self.tail.last().map(str::to_owned),
                };
            }
        }
    }

    /// Stops what runs and starts again with the same flags.
    pub fn restart(&mut self) {
        self.stop_child();
        self.start();
    }

    /// Ends the child (stdin closed, 5 s, then kill) and removes the private folder. Safe to call again.
    pub fn shutdown(&mut self) {
        self.stop_child();
        if self.spec.dir.exists() {
            drop(std::fs::remove_dir_all(&self.spec.dir));
        }
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            child.stop(server_child::STOP_GRACE);
        }
    }

    /// The private folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.spec.dir
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.shutdown();
    }
}
