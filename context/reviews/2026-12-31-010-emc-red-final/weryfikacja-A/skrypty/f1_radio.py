"""Z51-Z54, P13: RadioIntegration na prawdziwym programie, DRC KiCada i własny rachunek pola bliskiego."""
import json, math, os, subprocess, shutil
from plytka import Board, run, BIN, WORK, u, single
E = dict(os.environ, TMPDIR="/dev/shm/emcver-a/tmp")
def zone(layer, pts):
    p = " ".join(f"(xy {x} {y})" for x, y in pts)
    return f'(zone (net 0) (net_name "") (layer "{layer}") (uuid "{u()}") (hatch edge 0.5) (connect_pads (clearance 0)) (min_thickness 0.25) (filled_areas_thickness no) (keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed)) (fill (thermal_gap 0.5) (thermal_bridge_width 0.5)) (polygon (pts {p})))'
def rect(x0, y0, x1, y1): return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
def radio(b, name, product, spec):
    run(b, name, product=product); d = os.path.join(WORK, name)
    json.dump({"type": "RadioIntegration", "spec": {"project": "../../b.kicad_pro", **spec}}, open(d + "/tests/pcbcraft/radio.json", "w"))
    return single(d, "radio"), d
def drc(d):
    subprocess.run(["kicad-cli", "pcb", "drc", "--format", "json", "-o", "drc.json", "b.kicad_pcb"], cwd=d, capture_output=True, env=E)
    o = json.load(open(d + "/drc.json")); return [v["type"] + ": " + v["description"] for v in o["violations"] if "keepout" in v["type"] or "items_not_allowed" in v["type"] or "not allowed" in v["description"].lower()]
P = "product:\n  radio:\n"
print("== Z53")
for name, front in (("ten sam obrys F i B", rect(30, 5, 50, 15)), ("F.Cu 32-50, B.Cu 30-50", rect(32, 5, 50, 15)), ("ten sam obrys, inna kolejność wierzchołków", [(50, 5), (50, 15), (30, 15), (30, 5)])):
    b = Board(60, 40, 2); b.part("U1", "RF_Module:X", "X", 40, 20, [(1, "GND", 0, 0)], extra=zone("F.Cu", front) + zone("B.Cu", rect(30, 5, 50, 15)))
    b.track("CLK", "F.Cu", 35, 10, 45, 10)
    r, d = radio(b, "z53", P + "    - {part: U1, band: 2.4GHz}\n", {})
    print("--", name, r["antenna-keep-out"] if r else None, "| DRC:", drc(d))
print("== Z52, Z54, P13")
b = Board(60, 40, 2); b.part("U1", "RF_Module:X", "X", 40, 20, [(1, "GND", 0, 0)]).part("U2", "RF_Module:X", "X", 20, 20, [(1, "GND", 0, 0)])
lim = {"radiated": [{"band": "2.4GHz", "max": "20dBm", "source": "x"}], "exposure": [{"band": "2.4GHz", "max": "10W/m2", "distance": "20cm", "source": "x"}]}
def ent(p, g, part="U1"): return f"    - {{part: {part}, name: n{part}, band: 2.4GHz, power: {p}dBm, gain: {g}dBi, loss: 0dB}}\n"
for name, pr in (("2 x 35 dBm EIRP", ent(33, 2) + ent(33, 2, "U2")), ("2 x 20 dBm", ent(18, 2) + ent(18, 2, "U2")), ("17 dBm na tor, 2 dBi", ent(17, 2))):
    r, _ = radio(b, "z52", P + pr, lim); print("--", name); [print("  ", k, v) for k, v in r.items() if k in ("radiated-power", "exposure-distance")]
S = lambda dbm, r: 10 ** ((dbm - 30) / 10) / (4 * math.pi * r * r)
print("rachunek: S(35 dBm, 20 cm) =", round(S(35, .2), 2), "W/m2, dwa:", round(2 * S(35, .2) / 10, 2), "limitu; 20 dBm:", round(S(20, .2), 3), "W/m2; 23 dBm (LTE):", round(S(23, .2), 3), "; 33 dBm (GSM szczyt):", round(S(33, .2), 2), "; WLAN 5 GHz 30 dBm:", round(S(30, .2), 2))
print("P13: E dla 10 W/m2 =", round(math.sqrt(10 * 376.73), 1), "V/m; odległość 18 dBm:", round(math.sqrt(10 ** ((18 - 30) / 10) / (4 * math.pi * 10)) * 100, 2), "cm")
print("== Z51: dipol krótki: rzeczywisty |E|, |H| wobec pola dalekiego (kierunek poprzeczny, moc jednakowa)")
lam = 299.792458 / 2450
for r in (.0195, .03, .05, .1, .2):
    x = 2 * math.pi * r / lam
    Et = abs(complex(1 - 1 / x ** 2, -1 / x)) ; Ht = abs(complex(1, -1 / x))
    Er = 2 * math.hypot(1 / x, 1 / x ** 2)      # wzdłuż osi, względem E_theta pola dalekiego
    print(f"  r {r*100:.2f} cm kr {x:.2f}: |E|^2/dalekie {20*math.log10(Et):+.1f} dB, |H|^2 {20*math.log10(Ht):+.1f} dB, na osi |Er|^2 {20*math.log10(Er):+.1f} dB")
print("  antena na płytce 2,4 GHz: lambda/2pi =", round(lam / 2 / math.pi * 100, 2), "cm; 2D^2/lambda dla D = 3 cm:", round(2 * .03 ** 2 / lam * 100, 1), "cm, D = 10 cm:", round(2 * .1 ** 2 / lam * 100, 1), "cm, D = 30 cm:", round(2 * .3 ** 2 / lam * 100, 0), "cm")
for D, G in ((.1, 10), (.3, 19)):
    A = math.pi * D * D / 4; print(f"  apertura kołowa D {D} m, zysk {G} dBi, EIRP 20 dBm: wzór daleki w 20 cm {S(20,.2):.3f} W/m2, górna granica pola bliskiego 4P/A = {4*10**((20-G-30)/10)/A:.4f} W/m2")
