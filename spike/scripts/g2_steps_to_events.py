#!/usr/bin/env python3
"""Spike converter: g2core-sim `--steps` file ("<tick> <motor> <direction>", one line per pulse, 400 kHz
DDA ticks, motor 0..2 = X..Z with the spike's setup.gcode) into the grblHAL tap line format
"<tick> S <step_bits> <dir_bits>", pulses of one tick grouped. Direction 1 = negative (checked against
the recording's final `pos`). Usage: g2_steps_to_events.py <steps.txt> > events.txt"""
import sys

cur, bits, dirs = None, 0, 0
for line in open(sys.argv[1]):
    tick, motor, direction = (int(x) for x in line.split())
    if motor > 2:
        continue
    if tick != cur and bits:
        print(f"{cur} S {bits} {dirs}")
        bits, dirs = 0, 0
    cur = tick
    bits |= 1 << motor
    if direction:
        dirs |= 1 << motor
if bits:
    print(f"{cur} S {bits} {dirs}")
