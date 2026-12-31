"""T: a burst has 75 pulses, and the default calculates 3."""
from kibo import *
def two(b, ref, a, c, x, y, fp, val): b.part(ref, x, y, [("1", a, -.5, 0, .5, .5), ("2", c, .5, 0, .5, .5)], fp, val)
b = Board("r11", 2, 60, 40); b.zone("GND", "B.Cu")
b.part("J1", 8, 10, [("1", "VIN_RAW", 0, 0, 1.7, 1.7, 1.0), ("2", "GND", 0, 5.08, 1.7, 1.7, 1.0)], "Connector:TerminalBlock_1x02", "24V")
two(b, "D2", "VIN_RAW", "VIN", 16, 10, "Diode_SMD:D_SMA", "SS54"); two(b, "C1", "VIN", "GND", 22, 12, "Capacitor_SMD:C_0805", "2.2uF")
b.part("U1", 30, 20, [("1", "VIN", -2, 0, .6, 1), ("2", "GND", 2, 0, .6, 1)], "Package_SO:SOIC-8", "BUCK")
b.save(sch=True)
def spec(keeps, load, level, **burst):
    return b.spec(type_="PortImmunity", port={"pin": "J1.1", "return": "J1.2", "supply": "24V"}, schematic={"C1": {"keeps": keeps, "esr": "5mΩ", "esl": "1nH"}},
        parts={"D2": {"kind": "diode", "nets": ["VIN_RAW", "VIN"], "forward": "0.5V", "at": "3A"}, "load": {"kind": "current", "nets": ["VIN", "GND"], "value": load}},
        events={"burst": {"kind": "burst", "level": level, **burst}}, expect={"converter": {"signal": "VIN", "max": "36V", "events": ["burst"]}})
def show(title, s):
    print("--", title); o = b.run({"burst": s}); 
    for t in o["tests"]: print("  ", t["status"]); [print("     note:", n[:230]) for n in t.get("notes", []) if "not simulated" not in n]
    for x in o["findings"]: print("     finding:", x["message"][:200])
for keeps, load in ((0.5, "5mA"), (0.5, "50mA")):
    for level in ("500V", "1kV"):
        show(f"C1 = 2.2 uF, {keeps:.0%} left, load {load}, burst {level}, default (3 pulses)", spec(keeps, load, level))
        show("   the whole burst, pulses: 75", spec(keeps, load, level, pulses=75))
print("\n### the same at 5 kHz (every 200 us), as EN 301 489-1 asks except for xDSL")
for keeps, load in ((0.5, "0.5mA"), (0.5, "5mA"), (0.5, "50mA")):
    for level in ("500V", "1kV"):
        show(f"load {load}, burst {level}, 75 pulses every 200 us", spec(keeps, load, level, pulses=75, every="200us"))
        show(f"load {load}, burst {level}, 3 pulses every 200 us", spec(keeps, load, level, every="200us"))
