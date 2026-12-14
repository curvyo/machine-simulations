# Testing a sender against the simulated grblHAL

Spec [kthx](../../specs/kthx-test-harness-scenario-dump-faults/specification.md), issue 53. A connector test (Curvyo's
or anyone's) starts the simulated grblHAL from one file, talks to it over TCP or a pty as to a machine, and reads its
state as JSON. Nothing needs a sleep: every time in a dump is simulated time. Part A (scenario, dump, control socket) is
built; faults at a line or a position (parts B and D) and `reset` (part C) are not.

```text
machsim-ctl run --scenario tests/fixtures/scenarios/settings.toml --events /tmp/e.txt \
    --dump /tmp/end.json --control /tmp/m.sock --tcp 0 --exit-when-idle
tcp 127.0.0.1:41233
control /tmp/m.sock
```

- The scenario file (format: [`docs/config-formats.md`](../config-formats.md#scenario-spec-kthx)) names a job and the
  `$<n>=<value>` settings. They are sent before the first line is printed, so the first `$$` of the test already shows
  them (`$110=5000.000`).
- `machsim-ctl dump --control /tmp/m.sock` prints the state as one JSON line while the test runs: position, time,
  settings, offsets, tool, alarms, and how many lines the sender has sent. The sender sees nothing of it (its next line waits
  for the answers of the dump's own `?`, `$$`, `$#`, `$G`).
- `--dump <file>` writes the same at the end of the run; two runs of the same test write the same bytes, also under load,
  except `transport`: it names the listening address, so `--tcp 0` (a free port) or `--pty` makes it differ. To compare two
  dumps byte for byte, pin the port (`--tcp 49713`) or leave `transport` out of the comparison.
- An alarm is in the dump only when the firmware raised it (`A <code>` in the event file): a probe without contact gives
  `ALARM:5`, a soft reset in motion `ALARM:3`; the next `?` says `Alarm`.
- The socket is private (mode 0600), `machsim-ctl run` refuses a path that exists and removes it at the end.

What to know: a request waits up to one second for the sender to have no line outstanding, so a sender that streams its
whole program at once (no `ok` handshake) gets `firmware.settings.stale: true` while the machine runs; `$$`, `$#` and `$G`
are read only in `Idle` and `Alarm`. `time_ns` is the time of the last step. Scenarios, `--dump` and `--control` are for
`--controller grblhal` only.
