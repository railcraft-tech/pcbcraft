"""Z09: przesłuch zbliżny (nasycony) dwóch mikropasków; metoda momentów, szereg obrazów dla podłoża z masą, paski cienkie."""
import numpy as np, math
E0 = 8.8541878128e-12; C0 = 299792458.0
def cap(strips, h, er, n=60):
    x, w, k = [], [], []
    for s, (a, b) in enumerate(strips):
        t = np.linspace(0, math.pi, n + 1); e = (a + b) / 2 - (b - a) / 2 * np.cos(t)
        x += list((e[1:] + e[:-1]) / 2); w += list(np.diff(e)); k += [s] * n
    x, w, k = map(np.array, (x, w, k)); K = (1 - er) / (1 + er)
    def intlog(u, c, d):      # całka ln(u'^2+c^2) po odcinku u±d
        f = lambda v: v * np.log(v * v + c * c + 1e-300) - 2 * v + (2 * c * np.arctan(v / c) if c > 0 else 0)
        return f(u + d) - f(u - d)
    d = x[:, None] - x[None, :]; A = np.zeros_like(d)
    N = 400 if er > 1 else 1
    for m in range(1, N + 1):
        f = K ** (m - 1)
        if abs(f) < 1e-9: break
        A += f * (intlog(d, 2 * m * h, w[None, :] / 2) - intlog(d, 2 * (m - 1) * h, w[None, :] / 2))
    A /= 2 * math.pi * E0 * (er + 1)
    M = np.zeros((len(strips),) * 2)
    for j in range(len(strips)):
        q = np.linalg.solve(A, (k == j).astype(float)) * w
        for i in range(len(strips)): M[i, j] = q[k == i].sum()
    return M
def pair(w, s, h, er=4.4):
    st = [(0, w), (w + s, 2 * w + s)]
    C, Ca = cap(st, h, er), cap(st, h, 1.0); L = np.linalg.inv(Ca) / C0 ** 2
    ce, co = C[0, 0] + C[0, 1], C[0, 0] - C[0, 1]; le, lo = L[0, 0] + L[0, 1], L[0, 0] - L[0, 1]
    Ze, Zo = math.sqrt(le / ce), math.sqrt(lo / co)
    td = (math.sqrt(le * ce) + math.sqrt(lo * co)) / 2
    return dict(Ze=Ze, Zo=Zo, kL=L[0, 1] / L[0, 0], kC=-C[0, 1] / C[0, 0], next=(math.sqrt(Ze) - math.sqrt(Zo)) / (math.sqrt(Ze) + math.sqrt(Zo)), td=td * 1e9)
if __name__ == "__main__":
    c = cap([(0, 0.35)], 0.2, 4.4)[0, 0]; ca = cap([(0, 0.35)], 0.2, 1.0)[0, 0]; print(f"kontrola: 0,35 mm nad 0,2 mm, er 4,4: Z0 = {1/(C0*math.sqrt(c*ca)):.1f} om (Hammerstad ok. 52)")
    for name, w, s, h in (("2 warstwy: 0,41 (granica 2W)", .2, .41, 1.5), ("2 warstwy: w 0,25, odstęp 0,5", .25, .5, 1.5), ("2 warstwy: 3h = 4,5 mm", .2, 4.5, 1.5), ("4 warstwy: 0,61 (granica 3h)", .2, .61, .2), ("4 warstwy h 0,1: 0,31", .15, .31, .1), ("4 warstwy h 0,2: 2W = 0,41", .2, .41, .2)):
        r = pair(w, s, h); print(f"{name}: Ze {r['Ze']:.0f} Zo {r['Zo']:.0f} Lm/L {r['kL']:.3f} Cm/C {r['kC']:.3f} przesłuch zbliżny nasycony {100*r['next']:.1f} % ({20*math.log10(r['next']):.0f} dB)", end="; ")
        for tr in (1.0, 4.0): print(f"tr {tr} ns: nasycenie od {tr/2/r['td']*1000:.0f} mm, przy 5 mm {100*r['next']*min(1, 0.005*2*r['td']/tr):.2f} %, przy 30 mm {100*r['next']*min(1, 0.03*2*r['td']/tr):.1f} %", end="; ")
        print()
