"""T: a clock over a slot in its plane."""
from kibo import *
def slotted(b, net, layer, x0=38.0, x1=39.0, y0=5.0):
    # a plane with a slot 1 mm wide from y0 to the lower edge of the board: two halves joined at the top
    w, h = b.w - .3, b.h - .3
    b.zone(net, layer, poly=[(.3, .3), (w, .3), (w, h), (x1, h), (x1, y0), (x0, y0), (x0, h), (.3, h)])
def case(name, layers, segs, slot_layers, vias=(), net="SPI_CLK", planes=None):
    b = Board(name, layers, 80, 50)
    for l in planes or ({2: ["B.Cu"], 4: ["In1.Cu", "In2.Cu"], 6: ["In1.Cu", "In4.Cu"]}[layers]):
        if l in slot_layers: slotted(b, "GND", l)
        else: b.zone("GND", l)
    for layer, pts in segs: b.track(net, pts, layer)
    for x, y in vias: b.via(net, x, y); b.via("GND", x, y - 0.8)
    b.save(); b.run({"emc": b.spec(emc("clock-routing", "ground-plane", "return-path", "stackup", "board-edge"))}); b.human(["clock-routing", "ground-plane", "return-path", "stackup", "board-edge"]); return b
line = [(10, 25), (70, 25)]
print("### a) two layers, 60 mm clock on F.Cu, slot of 45 mm in the only ground below it"); case("r05a", 2, [("F.Cu", line)], ["B.Cu"])
print("### b) four layers, the same clock and slot in In1.Cu"); case("r05b", 4, [("F.Cu", line)], ["In1.Cu"])
print("### c) four layers, the same but the net is SPI_MOSI (not a clock name)"); case("r05c", 4, [("F.Cu", line)], ["In1.Cu"], net="SPI_MOSI")
print("### d) six layers, clock 30 mm on F.Cu over the slot and 40 mm on In2.Cu"); case("r05d", 6, [("F.Cu", [(20, 25), (50, 25)]), ("In2.Cu", [(50, 25), (50, 45), (70, 45)])], ["In1.Cu"], vias=[(50, 25)])
print("### e) six layers S/G/S/S/G/S, clock only on In2.Cu, slot in In1.Cu, In3 empty"); case("r05e", 6, [("In2.Cu", line)], ["In1.Cu"])
print("### f) four layers S/G/P/S, clock on B.Cu above a +3V3 / +5V split")
b = Board("r05f", 4, 80, 50); b.zone("GND", "In1.Cu"); b.zone("+3V3", "In2.Cu", (.3, .3, 38, 49.7)); b.zone("+5V", "In2.Cu", (39, .3, 79.7, 49.7)); b.track("SPI_CLK", line, "B.Cu")
b.save(); b.run({"emc": b.spec(emc("clock-routing"))}); b.human(["clock-routing"])
