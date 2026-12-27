(Spec zr2q part A-ii: two tool changes with automatic touch-off, the second one fails at the setter. Run with)
(machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-probe-closed.toml --gcode tests/fixtures/tool-change-fail.nc)
$H
G90 G0 X100 Y60 Z-20
T1 M6
T2 M6
