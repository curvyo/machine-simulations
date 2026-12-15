//! The `machsim-server` child process of the app: where its binary and its private socket folder are, how it is started,
//! and how it is stopped.

use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::server_log;

/// How long a normal stop waits for the server to end after its stdin closed, before it is killed.
pub const STOP_GRACE: Duration = Duration::from_secs(5);

/// The server binary: `explicit` (`--server-bin`), else `machsim-server` in the folder of `own_exe`.
#[must_use]
pub fn server_binary(explicit: Option<&Path>, own_exe: Option<&Path>) -> PathBuf {
    match (explicit, own_exe.and_then(Path::parent)) {
        (Some(path), _) => path.to_path_buf(),
        (None, Some(folder)) => folder.join("machsim-server"),
        (None, None) => PathBuf::from("machsim-server"),
    }
}

/// The binary, or the text of the chip when it is not a file.
///
/// # Errors
/// `machsim-server not found: <path>`.
pub fn check_binary(path: &Path) -> Result<(), String> {
    if path.is_file() {
        Ok(())
    } else {
        Err(format!("machsim-server not found: {}", path.display()))
    }
}

/// The arguments of the child: its socket, the lifeline flag, then the flags the user passed, in their order.
#[must_use]
pub fn server_args(socket: &Path, flags: &[String]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--socket"),
        socket.as_os_str().to_owned(),
        OsString::from("--exit-on-stdin-eof"),
    ];
    args.extend(flags.iter().map(OsString::from));
    args
}

/// The user's id, read from the owner of `/proc/self` (no `unsafe`, no dependency).
#[must_use]
pub fn current_uid() -> u32 {
    std::fs::metadata("/proc/self").map_or(0, |meta| meta.uid())
}

/// `$XDG_RUNTIME_DIR/machsim-app-<pid>`, else `/tmp/machsim-app-<uid>-<pid>`.
#[must_use]
pub fn private_dir(runtime_dir: Option<OsString>, uid: u32, pid: u32) -> PathBuf {
    match runtime_dir {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join(format!("machsim-app-{pid}")),
        _ => PathBuf::from(format!("/tmp/machsim-app-{uid}-{pid}")),
    }
}

/// Creates the private folder with mode 0700.
///
/// # Errors
/// The I/O error of the creation.
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

/// The private folder, created with mode 0700; an existing one is taken only when it is a real folder (no link) of `uid`
/// with mode 0700, so that nobody else can have prepared it (its name is predictable).
///
/// # Errors
/// The I/O error of the creation, or `PermissionDenied` for an existing folder that is not such a folder.
pub fn ensure_private_dir(path: &Path, uid: u32) -> std::io::Result<()> {
    match create_private_dir(path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let meta = std::fs::symlink_metadata(path)?;
            if meta.is_dir() && meta.uid() == uid && meta.mode() & 0o7777 == 0o700 {
                Ok(())
            } else {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!(
                        "{} exists and is not a private folder (mode 0700) of this user",
                        path.display()
                    ),
                ))
            }
        }
        other => other,
    }
}

/// The pid in the name of a private folder (`machsim-app-<pid>` or `machsim-app-<uid>-<pid>`), when it is `uid`'s.
fn folder_pid(name: &[u8], uid: u32) -> Option<u32> {
    let rest = std::str::from_utf8(name)
        .ok()?
        .strip_prefix("machsim-app-")?;
    match rest.split_once('-') {
        Some((owner, pid)) if owner.parse::<u32>().ok()? == uid => pid.parse().ok(),
        Some(_) => None,
        None => rest.parse().ok(),
    }
}

/// Removes the private folders of `uid` under `parents` whose app is no longer alive (`alive` says by pid).
pub fn remove_stale(parents: &[PathBuf], uid: u32, alive: impl Fn(u32) -> bool) {
    for parent in parents {
        let Ok(entries) = std::fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.flatten() {
            let Some(pid) = folder_pid(entry.file_name().as_bytes(), uid) else {
                continue;
            };
            let owned = entry
                .metadata()
                .is_ok_and(|meta| meta.is_dir() && meta.uid() == uid);
            if owned && !alive(pid) {
                drop(std::fs::remove_dir_all(entry.path()));
            }
        }
    }
}

/// Whether a process with this pid exists.
#[must_use]
pub fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// How the child ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit {
    /// It returned this exit code.
    Code(i32),
    /// A signal ended it.
    Signal(i32),
}

impl Exit {
    fn of(status: ExitStatus) -> Exit {
        status
            .code()
            .map(Exit::Code)
            .or_else(|| status.signal().map(Exit::Signal))
            .unwrap_or(Exit::Code(-1))
    }

    /// `exit code 1` or `signal 9`, for the chip.
    #[must_use]
    pub fn short(&self) -> String {
        match self {
            Exit::Code(code) => format!("exit code {code}"),
            Exit::Signal(signal) => format!("signal {signal}"),
        }
    }
}

/// A started child: its stdin is the lifeline, its output goes to the log file and to `lines`.
pub struct Started {
    child: Child,
    stdin: Option<ChildStdin>,
    pumps: Vec<JoinHandle<()>>,
    /// The lines the child wrote, stdout and stderr in the order they arrive.
    pub lines: Receiver<String>,
    /// The log file.
    pub log_path: PathBuf,
}

impl Started {
    /// Makes room in `log_dir`, opens a new log file and starts `bin` with `args`.
    ///
    /// # Errors
    /// The I/O error of the log file or of the start.
    pub fn spawn(bin: &Path, args: &[OsString], log_dir: &Path) -> std::io::Result<Started> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(log_dir)?;
        server_log::make_room(log_dir, server_log::KEEP_FILES);
        // One pipe for both outputs, so that the lines keep the order the server wrote them in.
        let (reader, writer) = std::io::pipe()?;
        let mut command = Command::new(bin);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(writer.try_clone()?)
            .stderr(writer);
        let mut child = command.spawn()?;
        // The command holds the app's copies of the write end; the pipe ends when the child's copies close.
        drop(command);
        let log_path = log_dir.join(server_log::file_name(
            std::time::SystemTime::now(),
            child.id(),
        ));
        // A new file (O_EXCL: never through a link, never a file that exists), readable by the user only.
        let file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&log_path)
        {
            Ok(file) => Arc::new(Mutex::new(file)),
            Err(error) => {
                // No log, no server: its stdin closes with `child`, but do not wait for that.
                drop(child.kill());
                drop(child.wait());
                return Err(error);
            }
        };
        let (sender, lines) = mpsc::channel();
        let pumps = vec![server_log::pump(reader, file, sender)];
        let stdin = child.stdin.take();
        Ok(Started {
            child,
            stdin,
            pumps,
            lines,
            log_path,
        })
    }

    /// The child's pid.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// How it ended, if it has.
    pub fn exited(&mut self) -> Option<Exit> {
        self.child.try_wait().ok().flatten().map(Exit::of)
    }

    /// Closes its stdin (the server stops as on SIGTERM), waits up to `grace`, then kills it; reaps it and the pumps.
    pub fn stop(&mut self, grace: Duration) {
        drop(self.stdin.take());
        let end = Instant::now() + grace;
        while self.exited().is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        if self.exited().is_none() {
            drop(self.child.kill());
            drop(self.child.wait());
        }
        // The pumps end at the end of the pipes; a grandchild that kept one open must not hold the app.
        self.pumps.clear();
    }
}
