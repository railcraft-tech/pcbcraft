"""Inductive coupling of two tracks over a plane (2D moments, copper 35 um, image in the plane).
Lm/L does not depend on the insulation. Near-end crosstalk of a long matched line is at most about Lm/L/2."""
import numpy as np
def L_matrix(w, h, gap, t=0.035, n=14):
    # boundary charges on the rectangles, plane as image; 1/(2 pi eps0) left out
    segs, own = [], []
    for k, x0 in enumerate((0.0, w + gap)):
        c = [(x0, h), (x0 + w, h), (x0 + w, h + t), (x0, h + t)]
        for (ax, ay), (bx, by) in zip(c, c[1:] + c[:1]):
            m = max(4, int(n * np.hypot(bx - ax, by - ay) / t / 3)); m = min(m, 60)
            u = 0.5 - 0.5 * np.cos(np.linspace(0, np.pi, m + 1))
            for a, b in zip(u, u[1:]):
                segs.append(((ax + (bx - ax) * a, ay + (by - ay) * a), (ax + (bx - ax) * b, ay + (by - ay) * b))); own.append(k)
    a = np.array([s[0] for s in segs]); b = np.array([s[1] for s in segs]); own = np.array(own)
    mid, ln = (a + b) / 2, np.hypot(*(b - a).T)
    # potential of a line segment by 8-point Gauss, own term analytic
    g, gw = np.polynomial.legendre.leggauss(8)
    P = np.zeros((len(mid), len(mid)))
    for q, wq in zip(g, gw):
        p = a + (b - a) * (q + 1) / 2
        d = np.hypot(mid[:, None, 0] - p[None, :, 0], mid[:, None, 1] - p[None, :, 1])
        i = np.hypot(mid[:, None, 0] - p[None, :, 0], mid[:, None, 1] + p[None, :, 1])
        with np.errstate(divide="ignore"): P += wq / 2 * (-np.log(d) + np.log(i))
    for k in range(len(mid)):
        i = np.hypot(mid[k, 0] - mid[k, 0], 2 * mid[k, 1])
        P[k, k] = 1 - np.log(ln[k] / 2) + np.log(i)
    q = np.linalg.solve(P, np.stack([(own == 0) * 1.0, (own == 1) * 1.0], 1))
    C = np.array([[q[own == i, j] .sum() for j in (0, 1)] for i in (0, 1)])   # q per element = total charge
    return np.linalg.inv(C)
def k(w, h, gap):
    L = L_matrix(w, h, gap); return L[0, 1] / L[0, 0]
if __name__ == "__main__":
    print("check: single 0.35 mm over 0.21 mm, L in nH/mm (0.2*L):", round(0.2 * L_matrix(0.35, 0.2104, 50)[0, 0], 4), " Hammerstad 50 ohm line, eps_eff 3.27: 0.302")
    print("  w     h    gap   limit of the check            Lm/L   NEXT<=   D/H   1/(1+(D/H)^2)")
    for w, h, gap, why in [(0.2, 1.51, 0.40, "2 layers: min(3h, 2W) = 0.40 mm"), (0.25, 1.51, 0.50, "2 layers: 0.50 mm"), (0.2, 0.71, 0.40, "2 layers, 0.8 mm board: 0.40 mm"),
                           (0.2, 0.2104, 0.63, "4 layers: 3h = 0.63 mm"), (0.2, 0.1, 0.30, "4 layers, 0.1 mm: 3h = 0.30 mm"), (0.35, 0.2104, 0.70, "50 ohm track, 3W (gap 2W)"), (2.7, 1.51, 5.4, "50 ohm track on 1.5 mm, 3W (gap 2W)"),
                           (0.2, 1.51, 1.0, "2 layers, 1.0 mm"), (0.2, 1.51, 2.0, "2 layers, 2.0 mm"), (0.2, 1.51, 4.53, "2 layers, 3h")]:
        K = k(w, h, gap); r = (gap + w) / h
        print(f"{w:5} {h:6} {gap:5}  {why:38} {K:6.3f}  {K/2*100:5.1f} %  {r:5.2f}  {1/(1+r*r):.3f}")
