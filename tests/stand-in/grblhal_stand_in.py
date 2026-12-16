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
Spec kthx: `$n=v` stores a setting (the speeds and accelerations print with three decimals, as grblHAL does; a number the
table lacks is `error:3`), `$$`, `$#` and `$G` print the settings, the offsets and the parser state; `G10 L2 P1` sets
the G54 offset, `M61 Q<n>` the tool; G90 and G91 are understood; `G38.2` moves and then raises `ALARM:5` (the event
`A 5` at the tick of the last step, `Alarm` in the status until the end).
Spec hzak part C: `T<n> M6` to the tool it already has holds nothing and writes no event (like the real firmware); `M0` is
answered only after `~` and the status says `Hold:0` meanwhile (real grblHAL, 2026-12-14); every `~` is logged as a line of
`<event file>.realtime`.
Spec 2vw2: with the environment variable STAND_IN_STRICT_FEED set, `G1` before any feed rate was given is `error:22`
(like grblHAL; older tests send `G1` without one); `!` puts the status in `Hold:0` (a feed hold,
no reply is owed), `~` ends it.
A line with the comment `(run <seconds>)` leaves the firmware in `Run` for that many wall seconds after its `ok` (a planner
buffer that is still executing; a soft reset ends it), and one with `(die)` makes it exit with status 1 before it answers.
"""
import os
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
realtime = open(args[args.index("-E") + 1] + ".realtime", "w")  # every `~` (cycle start), for the tests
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
spindle_on = False  # M3 until M5 or a soft reset
spindle_ccw = 0  # M4
programmed_s = 0.0  # the S word in effect
motion_g1 = False  # the modal motion is G1 (G0 modal: M3 power is 0, as the firmware's laser_disable)
last_q = None  # the S of the last Q line, in thousandths (spec qrdr)
line_number = 0  # the N word of the line being executed, 0 for none
line_written = 0  # the number of the last L line
run_until = 0.0  # `Run` is reported until this monotonic time (`(run <seconds>)`)
relative = False  # G91
tool = 0  # the tool number of the parser state
g54 = [0.0, 0.0, 0.0]
probe_result = ([0.0, 0.0, 0.0], 0)
feed_given = False  # an F word was seen (spec 2vw2: G1 without one is error:22)
m0_pending = False  # the reply of an M0 is owed at the cycle start
settings = {
    0: "5.0", 1: "25", 2: "0", 3: "0", 4: "7", 5: "0", 6: "0", 9: "1", 10: "511", 100: "250.00000", 101: "250.00000",
    102: "250.00000", 110: "500.000", 111: "500.000", 112: "500.000", 120: "10.000", 121: "10.000", 122: "10.000",
    130: "200.000", 131: "200.000", 132: "200.000", 341: "0",
    30: "1000.000", 31: "0.000", 32: "0", 33: "5000.000",
}


def thousandths(value):
    """S as the tap writes it: three decimals, from an integer count of thousandths."""
    return f"{value // 1000}.{value % 1000:03d}"


def setting(number):
    return float(settings[number])


def applied_s(value):
    """S in thousandths: 0 stays 0, any S above 0 is constrained to `$31..$30` as the firmware does."""
    return 0 if value <= 0 else raised(round(min(value, setting(30)) * 1000))


def raised(thousands):
    """A power above 0 is never below `$31` (the firmware constrains the scaled M4 values too)."""
    return 0 if thousands <= 0 else max(thousands, round(setting(31) * 1000))


def laser_mode():
    return settings[32] == "1"


def emit_q(thousands):
    """A `Q` line for the S in thousandths; the duty is S / $30 of the 200 counts a 1 MHz timer has at $33=5000."""
    global last_q
    if thousands != last_q:
        last_q = thousands
        duty = round(thousands / 1000 / setting(30) * 200)
        emit(f"Q {thousandths(thousands)} {duty} 200")


def emit(text):
    events.write(f"{tick} {text}\n")
    events.flush()


def busy():
    """The core stops waiting for the sender: `I 0`, like the tap's first step pulse or dwell."""
    global idle
    if idle:
        idle = False
        emit("I 0")


