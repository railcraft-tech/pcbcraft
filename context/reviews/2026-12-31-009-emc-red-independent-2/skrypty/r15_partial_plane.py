"""T: a pour that covers 25 % of the board is a plane everywhere: lines over bare laminate, and layer changes outside it."""
from kibo import *
def show(b, checks, **settings):
    o = b.run({"e": b.spec(emc(*checks, **settings))})
    for t in o["tests"]: print("  ", t["subtest"], t["status"], "|", " | ".join(t.get("notes", []))[:300])
    for x in o["findings"][:6]: print("     ", x["severity"], x["message"][:330])
CH = ("ground-plane", "stackup", "clock-routing", "return-path", "crosstalk", "board-edge")
def b2(name, share):
    b = Board(name, 2, 80, 50)
    b.zone("GND", "B.Cu", box=(0.3, 0.3, 0.3 + 79.4 * share, 49.7))
    b.part("U1", 10, 25, [("1", "SPI_CLK", 1, 0, .4, .6), ("2", "GND", -1, 0, .4, .6)], "Package_SO:SOIC-8", "MCU")
    b.part("U2", 70, 25, [("1", "SPI_CLK", -1, 0, .4, .6), ("2", "GND", 1, 0, .4, .6)], "Package_SO:SOIC-8", "FLASH")
    b.track("SPI_CLK", [(11, 25), (69, 25)])
    b.track("GND", [(9, 25), (9, 45), (71, 45), (71, 25)], width=0.5); b.via("GND", 9, 30); b.via("GND", 9, 44)
    b.save(); return b
for share in (1.0, 0.6, 0.45, 0.3, 0.26, 0.2):
    print(f"### 2 layers 80x50, SPI_CLK 58 mm on F.Cu, GND on B.Cu under the left {share:.0%} of the board"); show(b2(f"r15a{int(share*100)}", share), CH)
print("### 4 layers: In1 GND only under the left 30 %, In2 whole GND; SPI_CLK F->B at the right, no via near")
def b4(name, share, via):
    b = Board(name, 4, 80, 50)
    b.zone("GND", "In1.Cu", box=(0.3, 0.3, 0.3 + 79.4 * share, 49.7)); b.zone("GND", "In2.Cu")
    b.track("SPI_CLK", [(50, 25), (60, 25)]); b.via("SPI_CLK", 60, 25); b.track("SPI_CLK", [(60, 25), (70, 25)], "B.Cu"); b.via("GND", 10, 25)
    b.via("GND", 10, 10)
    if via: b.via("GND", 60, 26)
    b.save(); return b
show(b4("r15b", 0.3, False), CH); 
print("### the same, In1 whole"); show(b4("r15c", 1, False), CH)
