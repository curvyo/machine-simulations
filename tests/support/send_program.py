#!/usr/bin/env python3
"""Runs the built simulator through `machsim-ctl run --tcp 0` and sends a G-code file to it from outside, one line at a time,
the way the first recordings of `tests/fixtures/` were made (spike of issue #2): a sender that waits for every `ok`, polls `?`
and answers a `<Tool` state with `~`. The program is not given to the simulator with `--gcode`, so the recording has no
program-line events (`0 G`, `L`).

    python3 tests/support/send_program.py <rebased out> <speed> <program.nc> [machsim-ctl run options...]

Writes the rebased event file to `<rebased out>` (gap 1 s). Needs `target/debug/machsim-ctl` and the built simulator."""
import os
import select
import signal
import socket
import subprocess
import sys
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
# The binary under test: `MACHSIM_CTL` (the ignored test of issue 136 sets it to its own build), else the debug build.
CTL = os.environ.get("MACHSIM_CTL") or f"{ROOT}/target/debug/machsim-ctl"
WITHIN = 200


def main():
    out, speed, program, extra = os.path.abspath(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4:]
    work = out + ".work"
    os.makedirs(work, exist_ok=True)
    ctl = subprocess.Popen(
        [CTL, "run", "--speed", speed, "--events", f"{work}/raw.txt", "--rebased", out,
         "--tcp", "0", *extra],
        stdout=subprocess.PIPE, cwd=ROOT, text=True)
    try:
        address = next(line.split()[1] for line in ctl.stdout if line.startswith("tcp "))
        host, port = address.split(":")
        send_file(socket.create_connection((host, int(port))), program)
    finally:
        ctl.send_signal(signal.SIGTERM)
        try:
            ctl.wait(60)
        except subprocess.TimeoutExpired:
            ctl.kill()
            ctl.wait()
        for name in os.listdir(work):
            os.remove(f"{work}/{name}")
        os.rmdir(work)


class Reader:
    def __init__(self, sock):
        self.sock, self.buffer = sock, b""

    def lines(self):
        ready, _, _ = select.select([self.sock], [], [], 0.2)
        data = self.sock.recv(4096) if ready else b""
        if ready and not data:
            raise SystemExit("the simulator closed the connection")
        self.buffer += data
        out = []
        while b"\n" in self.buffer:
            line, self.buffer = self.buffer.split(b"\n", 1)
            if line.strip():
                out.append(line.strip().decode(errors="replace"))
        return out


def send_file(sock, path):
    reader = Reader(sock)
    deadline = time.monotonic() + WITHIN
    time.sleep(1.5)  # the simulator reads input only after one simulated second
    reader.lines()

    def wait_ok():
        last_poll = time.monotonic()
        while time.monotonic() < deadline:
            for line in reader.lines():
                if line.startswith("<Tool"):
                    sock.sendall(b"~")
                if line == "ok" or line.startswith("error"):
                    return
            if time.monotonic() - last_poll > 0.5:
                sock.sendall(b"?")
                last_poll = time.monotonic()
        raise SystemExit("no reply within the time")

    for raw in open(path):
        line = raw.strip()
        if line:
            sock.sendall(line.encode() + b"\n")
            wait_ok()
    while time.monotonic() < deadline:
        sock.sendall(b"?")
        time.sleep(0.3)
        if any(line.startswith("<Idle") for line in reader.lines()):
            return
    raise SystemExit("the machine did not become idle")


main()
