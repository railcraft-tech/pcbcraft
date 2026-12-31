"""T: FrequencyResponse: the top of a narrow resonance between two points, and harmonics beside the real frequency."""
from kibo import *
import math
def two(b, ref, a, c, x, y, fp, val): b.part(ref, x, y, [("1", a, -.5, 0, .5, .5), ("2", c, .5, 0, .5, .5)], fp, val)
def board(name, L="10uH", C="1uF"):
    b = Board(name, 2, 60, 40); b.zone("GND", "B.Cu")
    b.part("J1", 8, 10, [("1", "VBUS", 0, 0, 1.7, 1.7, 1.0), ("2", "GND", 0, 5.08, 1.7, 1.7, 1.0)], "Connector:TerminalBlock_1x02", "5V")
    two(b, "L1", "VBUS", "VIN", 16, 10, "Inductor_SMD:L_1210", L); two(b, "C1", "VIN", "GND", 22, 12, "Capacitor_SMD:C_0805", C)
    b.product = "product:\n  frequencies:\n    U3: 500kHz\n"
    b.part("U3", 30, 20, [("1", "VIN", -2, 0, .6, 1), ("2", "GND", 2, 0, .6, 1)], "Package_SO:SOIC-8", "BUCK")
    b.save(sch=True); return b
def show(b, title, **spec):
    o = b.run({"r": b.spec(type_="FrequencyResponse", **spec)})
    for t in o["tests"]: print(f"  {title}: {t['status']} |", " | ".join(n for n in t.get("notes", []) if "not simulated" not in n)[:330])
    for x in o["findings"]: print("       ", x["message"][:260])
    if not o["tests"]: print(b.err[:800], o)
b = board("r14a")
f0 = 1 / (2 * math.pi * math.sqrt(10e-6 * 1e-6)); Z0 = math.sqrt(10e-6 / 1e-6)
print(f"### narrow top: L 10 uH, C 1 uF, f0 {f0/1e3:.2f} kHz, Z0 {Z0:.2f} ohm; impedance at VIN")
for r in (0.316, 0.105, 0.0316):
    q = Z0 / r
    s = {"L1": {"resistance": f"{r*1000:.1f}mΩ"}, "C1": {"keeps": 1.0, "esr": "0.1mΩ", "esl": "0.1nH"}}
    parts = {"src": {"kind": "voltage", "nets": ["VBUS", "GND"], "value": "5V"}}
    print(f" Q = {q:.0f}, top expected {Z0*q:.1f} ohm; tops found by position of the grid:")
    for start in ("1kHz", "1.003kHz", "1.006kHz"):
        for pts in (None, 1000):
            show(b, f"from {start:8s} points {pts or 'default':>7}", schematic=s, parts=parts, **({"points": pts} if pts else {}),
                 expect={"supply": {"impedance": "VIN", "from": start, "to": "1MHz", "max": "1Ω"}})
print("### a realistic limit between: Q 100, max 250 ohm, the same circuit from three starts")
s = {"L1": {"resistance": "31.6mΩ"}, "C1": {"keeps": 1.0, "esr": "0.1mΩ", "esl": "0.1nH"}}
for start in ("1kHz", "1.003kHz", "1.006kHz"):
    show(b, f"from {start}", schematic=s, parts=parts, expect={"supply": {"impedance": "VIN", "from": start, "to": "1MHz", "max": "250Ω"}})
print("### harmonics_of U3 (500 kHz): the filter resonates at 480 kHz, the converter runs at 480 kHz (-4 %)")
b = board("r14b", "1uH", "110nF")
s = {"L1": {"resistance": "30mΩ"}, "C1": {"keeps": 1.0, "esr": "10mΩ", "esl": "0.5nH"}}
for h in ("U3", None):
    show(b, f"harmonics_of {h}", schematic=s, parts=parts, expect={"supply": {"impedance": "VIN", "from": "150kHz", "to": "30MHz", "max": "40Ω", **({"harmonics_of": h} if h else {})}})
