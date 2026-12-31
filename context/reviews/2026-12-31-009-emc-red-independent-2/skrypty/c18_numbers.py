"""Own numbers for constants, conversions and statements of the documentation."""
import math
db = lambda x: 20 * math.log10(x)
print("dBm -> dBuV at 50 ohm:", round(db(math.sqrt(1e-3 * 50) / 1e-6), 2), " at 75 ohm:", round(db(math.sqrt(1e-3 * 75) / 1e-6), 2))
print("RBW 9 kHz -> 120 kHz: impulsive 20log", round(db(120 / 9), 2), "dB, noise 10log", round(db(120 / 9) / 2, 2), "dB")
print("lambda/20 at 500 MHz, er 4.4:", round(299.792458 / 500 / math.sqrt(4.4) * 1000 / 20, 2), "mm; in air", round(299.792458 / 500 * 1000 / 20, 1))
for m, n in ((1, 0), (0, 1), (1, 1)): print(f"cavity 60x40 er 4.4 ({m},{n}): {299792.458 / 2 / math.sqrt(4.4) * math.sqrt((m / 60) ** 2 + (n / 40) ** 2):.1f} MHz")
print("clock 25 MHz, 5th harmonic, lambda/20 in er 4.4:", round(299792.458 / 125 / math.sqrt(4.4) / 20, 1), "mm (product.md: 57 mm)")
def env(A, f0, tr, f, duty=.5):
    """envelope of a trapezoid's harmonics, peak"""
    pw = duty / f0; a = 2 * A * duty
    if f > 1 / (math.pi * pw): a /= math.pi * f * pw
    if f > 1 / (math.pi * tr): a /= math.pi * f * tr
    return a
def line(A, f0, tr, n, duty=.5):
    s = lambda x: 1.0 if x == 0 else math.sin(math.pi * x) / (math.pi * x)
    return 2 * A * duty * abs(s(n * duty) * s(n * f0 * tr))
print("emc-design.md: 'a 5 MHz clock with 1 ns edges is worse than 50 MHz with 4 ns'. 3.3 V, envelope and largest line in a band")
for f in (50e6, 100e6, 150e6, 250e6, 350e6, 500e6, 1e9):
    a, b = env(3.3, 5e6, 1e-9, f), env(3.3, 50e6, 4e-9, f)
    la = max(line(3.3, 5e6, 1e-9, n) for n in range(1, 401) if abs(n * 5e6 - f) <= 50e6); lb = max(line(3.3, 50e6, 4e-9, n) for n in range(1, 41) if abs(n * 50e6 - f) <= 50e6)
    print(f"  {f/1e6:5.0f} MHz: 5 MHz/1 ns {a*1e3:8.2f} mV ({la*1e3:7.2f}), 50 MHz/4 ns {b*1e3:8.2f} mV ({lb*1e3:7.2f}); difference {db(b/a):+.1f} dB for 50 MHz")
print("  lines of 5 MHz in an RBW of 120 kHz: one at a time, so they do not add up below 1 GHz; in 1 MHz neither")
print("skew delay of a via through 1.6 mm: about", round(1.6 * math.sqrt(4.4) / 0.299792, 1), "ps")
