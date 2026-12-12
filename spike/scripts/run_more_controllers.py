#!/usr/bin/env python3
"""Spike (issue #9): runs spike/3axis.nc through the three host builds that build_more_controllers.sh
made, twice each, writes event files in the grblHAL tap format into firmware/more/run/<controller>/<a|b>/
and prints wall/CPU time and a determinism check. Run from the repository root."""
import os
import resource
import shutil
import signal
import struct
import subprocess
import sys
import time

root = os.getcwd()
more = os.path.join(root, "firmware", "more")
prog_gcode = os.path.join(root, "spike", "3axis.nc")
scripts = os.path.join(root, "spike", "scripts")
gcode = [l.strip() for l in open(prog_gcode) if l.strip()]


def cpu():
    ru = resource.getrusage(resource.RUSAGE_CHILDREN)
    return ru.ru_utime + ru.ru_stime


def timed(label, fn):
    c0, t0 = cpu(), time.time()
    fn()
    print(f"{label}: wall {time.time() - t0:.2f} s, cpu {cpu() - c0:.2f} s")


def fluidnc(d):
    shutil.copytree(os.path.join(root, "spike", "configs", "fluidnc", "native_localfs"),
                    os.path.join(d, "native_localfs"))
    os.makedirs(os.path.join(d, "native_nvs"))
    # The emulated NVS is one file per setting; telnet 23 and HTTP 80 need root and the emulator's
    # bind() retries forever, so move them before the first start.
    open(os.path.join(d, "native_nvs", "Telnet.Port"), "wb").write(struct.pack("<i", 23023))
    open(os.path.join(d, "native_nvs", "HTTP.Port"), "wb").write(struct.pack("<i", 23080))
    open(os.path.join(d, "native_nvs", "HTTP.Enable"), "wb").write(struct.pack("<b", 0))
    args = [os.path.join(more, "fluidnc", ".pio", "build", "linux_x86_64", "program")]
    for line in gcode + ["G4 P0.01"]:
        args += ["-c", line]
    env = dict(os.environ, FLUIDNC_TAP=os.path.join(d, "events.txt"))
    with open(os.path.join(d, "output.txt"), "w") as out:
        # exits with SIGABRT at the end ("terminate called without an active exception"): known, harmless
        subprocess.run(args, cwd=d, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, env=env,
                       timeout=120)


def marlin(d):
    prog = os.path.join(more, "marlin", ".pio", "build", "linux_native", "program")
    subprocess.run([sys.executable, "-I", os.path.join(scripts, "ok_sender.py"), prog, d, prog_gcode, "120"],
                   check=True, timeout=200)
    with open(os.path.join(d, "events.txt"), "w") as ev:
        subprocess.run([sys.executable, "-I", os.path.join(scripts, "marlin_gpio_to_events.py"),
                        os.path.join(d, "all_gpio_log.csv")], stdout=ev, check=True)


def g2core(d):
    prog = os.path.join(more, "g2core", "sim", "build", "g2core-sim")
    setup = os.path.join(root, "spike", "configs", "g2core", "setup.gcode")
    subprocess.run([prog, prog_gcode, "--setup", setup, "--out", os.path.join(d, "recording.jsonl"),
                    "--steps", os.path.join(d, "steps.txt")], check=True, timeout=120)
    with open(os.path.join(d, "events.txt"), "w") as ev:
        subprocess.run([sys.executable, "-I", os.path.join(scripts, "g2_steps_to_events.py"),
                        os.path.join(d, "steps.txt")], stdout=ev, check=True)


HZ = {"fluidnc": "1e6", "marlin": "1e9", "g2core": "4e5"}
for name, fn in (("fluidnc", fluidnc), ("g2core", g2core), ("marlin", marlin)):
    for run in "ab":
        d = os.path.join(more, "run", name, run)
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(d)
        timed(f"{name} {run}", lambda: fn(d))
    for run in "ab":
        subprocess.run([sys.executable, "-I", os.path.join(scripts, "summarize_events.py"),
                        os.path.join(more, "run", name, run, "events.txt"), HZ[name], "250"])
    subprocess.run([sys.executable, "-I", os.path.join(scripts, "compare_runs.py"),
                    os.path.join(more, "run", name, "a", "events.txt"),
                    os.path.join(more, "run", name, "b", "events.txt"), HZ[name]])
