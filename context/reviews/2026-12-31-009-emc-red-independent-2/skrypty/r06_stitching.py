"""T: spacing between ground vias at the limit of via-stitching."""
from kibo import *
import math
lam20 = 299.792458 / 0.5 / math.sqrt(4.4) / 20
print(f"lambda/20 at 500 MHz, er 4.4: {lam20:.2f} mm")
def grid(name, pitch, w=100, h=80):
    b = Board(name, 4, w, h); b.zone("GND", "In1.Cu"); b.zone("GND", "In2.Cu")
    nx, ny = int(w // pitch), int(h // pitch)
    ox, oy = (w - (nx - 1) * pitch) / 2, (h - (ny - 1) * pitch) / 2
    for i in range(nx):
        for j in range(ny): b.via("GND", round(ox + i * pitch, 3), round(oy + j * pitch, 3))
    b.save(); b.run({"emc": b.spec(emc("via-stitching"))}); b.human(["via-stitching"])
for p in (14.0, 16.0, 18.0, 20.0, 21.0): print(f"-- square grid of {p} mm = lambda/{lam20*20/p:.1f}"); grid(f"r06_{int(p)}", p)
print("### a row of vias: two of them 28 mm apart on a strip of ground 6 mm wide (lambda/10)")
b = Board("r06row", 2, 90, 6); b.zone("GND", "F.Cu"); b.zone("GND", "B.Cu")
for x in (3, 31, 59, 87): b.via("GND", x, 3)
b.save(); b.run({"emc": b.spec(emc("via-stitching"))}); b.human(["via-stitching"])
