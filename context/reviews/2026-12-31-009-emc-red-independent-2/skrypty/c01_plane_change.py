"""T: what the return current meets when a via changes its reference from GND to +3V3: the pair of planes, or a capacitor beside it.
Cavity model of a rectangular pair of planes (open edges), port 0.6 mm; own calculation."""
import numpy as np, math
eps0, mu0, c = 8.854e-12, 4e-7 * math.pi, 299792458.0
def zplane(f, a, b, d, er, x, y, p=0.6e-3, tan=0.02, N=60):
    w = 2 * np.pi * f; k2 = w ** 2 * er * (1 - 1j * tan) * eps0 * mu0; z = 0
    for m in range(N):
        for n in range(N):
            cm = (1 if m == 0 else 2) * (1 if n == 0 else 2); kx, ky = m * np.pi / a, n * np.pi / b
            s = np.sinc(m * p / a / 2) * np.sinc(n * p / b / 2)
            z += cm * (np.cos(kx * x) * np.cos(ky * y) * s) ** 2 / (kx ** 2 + ky ** 2 - k2)
    return 1j * w * mu0 * d / (a * b) * z
def lcap(d, r, rv=0.15e-3, h=0.21e-3):
    """a capacitor on the surface at distance r: its two vias down to the planes, its own 0.4 nH, and the way between the planes from the signal via"""
    lv = mu0 / (2 * np.pi) * h * 2 * np.log(2e-3 / rv); spread = mu0 * d / (2 * np.pi) * np.log(r / rv) * 2
    return 0.4e-9 + lv + spread
a, b, d = 60e-3, 40e-3, 1.065e-3
C = eps0 * 4.4 * a * b / d; print(f"planes 60 x 40 mm, 1.065 mm apart: C = {C*1e12:.0f} pF")
L = lcap(d, 1.2e-3); print(f"100 nF at 1.2 mm: loop about {L*1e9:.1f} nH (own rough sum)")
for f in (30e6, 50e6, 100e6, 200e6, 300e6, 500e6, 1190e6):
    zp = zplane(f, a, b, d, 4.4, 20e-3, 20e-3); w = 2 * np.pi * f
    print(f"  {f/1e6:5.0f} MHz: planes alone {abs(zp):7.1f} ohm; with the capacitor beside it {abs(1/(1/zp + 1/(1j*w*L + 0.02))):6.2f} ohm; a ground via changes nothing between GND and +3V3")
print("sensitivity: capacitor 5 mm away:", [round(abs(1/(1/zplane(f, a, b, d, 4.4, 20e-3, 20e-3) + 1/(1j*2*np.pi*f*lcap(d, 5e-3)))), 2) for f in (1e8, 3e8)], "ohm at 100, 300 MHz; planes 0.1 mm apart (six layers):", [round(abs(zplane(f, a, b, 0.11e-3, 4.4, 20e-3, 20e-3)), 2) for f in (1e8, 3e8)], "ohm without a capacitor")
