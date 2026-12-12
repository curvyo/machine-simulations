#!/usr/bin/env python3
"""Summarizes a tap event file (`<tick> <kind> <values...>` per line) of the patched grblHAL simulator
or grbl-sim: steps and final position per axis, simulated span, step-interval statistics and every
non-step event. Usage: summarize_events.py <events.txt> [ticks_per_second] [steps_per_mm]"""
import sys

path = sys.argv[1]
hz = float(sys.argv[2]) if len(sys.argv) > 2 else 16e6
spm = float(sys.argv[3]) if len(sys.argv) > 3 else 250.0
axes = "XYZ"
pos = [0, 0, 0]
count = [0, 0, 0]
first = last = None
last_step = [None, None, None]
min_dt = [None, None, None]
others = []
nonmono = 0
prev_tick = None
for line in open(path):
    parts = line.split()
    if len(parts) < 2 or not parts[0].isdigit():
        continue
    tick = int(parts[0])
    if prev_tick is not None and tick < prev_tick:
        nonmono += 1
    prev_tick = tick
    first = tick if first is None else first
    last = tick
    if parts[1] == "S" and len(parts) >= 4:
        step, dirs = int(parts[2]), int(parts[3])
        for i in range(3):
            if step & (1 << i):
                pos[i] += -1 if dirs & (1 << i) else 1
                count[i] += 1
                if last_step[i] is not None:
                    dt = tick - last_step[i]
                    min_dt[i] = dt if min_dt[i] is None else min(min_dt[i], dt)
                last_step[i] = tick
    elif parts[1] != "S":
        others.append((tick, " ".join(parts[1:]), [p / spm for p in pos]))
print(f"events file: {path}")
print(f"span: ticks {first}..{last} = {(last - first) / hz:.3f} s simulated; non-monotonic ticks: {nonmono}")
for i, a in enumerate(axes):
    mdt = f"{min_dt[i] / hz * 1e6:.1f} us" if min_dt[i] else "-"
    print(f"{a}: {count[i]} steps, final {pos[i]} steps = {pos[i] / spm:.3f} mm, min step interval {mdt}")
for tick, ev, p in others:
    print(f"  t={tick / hz:10.4f} s  {ev:<14} at X{p[0]:.3f} Y{p[1]:.3f} Z{p[2]:.3f}")
