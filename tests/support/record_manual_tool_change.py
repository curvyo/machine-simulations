#!/usr/bin/env python3
"""Records a manual tool change (spec zr2q part A-iii) on the built simulator with a test sender over TCP: grblHAL's `$341=1`
or `$341=2`, which the built-in senders refuse (they cannot probe with `$TPW`).

    python3 tests/support/record_manual_tool_change.py <1|2> <output prefix>

Writes `<prefix>.events.txt.gz` (the rebased event file, gap 1 s), `<prefix>.dump.json` and `<prefix>.transcript.txt`: every line
the sender sent (`> text`; a realtime byte as `> 0xA3`, `> ~`) and every line the firmware wrote back (`< text`), in the order
the sender saw them, with the status lines left out except the ones a wait ended on (`< ? <state|MPos:..>`, shortened to those two fields: the
others come now and then, by the number of `?` sent). Needs `target/debug/machsim-ctl` (`cargo build -p machsim-ctl`) and the built
simulator. Mode 1 first sends `$TPW` where the tool touches nothing (spec fact 5), then jogs over the setter and probes."""
import gzip
import os
import queue
import signal
import socket
import subprocess
import sys
import threading
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
# The binary under test: `MACHSIM_CTL` (the ignored test of issue 136 sets it to its own build), else the debug build.
CTL = os.environ.get("MACHSIM_CTL") or f"{ROOT}/target/debug/machsim-ctl"
WITHIN = 60


def main():
    mode, prefix = sys.argv[1], os.path.abspath(sys.argv[2])
    assert mode in ("1", "2"), "the mode is 1 or 2"
    work = prefix + ".work"
    os.makedirs(work, exist_ok=True)
    scenario = f"{ROOT}/tests/fixtures/scenarios/tool-change-mode{mode}.toml"
    ctl = subprocess.Popen(
        [CTL, "run", "--scenario", scenario, "--tcp", "0", "--speed", "0",
         "--events", f"{work}/raw.txt", "--rebased", f"{work}/rebased.txt", "--dump", f"{prefix}.dump.json",
         "--control", f"{work}/c.sock"],
        stdout=subprocess.PIPE, cwd=ROOT, text=True)
    try:
        address = None
        for line in ctl.stdout:
            if line.startswith("tcp "):
                address = line.split()[1]
            if line.startswith("control "):
                break
        host, port = address.split(":")
        sender = Sender(socket.create_connection((host, int(port))))
        sender.script(int(mode))
        transcript = sender.transcript
    finally:
        ctl.send_signal(signal.SIGTERM)
        try:
            ctl.wait(60)
        except subprocess.TimeoutExpired:
            ctl.kill()
            ctl.wait()
    with open(f"{prefix}.transcript.txt", "w") as out:
        out.write("\n".join(transcript) + "\n")
    with open(f"{work}/rebased.txt", "rb") as source, gzip.GzipFile(f"{prefix}.events.txt.gz", "wb", mtime=0) as out:
        out.write(source.read())
    for name in os.listdir(work):
        os.remove(f"{work}/{name}")
    os.rmdir(work)


def shortened(status):
    """The state and MPos of a status line: its other fields (`WCO`, `Ov`, `T`, `Bf`) come now and then, by the number of
    `?` the sender sent, which is host-timed."""
    fields = status.strip("<>").split("|")
    return "<" + "|".join(f for f in fields if f.startswith("MPos:") or f is fields[0]) + ">"


class Sender:
    def __init__(self, sock):
        self.sock = sock
        self.lines = queue.Queue()
        self.transcript = []
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        buffer = b""
        while True:
            chunk = self.sock.recv(4096)
            if not chunk:
                return
            buffer += chunk
            while b"\n" in buffer:
                line, buffer = buffer.split(b"\n", 1)
                self.lines.put(line.decode("utf-8", "replace").rstrip("\r"))

    def next(self):
        return self.lines.get(timeout=WITHIN)

    def note(self, line):
        # A status line printed while the machine moves is host-timed: only the waits' own results are recorded.
        if not line.startswith("<"):
            self.transcript.append("< " + line)

    def command(self, text):
        """One line and everything up to its `ok` or `error:<n>`."""
        self.transcript.append("> " + text)
        self.sock.sendall(text.encode() + b"\n")
        while True:
            line = self.next()
            self.note(line)
            if line == "ok" or line.startswith("error:"):
                return line

    def realtime(self, name, data):
        self.transcript.append("> " + name)
        self.sock.sendall(data)

    def status(self):
        self.sock.sendall(b"?")
        while True:
            line = self.next()
            if line.startswith("<"):
                return line
            self.note(line)

    def wait_state(self, state, where=None):
        """Polls `?` until the state word is `state` (and, when given, MPos is `where`); records that status."""
        end = time.time() + WITHIN
        status = ""
        while time.time() < end:
            status = self.status()
            if status.startswith("<" + state) and (where is None or f"MPos:{where}|" in status):
                self.transcript.append("< ? " + shortened(status))
                return status
            time.sleep(0.02)
        raise SystemExit(f"no {state} at {where}: the last status was {status}")

    def wait_line(self, needle):
        while True:
            line = self.next()
            self.note(line)
            if needle in line:
                return

    def script(self, mode):
        self.command("$H")
        self.command("G90 G0 X100 Y60 Z-20")
        self.command("T2 M6")
        self.wait_state("Tool")
        self.realtime("0xA3", b"\xa3")
        self.realtime("~", b"~")
        self.wait_line("Perform a probe with $TPW first")
        self.wait_state("Tool")
        if mode == 1:
            # Where the tool touches nothing: no alarm, `[PRB:..:0]`, `error:47`, still `Tool`.
            self.command("$TPW")
            self.wait_state("Tool", "100.000,60.000,-30.000")  # the probe cycle went down $342 (30 mm) and stands there
            # The firmware does not sync its planner after a probe that found nothing: a jog without a Z word takes Z from
            # before the probe, so this one ends at Z 0 (the home height), not at -30.
            self.command("$J=G90 G53 X250 Y150 F5000")
            self.wait_state("Tool", "250.000,150.000,0.000")
            self.command("$J=G90 G53 Z-40 F5000")
            self.wait_state("Tool", "250.000,150.000,-40.000")
        self.command("$TPW")
        self.wait_state("Tool")
        self.realtime("~", b"~")
        self.wait_state("Idle")
        self.command("$#")
        self.wait_state("Idle")


main()
