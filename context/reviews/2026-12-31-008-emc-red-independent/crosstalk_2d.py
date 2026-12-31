#!/usr/bin/env python3
"""Przesluch wsteczny (nasycony) dwoch mikropaskow, metoda momentow 2-D, paski bez grubosci.
Funkcja Greena ladunku liniowego na granicy laminatu nad masa:
  phi(x) = q/(2 pi e0 (er+1)) * sum_n (-k)^n ln[(x^2+(2(n+1)h)^2)/(x^2+(2nh)^2)], k=(er-1)/(er+1)
Kb = 1/4 (Cm/C + Lm/L). Sprawdzian: Z0 wedlug Hammerstada-Jensena."""
import numpy as np
E0, C0 = 8.8541878128e-12, 299792458.0

def ln_int(a, b, c):
    """calka ln(x^2+c^2) od a do b"""
    F = lambda x: x * np.log(x * x + c * c) - 2 * x + (2 * c * np.arctan(x / c) if c > 0 else 0) if c > 0 else np.where(x == 0, 0, x * np.log(np.where(x == 0, 1, x * x)) - 2 * x)
    return F(b) - F(a)

def cap(strips, h, er, n=60):
    xs, ws, own = [], [], []
    for i, (lo, hi) in enumerate(strips):
        t = np.linspace(0, np.pi, n + 1); e = (lo + hi) / 2 - (hi - lo) / 2 * np.cos(t)
        for a, b in zip(e, e[1:]):
            xs.append((a + b) / 2); ws.append((a, b)); own.append(i)
    xs, own = np.array(xs), np.array(own); a = np.array([w[0] for w in ws]); b = np.array([w[1] for w in ws])
    k = (er - 1) / (er + 1); P = np.zeros((len(xs),) * 2)
    for m in range(200):
        f = (-k) ** m
        if abs(f) < 1e-12: break
        A, B = a[None, :] - xs[:, None], b[None, :] - xs[:, None]
        P += f * (ln_int(A, B, 2 * (m + 1) * h) - ln_int(A, B, 2 * m * h))
    P /= (b - a)[None, :] * 2 * np.pi * E0 * (er + 1)
    q = np.linalg.inv(P); N = len(strips)
    return np.array([[q[np.ix_(own == i, own == j)].sum() for j in range(N)] for i in range(N)])

def hj(w, h, er):
    u = w / h; f = 6 + (2 * np.pi - 6) * np.exp(-(30.666 / u) ** .7528)
    z = 376.73 / (2 * np.pi) * np.log(f / u + np.sqrt(1 + 4 / u / u))
    aa = 1 + np.log((u**4 + (u / 52) ** 2) / (u**4 + .432)) / 49 + np.log(1 + (u / 18.1) ** 3) / 18.7
    bb = .564 * ((er - .9) / (er + 3)) ** .053
    return z / np.sqrt((er + 1) / 2 + (er - 1) / 2 * (1 + 10 / u) ** (-aa * bb))

for w, h in ((.2, .2), (.2, 1.5), (3, 1.5)):
    c, c0 = cap([(0, w)], h, 4.4)[0, 0], cap([(0, w)], h, 1)[0, 0]
    print(f"sprawdzian W={w} H={h}: Z0 = {1/(C0*np.sqrt(c*c0)):.1f} om, Hammerstad-Jensen {hj(w,h,4.4):.1f} om")

def kb(w, h, gap, er=4.4):
    s = [(0, w), (w + gap, 2 * w + gap)]
    c, l = cap(s, h, er), np.linalg.inv(cap(s, h, 1)) / C0**2
    return (-c[0, 1] / c[0, 0] + l[0, 1] / l[0, 0]) / 4

print("\nplytka       W    H    odstep krawedzi       regula kodu            Kb      1/(1+(D/H)^2)")
for name, w, h, gap, rule in (
    ("2 warstwy", .2, 1.5, .41, "PASS (limit min(3H,2W)=0,40)"), ("2 warstwy", .15, 1.5, .31, "PASS (limit 0,30)"),
    ("2 warstwy", .2, 1.5, 4.5, "3H"), ("2 warstwy", .2, .7, .41, "PASS, plytka 0,8 mm"),
    ("4 warstwy", .2, .2, .61, "PASS (limit 3H=0,60)"), ("4 warstwy", .2, .2, .41, "WARN/FAIL"), ("4 warstwy", .2, .1, .31, "PASS (limit 3H=0,30)")):
    print(f"{name:10s} {w:4.2f} {h:4.2f} {gap:6.2f} mm  {rule:30s} {100*kb(w,h,gap):6.2f} %  {100/(1+((gap+w)/h)**2):6.1f} %")
print("\n3,3 V zegar przy 0,41 mm na 2 warstwach: %.0f mV na wejsciu analogowym (linia dluzsza niz pol czasu narastania)" % (3300 * kb(.2, 1.5, .41)))
