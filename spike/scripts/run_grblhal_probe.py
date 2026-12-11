#!/usr/bin/env python3
"""Probe and feed-hold check of the patched grblHAL simulator: starts it with `-p <port>`, streams
probe.nc (G38.2 Z-10) and toggles the simulated probe pin with `p` on the simulator's stdin after
`delay` seconds (what our machine model would do when the tool touches the stock), then streams
throughput.nc with a feed hold after line 3. Usage: run_grblhal_probe.py <grblHAL_sim> <workdir> <port> [delay]"""
import pathlib
import subprocess
import sys
import threading
import time

sim, work, port = sys.argv[1:4]
delay = float(sys.argv[4]) if len(sys.argv) > 4 else 3.0
here = pathlib.Path(__file__).resolve().parent
gcode = here.parent / "gcode"
work = pathlib.Path(work)
work.mkdir(parents=True, exist_ok=True)
(work / "EEPROM.DAT").unlink(missing_ok=True)
proc = subprocess.Popen([str(pathlib.Path(sim).resolve()), "-n", "-t", "1", "-p", port, "-E", "events.txt"],
                        cwd=work, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)


def touch():
    time.sleep(delay)
    print(f"[probe pin toggled after {delay} s]", flush=True)
    proc.stdin.write(b"p")
    proc.stdin.flush()


with open(work / "transcript.txt", "w") as out:
    threading.Thread(target=touch, daemon=True).start()
    subprocess.run([sys.executable, str(here / "sender.py"), "tcp", port, str(gcode / "probe.nc"), "--report-probe"],
                   stdout=out)
    out.write("---- feed hold run ----\n")
    out.flush()
    hold = gcode / "hold.nc"
    subprocess.run([sys.executable, str(here / "sender.py"), "tcp", port, str(hold), "--hold-at-line", "3", "--exit"],
                   stdout=out)
proc.wait(timeout=60)
