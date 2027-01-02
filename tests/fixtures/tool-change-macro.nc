(Spec zr2q part B: T2 M6 on the ATC router, its macro drops T1 at slot 1, picks T2 at slot 2, probes the setter and returns. Run with)
(machsim-ctl run --scenario tests/fixtures/scenarios/tool-change-macro.toml --gcode tests/fixtures/tool-change-macro.nc --speed 0 --exit-when-idle --events raw.txt --rebased run.txt --dump end.json)
(T1 is in the spindle at power-on: M61 tells the firmware so.)
M61 Q1
G90 G0 X300 Y300 Z-20
T2 M6
G0 X120
