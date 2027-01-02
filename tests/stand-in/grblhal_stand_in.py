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
`<event file>.realtime`. Spec zr2q: the byte 0xA3 (tool change acknowledgement) is logged there as the line `0xA3` and does nothing
else; the stand-in does not run the core's automatic touch-off (`$341=3`), it ends a tool change with `~` as in mode 0.
Spec zr2q part A-iii: while `$341` is 1 to 3 every `[MSG:...]` line it sends is also written as `<tick> W <text>` (the real tap's line, for the
messages the stand-in has: `[MSG:]` after `$H` and the alarm texts).
Spec zr2q part B: a line that sets a parameter (`#<_tc_rack_x>=150`, `#1001=1`) is answered `ok` and forgotten; the stand-in mounts no
macro folder (`-d` is ignored) and `M6` stays the manual change.
Spec 2vw2: with the environment variable STAND_IN_STRICT_FEED set, `G1` before any feed rate was given is `error:22`
(like grblHAL; older tests send `G1` without one); `!` puts the status in `Hold:0` (a feed hold,
no reply is owed), `~` ends it.
Spec anjs part A1: the inputs file (`-P`, `machsim-inputs 1`) may hold `limit <axis> <min|max> <steps> no` lines: a switch is
pressed at or beyond that step count of its axis (counted from power-on), a change of the level is written as `N <axes>`
after the step. `$H` (when `$22` bit 0 is set, else `error:5`) runs grblHAL's default cycles, Z and then X Y together, in the
direction `$23` says: seek until a switch, pull off `$27` mm, locate, pull off; an axis without a switch is driven on for
1.5 x `$13x` mm and ends the cycle with `ALARM:9`. It writes `R home`, `H <axes> <0|1>` and `R idle` (`R alarm` and `A 9`
after a failure) and sets MPos to 0 on the axes it homed (force_set_origin, `$22` bit 3). With `$21=1` a move that presses a
switch stops there with `ALARM:1` (`R alarm`, `A 1`; `$X` is `error:79` until a soft reset, as the firmware's critical alarm wants; the real firmware stays refused after the reset while the switch is pressed, the stand-in lets `$X` through then so that a stream test can see the unlock and the release); `$X` unlocks (`R idle`). The status shows `Pn:` with the pressed
axes. Plain moves write no `R` lines (the real firmware writes `R run` and `R idle` around them).
Spec anjs part A2: a `limit` line may end in `nc` (the input is active while no switch of its axis is pressed; the status shows
the input with `$5` applied, as the firmware does, and a hard limit is a change to active as the firmware sees it), `stop <axis>
<min|max> <steps>` lines (`machsim-inputs 2`) are shut-off switches: wired to the limit input of their axis like a limit switch,
and the step that reaches one is the machine's last (`O <x|y|z> <min|max>` after the `N` line); the firmware goes on believing it
moves (MPos), no step is written, the controller stays on. `$H` runs the cycles `$44`..`$46` (axis masks, default Z, then X Y).
Issue 90: `$J=<words>` jogs (a G1 move whose G90/G91 and F do not stay modal, as in the firmware). `$H` seeks at `$25` and
locates and pulls off at `$24` (mm/min) in machine time. With the environment variable STAND_IN_PACE_HOMING set and
`-t <factor>` above 0 the cycle also runs at that factor of real time, as the simulator does with `-t 1`, answering status
requests meanwhile (other bytes wait for the end of the cycle) and writing its events in batches: an axis that finds its
switch first stays on it while the others seek on, long enough for the app's picture (the screenshot tests set it). Other
moves still take no wall time.
Spec kthx part B: every soft reset (0x18) prints the welcome line `GrblHAL 1.1f ['$' or '$HELP' for help]` as the firmware does
(the broker's own reset of a `reset` fault, and the one that starts a new run, wait for it).
Spec kthx part D: an inputs file with the header `machsim-inputs 3` has `gap <ticks>` and `at <n> time <ticks>` / `at <n> box
<x0> <y0> <z0> <x1> <y1> <z1>` fault points, and stdin is the command pipe (`sync`, `arm <n> <seq>`, `timer <n> <ticks>`, `reset`,
`continue`; the pipe's end ends the process). Like the tap it keeps the run clock of the rebase (`gap`, the idle markers it writes)
and, after the step that reaches a fault point, writes `F <n>`, tells the sender in the byte stream (the line `\x01machsim-tap fault <n>`)
and waits for `continue`. A fault point after reply number <seq> (`arm`) stops after that line. A timer runs out at once (the
stand-in has no clock that runs by itself): its `F` is stamped exactly the ticks after the first, and it stops again. In a run
with fault points a move's `ok` comes before its steps, as the firmware's does, so that a point can fall inside the move; a `reset`
in a move raises `ALARM:3`, prints the welcome line and ends the move.
With the environment variable STAND_IN_FREEZE_PAUSE (seconds) the stand-in waits that long, wall time, between the `F` line of a
fault point and its line in the byte stream, so that a test can stop the broker before it hears of the point and then find the
simulator waiting for a `continue` that does not come (criterion 35, SIGKILL).
Spec anjs part B: an inputs file with the header `machsim-inputs 4` is kthx's header 3 and the pipe command `input <pin> <on|off>`
(pins door, estop, reset, hold, start; at a fault point, the clock stands) or `input <pin> <on|off> <n>` (a fault at a line: the
machine must be at rest first; it writes `F <n>`, then answers `pressed`). Spec zr2q part A-ii: the pin `probe` takes `on`, `off` or
`auto` and forces the level of the probe input (the stand-in has no contact rules: `auto` is open); a change is written as `P <0|1>`,
`Pn:` shows `P` while it is closed, and a `G38` that starts with it closed is `ALARM:4` (`A 4`) without moving, as the firmware's. The input is written as `N <letters>` (limit axes X Y Z, then
R H S D E, as `Pn:` prints them) and shows in `Pn:`. A door or a hold pressed in a move stops it after DECEL_STEPS more steps
(`R door`, `R hold`; `Door:1` while the door is open and `Door:0` once it is closed, `Hold:0`); the machine waits for `~` or a start
input (with the door closed) and goes on to the end of the move; a motion line that arrives meanwhile waits (behind a door, where the firmware answers no motion line and no `$` line, it is answered when the machine goes on; in a hold it is answered `ok` at once). A reset
input in a move is `ALARM:3`, an e-stop `ALARM:10` with its message (`Pn:E`; `$X` is refused while the input is active, and until a
soft reset). The timer of a fault with a `duration` runs out when the machine waits (the stand-in has no clock of its own). With this
header every state change is written as `R` (run, door, hold, alarm, idle) and a machine that waits in a hold or behind its door is
idle (`I 1`), as the tap does.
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
# Machine time per wall time in a homing cycle; 0: as fast as it can.
speed = float(args[args.index("-t") + 1]) if "-t" in args and os.environ.get("STAND_IN_PACE_HOMING") else 0.0
pending = b""  # bytes the sender sent during a paced homing cycle, other than status requests
pacing = False  # a paced homing cycle runs: event lines are flushed in batches, as the simulator's stdio buffer does
PACE_BATCH = 0.02  # seconds of machine time written at once while pacing
events = open(args[args.index("-E") + 1], "a")  # append: the sender may have written the program block
received = open(args[args.index("-E") + 1] + ".received", "w")  # every line the sender sent, for the tests
realtime = open(args[args.index("-E") + 1] + ".realtime", "w")  # every `~` (cycle start), for the tests
if "-P" in args:  # the probe rule file (spec n030), kept next to the event file for the tests
    shutil.copy(args[args.index("-P") + 1], args[args.index("-E") + 1] + ".rules")

limits = []  # (axis index, "min"|"max", steps) from the inputs file: limit and shut-off switches
stops = []  # the shut-off switches among them
limit_nc = 0  # the axes whose limit input has a normally closed contact
limit_level = 0  # the axes whose limit input is active
motors_off = False  # a shut-off switch took the power from the motors (spec anjs part A2)
lost = [0, 0, 0]  # steps the firmware believes it made while the motors were off
mpos_origin = [0, 0, 0]  # steps: the physical position that is MPos 0 (set by a homing cycle)
if "-P" in args:
    for text in open(args[args.index("-P") + 1]).read().splitlines()[1:]:
        words = text.split()
        if words and words[0] in ("limit", "stop"):
            limits.append(("xyz".index(words[1]), words[2], int(words[3])))
            if words[0] == "stop":
                stops.append(limits[-1])
            elif words[4] == "nc":
                limit_nc |= 1 << "xyz".index(words[1])

scripted = False  # the header is `machsim-inputs 4`: control inputs are pressed from the pipe (spec anjs part B)
points = []  # (n, ("time", ticks) | ("box", lo, hi)) from the inputs file (spec kthx part D)
pipe = False  # the inputs file has the header `machsim-inputs 3`: stdin is the command pipe
gap_ticks = 0  # the idle gap of the run clock
if "-P" in args:
    lines = open(args[args.index("-P") + 1]).read().splitlines()
    pipe = lines[0] in ("machsim-inputs 3", "machsim-inputs 4")
    scripted = lines[0] == "machsim-inputs 4"
    for text in lines[1:]:
        words = text.split()
        if words and words[0] == "gap":
            gap_ticks = int(words[1])
        elif words and words[0] == "at":
            if words[2] == "time":
                points.append((int(words[1]), ("time", int(words[3]))))
            else:
                box = [int(w) for w in words[3:9]]
                points.append((int(words[1]), ("box", box[:3], box[3:])))
fired_points = set()
boxes = any(rule[0] == "box" for _, rule in points)  # a position trigger is looked at after every step
next_time = min((rule[1] for _, rule in points if rule[0] == "time"), default=float("inf"))  # the first time trigger
reply_seq = 0  # replies (ok, error) written since `sync`
arms = []  # (n, seq) fault points after a reply
timers = []  # (n, ticks): a delay's timer, run out at once after the first stop
fault_tick = 0
PIN_BITS = {"reset": 1, "hold": 2, "start": 4, "door": 8, "estop": 16}  # the order of `Pn:`: R H S D E
PIN_LETTERS = "RHSDE"
probe_forced = None  # spec zr2q part A-ii: None (auto), True (closed) or False (open), set by `input probe <on|off|auto>`
DECEL_STEPS = 50  # steps a move takes to stop after a door or a hold (the firmware's depend on its planner)
pins = 0  # the control inputs that are active
held = None  # "door" or "hold": the machine waits for the input that ends it and a cycle start
resume_flag = False  # a `~` or a start input came while the door was closed
moving = False  # a move is stepping (a hold or a door in it stops it)
stop_request = None  # a pin pressed in a move at a fault point, acted on after that step
queue = []  # motion lines answered `ok` while the machine was held: they run when it goes on
deferred = []  # `input ... <n>` commands that came while a move was stepping: they wait for the machine to be at rest
input_faults = set()  # the faults that pressed an input (their timers run out when the machine waits)
input_timers = []  # (n, ticks) of faults with a `duration`: they run out when the machine waits
last_input = False  # the command before was `input`: a `timer` right after it belongs to that fault
rc_last_step = 0  # the run clock of the rebase: the run time of the last step
rc_shift = 0
rc_group = True  # the file starts with "0 I 1"
rc_busy = 0
rc_busy_since = None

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
    21: "0", 22: "0", 23: "0", 24: "25.000", 25: "500.000", 26: "250", 27: "1.000", 44: "4", 45: "3", 46: "0",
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


def rc_idle(value):
    """The run clock's idle group, as the rebase and the tap do it (`I 1` opens or closes a busy stretch, `I 0` starts one)."""
    global rc_group, rc_busy, rc_busy_since
    if value:
        if not rc_group:
            rc_group, rc_busy, rc_busy_since = True, 0, None
        elif rc_busy_since is not None:
            rc_busy += max(0, tick - rc_busy_since)
            rc_busy_since = None
    elif rc_group and rc_busy_since is None:
        rc_busy_since = tick


def rc_step():
    """The run time of the step written now."""
    global rc_group, rc_shift, rc_last_step
    if rc_group:
        run = rc_last_step + gap_ticks + rc_busy
        rc_group = False
    else:
        run = tick - rc_shift
    rc_shift = tick - run
    rc_last_step = run
    return run


run_tick = 0


def emit(text):
    global run_tick
    events.write(f"{tick} {text}\n")
    if not pacing:
        events.flush()
    if text.startswith("I "):
        rc_idle(int(text[2]))
    elif text.startswith("S "):
        run_tick = rc_step()


class HardLimit(Exception):
    """A move pressed a switch with hard limits on."""


def pressed_axes():
    """The axes whose limit input is active: a switch is pressed at or beyond its step count."""
    mask = 0
    for axis, end, steps in limits:
        if (pos[axis] <= steps) if end == "min" else (pos[axis] >= steps):
            mask |= 1 << axis
    return mask ^ limit_nc


def seen_axes(level=None):
    """The limit inputs as the firmware reads them: the level with `$5` (the invert mask) applied."""
    return (limit_level if level is None else level) ^ (int(float(settings[5])) & 7)


def update_limits():
    """Writes `N` when the level changed; returns the axes that became active as the firmware sees them."""
    global limit_level
    level = pressed_axes()
    if level == limit_level:
        return 0
    risen = seen_axes(level) & ~seen_axes()
    limit_level = level
    emit("N " + n_letters(level))
    return risen


def n_letters(level):
    """The active inputs as `Pn:` prints them: the limit axes X Y Z, then the control inputs R H S D E; `-` for none."""
    letters = "".join("XYZ"[a] for a in range(3) if level >> a & 1)
    letters += "".join(PIN_LETTERS[bit] for bit in range(5) if pins >> bit & 1)
    return letters or "-"


def cut_motors(axis):
    """The step just made may have pressed a shut-off switch: the machine's last one (`O` after the `N` line)."""
    global motors_off
    for stop_axis, end, steps in stops:
        if not motors_off and stop_axis == axis and ((pos[axis] <= steps) if end == "min" else (pos[axis] >= steps)):
            motors_off = True
            emit(f"O {'xyz'[axis]} {end}")


def hard_limit_hit():
    return int(float(settings[21])) & 1 == 1


def emit_state(name):
    emit(f"R {name}")


critical = False  # a hard limit's alarm: `$X` is refused until a soft reset ("Reset to continue")


def alarm(code):
    """The firmware's alarm: state, `R alarm`, `A <code>`."""
    global state, critical
    state = "Alarm"
    critical = code in (1, 10)
    emit_state("alarm")
    emit(f"A {code}")


def step_ticks(rate):
    """The ticks between two steps at `rate` mm/min."""
    return max(1, round(HZ * 60 / (max(rate, 1.0) * PER_MM)))


def keep_pace(start):
    """With `-t` above 0: waits until the wall clock has caught up with the ticks since `start` (wall time, tick),
    answering status requests and keeping the other bytes for later."""
    global pending, client
    if speed <= 0 or client is None:
        return
    due = start[0] + (tick - start[1]) / HZ / speed
    if due - time.monotonic() < PACE_BATCH:
        return
    events.flush()
    while (left := due - time.monotonic()) > 0:
        ready, _, _ = select.select([client], [], [], min(left, 0.05))
        if not ready:
            continue
        data = client.recv(4096)
        if not data:
            return
        for byte in data:
            if byte in (ord("?"), 0x80, 0x87):
                client.sendall(status(byte == 0x87).encode())
            else:
                pending += bytes([byte])


def home_cycle(axes, start):
    """One cycle of `$H` for `axes`: seek, pull off, locate, pull off. Returns the failure's alarm code or None."""
    global tick
    dirs = int(float(settings[23]))
    if motors_off:  # the motors have no power: the axes do not move, nothing is found
        return 9
    pulloff = round(setting(27) * PER_MM)
    # An axis homes toward positive unless `$23` has its bit; the pull-off goes the other way.
    toward = {a: (-1 if dirs >> a & 1 else 1) for a in axes}
    limit = {a: round(1.5 * setting(130 + a) * PER_MM) for a in axes}
    for phase in ("seek", "locate"):
        free, count = set(axes), 0
        ticks = step_ticks(setting(25) if phase == "seek" else setting(24))
        while free:
            if count >= (limit[min(free)] if phase == "seek" else 2 * pulloff):
                return 9
            mask = sum(1 << a for a in free)
            negative = sum(1 << a for a in free if toward[a] < 0)
            busy()
            tick += ticks
            emit(f"S {mask} {negative}")
            for a in free:
                pos[a] += toward[a]
            count += 1
            update_limits()
            if boxes or run_tick >= next_time:  # a fault point is due (the check is inline: it runs once per step)
                points_after_step()
            keep_pace(start)
            free -= {a for a in free if seen_axes() >> a & 1}
        for _ in range(pulloff):
            tick += step_ticks(setting(24))
            mask = sum(1 << a for a in axes)
            emit(f"S {mask} {sum(1 << a for a in axes if toward[a] > 0)}")
            for a in axes:
                pos[a] -= toward[a]
            update_limits()
            if boxes or run_tick >= next_time:  # a fault point is due (the check is inline: it runs once per step)
                points_after_step()
            keep_pace(start)
        if seen_axes() & mask_of(axes):
            return 8
    return None


def mask_of(axes):
    return sum(1 << a for a in axes)


homed = 0


def home():
    """`$H`: the cycles `$44..$46` are axis masks, by default Z, then X and Y together."""
    global state, pacing
    if int(float(settings[22])) & 1 == 0:
        return "error:5\r\n"
    state = "Home"
    emit_state("home")
    start = (time.monotonic(), tick)
    pacing = speed > 0
    try:
        return home_cycles(start)
    except AbortMove:  # a `reset` fault point in the cycle
        return soft_reset_in_motion()
    finally:
        pacing = False
        events.flush()


def home_cycles(start):
    """The cycles of `$H` after `R home`; returns the reply."""
    global state, homed
    for cycle in (44, 45, 46):
        axes = [a for a in range(3) if int(float(settings[cycle])) >> a & 1]
        if not axes:
            continue
        code = home_cycle(axes, start)
        if code:
            alarm(code)
            return f"ALARM:{code}\r\n"
        for a in axes:
            mpos_origin[a] = pos[a]
            homed |= 1 << a
    emit("H " + "".join("XYZ"[a] for a in range(3) if homed >> a & 1) + " 1")
    state = "Idle"
    emit_state("idle")
    return "[MSG:]\r\nok\r\n"


class AbortMove(Exception):
    """A `reset` fault point stopped the move in progress (ALARM:3)."""


cmdbuf = b""  # bytes of the command pipe not yet a whole line
soft_reset_asked = False


def say(text):
    """A line to the sender: the tap's own lines go in the byte stream, like the firmware's replies."""
    if client is not None:
        # Spec zr2q part A-iii: like the tap, a `[MSG:...]` line is also written as `W <text>`, only while `$341` is 1 to 3.
        for line in text.splitlines():
            if line.startswith("[MSG:") and line.endswith("]") and 1 <= setting(341) <= 3:
                emit("W " + line[5:-1])
        client.sendall(text.encode())


def handle(command):
    """One command of the pipe; True for `continue`."""
    global reply_seq, soft_reset_asked, last_input
    words = command.split()
    if not words:
        return False
    after_input, last_input = last_input, False
    if words[0] == "continue":
        return True
    if words[0] == "input":
        last_input = True
        press(words[1], words[2] if words[1] == "probe" else words[2] == "on", int(words[3]) if len(words) > 3 else None, int(words[4]) if len(words) > 4 else None)
        return False
    if words[0] == "reset":
        soft_reset_asked = True
    elif words[0] == "sync":
        reply_seq = 0
        arms.clear()
        say("\x01machsim-tap ack\r\n")
    elif words[0] == "arm":
        arms.append((int(words[1]), int(words[2])))
        say("\x01machsim-tap ack\r\n")
    elif words[0] == "timer":
        # The timer of an input fault runs out when the machine waits; a delay's runs out at once.
        (input_timers if after_input or int(words[1]) in input_faults else timers).append((int(words[1]), int(words[2])))
    return False


def press(pin, on, n, ticks=None):
    """`input <pin> <on|off> [<n> [<ticks>]]`: sets the pin. With `n` (a fault at a line) the machine must be at rest first; the
    answer is `pressed` (not `ack`: the other commands are answered at once), and `ticks` is the timer of the fault, set at the press."""
    global fault_tick
    if n is not None:
        input_faults.add(n)
        if moving and held is None:
            deferred.append((pin, on, n, ticks))
            return
        emit(f"F {n}")
        fault_tick = tick
        if ticks is not None:
            input_timers.append((n, ticks))
    apply_input(pin, on)
    if n is not None:
        say("\x01machsim-tap pressed\r\n")


def apply_input(pin, on):
    """The pin changes: `N`, and a rising edge makes the firmware react."""
    global pins, probe_forced
    if pin == "probe":
        before = probe_forced is True
        probe_forced = {"on": True, "off": False}.get(on)
        if (probe_forced is True) != before:
            emit(f"P {int(probe_forced is True)}")
        return
    bit = PIN_BITS[pin]
    if bool(pins & bit) == on:
        return
    pins = pins | bit if on else pins & ~bit
    emit("N " + n_letters(limit_level))
    if on:
        rising(pin)


def rising(pin):
    """What the firmware does about an input that became active."""
    global stop_request, resume_flag
    if pin == "start":
        resume_flag = held is not None
    elif moving:
        stop_request = pin
    elif pin == "door":
        enter_hold("door")
    elif pin == "estop":
        raise_estop()


def enter_hold(kind):
    """The machine stands in a hold or behind its door: it waits, as the tap's idle mark says."""
    global held, idle
    held = kind
    emit(f"R {kind}" if scripted else "R idle")
    if scripted and not idle:
        idle = True
        emit("I 1")


unlock_message = False  # an e-stop alarm: every soft reset prints the unlock message until `$X` clears it
ESTOP_TEXT = "ALARM:10\r\n[MSG:Emergency stop - clear, then reset to continue]\r\n"


def estop_alarm():
    """The e-stop input: the spindle goes off and the firmware raises ALARM:10, which only a soft reset after the input is off
    (and `$X`) clears. Returns what it prints."""
    global spindle_on, unlock_message
    if spindle_on:
        spindle_on = False
        emit("M 0 0 0.000")
    alarm(10)
    unlock_message = True
    return ESTOP_TEXT


def raise_estop():
    """The e-stop pressed while the machine stands: what the firmware prints comes without a line to answer."""
    say(estop_alarm())


def input_stop_reply(kind):
    """What the firmware prints when a reset or an e-stop input stops the move (the `ok` went out before the steps)."""
    text = estop_alarm() if kind == "estop" else soft_reset_in_motion()
    run_input_timers()  # the firmware's clock runs on: a `duration` runs out
    return text


def run_deferred():
    """The commands that waited for the machine to be at rest."""
    while deferred and not moving:
        press(*deferred.pop(0))


def run_input_timers():
    """The firmware's own clock runs while the machine waits: the timers of faults with a `duration` run out, one after the other."""
    global tick
    while input_timers:
        n, ticks = input_timers.pop(0)
        tick = max(tick, fault_tick + ticks)
        emit(f"F {n}")
        events.flush()
        say(f"\x01machsim-tap fault {n}\r\n")
        pump(True)


def pump(wait):
    """Reads the command pipe; True once `continue` came. With `wait` it blocks for one; the pipe's end ends the process."""
    global cmdbuf
    while True:
        while b"\n" in cmdbuf:
            line, cmdbuf = cmdbuf.split(b"\n", 1)
            if handle(line.decode()):
                return True
        if not wait:
            ready, _, _ = select.select([0], [], [], 0)
            if not ready:
                return False
        data = os.read(0, 4096)
        if not data:
            events.flush()
            sys.exit(0)
        cmdbuf += data


def freeze(n):
    """The clock stops at fault point `n` until the broker says `continue`."""
    global soft_reset_asked, fault_tick, tick
    events.flush()
    fault_tick = tick
    soft_reset_asked = False
    if os.environ.get("STAND_IN_FREEZE_PAUSE"):
        time.sleep(float(os.environ["STAND_IN_FREEZE_PAUSE"]))
    say(f"\x01machsim-tap fault {n}\r\n")
    pump(True)
    while timers:  # a delay's timer: out at once, exactly its ticks after the stop
        timer, ticks = timers.pop(0)
        tick = fault_tick + ticks
        emit(f"F {timer}")
        events.flush()
        say(f"\x01machsim-tap fault {timer}\r\n")
        pump(True)
    if soft_reset_asked:
        soft_reset_asked = False
        raise AbortMove()


def points_after_step():
    """After a step: the fault points the run clock or the position has reached."""
    global next_time
    for n, rule in points:
        if n in fired_points:
            continue
        if rule[0] == "time":
            hit = run_tick >= rule[1]
        else:
            hit = all(rule[1][a] <= pos[a] <= rule[2][a] for a in range(3))
        if hit:
            fired_points.add(n)
            next_time = min((r[1] for k, r in points if r[0] == "time" and k not in fired_points), default=float("inf"))
            emit(f"F {n}")
            freeze(n)


def reply(text):
    """Sends reply text line by line; a fault point that waits for a reply stops the clock after it."""
    global reply_seq
    for line in text.splitlines(keepends=True):
        say(line if line.endswith("\n") else line + "\r\n")
        if pipe and (line.startswith("ok") or line.startswith("error")):
            reply_seq += 1
            for arm in [a for a in arms if a[1] == reply_seq]:
                arms.remove(arm)
                emit(f"F {arm[0]}")
                freeze(arm[0])


def busy():
    """The core stops waiting for the sender: `I 0`, like the tap's first step pulse or dwell."""
    global idle
    if idle:
        idle = False
        emit("I 0")


class InputStop(Exception):
    """A reset or an e-stop input stopped the move in progress."""

    def __init__(self, kind):
        super().__init__(kind)
        self.kind = kind


def decelerate(axis, negative, remaining):
    """The step that stood at the fault point was the last at full speed: a door or a hold needs DECEL_STEPS more steps (fewer
    when the move ends first), a reset or an e-stop none. Returns the steps made."""
    global stop_request, tick
    kind, stop_request = stop_request, None
    if kind in ("reset", "estop"):
        raise InputStop(kind)
    steps = min(DECEL_STEPS, remaining)
    for _ in range(steps):
        tick += STEP_TICKS
        emit(f"S {1 << axis} {(1 << axis) if negative else 0}")
        pos[axis] += -1 if negative else 1
        update_limits()
    enter_hold(kind)
    wait_held()
    return steps


def move(target, lit):
    """Steps to `target`. In laser mode a lit move (G1 with the spindle on) starts at its S with a `Q` line before the first
    step and ends at 0 after the last one in M4 (M3 keeps its power until the next block or M5); with M4 the power rises with the speed, imitated by a quarter of S at the start
    and half of it from the middle of the move on (the real firmware ramps it with the acceleration); other moves (G0)
    run at 0. A door or a hold pressed in the move stops it (spec anjs part B); it goes on when they end."""
    global tick, line_written, moving
    deltas = [round(target[axis] * PER_MM) - pos[axis] - lost[axis] for axis in range(3)]
    total, done = sum(abs(delta) for delta in deltas), 0
    power = applied_s(programmed_s) if lit and spindle_on and laser_mode() else 0
    if total and held:  # a move that comes while the door is open or a hold stands waits
        wait_held()
    started = False
    moving = True
    try:
        for axis in range(3):
            remaining = abs(deltas[axis])
            while remaining > 0:
                remaining -= 1
                if motors_off:  # the firmware believes it steps; the machine stands (no event, no time)
                    lost[axis] += 1 if deltas[axis] > 0 else -1
                    done += 1
                    continue
                busy()
                if scripted and not started:
                    started = True
                    emit("R run")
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
                risen = update_limits()
                cut_motors(axis)
                if risen and hard_limit_hit():
                    raise HardLimit()
                if boxes or run_tick >= next_time:  # a fault point is due (the check is inline: it runs once per step)
                    points_after_step()
                if stop_request:
                    stopped = decelerate(axis, deltas[axis] < 0, remaining)
                    remaining -= stopped
                    done += stopped
    finally:
        moving = False
    if started:
        emit("R idle")
    if laser_mode() and total and spindle_ccw:  # only rate-adjusted (M4) blocks end with the PWM off; M3 keeps its power
        emit_q(0)


def wait_held():
    """The machine stands in a hold or behind its door and waits for the input that ends it and a cycle start (`~` or the start
    input). The firmware's own clock runs meanwhile: the timers of faults with a `duration` run out."""
    global resume_flag, held, moving, tick
    was_moving, moving = moving, False
    run_input_timers()
    while True:
        run_deferred()
        run_input_timers()
        if resume_flag and not pins & PIN_BITS["door"]:
            break
        ready, _, _ = select.select([client, 0] if pipe else [client], [], [], 0.05)
        if client in ready:
            data = client.recv(4096)
            if not data:
                break
            feed(data)
        elif pipe and 0 in ready:  # the sender's bytes first: an input at a line must not overtake a cycle start sent before it
            pump(False)
    resume_flag = False
    held = None
    moving = was_moving
    if scripted:
        emit("R run")


def run_line(line, log=True, quiet=False):
    """Executes one G-code line and returns the reply text; `log`: the sender sent it (not a jog's own move)."""
    global tick, state, tool_wanted, line_number, run_until, relative, tool, probe_result, spindle_on
    global feed_given, m0_pending, spindle_ccw, programmed_s, motion_g1, last_q
    early = False  # the reply went out before the steps (a run with fault points)
    if log:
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
    if re.fullmatch(r"#(<[A-Za-z_][A-Za-z_0-9]*>|[0-9]+)\s*=\s*-?[0-9.]+", line):
        return "ok\r\n"  # a parameter line (spec zr2q part B): answered, kept nowhere, the stand-in runs no macro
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
        # Machine coordinates: the homing cycle moved their zero (`mpos_origin`).
        target = [(pos[i] + lost[i] - mpos_origin[i]) / PER_MM for i in range(3)]
        for i, axis in enumerate("XYZ"):
            if axis in words:
                target[i] = (target[i] if relative else 0.0) + words[axis][0]
        if 38 in gs and probe_forced:
            alarm(4)  # the probe is closed at the start: the firmware's alarm, no move
            return "ALARM:4\r\nok\r\n"
        early = pipe and 38 not in gs
        if early and not quiet:  # the firmware answers a move when it has planned it, before the first step (a fault point may fall inside it)
            reply("ok\r\n")
        try:
            move([target[i] + mpos_origin[i] / PER_MM for i in range(3)], 1 in gs)
        except HardLimit:
            alarm(1)
            return "ok\r\nALARM:1\r\n[MSG:Reset to continue]\r\n"
        except AbortMove:
            return soft_reset_in_motion()
        except InputStop as stop:
            return input_stop_reply(stop.kind)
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
    return "" if early else "ok\r\n"


def soft_reset_in_motion():
    """A `reset` fault point in a move: the alarm the firmware raises when the steppers are stopped, and its welcome."""
    global spindle_on, run_until, critical
    if spindle_on:
        spindle_on = False
        emit("M 0 0 0.000")
    run_until = 0.0
    alarm(3)
    critical = False
    return "ALARM:3\r\n\r\nGrblHAL 1.1f ['$' or '$HELP' for help]\r\n[MSG:'$H'|'$X' to unlock]\r\n"


def run_system_line(line):
    """`$I`, `$$`, `$#`, `$G`, `$H`, `$X` and `$n=v`."""
    global state, relative, motion_g1, feed_given, unlock_message
    if line == "$H":
        return home()
    if line.startswith("$J="):
        # A jog is a G1 move; its distance mode and feed are its own, the parser state stays as it was.
        kept = (relative, motion_g1, feed_given)
        reply = run_line("G1 " + line[3:], log=False)
        relative, motion_g1, feed_given = kept
        return reply
    if line == "$X":
        if critical or pins & PIN_BITS["estop"]:
            return "error:79\r\n"
        if state == "Alarm":
            state = "Idle"
            emit_state("idle")
        unlock_message = False
        return "[MSG:Caution: Unlocked]\r\nok\r\n"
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
    mpos = ",".join(f"{(p + extra - o) / PER_MM:.3f}" for p, extra, o in zip(pos, lost, mpos_origin))
    shown = "Run" if state == "Idle" and time.monotonic() < run_until else state
    if held == "door":
        shown = f"Door:{1 if pins & PIN_BITS['door'] else 0}"
    elif held == "hold":
        shown = "Hold:0"
    # The real one adds Ln:, Ov:, WCO: and more now and then, and all of it, ending in the firmware's name, for 0x87.
    more = "|WCO:0.000,0.000,0.000|WCS:G54|Ov:100,100,100|FW:stand-in" if full else ""
    letters = "P" if probe_forced else ""
    letters += "".join("XYZ"[a] for a in range(3) if seen_axes() >> a & 1)
    letters += "".join(PIN_LETTERS[bit] for bit in range(5) if pins >> bit & 1)
    shown_pins = f"|Pn:{letters}" if letters else ""
    return f"<{shown}|MPos:{mpos}|Bf:100,1023|FS:0,0{shown_pins}{more}>\r\n"


def go_idle():
    """Every line received is answered and nothing is moving: the core waits for the sender."""
    global tick, idle, idle_since
    if not idle and not inbuf.strip():
        tick += 5000
        idle = True
        idle_since = time.monotonic()
        emit("I 1")


update_limits()  # a switch pressed at the power-on position is active from the start (the tap does the same)

server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(("127.0.0.1", port))
server.listen(1)
client = None

def resume_idle():
    """The machine stood in a hold or behind its door with nothing moving: the cycle start ends it, and what was queued runs."""
    global resume_flag, held
    resume_flag = False
    held = None
    if scripted:
        emit("R idle")
    drain_queue()


def drain_queue():
    """The motion lines that were answered `ok` while the machine was held run now (in order, until a hold stops them again)."""
    while queue and held is None and not moving:
        line, answered = queue.pop(0)
        if answered:
            run_line(line, log=False, quiet=True)
        else:
            reply(run_line(line, log=False))


MOTION_LINE = re.compile(r"\s*(N\d+\s*)?G0?[01]\b")


def feed(data):
    """The bytes the sender sent: realtime commands act at once, a line ends at its line end."""
    global inbuf, critical, spindle_on, run_until, state, m0_pending, tool, held, resume_flag, queue, tick
    for byte in data:
        if byte == 0x18 and pins & PIN_BITS["estop"]:
            # With the e-stop input on the firmware stays in its alarm loop: the reset shows nothing and unlocks nothing.
            received.write("0x18\n")
            received.flush()
        elif byte == 0x18:
            # Every soft reset prints the welcome line, as the firmware does (spec kthx part B: the broker's own reset waits for it).
            client.sendall(b"\r\nGrblHAL 1.1f ['$' or '$HELP' for help]\r\n")
            if critical or unlock_message:
                # As the firmware after a reset out of a critical alarm (protocol.c: the lock message once the input is flushed):
                # a sender waits for this line before it sends anything, as bytes sent earlier are thrown away (issue 91).
                say("[MSG:'$H'|'$X' to unlock]\r\n")
            critical = False
            received.write("0x18\n")
            received.flush()
            if spindle_on:  # like grblHAL: a soft reset switches the spindle off
                spindle_on = False
                emit("M 0 0 0.000")
            run_until = 0.0
            inbuf = b""
            held, resume_flag, queue = None, False, []
        elif byte == 0x06:
            events.close()
            sys.exit(0)
        elif byte in (ord("?"), 0x80, 0x87):  # grblHAL's own status request is 0x80; 0x87 asks for every field
            client.sendall(status(byte == 0x87).encode())
        elif byte == ord("!"):
            if state == "Idle":
                state = "Hold:0"
        elif byte == 0xA3:
            # Spec zr2q: the tool change acknowledgement (CMD_TOOL_ACK). The stand-in has no automatic touch-off; it takes the
            # byte as a realtime command, as the firmware does, and writes it to the realtime log in front of the `~`.
            realtime.write("0xA3\n")
            realtime.flush()
        elif byte == ord("~"):
            realtime.write("~\n")
            realtime.flush()
            if held is not None:
                resume_flag = not pins & PIN_BITS["door"]  # with the door open a cycle start does nothing
            elif state == "Hold:0":
                state = "Idle"
                if m0_pending:
                    m0_pending = False
                    reply("[MSG:]\r\nok\r\n")
            elif state == "Tool":
                tick += 20_000
                emit(f"T {tool_wanted}")
                tool = tool_wanted
                state = "Idle"
        elif byte in (ord("\n"), ord("\r")):
            line, inbuf = inbuf.decode(), b""
            if held is not None and (MOTION_LINE.match(line.upper()) or (held == "door" and line.startswith("$"))):
                # Behind an open door the firmware takes the line in and answers it when the cycle goes on; in a hold the
                # planner takes it (`ok`) and it runs when the machine goes on.
                received.write(line + "\n")
                received.flush()
                if held == "hold":
                    reply("ok\r\n")
                queue.append((line, held == "hold"))
            else:
                # An empty line is answered with ok, "for syncing purposes", like the firmware does.
                reply(run_line(line))
                drain_queue()
        else:
            inbuf += bytes([byte])
    go_idle()


while True:
    if pipe:
        run_deferred()
        run_input_timers()
        if held is not None and resume_flag and not moving and not pins & PIN_BITS["door"]:
            resume_idle()
    readable = [server] + ([client] if client else []) + ([0] if pipe else [])
    ready, _, _ = select.select(readable, [], [], 0 if pending else 0.005)
    if not ready and not pending:
        continue
    # The broker writes the sender's bytes before the command that follows them (an `input` at a line): bytes that wait on the
    # connection are read first, so that an input is never applied before a cycle start the sender sent ahead of it.
    if pipe and 0 in ready and client not in ready:
        pump(False)
        if ready == [0]:
            continue
    if server in ready:
        conn, _ = server.accept()
        if client is None:
            client = conn
            go_idle()
        else:
            conn.close()
        continue
    fresh = client.recv(4096) if client in ready else None
    if fresh == b"":
        client.close()
        client = None
        inbuf, pending = b"", b""
        continue
    data, pending = pending + (fresh or b""), b""
    if idle and any(b not in b"?~!\x80\x87" for b in data):
        # The simulator's clock ran ahead while it waited for this line.
        tick += int((time.monotonic() - idle_since) * HZ * RUN_AHEAD)
        idle_since = time.monotonic()
    feed(data)
