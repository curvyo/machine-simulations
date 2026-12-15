(M0 stops the program: the customer changes the tool by hand, then continues)
G21 G90 G94
T1 M6
M3 S12000
G0 X10 Y10
G1 Z-1 F300
G1 X30
M5
M0
M3 S12000
G1 X50
M5
M30
