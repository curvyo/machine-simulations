#!/usr/bin/env python3
"""Spike converter: Marlin LINUX HAL `all_gpio_log.csv` ("<ns>, <pin>, <event>" with event 2 = RISE,
1 = FALL, 3 = SET_VALUE) into the grblHAL tap line format "<ns> S <step_bits> <dir_bits>" (one line per
rising step edge), "<ns> G <pin> <level>" for spindle and coolant pins. Pins are those of
pins_RAMPS_NATIVE.h; dir level 0 = negative (Marlin's default INVERT_*_DIR false means HIGH = +).
Usage: marlin_gpio_to_events.py <all_gpio_log.csv> > events.txt"""
import sys

STEP = {54: 0, 60: 1, 46: 2}
DIR = {55: 0, 61: 1, 48: 2}
INVERTED_DIR = {61}  # INVERT_Y_DIR true in the default Configuration.h
OTHER = {140, 141, 142, 143}  # spindle enable/dir, flood, mist (set in Configuration_adv.h)
level = {}
dirs = 0
for row in open(sys.argv[1]):
    parts = [x.strip() for x in row.split(",")]
    if len(parts) != 3:
        continue
    ns, pin, ev = int(parts[0]), int(parts[1]), int(parts[2])
    if ev not in (1, 2):
        continue
    up = ev == 2
    if pin in DIR:
        bit = 1 << DIR[pin]
        if pin in INVERTED_DIR:
            up = not up
        dirs = (dirs & ~bit) if up else (dirs | bit)
    elif pin in STEP and up:
        b = 1 << STEP[pin]
        print(f"{ns} S {b} {dirs & b}")
    elif pin in OTHER:
        print(f"{ns} G {pin} {1 if up else 0}")
