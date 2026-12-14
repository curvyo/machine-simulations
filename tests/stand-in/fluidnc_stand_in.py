#!/usr/bin/env python3
"""Stand-in for the tapped FluidNC POSIX build (spec 08pf): same start (no arguments, the run directory as working
directory, the telnet port in `native_nvs/Telnet.Port`, the tap file in $FLUIDNC_TAP), same replies to a small subset of
G-code over telnet, same tap file lines. Used by the gate so that it needs no firmware.

Model: 250 steps/mm, a simulated 1 MHz clock that moves only while steps are taken (800 us each, one axis after the
other), absolute coordinates only. Words understood: G0/G1 X Y Z, G4 P<s>, T<n> M6 (no hold: FluidNC has no changer),
M3 S<rpm>/M5 (PWM duty and enable pin, duty period 200 and 24000 rpm at 100 %), M8/M9, G81 (error:20), `$I`, `?`.
Like FluidNC it writes `I 0`, the steps and `I 1` around every line that moves, `D <ms>` and the pin lines at the tick
they happen, and it takes the wall time a dwell says (the tests give it short ones). SIGTERM or SIGKILL end it; the tap
file is flushed per line. A line with the comment `(die)` is executed and then the process exits with status 1 before it
answers: a firmware that dies right after its last steps (issue #63).
"""
import os
import re
import select
import socket
import struct
import sys
import time

STEP_US = 800
PER_MM = 250
PERIOD = 200
MAX_RPM = 24000

port = struct.unpack("<i", open("native_nvs/Telnet.Port", "rb").read())[0]


tap = open(os.environ["FLUIDNC_TAP"], "w")
tick = 0
pos = [0, 0, 0]
inbuf = b""
spindle = (0, 0)  # speed, enabled
speed_rpm = 0


burst = False  # the line being run ends the process: its tap lines are flushed together, at the end


def emit(text):
    tap.write(f"{tick} {text}\n")
    if not burst:
        tap.flush()


def move(target):
    global tick
    deltas = [round(target[axis] * PER_MM) - pos[axis] for axis in range(3)]
    if not any(deltas):
        return
    emit("I 0 0")
    for axis in range(3):
        for _ in range(abs(deltas[axis])):
            tick += STEP_US
            emit(f"S {1 << axis} {(1 << axis) if deltas[axis] < 0 else 0}")
            pos[axis] += 1 if deltas[axis] > 0 else -1
    tick += STEP_US
    emit("I 1 0")


def run_line(line):
    global tick, speed_rpm
    line = re.sub(r"\(.*?\)", "", line).strip()
    line = re.sub(r"^N\d+\s*", "", line.upper())
    if line == "$I":
        return "[VER:4.x FluidNC stand-in:]\r\n[OPT:MPHS]\r\nok\r\n"
    if line.startswith("$"):
        return "ok\r\n"
    words = {}
    for letter, value in re.findall(r"([A-Z])\s*(-?[0-9.]+)", line):
        words.setdefault(letter, []).append(float(value))
    gs = [int(g) for g in words.get("G", [])]
    ms = [int(m) for m in words.get("M", [])]
    if 81 in gs:
        return "[MSG:ERR: Bad GCode: " + line + "]\r\nerror:20\r\n"
    if 4 in gs:
        milliseconds = int(words.get("P", [0])[0] * 1000)
        emit(f"D {milliseconds} 0")
        time.sleep(milliseconds / 1000)
    if 0 in gs or 1 in gs:
        target = [pos[i] / PER_MM for i in range(3)]
        for i, axis in enumerate("XYZ"):
            if axis in words:
                target[i] = words[axis][0]
        move(target)
    if "S" in words:
        speed_rpm = int(words["S"][0])
    for m in ms:
        if m == 6:
            emit(f"T {int(words.get('T', [0])[0])} 0")
        elif m == 3:
            emit(f"P 6 {round(speed_rpm * (PERIOD - 1) / MAX_RPM)}")
            emit("G 7 1")
        elif m == 5:
            emit("G 7 0")
            emit("P 6 0")
        elif m in (8, 9):
            emit(f"G 8 {1 if m == 8 else 0}")
    return "ok\r\n"


def status():
    mpos = ",".join(f"{p / PER_MM:.3f}" for p in pos)
    return f"<Idle|MPos:{mpos}|FS:0,{speed_rpm}>\r\n"


server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(("127.0.0.1", port))
server.listen(2)
client = None

while True:
    readable = [server] + ([client] if client else [])
    ready, _, _ = select.select(readable, [], [], 0.005)
    if not ready:
        continue
    if server in ready:
        conn, _ = server.accept()
        if client is None:
            client = conn
        else:
            conn.close()
        continue
    data = client.recv(4096)
    if not data:
        client.close()
        client = None
        inbuf = b""
        continue
    for byte in data:
        if byte == ord("?"):
            client.sendall(status().encode())
        elif byte in (ord("\n"), ord("\r")):
            line, inbuf = inbuf.decode(), b""
            burst = "(die)" in line
            reply = run_line(line)
            if burst:
                tap.flush()
                sys.exit(1)
            client.sendall(reply.encode())
        else:
            inbuf += bytes([byte])
