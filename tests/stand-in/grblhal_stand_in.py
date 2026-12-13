#!/usr/bin/env python3
"""Stand-in for the tapped grblHAL Simulator (spec yq50): same command line, same replies to a small subset of G-code,
same event file with idle markers. Used by the gate so that it needs no firmware.

Command line (the rest of the simulator's options is ignored): -p <port> -E <event file> -t <factor>.
Model: 250 steps/mm, 16 MHz tick, steps every 800 ticks, one axis after the other, absolute coordinates only.
Words understood: G0/G1 X Y Z, G4 P<s>, T<n> M6 (state Tool until `~`), M3/M5, M8/M9, `$...` settings, `$I`.
Like the real simulator it runs the clock ahead while it waits for the sender (100 times the wall time waited, so the
ticks between `I 1` and the first step differ from run to run), writes `I 1` when it has nothing to do but wait and
`I 0` just before the first step or when a dwell starts. Ctrl-F ends it with the event file closed.
Spec 8s5x: a line that starts with `N<number>` gives its moves that line number; like the tap it writes `L <number>`
just before the first step of a block whose number differs from the one written last (0 for a line without a number),
and it opens the event file for appending so that the sender's program block (`0 G <n> <text>`) stays in front. The lines
it was sent go to `<event file>.received`; a soft reset (0x18) is written there as the line `0x18`, and the probe rule file (`-P`) is copied to
`<event file>.rules`.
A line with the comment `(run <seconds>)` leaves the firmware in `Run` for that many wall seconds after its `ok` (a planner
buffer that is still executing; a soft reset ends it), and one with `(die)` makes it exit with status 1 before it answers.
"""
import re
import select
import shutil
import socket
import sys
import time

HZ = 16_000_000
STEP_TICKS = 800
PER_MM = 250
RUN_AHEAD = 100

args = sys.argv[1:]
port = int(args[args.index("-p") + 1])
events = open(args[args.index("-E") + 1], "a")  # append: the sender may have written the program block
received = open(args[args.index("-E") + 1] + ".received", "w")  # every line the sender sent, for the tests
if "-P" in args:  # the probe rule file (spec n030), kept next to the event file for the tests
    shutil.copy(args[args.index("-P") + 1], args[args.index("-E") + 1] + ".rules")

tick = HZ  # the simulator waits one simulated second before it reads its input
pos = [0, 0, 0]
state = "Idle"
tool_wanted = None
idle = False
idle_since = 0.0
inbuf = b""
spindle = (0, 0, 0)
line_number = 0  # the N word of the line being executed, 0 for none
line_written = 0  # the number of the last L line
run_until = 0.0  # `Run` is reported until this monotonic time (`(run <seconds>)`)


def emit(text):
    events.write(f"{tick} {text}\n")
    events.flush()


def busy():
    """The core stops waiting for the sender: `I 0`, like the tap's first step pulse or dwell."""
    global idle
    if idle:
        idle = False
        emit("I 0")


def move(target):
    global tick, line_written
    for axis in range(3):
        delta = round(target[axis] * PER_MM) - pos[axis]
        for _ in range(abs(delta)):
            busy()
            tick += STEP_TICKS
            if line_number != line_written:
                line_written = line_number
                emit(f"L {line_number}")
            emit(f"S {1 << axis} {(1 << axis) if delta < 0 else 0}")
            pos[axis] += 1 if delta > 0 else -1


def run_line(line):
    """Executes one G-code line and returns the reply text."""
    global tick, state, tool_wanted, line_number, run_until
    received.write(line + "\n")
    received.flush()
    if "(die)" in line:
        events.flush()
        sys.exit(1)
    running = re.search(r"\(run (\d+)\)", line)
    if running:
        run_until = time.monotonic() + int(running.group(1))
    line = re.sub(r"\(.*?\)", "", line).strip()
    numbered = re.match(r"N(\d+)\s*", line.upper())
    line_number = int(numbered.group(1)) if numbered else 0
    if numbered:
        line = line[numbered.end():]
    tick += 1389 * (len(line) + 1)  # the bytes of the line at 115200 baud
    if "#" in line:
        return "error:20\r\n"  # an unknown word: rejected before anything moves
    if line.startswith("$"):
        if line == "$I":
            return "[VER:1.1f.stand-in:]\r\n[OPT:V,15,128]\r\nok\r\n"
        return "ok\r\n"
    words = dict()
    for letter, value in re.findall(r"([A-Z])\s*(-?[0-9.]+)", line.upper()):
        words.setdefault(letter, []).append(float(value))
    gs = [int(g) for g in words.get("G", [])]
    ms = [int(m) for m in words.get("M", [])]
    if 4 in gs:
        busy()
        tick += int(words.get("P", [0])[0] * HZ)
    if 0 in gs or 1 in gs:
        target = [pos[i] / PER_MM for i in range(3)]
        for i, axis in enumerate("XYZ"):
            if axis in words:
                target[i] = words[axis][0]
        move(target)
    for m in ms:
        if m == 6:
            tool_wanted = int(words.get("T", [0])[0])
            state = "Tool"
        elif m in (3, 5):
            emit(f"M {1 if m == 3 else 0} 0 {int(words.get('S', [0])[0]) if m == 3 else 0}")
        elif m in (8, 9):
            emit(f"C {1 if m == 8 else 0} 0")
    return "ok\r\n"


def status():
    mpos = ",".join(f"{p / PER_MM:.3f}" for p in pos)
    shown = "Run" if state == "Idle" and time.monotonic() < run_until else state
    return f"<{shown}|MPos:{mpos}|Bf:100,1023|FS:0,0>\r\n"


def go_idle():
    """Every line received is answered and nothing is moving: the core waits for the sender."""
    global tick, idle, idle_since
    if not idle and not inbuf.strip():
        tick += 5000
        idle = True
        idle_since = time.monotonic()
        emit("I 1")


server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(("127.0.0.1", port))
server.listen(1)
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
            go_idle()
        else:
            conn.close()
        continue
    data = client.recv(4096)
    if not data:
        client.close()
        client = None
        inbuf = b""
        continue
    if idle and any(b not in b"?~!" for b in data):
        # The simulator's clock ran ahead while it waited for this line.
        tick += int((time.monotonic() - idle_since) * HZ * RUN_AHEAD)
        idle_since = time.monotonic()
    for byte in data:
        if byte == 0x18:
            received.write("0x18\n")
            received.flush()
            run_until = 0.0
            inbuf = b""
        elif byte == 0x06:
            events.close()
            sys.exit(0)
        elif byte == ord("?"):
            client.sendall(status().encode())
        elif byte == ord("~"):
            if state == "Tool":
                tick += 20_000
                emit(f"T {tool_wanted}")
                state = "Idle"
        elif byte in (ord("\n"), ord("\r")):
            line, inbuf = inbuf.decode(), b""
            # An empty line is answered with ok, "for syncing purposes", like the firmware does.
            client.sendall(run_line(line).encode())
        else:
            inbuf += bytes([byte])
    go_idle()
