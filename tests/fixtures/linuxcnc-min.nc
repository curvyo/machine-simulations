(LinuxCNC tap smoke program: tool, spindle, coolant, one move out and back)
G21 G90 G17 G94
T1 M6
M3 S12000
M8
G1 X2 F600
G1 X0
M9
M5
M30
