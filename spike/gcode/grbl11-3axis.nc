(GRBL 1.1 3-axis spike program: no M6, no canned cycles in GRBL 1.1)
G21 G90 G17 G94
G54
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
(drill: three holes by hand, G81 does not exist in GRBL 1.1)
G0 X5 Y20
G0 Z2
G1 Z-3 F200
G0 Z5
G0 X10
G0 Z2
G1 Z-3 F200
G0 Z5
G0 X15
G0 Z2
G1 Z-3 F200
G0 Z5
(arc: half circle around 25,20)
G0 X20 Y20
G1 Z-1 F300
G2 X30 Y20 I5 J0 F600
G0 Z5
M9
M5
M3 S8000
G1 X0 Y0 F1000
M5
M30
