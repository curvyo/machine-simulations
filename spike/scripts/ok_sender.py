#!/usr/bin/env python3
"""Spike sender for line-based firmware on stdin/stdout (Marlin LINUX HAL): starts the program in
<run dir>, sends each G-code line and waits for "ok", then M400 and waits again, stops the process
group and writes the transcript. Usage: ok_sender.py <program> <run dir> <gcode> [timeout_s]"""
import os
import signal
import subprocess
import sys
import time
import resource
import select

prog, run_dir, gcode = sys.argv[1], sys.argv[2], sys.argv[3]
limit = float(sys.argv[4]) if len(sys.argv) > 4 else 120.0
os.makedirs(run_dir, exist_ok=True)
lines = [l.split(";")[0].strip() for l in open(gcode)]
lines = [l for l in lines if l and not (l.startswith("(") and l.endswith(")"))] + ["M400"]
# stdbuf: the LINUX HAL writes with fputc and never flushes, so a pipe sees nothing until 4 KiB
p = subprocess.Popen(["stdbuf", "-o0", os.path.abspath(prog)], cwd=run_dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                     stderr=subprocess.STDOUT, start_new_session=True, bufsize=0)
log = open(os.path.join(run_dir, "transcript.txt"), "w", buffering=1)
t0 = time.time()


def read_until_ok():
    while time.time() - t0 < limit:
        if not select.select([p.stdout], [], [], 1.0)[0]:
            continue
        raw = p.stdout.readline()
        if not raw:
            return False
        s = raw.decode(errors="replace").rstrip()
        log.write(f"{time.time() - t0:8.3f} < {s}\n")
        if s.startswith("ok"):
            return True
    return False


time.sleep(1.0)
for line in lines:
    log.write(f"{time.time() - t0:8.3f} > {line}\n")
    p.stdin.write((line + "\n").encode())
    if not read_until_ok():
        log.write("no ok, stopping\n")
        break
wall = time.time() - t0
time.sleep(0.5)  # let the logger thread flush
os.killpg(p.pid, signal.SIGTERM)
try:
    p.wait(timeout=3)
except subprocess.TimeoutExpired:
    os.killpg(p.pid, signal.SIGKILL)
    p.wait()
ru = resource.getrusage(resource.RUSAGE_CHILDREN)
print(f"wall {wall:.2f} s, cpu {ru.ru_utime + ru.ru_stime:.2f} s, transcript {run_dir}/transcript.txt")
