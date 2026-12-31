"""T: pair-impedance judges the mean of a line; diff-pair-skew counts all copper of a net, but no vias and no series parts."""
from kibo import *
import math
def show(b, checks, **settings):
    o = b.run({"e": b.spec(emc(*checks, **settings))})
    for t in o["tests"]:
        if t["subtest"] in checks: print("  ", t["subtest"], t["status"], "|", " | ".join(t.get("notes", []))[:500])
    for x in o["findings"][:6]: print("     ", x["severity"], x["message"][:330])
def pair(name, pieces, layers=4):
    b = Board(name, layers, 70, 40)
    b.zone("GND", "In1.Cu" if layers == 4 else "B.Cu"); 
    if layers == 4: b.zone("GND", "In2.Cu")
    x = 10
    for w, g, l in pieces:
        for s, n in ((1, "USB_DP"), (-1, "USB_DM")): b.track(n, [(x, 20 + s * (w + g) / 2), (x + l, 20 + s * (w + g) / 2)], width=w)
        x += l
    b.save(); return b
print("### one width: 0.2 mm, gap 0.15; h 0.2104, er 4.4, t 35 um"); show(pair("r16a", [(0.2, 0.15, 40)]), ("pair-impedance",))
print("### 0.35/0.13 alone"); show(pair("r16b", [(0.40, 0.13, 40)]), ("pair-impedance",))
print("### 0.11/0.2 alone"); show(pair("r16c", [(0.12, 0.25, 40)]), ("pair-impedance",))
print("### half and half"); show(pair("r16d", [(0.40, 0.13, 20), (0.12, 0.25, 20)]), ("pair-impedance",))
print("### the same, guessed limits replaced by a named pair of 90 ohm"); show(pair("r16e", [(0.40, 0.13, 20), (0.12, 0.25, 20)]), ("pair-impedance",), pair_impedance={"pairs": [{"nets": ["USB_DP", "USB_DM"], "ohms": 90}]})
print("### skew: both lines 40 mm, and a branch of 6 mm on USB_DP to a test point (it is no delay of the pair)")
b = pair("r16f", [(0.2, 0.15, 40)]); b.track("USB_DP", [(30, 20.175), (30, 26.175)]); b.save(); show(b, ("diff-pair-skew",))
print("### skew: USB_DP longer by 6 mm, and a branch of 6 mm on USB_DM hides it")
b = Board("r16g", 4, 70, 40); b.zone("GND", "In1.Cu"); b.zone("GND", "In2.Cu")
b.track("USB_DP", [(10, 20.175), (30, 20.175), (30, 23.175), (30.4, 23.175), (30.4, 20.175), (50, 20.175)]); b.track("USB_DM", [(10, 19.825), (50, 19.825)])
print(" without the branch:"); b.save(); show(b, ("diff-pair-skew",))
b.track("USB_DM", [(40, 19.825), (40, 13.825)]); print(" with it:"); b.save(); show(b, ("diff-pair-skew",))
