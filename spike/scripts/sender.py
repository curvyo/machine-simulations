#!/usr/bin/env python3
"""Streams a G-code file to a GRBL-family controller, one line at a time, waiting for `ok`/`error`.
Polls `?` while waiting; when the controller reports the `Tool` state (M6 in manual tool-change
mode) it sends cycle start `~` like a sender's "tool changed" button. Ends when the file is sent
and the controller is `Idle`. Prints a timestamped transcript.

Usage:
  sender.py tcp <port> <file.nc> [options]           grblHAL simulator `-p <port>`
  sender.py pipe <file.nc> [options] -- <command...> runs the command with stdin/stdout pipes
                                                     (grbl-sim, which only talks stdin/stdout; its
                                                     termios calls break raw pty use, so no pty)
Options: --hold-at-line N  feed hold `!` after line N, cycle start `~` two seconds later;
         --exit            Ctrl-F at the end, which stops the simulators once idle;
         --report-probe    send `$#` at the end to print the probe result (PRB)."""
import os
import select
import socket
import subprocess
import sys
import time

t0 = time.monotonic()
args = sys.argv[1:]
cmd = args[args.index("--") + 1:] if "--" in args else []
args = args[: args.index("--")] if "--" in args else args
hold_at = int(args[args.index("--hold-at-line") + 1]) if "--hold-at-line" in args else None


def log(direction, text):
    print(f"{time.monotonic() - t0:8.3f} {direction} {text}", flush=True)


if args[0] == "tcp":
    port, path = int(args[1]), args[2]
    for _ in range(100):
        try:
            sock = socket.create_connection(("127.0.0.1", port))
            break
        except OSError:
            time.sleep(0.1)
    send = sock.sendall

    def recv_raw():
        r, _, _ = select.select([sock], [], [], 0.2)
        return sock.recv(4096) if r else b""
else:
    path = args[1]
    proc = subprocess.Popen(["stdbuf", "-oL", *cmd], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, bufsize=0)
    out_fd = proc.stdout.fileno()

    def send(data):
        proc.stdin.write(data)
        proc.stdin.flush()

    def recv_raw():
        r, _, _ = select.select([out_fd], [], [], 0.2)
        data = os.read(out_fd, 4096) if r else b""
        if r and not data:
            raise SystemExit("simulator closed its output")
        return data

buf = b""


def lines():
    global buf
    buf += recv_raw()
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
                send(b"~")
            if line == "ok" or line.startswith("error"):
                return line
        if time.monotonic() - last_poll > 0.5:
            send(b"?")
            last_poll = time.monotonic()


time.sleep(1.5)  # both simulators read input only after one simulated second
for line in lines():
    log("<", line)
for n, raw in enumerate(open(path), 1):
    line = raw.strip()
    if not line:
        continue
    log(">", line)
    send(line.encode() + b"\n")
    wait_ok()
    if hold_at == n:
        time.sleep(0.3)
        log(">", "! (feed hold)")
        send(b"!")
        time.sleep(2.0)
        send(b"?")
        time.sleep(0.3)
        for l in lines():
            log("<", l)
        log(">", "~ (cycle start)")
        send(b"~")
while True:
    send(b"?")
    time.sleep(0.3)
    got = lines()
    for l in got:
        log("<", l)
    if any(l.startswith("<Idle") for l in got):
        break
if "--report-probe" in args:
    log(">", "$#")
    send(b"$#\n")
    wait_ok()
if "--exit" in args:
    log(">", "Ctrl-F (exit)")
    send(b"\x06")
    if args[0] == "pipe":
        try:
            proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            proc.kill()
            log("=", "simulator did not exit after Ctrl-F; killed")
    else:
        time.sleep(0.5)
log("=", f"done after {time.monotonic() - t0:.3f} s wall")
