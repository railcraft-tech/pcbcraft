#!/usr/bin/env python3
"""Czy to, co port-protection uznaje za wystarczające, chroni wejście układu?
Generator ESD jak w generators.py (IEC 61000-4-2, 8 kV kontakt). Układ: diody do
3,3 V i masy, 1 om w obwodzie (tyle przyjmuje TI SLAA530B dla modelu wyprowadzenia),
zasilanie 3,3 V sztywne. Dla porównania HBM 2 kV: 100 pF przez 1500 om.
Użycie: python3 port_protection_cases.py KATALOG_ROBOCZY"""
import importlib.util, io, contextlib, os, sys
spec = importlib.util.spec_from_file_location("g", os.path.join(os.path.dirname(os.path.abspath(__file__)), "generators.py"))
g = importlib.util.module_from_spec(spec)
with contextlib.redirect_stdout(io.StringIO()):
    spec.loader.exec_module(g)

CHIP = """.model esd d(is=1e-14 n=1 rs=0 cjo=2p)
D1 {n} vup esd
Rup vup vdd 1
D2 vdn {n} esd
Rdn 0 vdn 1
Vdd vdd 0 3.3
"""
def chip(node):
    return CHIP.format(n=node)

def esd(level):
    return f"I1 0 p {g.pwl(g.esd(level))}\nCg p g 150p\nRg g 0 330\nCp p 0 5p\n"

BEAD = "Lb {a} m 1.2u\nRb {a} m 800\nCb {a} m 0.4p\nRdc m {b} 0.15\n"
cases = [
    ("HBM 2 kV prosto w wyprowadzenie", None),
    ("bez niczego", esd(8e3) + "R0 p u 1m\n" + chip("u")),
    ("sam ferryt 600 om/100 MHz (idealny, nienasycony)", esd(8e3) + BEAD.format(a="p", b="u") + chip("u")),
    ("cewka 10 uH, 0,1 om (kod: ostrzezenie)", esd(8e3) + "L1 p m 10u\nR1 m u 0.1\n" + chip("u")),
    ("10 om + 100 nF za nim, linia w spoczynku 0 V", esd(8e3) + "R1 p u 10\nC1 u c 100n\nLc c d 0.5n\nRc d 0 10m\n" + chip("u")),
    ("10 om + 100 nF za nim, linia w spoczynku 3,3 V", esd(8e3) + "Rpu vdd u 10k\nR1 p u 10\nC1 u c 100n ic=3.3\nLc c d 0.5n\nRc d 0 10m\n" + chip("u")),
    ("100 nF przy zlaczu + 10 om, linia 3,3 V", esd(8e3) + "Rpu vdd u 10k\nC1 p c 100n ic=3.3\nLc c d 0.5n\nRc d 0 10m\nR1 p u 10\n" + chip("u")),
    ("100 nF przy zlaczu + 1 kom, linia 3,3 V", esd(8e3) + "Rpu vdd u 10k\nC1 p c 100n ic=3.3\nLc c d 0.5n\nRc d 0 10m\nR1 p u 1k\n" + chip("u")),
    ("TVS (idealny: 8 V + 0,5 om, 1 nH) + 10 om", esd(8e3) + ".model tvs d(is=1e-12 n=1 bv=8 rs=0.5)\nDt vt p tvs\nLt vt 0 1n\nR1 p u 10\n" + chip("u")),
]
print(f"{'przypadek':52s} {'I szczyt':>9s} {'ladunek':>9s} {'czas >0,1 A':>11s} {'U na ukladzie':>13s}")
for name, body in cases:
    if body is None:
        body = "Ch h 0 100p ic=2000\nRh h u 1500\n" + chip("u")
    uic = "uic" if "ic=" in body else ""
    r = g.run("pp", body, f"50p 3u 0 0.2n {uic}", ["v(vup,vdd)", "v(u)", "v(vdn)"])
    i = [[t, a + abs(c), b] for t, a, b, c in r]
    pk = max(x[1] for x in i); q = g.integ(i); v = max(x[2] for x in i)
    long = sum(b[0] - a[0] for a, b in zip(i, i[1:]) if a[1] > .1)
    print(f"{name:52s} {pk:7.2f} A {1e6*q:6.3f} uC {1e9*long:8.0f} ns {v:11.1f} V")
print("\nRachunek reczny: 150 pF x 8 kV = 1,2 uC; w 100 nF to 12 V; do 3,3+0,7 V kondensator bierze 0,1 uF x 4 V = 0,4 uC od 0 V albo 0,07 uC od 3,3 V.")
print("Wtedy za rezystorem 10 om: (12-4)/10 = 0,8 A, stala czasowa 10 om x 100 nF = 1 us. HBM 2 kV: 1,33 A, 0,2 uC.")

print("\nTo samo z generatorem jako siecia RC (150 pF/330 om, 0,3 uH w przewodzie; glowica 12 pF/270 om), 8 kV, bez wymuszonego pradu:")
RC = "Cs s 0 150p ic=8000\nRs s s1 330\nLs s1 p 0.3u\nCh hh 0 12p ic=8000\nRh hh p 270\nCp p 0 2p\n"
for name, body in (("bez niczego", "R0 p u 1m\n" + chip("u")), ("sam ferryt 600 om", BEAD.format(a="p", b="u") + chip("u")),
                   ("10 om + 100 nF za nim, linia 3,3 V", "Rpu vdd u 10k\nR1 p u 10\nC1 u c 100n ic=3.3\nLc c d 0.5n\nRc d 0 10m\n" + chip("u"))):
    r = g.run("rc", RC + body, "20p 3u 0 0.1n uic", ["v(vup,vdd)", "v(u)", "v(vdn)"])
    i = [[t, a + abs(c)] for t, a, b, c in r]
    print(f"{name:52s} {max(x[1] for x in i):7.2f} A {1e6*g.integ(i):6.3f} uC")
