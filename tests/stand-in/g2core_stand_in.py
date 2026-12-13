#!/usr/bin/env python3
"""Stand-in for g2core-sim (spec avqf): same command line (`<program> --setup <file> --out <file> --steps <file>
[--max-seconds N]`), same files, same record kinds, for a small subset of G-code. Used by the gate so that it needs no
firmware and no 32-bit libraries.

Model: 250 steps/mm, 400 kHz DDA tick, start-up of 160 000 ticks, absolute coordinates only. Words understood: G0/G1
X Y Z (one axis after the other, 400 ticks per step), G4 P<s>, T<n> M6, M3/M4 S<rpm> (enable pin 4 low, direction pin 5,
PWM duty pin 6 = rpm / 24 000 ramping 5 rpm per millisecond, the next block waits for the ramp), M5, M7/M8/M9 (no pin,
a `cmd` record only, as in g2core's host build), M2/M30, G81 (status 131). Every non-blank line gets a reply with its
byte count in the footer, as g2core writes one; the setup's lines get one too.
Records: header, out, cmd (twice for T..M6 and spindle lines), dwell, tx, end. The files are written when the run ends.
"""
import json
import re
import sys

PER_MM = 250
STEP_TICKS = 400
START = 160_000
TICKS_PER_MS = 400
MAX_RPM = 24_000


def main():
    args = sys.argv[1:]
    program = args[0]
    opts = {args[i]: args[i + 1] for i in range(1, len(args) - 1, 2)}
    setup_lines = [l for l in open(opts["--setup"]).read().splitlines() if l.strip()]
    lines = open(program).read().splitlines()

    rec = [
        {"t": "header", "harness": 1, "board": "stand-in", "dda_hz": 400000, "setup": opts["--setup"], "program": program}
    ]
    steps = []
    state = {"tick": START, "pos": [0, 0, 0], "net": [0, 0, 0], "count": [0, 0, 0], "rpm": 0, "on": False, "dir": 1}

    def tx(text, k=None):
        rec.append({"t": "tx", "k": state["tick"] if k is None else k, "s": text})

    tx(json.dumps({"r": {"fv": 0.99, "msg": "Loading configs from EEPROM"}, "f": [1, 15, 1]}, separators=(",", ":")), START)
    tx(json.dumps({"r": {"fv": 0.99, "msg": "SYSTEM READY"}, "f": [1, 0, 1]}, separators=(",", ":")), START)
    rec.append({"t": "out", "k": START, "pin": 4, "v": 1})
    rec.append({"t": "out", "k": START, "pin": 6, "v": 0})
    for setup in setup_lines:
        tx(json.dumps({"r": {}, "f": [1, 0, len(setup) + 1]}, separators=(",", ":")))

    def out(pin, value):
        rec.append({"t": "out", "k": state["tick"], "pin": pin, "v": value})

    def cmd(number, times=1):
        for _ in range(times):
            rec.append({"t": "cmd", "k": state["tick"], "type": 2, "line": number})
            state["tick"] += 1

    def move(target):
        for axis in range(3):
            delta = round(target[axis] * PER_MM) - state["pos"][axis]
            for _ in range(abs(delta)):
                state["tick"] += STEP_TICKS
                steps.append(f"{state['tick']} {axis} {1 if delta < 0 else 0}")
                sign = -1 if delta < 0 else 1
                state["pos"][axis] += sign
                state["net"][axis] += sign
                state["count"][axis] += 1

    def spindle(rpm, direction, number):
        cmd(number, 2)
        if rpm == 0:
            out(6, 0)
            out(4, 1)
            state["rpm"] = 0
            return
        out(4, 0)
        out(5, direction)
        target = min(rpm, MAX_RPM)
        while state["rpm"] != target:
            state["tick"] += TICKS_PER_MS
            state["rpm"] = min(target, state["rpm"] + 5)
            out(6, state["rpm"] / MAX_RPM)

    for index, raw in enumerate(lines):
        text = re.sub(r"\(.*?\)", "", raw).strip()
        text = re.sub(r"^N(\d+)\s*", "", text.upper())
        number = int(re.match(r"N(\d+)", raw.strip().upper()).group(1)) if re.match(r"N(\d+)", raw.strip().upper()) else 0
        if not raw.strip():
            continue
        status = 0
        words = {}
        for letter, value in re.findall(r"([A-Z])\s*(-?[0-9.]+)", text):
            words.setdefault(letter, []).append(float(value))
        gs = [int(g) for g in words.get("G", [])]
        ms = [int(m) for m in words.get("M", [])]
        if 81 in gs:
            status = 131
        else:
            if 4 in gs:
                milliseconds = int(words.get("P", [0])[0] * 1000)
                rec.append({"t": "dwell", "k": state["tick"], "ms": milliseconds})
                state["tick"] += milliseconds * TICKS_PER_MS
            if 0 in gs or 1 in gs:
                target = [state["pos"][i] / PER_MM for i in range(3)]
                for i, axis in enumerate("XYZ"):
                    if axis in words:
                        target[i] = words[axis][0]
                move(target)
            if 6 in ms:
                cmd(number, 2)
            for m in ms:
                if m in (3, 4):
                    state["dir"] = 1 if m == 3 else 0
                    spindle(int(words.get("S", [state["rpm"]])[0]), state["dir"], number)
                elif m == 5:
                    spindle(0, state["dir"], number)
                elif m in (7, 8, 9, 2, 30):
                    cmd(number)
        tx(json.dumps({"r": {}, "f": [1, status, len(raw) + 1]}, separators=(",", ":")), START + 1000 + index)

    state["tick"] += 400_000
    rec.append(
        {"t": "end", "k": state["tick"], "steps": state["count"] + [0, 0], "pos": state["net"] + [0, 0], "hash": []}
    )
    with open(opts["--out"], "w") as f:
        for record in rec:
            if record["t"] == "tx":
                record = {"t": "tx", "k": record["k"], "s": record["s"]}
            f.write(json.dumps(record, separators=(",", ":")) + "\n")
    with open(opts["--steps"], "w") as f:
        f.write("".join(line + "\n" for line in steps))


main()