def move(target, lit):
    """Steps to `target`. In laser mode a lit move (G1 with the spindle on) starts at its S with a `Q` line before the first
    step and ends at 0 after the last one in M4 (M3 keeps its power until the next block or M5); with M4 the power rises with the speed, imitated by a quarter of S at the start
    and half of it from the middle of the move on (the real firmware ramps it with the acceleration); other moves (G0)
    run at 0."""
    global tick, line_written
    deltas = [round(target[axis] * PER_MM) - pos[axis] for axis in range(3)]
    total, done = sum(abs(delta) for delta in deltas), 0
    power = applied_s(programmed_s) if lit and spindle_on and laser_mode() else 0
    for axis in range(3):
        for _ in range(abs(deltas[axis])):
            busy()
            tick += STEP_TICKS
            if laser_mode() and done == 0:
                emit_q(raised(power // 4) if spindle_ccw else power)
            elif laser_mode() and spindle_ccw and done == total // 2:
                emit_q(raised(power // 2))
            if line_number != line_written:
                line_written = line_number
                emit(f"L {line_number}")
            emit(f"S {1 << axis} {(1 << axis) if deltas[axis] < 0 else 0}")
            pos[axis] += 1 if deltas[axis] > 0 else -1
            done += 1
    if laser_mode() and total and spindle_ccw:  # only rate-adjusted (M4) blocks end with the PWM off; M3 keeps its power
        emit_q(0)


def run_line(line):
    """Executes one G-code line and returns the reply text."""
    global tick, state, tool_wanted, line_number, run_until, relative, tool, probe_result, spindle_on
    global feed_given, m0_pending, spindle_ccw, programmed_s, motion_g1, last_q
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
    if line.startswith("$"):
        return run_system_line(line)
    if "#" in line:
        return "error:20\r\n"  # an unknown word: rejected before anything moves
    if state == "Alarm":
        return "error:9\r\n"  # G-code is locked out in an alarm
    words = dict()
    for letter, value in re.findall(r"([A-Z])\s*(-?[0-9.]+)", line.upper()):
        words.setdefault(letter, []).append(float(value))
    gs = [int(g) for g in words.get("G", [])]
    ms = [int(m) for m in words.get("M", [])]
    if "F" in words:
        feed_given = True
    if 1 in gs and not feed_given and os.environ.get("STAND_IN_STRICT_FEED"):
        return "error:22\r\n"
    if 4 in gs:
        busy()
        tick += int(words.get("P", [0])[0] * HZ)
    if 90 in gs or 91 in gs:
        relative = 91 in gs
    if 10 in gs and words.get("L") == [2.0] and words.get("P") == [1.0]:
        for i, axis in enumerate("XYZ"):
            if axis in words:
                g54[i] = words[axis][0]
    if "S" in words:  # an S word applies to its own block, also to a motion on the same line
        programmed_s = words["S"][0]
    if 0 in gs or 1 in gs:
        motion_g1 = 1 in gs
    if 0 in gs or 1 in gs or 38 in gs:
        target = [pos[i] / PER_MM for i in range(3)]
        for i, axis in enumerate("XYZ"):
            if axis in words:
                target[i] = (target[i] if relative else 0.0) + words[axis][0]
        move(target, 1 in gs)
        if 38 in gs:
            # No contact: the move ends where it ends, the probe fails and the firmware raises ALARM:5.
            probe_result = ([p / PER_MM for p in pos], 0)
            state = "Alarm"
            emit("A 5")
            x, y, z = probe_result[0]
            return f"ALARM:5\r\n[PRB:{x:.3f},{y:.3f},{z:.3f}:0]\r\nok\r\n"
    if "S" in words and spindle_on and not ms and 0 not in gs and 1 not in gs:
        # An S of its own: the firmware applies it at once; in laser mode it is 0 under M4 and while G0 is modal.
        lit = not laser_mode() or (not spindle_ccw and motion_g1)
        emit(f"M 1 {spindle_ccw} {thousandths(applied_s(programmed_s) if lit else 0)}")
    for m in ms:
        if m == 61:
            tool = int(words.get("Q", [0])[0])
        elif m == 6:
            tool_wanted = int(words.get("T", [0])[0])
            if tool_wanted != tool:
                state = "Tool"
        elif m == 0:
            state = "Hold:0"
            m0_pending = True
            return ""  # the reply comes with the cycle start
        elif m in (3, 4, 5):
            spindle_on = m != 5
            spindle_ccw = 1 if m == 4 else 0
            # In laser mode the power is 0 until a move lights it (M4: always 0 here, as in the firmware).
            shown = 0 if m == 5 or laser_mode() else applied_s(programmed_s)
            emit(f"M {1 if spindle_on else 0} {spindle_ccw} {thousandths(shown)}")
            if m == 5:
                last_q = 0  # the PWM is off; the next lit move writes its Q again
        elif m in (8, 9):
            emit(f"C {1 if m == 8 else 0} 0")
    return "ok\r\n"


def run_system_line(line):
    """`$I`, `$$`, `$#`, `$G` and `$n=v`."""
    if line == "$I":
        return "[VER:1.1f.stand-in:]\r\n[OPT:V,15,128]\r\nok\r\n"
    if line == "$$":
        return "".join(f"${n}={v}\r\n" for n, v in sorted(settings.items())) + "ok\r\n"
    if line == "$#":
        names = ["G54", "G55", "G56", "G57", "G58", "G59", "G59.1", "G59.2", "G59.3", "G28", "G30", "G92", "TLO"]
        out = []
        for name in names:
            x, y, z = g54 if name == "G54" else (0.0, 0.0, 0.0)
            out.append(f"[{name}:{x:.3f},{y:.3f},{z:.3f}]\r\n")
        x, y, z = probe_result[0]
        out.append(f"[PRB:{x:.3f},{y:.3f},{z:.3f}:{probe_result[1]}]\r\n")
        return "".join(out) + "ok\r\n"
    if line == "$G":
        return f"[GC:G0 G54 G17 G21 G90 G94 G40 G49 G98 G50 M5 M9 T{tool} F0 S0.]\r\nok\r\n"
    match = re.fullmatch(r"\$(\d+)=(.+)", line)
    if match:
        number, value = int(match.group(1)), match.group(2)
        if number not in settings:
            return "error:3\r\n"
        if number in (110, 111, 112, 120, 121, 122, 130, 131, 132):
            try:
                value = f"{float(value):.3f}"
            except ValueError:
                return "error:2\r\n"
        settings[number] = value
    return "ok\r\n"


def status(full=False):
    mpos = ",".join(f"{p / PER_MM:.3f}" for p in pos)
    shown = "Run" if state == "Idle" and time.monotonic() < run_until else state
    # The real one adds Ln:, Ov:, WCO: and more now and then, and all of it, ending in the firmware's name, for 0x87.
    more = "|WCO:0.000,0.000,0.000|WCS:G54|Ov:100,100,100|FW:stand-in" if full else ""
    return f"<{shown}|MPos:{mpos}|Bf:100,1023|FS:0,0{more}>\r\n"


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
    if idle and any(b not in b"?~!\x80\x87" for b in data):
        # The simulator's clock ran ahead while it waited for this line.
        tick += int((time.monotonic() - idle_since) * HZ * RUN_AHEAD)
        idle_since = time.monotonic()
    for byte in data:
        if byte == 0x18:
            received.write("0x18\n")
            received.flush()
            if spindle_on:  # like grblHAL: a soft reset switches the spindle off
                spindle_on = False
                emit("M 0 0 0.000")
            run_until = 0.0
            inbuf = b""
        elif byte == 0x06:
            events.close()
            sys.exit(0)
        elif byte in (ord("?"), 0x80, 0x87):  # grblHAL's own status request is 0x80; 0x87 asks for every field
            client.sendall(status(byte == 0x87).encode())
        elif byte == ord("!"):
            if state == "Idle":
                state = "Hold:0"
        elif byte == ord("~"):
            realtime.write("~\n")
            realtime.flush()
            if state == "Hold:0":
                state = "Idle"
                if m0_pending:
                    m0_pending = False
                    client.sendall(b"[MSG:]\r\nok\r\n")
            elif state == "Tool":
                tick += 20_000
                emit(f"T {tool_wanted}")
                tool = tool_wanted
                state = "Idle"
        elif byte in (ord("\n"), ord("\r")):
            line, inbuf = inbuf.decode(), b""
            # An empty line is answered with ok, "for syncing purposes", like the firmware does.
            client.sendall(run_line(line).encode())
        else:
            inbuf += bytes([byte])
    go_idle()
