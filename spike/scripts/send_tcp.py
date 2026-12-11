#!/usr/bin/env python3
"""Streams a G-code file to a GRBL-family controller over TCP (grblHAL simulator `-p <port>`), one
line at a time, waiting for `ok`/`error`. Polls `?` while waiting; when the controller reports the
`Tool` state (M6 in manual tool-change mode) it sends cycle start `~` like a sender's "tool changed"
button. Ends when the file is sent and the controller is `Idle`. Prints a timestamped transcript.
Usage: send_tcp.py <port> <file.nc> [--hold-at-line N]  (sends feed hold `!` after line N, then
`~` two seconds later); `--exit` sends Ctrl-F at the end, which stops the simulator once idle."""
import socket
import sys
import time

port, path = int(sys.argv[1]), sys.argv[2]
hold_at = int(sys.argv[sys.argv.index("--hold-at-line") + 1]) if "--hold-at-line" in sys.argv else None
t0 = time.monotonic()


def log(direction, text):
    print(f"{time.monotonic() - t0:8.3f} {direction} {text}", flush=True)


for _ in range(100):
    try:
        s = socket.create_connection(("127.0.0.1", port))
        break
    except OSError:
        time.sleep(0.1)
s.settimeout(0.2)
buf = b""


def lines():
    global buf
    try:
        chunk = s.recv(4096)
        if not chunk:
            raise SystemExit("connection closed")
        buf += chunk
    except socket.timeout:
        pass
    out = []
    while b"\n" in buf:
        line, buf = buf.split(b"\n", 1)
        line = line.strip().decode(errors="replace")
        if line:
            out.append(line)
    return out


def wait_ok():
    last_poll = time.monotonic()
    while True:
        for line in lines():
            log("<", line)
            if line.startswith("<Tool"):
                log(">", "~ (tool changed)")
                s.sendall(b"~")
            if line == "ok" or line.startswith("error"):
                return line
        if time.monotonic() - last_poll > 0.5:
            s.sendall(b"?")
            last_poll = time.monotonic()


time.sleep(1.5)  # simulator reads input only after one simulated second
for line in lines():
    log("<", line)
for n, raw in enumerate(open(path), 1):
    line = raw.strip()
    if not line:
        continue
    log(">", line)
    s.sendall(line.encode() + b"\n")
    wait_ok()
    if hold_at == n:
        time.sleep(0.3)
        log(">", "! (feed hold)")
        s.sendall(b"!")
        time.sleep(2.0)
        s.sendall(b"?")
        time.sleep(0.3)
        for l in lines():
            log("<", l)
        log(">", "~ (cycle start)")
        s.sendall(b"~")
while True:
    s.sendall(b"?")
    time.sleep(0.3)
    got = lines()
    for l in got:
        log("<", l)
    if any(l.startswith("<Idle") for l in got):
        break
if "--exit" in sys.argv:
    log(">", "Ctrl-F (exit)")
    s.sendall(b"\x06")
    time.sleep(0.5)
log("=", f"done after {time.monotonic() - t0:.3f} s wall")
