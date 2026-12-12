(Spec n030: the same job as tool-length.nc, but the length offset of T2 is given as a value, not measured.)
(Machine: probe-router; tools: probe-tools; material: pine-probe. Setup $341=0, the sender answers the tool change with ~.)
G21 G90 G49
T1 M6
(Work zero of T1 on the touch plate: the plate is 10 mm thick, so the current work Z is 10.)
G53 G0 Z0
G53 G0 X20 Y20
G91 G38.2 Z-60 F200
G90
(The tool has run on past the contact while it stopped: back to the probed point, then zero.)
G1 Z[#5063] F200
G10 L20 P1 Z10
(T1 on the tool setter: its probe result is the reference.)
G53 G0 Z0
G53 G0 X280 Y160
G91 G38.2 Z-60 F200
G90
#100 = #5063
(Cut 1 with T1: 2 mm deep along Y 40.)
G53 G0 Z0
G53 G0 X30 Y40
M3 S12000
G1 Z-2 F200
G1 X70 F600
G53 G0 Z0
M5
(T2: the offset it should get on probe-tools is -7.5, as a value from the controller's table would give it.)
T2 M6
G43.1 Z-7.5
(Cut 2 with T2: 1 mm deep along Y 50.)
G53 G0 Z0
G53 G0 X30 Y50
M3 S12000
G1 Z-1 F200
G1 X70 F600
G53 G0 Z0
M5
