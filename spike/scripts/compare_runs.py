#!/usr/bin/env python3
"""Compares two tap event files: are the step sequences (bits, directions) identical, and how many
tick gaps between consecutive step events differ. Gaps above a threshold (default 0.05 s) are counted
apart as idle gaps (input wait, dwell, tool change). Usage: compare_runs.py <a> <b> [hz] [idle_s]"""
import sys

hz = float(sys.argv[3]) if len(sys.argv) > 3 else 16e6
idle = float(sys.argv[4]) if len(sys.argv) > 4 else 0.05


def steps(path):
    out = []
    for line in open(path):
        p = line.split()
        if len(p) >= 4 and p[1] == "S":
            out.append((int(p[0]), p[2], p[3]))
    return out


a, b = steps(sys.argv[1]), steps(sys.argv[2])
print(f"step events: {len(a)} vs {len(b)}; same bit sequence: {[x[1:] for x in a] == [x[1:] for x in b]}")
moving_diff = moving_same = idle_gaps = 0
max_diff = 0
for i in range(1, min(len(a), len(b))):
    da, db = a[i][0] - a[i - 1][0], b[i][0] - b[i - 1][0]
    if da > idle * hz or db > idle * hz:
        idle_gaps += 1
        continue
    if da == db:
        moving_same += 1
    else:
        moving_diff += 1
        max_diff = max(max_diff, abs(da - db))
print(f"gaps below {idle} s: {moving_same} identical, {moving_diff} different (max {max_diff / hz * 1e6:.1f} us)")
print(f"idle gaps (>= {idle} s in either run): {idle_gaps}")
print(f"motion time without idle gaps: a {sum(min(a[i][0]-a[i-1][0], int(idle*hz)) for i in range(1,len(a)))/hz:.3f} s")
