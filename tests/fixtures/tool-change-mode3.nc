(Spec zr2q part A-i: the firmware's own tool change with automatic touch-off, `$341=3`. Run with)
(machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-mode3.toml --gcode tests/fixtures/tool-change-mode3.nc)
$H
G90 G0 X100 Y60 Z-20
T2 M6
G0 X120
