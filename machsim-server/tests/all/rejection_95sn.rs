//! Review finding of spec 95sn: a firmware rejection of a database machine's setup line reaches the client of
//! `machsim-server` worded as `machsim-ctl run` words it, naming the `db:<id>` entry.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use machsim_core::stream::{ClientMessage, ServerMessage};

use crate::support::{Server, fixture, scratch, stand_in};

/// A firmware that forwards to the stand-in and answers `error:3` to `$122=200.000`.
pub(crate) fn rejecting_firmware(dir: &Path) -> PathBuf {
    let script = dir.join("rejecting_firmware.py");
    let text = r#"#!/usr/bin/env python3
import os, socket, subprocess, sys, time
args = sys.argv[1:]
port = int(args[args.index("-p") + 1])
probe = socket.socket(); probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); probe.bind(("127.0.0.1", 0)); inner = probe.getsockname()[1]  # held (never listening) until the stand-in has been reached: nobody else can take the port
inner_args = list(args)
inner_args[inner_args.index("-p") + 1] = str(inner)
import ctypes, signal
def die_with_parent():
    ctypes.CDLL("libc.so.6", use_errno=True).prctl(1, signal.SIGKILL)
child = subprocess.Popen(["STAND_IN"] + inner_args, preexec_fn=die_with_parent)
srv = socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", port)); srv.listen(1)
client, _ = srv.accept()
end = time.time() + 20
while True:
    try:
        fw = socket.create_connection(("127.0.0.1", inner)); break
    except OSError:
        if time.time() > end:
            child.kill(); sys.exit(4)
        time.sleep(0.05)
probe.close()
def fw_to_client():
    try:
        while True:
            data = fw.recv(4096)
            if not data:
                break
            client.sendall(data)
    except OSError:
        pass
threading = __import__("threading")
threading.Thread(target=fw_to_client, daemon=True).start()
buf = b""
try:
    while True:
        data = client.recv(4096)
        if not data:
            break
        buf += data
        while b"\n" in buf:
            line, buf = buf.split(b"\n", 1)
            if line.strip() == b"$122=200.000":
                client.sendall(b"error:3\r\n")
            else:
                fw.sendall(line + b"\n")
        if buf and not buf.startswith(b"$"):
            fw.sendall(buf); buf = b""
except OSError:
    pass
finally:
    child.kill()
    child.wait()
"#
    .replace("STAND_IN", stand_in().to_str().unwrap());
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[test]
fn a_rejected_line_of_a_database_machine_names_the_entry_and_the_line() {
    let dir = scratch("rej95sn");
    let firmware = rejecting_firmware(&dir);
    let gcode = fixture("grblhal-3axis.nc");
    let mut server = Server::start(
        &dir,
        &[
            "--live",
            "--gcode",
            gcode.to_str().unwrap(),
            "--firmware",
            firmware.to_str().unwrap(),
            "--machine",
            "db:sienci-altmill-4x8",
        ],
    );
    let mut client = server.connect();
    assert!(matches!(client.read(), ServerMessage::Hello { .. }));
    client.send(&ClientMessage::Start);
    let text = loop {
        if let ServerMessage::Error { text, .. } = client.read() {
            break text;
        }
    };
    assert!(
        text.contains("db:sienci-altmill-4x8: the firmware rejected `$122=200.000`: error:3"),
        "{text}"
    );
}
