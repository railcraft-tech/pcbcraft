"""Z55: gęstość mocy 10 dBm/MHz w SpectrumLimits; Z56: obwiednia trapezu; Z68."""
import math
from a_widmo import sl, say
f = lambda rbw, lvl, n: [(2.412e9 + (i - n // 2) * rbw, lvl) for i in range(n)]
kw = dict(unit="dBm", ldet="rms", lbw="1MHz")
B = [("2.405GHz", "2.419GHz", "10dBm")]
print("== Z55: ślad RMS o różnej RBW; prawdziwa gęstość = poziom + 10log10(1 MHz/RBW)")
for rbw, name, step in ((1e6, "1MHz", .4e6), (1e5, "100kHz", .05e6), (1e4, "10kHz", .005e6)):
    for lvl in (12 - 10 * math.log10(1e6 / rbw), 8 - 10 * math.log10(1e6 / rbw), -35):
        pts = [(2.404e9 + i * step, round(lvl, 2)) for i in range(int(16e6 / step) + 1)]
        r = sl(pts, B, det="rms", bw=name, **kw); print(f"  RBW {name}, poziom {lvl:.0f} dBm, gęstość {lvl+10*math.log10(1e6/rbw):.0f} dBm/MHz: {r[0]} {r[1][:1]}")
print("== Z56: pojedyncze harmoniczne trapezu 3,3 V, wypełnienie 50 %, dBuV (wartość skuteczna), maksimum w paśmie")
def line(n, f0, tr, A=3.3):
    T = 1 / f0; tau = T / 2; s = lambda x: 1 if x == 0 else math.sin(math.pi * x) / (math.pi * x)
    return abs(2 * A * tau / T * s(n * tau / T) * s(n * tr / T)) / math.sqrt(2)
for lo, hi in ((30, 100), (100, 230), (230, 400), (400, 700), (700, 1000)):
    row = []
    for f0, tr in ((5e6, 1e-9), (50e6, 4e-9)):
        v = [line(n, f0, tr) for n in range(1, 400) if lo * 1e6 <= n * f0 < hi * 1e6]; row.append(20 * math.log10(max(v) * 1e6))
    env = [20 * math.log10(2 * 3.3 * f0 / (math.pi * lo * 1e6) * min(1, 1 / (math.pi * lo * 1e6 * tr)) / math.sqrt(2) * 1e6) for f0, tr in ((5e6, 1e-9), (50e6, 4e-9))]
    print(f"  {lo}-{hi} MHz: 5 MHz/1 ns {row[0]:.0f}, 50 MHz/4 ns {row[1]:.0f}, różnica {row[1]-row[0]:+.0f} dB; obwiednia przy {lo} MHz {env[1]-env[0]:+.0f} dB")
print("  to samo f0: skrócenie zbocza 4 -> 1 ns podnosi obwiednię powyżej 318 MHz o", round(20 * math.log10(4)), "dB")
