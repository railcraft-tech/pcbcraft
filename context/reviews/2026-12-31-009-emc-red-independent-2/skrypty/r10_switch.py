"""T: a switch node whose name has a voltage, and copper counted twice."""
from kibo import *
def case(name, net, box=(10, 10, 26, 20), tracks=False):
    b = Board(name, 2, 60, 40); b.zone("GND", "B.Cu"); b.zone(net, "F.Cu", box)
    if tracks:
        for i in range(4): b.track(net, [(11, 11.5 + 2 * i), (25, 11.5 + 2 * i)], width=1.0)
    b.save(); b.run({"emc": b.spec(emc("switching-copper"))}); b.human(["switching-copper"])
for n in ("SW", "SW_3V3", "3V3_SW", "/DCDC/16V_PHASE", "Net-(U1-SW)", "Net-(L1-Pad1)", "SW1", "VSW", "SW_NODE", "LX"): print("--", n, "160 mm2"); case("r10_" + "".join(c if c.isalnum() else "_" for c in n), n)
print("### the same copper once as a zone, once with four tracks inside of it: 70 mm2 of copper"); case("r10z", "SW", (10, 10, 26, 14.4)); 
b = Board("r10zt", 2, 60, 40); b.zone("GND", "B.Cu"); b.zone("SW", "F.Cu", (10, 10, 26, 14.4))
for y in (11, 12.2, 13.4): b.track("SW", [(11, y), (25, y)], width=1.0)
b.save(); b.run({"emc": b.spec(emc("switching-copper"))}); b.human(["switching-copper"])
