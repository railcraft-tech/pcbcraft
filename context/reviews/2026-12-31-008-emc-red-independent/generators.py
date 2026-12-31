#!/usr/bin/env python3
"""Generatory z crates/domain/src/circuit/disturbance.rs (HEAD 578ff04) odtworzone
niezależnie w ngspice; mierzy parametry fali i porównuje z normami.
Użycie: python3 generators.py KATALOG_ROBOCZY"""
import math, os, subprocess, sys

WORK = sys.argv[1]
DIS = [(1.1e-9, 2e-9, 16.6), (12e-9, 37e-9, 9.3)]
BURST = (3.5e-9, 51e-9, 0.92)

def pulse(t, rise, decay, n=1.8):
    pk = math.exp(-(rise / decay) * (n * decay / rise) ** (1 / n))
    s = (t / rise) ** n
    return s / (1 + s) * math.exp(-t / decay) / pk

def grid(st):
    out, a = [0.0], 0.0
    for b, d in st:
        k = round((b - a) / d)
        out += [a + d * i for i in range(1, k + 1)]
        a = b
    return out

def esd(volts):
    f = volts / 4e3
    p = [(t, f * sum(a * pulse(t, r, d) for r, d, a in DIS)) for t in grid([(5e-9, .1e-9), (20e-9, .5e-9), (200e-9, 3e-9)])]
    return p + [(203e-9, 0.0)]

def burst(volts, period, n=1):
    r, d, k = BURST
    g = grid([(20e-9, .5e-9), (100e-9, 4e-9), (400e-9, 20e-9)])
    one = [(t, 0.0 if i == len(g) - 1 else volts * k * pulse(t, r, d)) for i, t in enumerate(g)]
    return [(j * period + t, v) for j in range(n) for t, v in one]

def pwl(p):
    return "PWL(" + " ".join(f"{t:.6g} {v:.6g}" for t, v in p) + ")"

def run(name, body, tran, out):
    f = os.path.join(WORK, name)
    probes = " ".join(out)
    open(f + ".cir", "w").write(f"* {name}\n{body}\n.options reltol=1e-4\n.control\nset wr_singlescale\nset numdgt=10\ntran {tran}\nwrdata {f}.txt {probes}\nquit\n.endc\n.end\n")
    r = subprocess.run(["ngspice", "-b", f + ".cir"], capture_output=True, text=True, cwd=WORK)
    rows = [[float(x) for x in l.split()] for l in open(f + ".txt")]
    return rows

def at(rows, t, c=1):
    for a, b in zip(rows, rows[1:]):
        if a[0] <= t <= b[0]:
            return a[c] + (b[c] - a[c]) * (t - a[0]) / ((b[0] - a[0]) or 1)
    return rows[-1][c]

def cross(rows, lev, c=1, last=False):
    hit = None
    for a, b in zip(rows, rows[1:]):
        if (a[c] - lev) * (b[c] - lev) <= 0 and a[c] != b[c]:
            hit = a[0] + (b[0] - a[0]) * (lev - a[c]) / (b[c] - a[c])
            if not last:
                return hit
    return hit

def integ(rows, c=1):
    return sum((b[0] - a[0]) * (a[c] + b[c]) / 2 for a, b in zip(rows, rows[1:]))

def main():
    print("== ESD, 4 kV, do 2 om (tarcza)")
    body = f"I1 0 p {pwl(esd(4e3))}\nCg p g 150p\nRg g 0 330\nRt p 0 2"
    r = run("esd", body, "20p 200n", ["v(p)"])
    i = [[t, v / 2] for t, v in r]
    pk = max(x[1] for x in i); t10 = cross(i, .1 * pk); t90 = cross(i, .9 * pk)
    print(f"  szczyt {pk:.2f} A ({pk/4:.2f} A/kV), narastanie 10-90 % {1e9*(t90-t10):.2f} ns")
    print(f"  30 ns po 10 %: {at(i, t10+30e-9):.2f} A (norma 8 A +-30 %); 60 ns: {at(i, t10+60e-9):.2f} A (4 A +-30 %)")
    slope = max((b[1] - a[1]) / (b[0] - a[0]) for a, b in zip(i, i[1:]) if b[0] > a[0])
    print(f"  ladunek {1e6*integ(i):.3f} uC (150 pF x 4 kV = 0.600 uC); najwieksze di/dt {slope*1e-9:.1f} A/ns = V na 1 nH")
    r = run("esdo", body.replace("Rt p 0 2", "Rt p 0 10Meg\nCt p 0 5p"), "20p 200n", ["v(p)"])
    print(f"  rozwarcie (5 pF): szczyt {max(x[1] for x in r):.0f} V, koniec {r[-1][1]:.0f} V")

    print("== Burst, 1 kV, zrodlo 50 om")
    for load, tail in ((50, "50 om"), (1000, "1000 om")):
        r = run(f"eft{load}", f"V1 h 0 {pwl(burst(1e3, 10e-6))}\nRs h p 50\nRl p 0 {load}", "0.1n 400n", ["v(p)"])
        pk = max(x[1] for x in r)
        print(f"  {tail}: szczyt {pk:.0f} V, tr {1e9*(cross(r,.9*pk)-cross(r,.1*pk)):.2f} ns, td(50 %) {1e9*(cross(r,.5*pk,last=True)-cross(r,.5*pk)):.1f} ns")

    print("== Udar, 1 kV; parametry na wyjsciu sieci sprzegajacej (bez zasilania)")
    for name, cf, cr, ser in (("2 om  (18 uF)", 18e-6, 1e-3, .75), ("12 om (9 uF + 10)", 9e-6, 10., .941), ("42 om (0.5 uF + 40)", .5e-6, 40., .941)):
        gen = (f"V1 high 0 PWL(0 0 1n {1000*1.082})\nCs high w1 6.038u\nRl1 w1 wave 1m\nRt wave 0 25.105\nLf wave b1 10.37u\nRl2 b1 bent 1m\n"
               f"Rs bent out {ser}\nRa out 0 19.8\nCc out c1 {cf}\nRc c1 p {cr}\n")
        o = run("so", gen + "Rp p 0 1Meg", "20n 200u", ["v(p)"])
        s = run("ss", gen + "Rp p 0 1m", "20n 200u", ["v(p)"])
        s = [[t, v / 1e-3] for t, v in s]
        vp = max(x[1] for x in o); ip = max(x[1] for x in s)
        tf_v = 1.67 * (cross(o, .9 * vp) - cross(o, .3 * vp)); tv = cross(o, .5 * vp, last=True)
        tf_i = 1.25 * (cross(s, .9 * ip) - cross(s, .1 * ip)); ti = cross(s, .5 * ip) and next(b[0] for a, b in zip(s, s[1:]) if a[1] >= .5 * ip > b[1])
        print(f"  {name}: Uoc {vp:.0f} V, front {1e6*tf_v:.2f} us, polszczyt {1e6*tv:.1f} us | Isc {ip:.1f} A, front {1e6*tf_i:.2f} us, polszczyt {1e6*ti:.1f} us | Uoc/Isc {vp/ip:.2f} om | min I {min(x[1] for x in s):.1f} A")

main()
