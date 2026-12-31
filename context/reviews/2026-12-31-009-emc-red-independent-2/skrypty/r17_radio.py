"""RadioIntegration: rotation, back side, sum of radios, near field, arithmetic."""
from kibo import *
import math
def board(name, rot, layer, radios, via):
    b = Board(name, 4, 100, 80); b.zone("GND", "In1.Cu", box=(1, 1, 5, 5))
    b.part("U1", 50, 40, [("1", "GND", 0, 5, 1, 1)], "RF_Module:ESP32", "ESP32", layer=layer)
    b.items[-1] = b.items[-1].replace("(at 50 40)", f"(at 50 40 {rot})", 1)
    b.via("GND", *via); b.product = "product:\n  radio:\n" + "".join(f"    - {r}\n" for r in radios); b.save(); return b
R1 = ["{ part: U1, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 1dB }"]
places = {"up": (50, 28), "down": (50, 52), "left": (38, 40), "right": (62, 40)}
print("### keepOut [-9,-15.75]..[9,-9.75] (library: up). Where is a via in it?")
for layer in ("F.Cu", "B.Cu"):
    for rot in (0, 90, 180, 270):
        hit = []
        for n, p in places.items():
            b = board("r17a", rot, layer, R1, p)
            o = b.run({"r": b.spec(type_="RadioIntegration", keepOut={"U1": {"from": [-9, -15.75], "to": [9, -9.75]}}, radiated=[{"band": "2.4GHz", "max": "20dBm", "source": "EN 300 328"}])})
            if any("via" in x["message"] for x in o["findings"]): hit.append(n)
        print(f"  {layer} rotated {rot:3d} deg: {hit}")
def show(b, **spec):
    o = b.run({"r": b.spec(type_="RadioIntegration", **spec)})
    for t in o["tests"]: print("  ", t["subtest"], t["status"]); [print("      note:", n[:260]) for n in t.get("notes", [])]
    for x in o["findings"]: print("     ", x["severity"], x["message"][:260])
print("### exposure: own numbers"); 
for p, S in ((18, 10), (21, 10), (33, 10)): w = 10 ** ((p - 30) / 10); print(f"  {p} dBm: S = {S} W/m2 at {100*math.sqrt(w/(4*math.pi*S)):.2f} cm; E = 61 V/m at {100*math.sqrt(30*w)/61:.2f} cm; at 20 cm {w/(4*math.pi*.04):.3f} W/m2")
print("### one radio near a limit, 2.4 GHz and 5 GHz together over it")
two = ["{ part: U1, name: wifi, band: 5.5GHz, power: 30dBm, gain: 5dBi, loss: 0dB }", "{ part: U1, name: lte, band: 1.9GHz, power: 24dBm, gain: 10dBi, loss: 0dB }"]
ex = [{"band": "5.5GHz", "max": "10W/m2", "distance": "17cm", "source": "1999/519/EC"}, {"band": "1.9GHz", "max": "9.5W/m2", "distance": "17cm", "source": "1999/519/EC"}]
w = [10 ** ((p - 30) / 10) / (4 * math.pi * .17 ** 2) for p in (35, 34)]; print(f"  own: {w[0]:.2f}/10 + {w[1]:.2f}/9.5 = {w[0]/10 + w[1]/9.5:.2f}")
show(board("r17b", 0, "F.Cu", two, (5, 60)), keepOut={"U1": {"from": [-9, -15.75], "to": [9, -9.75]}}, radiated=[{"band": "5.5GHz", "max": "36dBm", "source": "x"}, {"band": "1.9GHz", "max": "36dBm", "source": "x"}], exposure=ex)
