(FluidNC 3-axis program: tool change, spindle, coolant, pocket, arc; grblhal-3axis.nc without the three G81 holes)
G21 G90 G17 G94
G54
T1 M6
M3 S12000
M8
G0 Z5
G0 X0 Y0
(pocket 20 x 10 mm, two passes, 2 mm stepover)
G1 Z-1 F300
G1 X20 F800
G1 Y10
G1 X0
G1 Y0
G1 X2 Y2
G1 X18
G1 Y8
G1 X2
G1 Y2
G0 Z5
(arc: half circle around 25,20)
G0 X20 Y20
G1 Z-1 F300
G2 X30 Y20 I5 J0 F600
G0 Z5
M9
M5
T2 M6
M3 S8000
G1 X0 Y0 F1000
M5
M30
