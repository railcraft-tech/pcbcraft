"""Remaining questions: third layer of six, mean impedance, custom clock names."""
from kibo import *
def show(b, checks, **settings):
    o = b.run({"e": b.spec(emc(*checks, **settings))})
    for t in o["tests"]:
        if t["subtest"] in checks: print("  ", t["subtest"], t["status"], "|", " | ".join(t.get("notes", []))[:300])
    for x in o["findings"][:6]: print("     ", x["severity"], x["message"][:260])
print("### six layers, F GND sig GND PWR B; heights 0.1 / 0.55 / 0.11 / 0.55 / 0.1. SPI_CLK F.Cu -> In2.Cu, no ground via near")
b = Board("r20a", 6, 60, 40); b.zone("GND", "In1.Cu"); b.zone("GND", "In3.Cu"); b.zone("+3V3", "In4.Cu")
b.via("SPI_CLK", 20, 20); b.track("SPI_CLK", [(5, 20), (20, 20)]); b.track("SPI_CLK", [(20, 20), (50, 20)], "In2.Cu"); b.via("GND", 40, 35); b.save()
show(b, ("return-path", "clock-routing"))
h1, h2 = 0.55, 0.11; print(f"  own: share of the return current of In2 in In3 (0.11 mm away): {h1/(h1+h2):.0%}, in In1 (0.55 mm away): {h2/(h1+h2):.0%}")
print("### mean impedance: half too low, half too high")
def pair(name, pieces):
    b = Board(name, 4, 70, 40); b.zone("GND", "In1.Cu"); b.zone("GND", "In2.Cu"); x = 10
    for w, g, l in pieces:
        for s, n in ((1, "USB_DP"), (-1, "USB_DM")): b.track(n, [(x, 20 + s * (w + g) / 2), (x + l, 20 + s * (w + g) / 2)], width=w)
        x += l
    b.save(); return b
show(pair("r20b", [(0.40, 0.13, 20), (0.16, 0.2, 20)]), ("pair-impedance",)); show(pair("r20c", [(0.16, 0.2, 40)]), ("pair-impedance",))
print("### clock with a name of its own: clock-routing.nets, and product.frequencies. PIXDATA0 5 mm from the edge... 0.3 mm from the edge of the board")
def clock(name, product=None):
    b = Board(name, 4, 60, 40); b.zone("GND", "In1.Cu"); b.zone("GND", "In2.Cu"); b.track("DCLK", [(5, 0.45), (55, 0.45)]); b.product = product; b.save(); return b
show(clock("r20d"), ("board-edge",)); print("  - clock-routing.nets = [DCLK]"); show(clock("r20e"), ("board-edge", "clock-routing"), clock_routing={"nets": ["DCLK"]})
print("  - product.frequencies: DCLK"); show(clock("r20f", "product:\n  frequencies:\n    DCLK: 25MHz\n"), ("board-edge",))
