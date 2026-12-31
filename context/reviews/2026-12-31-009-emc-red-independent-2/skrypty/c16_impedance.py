"""Own calculation of line impedances: finite differences (numpy, conjugate gradients), rectangular copper, no solder mask.
Compared with pcbcraft's pair-impedance (Elmer) and with Hammerstad's formula for one microstrip."""
import numpy as np, math, sys
def solve(eps, fixed, V, tol=1e-7):
    """eps per cell (ny-1,nx-1); nodes ny,nx"""
    ny, nx = fixed.shape
    # conductances: horizontal link between (j,i),(j,i+1): mean of the cells above and below
    e = np.pad(eps, 1, mode="edge")
    gh = 0.5 * (e[:-1, 1:-1] + e[1:, 1:-1])        # ny, nx-1
    gv = 0.5 * (e[1:-1, :-1] + e[1:-1, 1:])        # ny-1, nx
    def A(u):
        r = np.zeros_like(u); d = (u[:, 1:] - u[:, :-1]) * gh; r[:, :-1] -= d; r[:, 1:] += d
        d = (u[1:] - u[:-1]) * gv; r[:-1] -= d; r[1:] += d; return r
    free = ~fixed
    diag = np.zeros((ny, nx)); diag[:, :-1] += gh; diag[:, 1:] += gh; diag[:-1] += gv; diag[1:] += gv
    u = V.copy(); r = -A(u) * free; z = r / diag; p = z.copy(); rz = (r * z).sum(); r0 = rz
    for k in range(20000):
        q = A(p) * free; a = rz / (p * q).sum(); u += a * p; r -= a * q; z = r / diag; n = (r * z).sum()
        if n < tol ** 2 * r0: break
        p = z + n / rz * p; rz = n
    d1 = (u[:, 1:] - u[:, :-1]); d2 = (u[1:] - u[:-1])
    return ((d1 ** 2 * gh).sum() + (d2 ** 2 * gv).sum()) * 8.854e-12, k      # = C V^2 per metre
def pair(w, g, t, h, er, H2=None, step=0.005, pad=2.2, top=1.8, odd=True, single=False, mask=None):
    """microstrip pair in mm; ground at the bottom. returns Z of the mode"""
    nx = int(round((pad * 2 + 2 * w + g) / step)) + 1; ny = int(round((h + t + top) / step)) + 1
    if (nx % 2) == 0: nx += 1
    x = (np.arange(nx) - (nx - 1) / 2) * step; y = np.arange(ny) * step
    X, Y = np.meshgrid(x, y); inside = (Y >= h - 1e-9) & (Y <= h + t + 1e-9)
    if single: strips = [(np.abs(X) <= w / 2 + 1e-9) & inside]; volts = [1.0]
    else:
        a = (X >= g / 2 - 1e-9) & (X <= g / 2 + w + 1e-9) & inside; b = (X <= -g / 2 + 1e-9) & (X >= -g / 2 - w - 1e-9) & inside
        strips, volts = [a, b], [0.5, -0.5 if odd else 0.5]
    fixed = np.zeros((ny, nx), bool); V = np.zeros((ny, nx)); fixed[0] = fixed[-1] = True; fixed[:, 0] = fixed[:, -1] = True
    for s, v in zip(strips, volts): fixed |= s; V[s] = v
    yc = (np.arange(ny - 1) + 0.5) * step; eps = np.where(yc < h, er, 1.0)[:, None] * np.ones((1, nx - 1))
    if mask:                                      # (er, thickness beside, over and at the sides of the copper)
        em, beside, over = mask; Xc = (x[:-1] + x[1:]) / 2; near = np.zeros(nx - 1, bool)
        for a0, a1 in ([(-w / 2, w / 2)] if single else [(g / 2, g / 2 + w), (-g / 2 - w, -g / 2)]): near |= (Xc > a0 - over) & (Xc < a1 + over)
        eps[(yc > h) & (yc < h + beside), :] = em
        row = (yc > h) & (yc < h + t + over); eps[np.ix_(row, near)] = em
    C, k = solve(eps, fixed, V); C0, _ = solve(np.ones_like(eps), fixed, V)
    return 1 / (2.99792458e8 * math.sqrt(C * C0)), C / C0
def hammerstad(w, h, t, er):
    u = w / h; T = t / h
    du1 = T / math.pi * math.log(1 + 4 * math.e / (T * (1 / math.tanh(math.sqrt(6.517 * u))) ** 2)); dur = 0.5 * (1 + 1 / math.cosh(math.sqrt(er - 1))) * du1
    z01 = lambda u: 376.73 / (2 * math.pi) * math.log((6 + (2 * math.pi - 6) * math.exp(-(30.666 / u) ** 0.7528)) / u + math.sqrt(1 + 4 / u ** 2))
    def ee(u):
        a = 1 + math.log((u ** 4 + (u / 52) ** 2) / (u ** 4 + 0.432)) / 49 + math.log(1 + (u / 18.1) ** 3) / 18.7; b = 0.564 * ((er - 0.9) / (er + 3)) ** 0.053
        return (er + 1) / 2 + (er - 1) / 2 * (1 + 10 / u) ** (-a * b)
    ur = u + dur; u1 = u + du1; z = z01(ur) / math.sqrt(ee(ur)); return z, ee(ur) * (z01(u1) / z01(ur)) ** 2
if __name__ == "__main__":
    M = (3.8, 0.025, 0.015)                       # the values that pcbcraft's stack.rs names
    from concurrent.futures import ProcessPoolExecutor as Pool
    with Pool(9) as pool:
        ones = [(w, pool.submit(pair, w, 0, 0.035, 0.21, 4.4, single=True)) for w in (0.2, 0.36, 0.6)]
        twos = [(w, g, tool, pool.submit(pair, w, g, 0.035, 0.21, 4.4), pool.submit(pair, w, g, 0.035, 0.21, 4.4, mask=M)) for w, g, tool in ((0.2, 0.15, 98.0), (0.40, 0.13, 71.6), (0.12, 0.25, 131.8))]
        print("one line, h 0.21 mm (grid 5 um), er 4.4, t 35 um: own Z, Hammerstad-Jensen Z")
        for w, f in ones:
            z, e = f.result(); print(f"  w {w}: {z:.1f} ohm, er_eff {e:.2f}; formula {hammerstad(w, 0.21, 0.035, 4.4)[0]:.1f}, {hammerstad(w, 0.21, 0.035, 4.4)[1]:.2f}")
        print(f"pair, h 0.21 mm: own Zdiff bare, and with mask (er, beside mm, over copper mm) {M}")
        for w, g, tool, f, m in twos:
            (z, e), (zm, em) = f.result(), m.result(); print(f"  {w}/{g}: bare {z:.1f} ohm (er_eff {e:.2f}, {math.sqrt(e)/0.299792:.2f} ps/mm), mask {zm:.1f} ohm (er_eff {em:.2f}, {math.sqrt(em)/0.299792:.2f} ps/mm); pcbcraft {tool}")
