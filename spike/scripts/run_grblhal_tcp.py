#!/usr/bin/env python3
"""Runs the patched grblHAL simulator with `-p <port> -E <events>` in a fresh directory, applies
setup lines (e.g. `$30=24000`), streams a G-code file with sender.py, then ends the simulator
cleanly with Ctrl-F over TCP (SIGTERM would lose buffered events) so the event file is flushed. Usage:
run_grblhal_tcp.py <grblHAL_sim> <workdir> <file.nc> <port> [time_factor] [sender options...]"""
import pathlib
import subprocess
import sys
import time

sim, work, gcode, port = sys.argv[1:5]
factor = sys.argv[5] if len(sys.argv) > 5 else "0"
extra = sys.argv[6:]
here = pathlib.Path(__file__).resolve().parent
work = pathlib.Path(work)
work.mkdir(parents=True, exist_ok=True)
(work / "EEPROM.DAT").unlink(missing_ok=True)
setup = work / "setup.nc"
setup.write_text("$30=24000\n$341=0\n")
t0 = time.monotonic()
proc = subprocess.Popen(
    [str(pathlib.Path(sim).resolve()), "-n", "-t", factor, "-p", port, "-E", "events.txt", "-b", "blocks.txt"],
    cwd=work, stdin=subprocess.PIPE, stdout=open(work / "sim-stdout.txt", "w"), stderr=subprocess.STDOUT,
)
with open(work / "transcript.txt", "w") as out:
    subprocess.run([sys.executable, str(here / "sender.py"), "tcp", port, str(setup.resolve())], stdout=out, check=True)
    subprocess.run([sys.executable, str(here / "sender.py"), "tcp", port, str(pathlib.Path(gcode).resolve()), *extra, "--exit"],
                   stdout=out, check=True)
try:
    proc.wait(timeout=30)
except subprocess.TimeoutExpired:
    proc.kill()
    print("simulator did not exit after Ctrl-F; killed (event file may be truncated)")
print(f"wall {time.monotonic() - t0:.3f} s, exit {proc.returncode}")
