"""T: crosstalk depends on how a track is cut, and the 3W limit on two layers."""
from kibo import *
def pair(name, layers, gap, piece, length=40, w=0.2, bend=0.0, n1="SPI_CLK", n2="ADC_IN"):
    b = Board(name, layers)
    if layers == 4: b.zone("GND", "In1.Cu"); b.zone("GND", "In2.Cu")
    else: b.zone("GND", "B.Cu")
    n = round(length / piece)
    xs = [10 + i * length / n for i in range(n + 1)]
    ys = [15 + (bend if i % 2 else 0) for i in range(n + 1)]
    b.track(n1, list(zip(xs, ys))); b.track(n2, [(x, y + w + gap) for x, y in zip(xs, ys)])
    b.save(); b.run({"emc": b.spec(emc("crosstalk"))}); b.human(["crosstalk"]); return b
print("### 4 layers, h = 0.21 mm, clock beside ADC_IN, edge gap 0.15 mm, 40 mm side by side")
for piece in (40, 10, 5, 4.4, 2):
    print(f"-- pieces of {piece} mm in one straight line"); pair(f"r03a{str(piece).replace('.','_')}", 4, 0.15, piece)
print("-- pieces of 4 mm, each 5 um up or down (a line drawn in steps)"); pair("r03b", 4, 0.15, 4, bend=0.005)
print("### 2 layers, h = 1.51 mm, 0.2 mm tracks, 40 mm")
for gap in (0.35, 0.39, 0.41, 0.6, 1.0):
    print(f"-- gap {gap}"); pair(f"r03c{str(gap).replace('.','_')}", 2, gap, 40)
print("### 4 layers, h = 0.21 mm")
for gap in (0.41, 0.6, 0.64):
    print(f"-- gap {gap}"); pair(f"r03d{str(gap).replace('.','_')}", 4, gap, 40)
