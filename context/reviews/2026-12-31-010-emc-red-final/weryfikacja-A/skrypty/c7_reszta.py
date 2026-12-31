"""Z46: wpływ szeregowego 10 nF generatora serii (norma) na narastanie; Z66: zapad jako zwarcie a przerwa; Z47."""
import c5_port as c, re
c.project()
port = {"pin": "J1.1", "return": "J1.2", "supply": "24V"}
D = {"d": {"kind": "diode", "nets": ["VBUS", "VIN"], "forward": "0.7V", "at": "1A"}, "c": {"kind": "capacitor", "nets": ["VIN", "GND"], "value": "2.2uF", "esr": "5mΩ"}, "load": {"kind": "current", "nets": ["VIN", "GND"], "value": "5mA"}}
print("== Z46: 33 nF klamry bez i z 10 nF odcinającym generatora (razem 7,67 nF), 500 V, 75 impulsów co 10 us")
for k in ("33nF", "7.67nF"):
    r = c.pi({"project": "b.kicad_pro", "port": port, "parts": D, "events": {"burst": {"kind": "burst", "level": "500V", "pulses": 75, "coupling": k}}, "expect": {"in": {"signal": "VIN", "max": "36V"}}})
    print("  ", k, r[0][1], [n for n in r[0][2] if "in VIN" in n])
print("== Z66: zapad do 0 V na 1 ms, wejście 24 V bez diody i z diodą, 470 uF, 50 mA; przerwa = dioda idealna w szeregu")
for name, parts in (("bez diody", {"c": {"kind": "capacitor", "nets": ["VBUS", "GND"], "value": "470uF", "esr": "50mΩ"}, "load": {"kind": "current", "nets": ["VBUS", "GND"], "value": "50mA"}}),
                    ("z diodą (jak wyjęta wtyczka)", {**D, "c": {"kind": "capacitor", "nets": ["VIN", "GND"], "value": "470uF", "esr": "50mΩ"}, "load": {"kind": "current", "nets": ["VIN", "GND"], "value": "50mA"}})):
    s = "VBUS" if name == "bez diody" else "VIN"
    r = c.pi({"project": "b.kicad_pro", "port": port, "parts": parts, "events": {"dip": {"kind": "dip", "to": "0V", "for": "1ms"}}, "expect": {"in": {"signal": s, "min": "9V"}}})
    c.show(name, r)
