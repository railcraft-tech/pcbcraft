"""Z46: szukanie konfiguracji, w której 3 impulsy przechodzą, a 75 nie (bez podpowiedzi programu)."""
import c5_port as c, re
from concurrent.futures import ThreadPoolExecutor
c.project()
port = {"pin": "J1.1", "return": "J1.2", "supply": "24V"}
def one(a):
    cap, load, lv, extra, lim = a
    parts = {"d": {"kind": "diode", "nets": ["VBUS", "VIN"], "forward": "0.7V", "at": "1A"}, "c": {"kind": "capacitor", "nets": ["VIN", "GND"], "value": cap, "esr": "5mΩ"}, "load": {"kind": "current", "nets": ["VIN", "GND"], "value": load}}
    if extra: parts["cin"] = {"kind": "capacitor", "nets": ["VBUS", "GND"], "value": extra, "esr": "10mΩ"}
    row = []
    for n in (3, 75):
        r = c.pi({"project": "b.kicad_pro", "port": port, "parts": parts, "events": {"burst": {"kind": "burst", "level": lv, "pulses": n}}, "expect": {"in": {"signal": "VIN", "max": lim}}})
        if isinstance(r, str): return a, r
        tops = [float(m.group(1)) for x in r[0][2] for m in [re.search(r"in VIN .* to ([\d.]+) V", x)] if m]
        row.append((n, r[0][1], max(tops)))
    return a, row
cases = [(cap, load, lv, extra, "36V") for cap in ("1uF", "2.2uF", "4.7uF") for load in ("5mA", "20mA", "50mA") for lv in ("500V", "1kV", "2kV") for extra in (None, "100nF")]
with ThreadPoolExecutor(6) as ex:
    for a, r in ex.map(one, cases): print(a, r)
