"""Z46, Z47: 3 a 75 impulsów serii; Z67: 100 pF a 1 nF; Z62."""
import json, os, subprocess
B = "/dev/shm/emcver-a/target/debug/pcbcraft"; W = "/dev/shm/emcver-a/work/fr"
E = dict(os.environ, TMPDIR="/dev/shm/emcver-a/tmp")
def pi(spec):
    p = subprocess.run([B, "tests", "single-run", "PortImmunity", "--format", "json"], input=json.dumps(spec), cwd=W, env=E, capture_output=True, text=True)
    try: o = json.loads(p.stdout)
    except Exception: return p.stdout[-700:] + p.stderr[-700:]
    return [(t["subtest"], t["status"], t.get("notes"), [f.get("message") or f for f in o["findings"] if f.get("subtest") == t["subtest"]]) for t in o["tests"]]
def show(name, r):
    print("--", name)
    if isinstance(r, str): print("   ", r); return
    for s in r: print("   ", s[0], s[1]); [print("       .", n) for n in s[2] or []]; [print("       !", n) for n in s[3]]
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from plytka import Board, run
def project():
    global W
    b = Board(60, 40, 2); b.zone("GND", "B.Cu")
    b.part("J1", "Connector:X", "X", 5, 20, [(1, "VBUS", 0, 0), (2, "GND", 0, 2), (3, "SIG", 0, 4)])
    b.part("U1", "X:Y", "U", 40, 20, [(1, "VIN", 0, 0), (2, "GND", 0, 2), (3, "SIG", 0, 4)])
    run(b, "c5", labels=True); W = "/dev/shm/emcver-a/work/c5"
if __name__ == "__main__":
    project()
    d = {"d": {"kind": "diode", "nets": ["VBUS", "VIN"], "forward": "0.7V", "at": "1A"}}
    def din(cap, load, esr="5mΩ"): return {**d, "c": {"kind": "capacitor", "nets": ["VIN", "GND"], "value": cap, "esr": esr}, "load": {"kind": "current", "nets": ["VIN", "GND"], "value": load}}
    port = {"pin": "J1.1", "return": "J1.2", "supply": "24V"}
    print("== Z46 wejście 24 V, dioda szeregowa, limit 36 V, 500 V, 33 nF")
    for cap, load in (("2.2uF", "5mA"), ("10uF", "50mA"), ("22uF", "100mA"), ("100uF", "100mA")):
        for name, ev in (("3 (domyślnie)", {}), ("75 co 10us", {"pulses": 75}), ("75 co 200us (5 kHz)", {"pulses": 75, "every": "200us"})):
            show(f"C={cap}, {load}, {name}", pi({"project": "b.kicad_pro", "port": port, "parts": din(cap, load), "events": {"burst": {"kind": "burst", "level": "500V", **ev}}, "expect": {"in": {"signal": "VIN", "max": "36V"}}}))
    print("== Z46 z TVS 24 V przed diodą (26,7/38,9 V)")
    tvs = {"tvs": {"kind": "diode", "nets": ["GND", "VBUS"], "forward": "0.9V", "at": "1A", "breakdown": "26.7V", "clamp": "38.9V", "clamp_at": "15.4A"}}
    for ev in ({}, {"pulses": 75}):
        show(str(ev), pi({"project": "b.kicad_pro", "port": port, "parts": {**din("2.2uF", "5mA"), **tvs}, "events": {"burst": {"kind": "burst", "level": "500V", **ev}}, "expect": {"in": {"signal": "VIN", "max": "36V"}, "e": {"energy": "tvs", "max": "1mJ"}}}))
    print("== Z67 wejście sygnałowe: 100 pF a 1 nF, 1 kV, R 100 om, C 1 nF, 10k")
    for cc in ("100pF", "300pF", "1nF"):
        show(cc, pi({"project": "b.kicad_pro", "port": {"pin": "J1.3", "return": "J1.2"}, "parts": {"r": {"kind": "resistor", "nets": ["SIG", "X"], "value": "100Ω"}, "c": {"kind": "capacitor", "nets": ["X", "GND"], "value": "1nF", "esr": "50mΩ"}, "in": {"kind": "resistor", "nets": ["X", "GND"], "value": "10kΩ"}}, "events": {"burst": {"kind": "burst", "level": "1kV", "coupling": cc}}, "expect": {"in": {"signal": "X", "max": "100kV"}}}))
