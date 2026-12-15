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
        let dir = server_child::private_dir(
            std::env::var_os("XDG_RUNTIME_DIR"),
            server_child::current_uid(),
            std::process::id(),
        );
        // Without a state folder the log lives in the private folder (and goes with it), never in a shared `/tmp` name.
        let log_dir = crate::server_log::default_log_dir().unwrap_or_else(|| dir.join("logs"));
        Spec {
            bin: server_child::server_binary(server_bin, own_exe.as_deref()),
            flags,
            dir,
            log_dir,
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
    /// The private folder was made (or checked) by this host, so it is ours to use again and to remove.
    dir_ready: bool,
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
        // A missing binary is noted when a start is asked for, not before: a server started by hand does not need it.
        Host {
            spec,
            child: None,
            started_at: Instant::now(),
            dir_ready: false,
            note: ServerNote::NotStarted,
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
        // A start that fails has no log; the one of the child before is not its.
        self.log_path = None;
        let made = if self.dir_ready {
            Ok(())
        } else {
            server_child::ensure_private_dir(&self.spec.dir, server_child::current_uid())
                .inspect(|()| self.dir_ready = true)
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

    /// Takes the child's new lines, notices its end, and moves Starting to Running once the server `answered` (a
    /// `Hello` of any format version is an answer). A server that does not answer in time is stopped, so that the
    /// note tells the truth and Restart starts a fresh one.
    pub fn poll(&mut self, answered: bool) {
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
            if answered {
                self.note = ServerNote::Running;
            } else if self.started_at.elapsed() > self.spec.ready_within {
                // The frame must not wait the full grace of a normal stop for a server that never answered.
                self.stop_child_within(Duration::from_secs(1));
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
        // Only a folder this host made or checked: never one somebody else prepared under the same name.
        if self.dir_ready {
            drop(std::fs::remove_dir_all(&self.spec.dir));
            self.dir_ready = false;
        }
    }

    fn stop_child(&mut self) {
        self.stop_child_within(server_child::STOP_GRACE);
    }

    fn stop_child_within(&mut self, grace: Duration) {
        if let Some(mut child) = self.child.take() {
            child.stop(grace);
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
