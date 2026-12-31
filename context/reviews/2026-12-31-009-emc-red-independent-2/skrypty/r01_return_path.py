"""T01: a via that changes its reference from ground to a supply plane."""
from kibo import *
def base(name, inner2="+3V3", net="SPI_CLK"):
    b = Board(name, 4)
    b.zone("GND", "In1.Cu"); b.zone(inner2, "In2.Cu")
    b.via(net, 20, 20)
    b.track(net, [(5, 20), (20, 20)]); b.track(net, [(20, 20), (50, 20)], "B.Cu")
    return b
def cap(b, x, y):
    # 100 nF between +3V3 and GND, each pad with a via of its own into its plane
    b.part("C1", x, y, [("1", "+3V3", -0.5, 0, 0.5, 0.5), ("2", "GND", 0.5, 0, 0.5, 0.5)], "Capacitor_SMD:C_0402_1005Metric", "100nF")
    b.via("+3V3", x - 1.0, y, 0.5, 0.25); b.via("GND", x + 1.0, y, 0.5, 0.25)
    b.track("+3V3", [(x - 1.0, y), (x - 0.5, y)]); b.track("GND", [(x + 0.5, y), (x + 1.0, y)])
print("### a) GND | +3V3, a ground via 0.8 mm away, no capacitor on the whole board")
b = base("r01a"); b.via("GND", 20.8, 20); b.save(); b.run({"emc": b.spec()}); b.human(["return-path", "OK", "Tests"])
print("### b) GND | +3V3, 100 nF from +3V3 to GND beside the signal via, as routing.md asks")
b = base("r01b"); cap(b, 20.0, 21.2); b.save(); b.run({"emc": b.spec()}); b.human(["return-path", "Tests"])
print("### c) GND | +3V3, nothing beside the via: what the finding proposes")
b = base("r01c"); b.via("GND", 40, 30); b.save(); b.run({"emc": b.spec()}); b.human(["return-path", "Tests"])
print("### d) GND | GND, a ground via 0.8 mm away: right")
b = base("r01d", "GND"); b.via("GND", 20.8, 20); b.save(); b.run({"emc": b.spec()}); b.human(["return-path"])
