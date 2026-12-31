"""Z04, P06 (kształt filtru RBW), Z05 (przemiatanie), Z06 (ujemna rezerwa)."""
import json, math, random
from a_widmo import sl, say, BIN, D
import subprocess

def gauss(d, B): return 6.0206 * (2 * d / B) ** 2           # tłumienie filtru Gaussa, B = szerokość przy -6 dB
def sync4(d, B):                                              # filtr 4-biegunowy (synchronicznie strojony), B przy -6 dB
    x = 2 * d / B; k = 10 ** (6.0206 / 40) - 1
    return 40 * math.log10(1 + k * x * x)

print("== Z04: ton za końcem zakresu; odczyt na końcu zakresu")
for shape in (gauss, sync4):
    T, d = 57, 60e3
    a, b = T - shape(d, 100e3), T - shape(d, 120e3)
    print(f"  {shape.__name__}: RBW 100 kHz {a:.2f}, 120 kHz {b:.2f}, różnica {b-a:.2f} dB, granica programu {20*math.log10(1.2):.2f} dB")
end = 230e6; T = 57; tone = end + 60e3
tr = [(end - 40e3 * (40 - i), max(10, T - gauss(tone - (end - 40e3 * (40 - i)), 100e3))) for i in range(41)]
say("  program, ślad RBW 100k, limit peak 120k", sl(tr, [("228.4MHz", "230MHz", "50dBµV")], bw="100kHz", ldet="peak", lbw="120kHz"))
tr = [(f, max(10, T - gauss(tone - f, 120e3))) for f, _ in tr]
say("  program, ślad RBW 120k", sl(tr, [("228.4MHz", "230MHz", "50dBµV")], bw="120kHz", ldet="peak", lbw="120kHz"))
print("  ton w środku zakresu: maksimum śladu to sam ton w obu RBW, więc pomyłka dotyczy tylko końców i stopni limitu")
print("== Z04b: RBW 1 MHz, wymagane 120 kHz, silny ton 500 kHz za końcem zakresu")
for T in (70, 75, 80):
    tr = [(end - 200e3 * (10 - i), max(10, T - gauss(end + 500e3 - (end - 200e3 * (10 - i)), 1e6))) for i in range(11)]
    r = sl(tr, [("228MHz", "230MHz", "50dBµV")], bw="1MHz", ldet="peak", lbw="120kHz")
    print(f"  ton {T}: odczyt 1 MHz na końcu {tr[-1][1]:.1f}, odczyt 120 kHz tam {T-gauss(500e3,120e3):.0f}; program: {r[0]} {r[1][:1]}")
print("== Z05: przemiatanie swept, log, 150 kHz-30 MHz, RBW 9 kHz; prawdziwe f0 wobec wpisanych 500 kHz")
for n in (401, 1001, 2001, 8001):
    out = []
    for f0 in (495e3, 490e3, 485e3, 480e3, 475e3, 456e3):
        pts = [150e3 * 200 ** (i / (n - 1)) for i in range(n)]
        tr = []
        for i, f in enumerate(pts):
            hi = pts[i + 1] if i + 1 < n else f
            has = math.floor((hi + 4.5e3) / f0) > math.floor((f - 4.5e3) / f0)
            k = math.floor((hi + 4.5e3) / f0)
            tr.append((round(f, 3), 68 - 20 * math.log10(max(k, 1)) if has else 30))
        r = sl(tr, [("150kHz", "30MHz", "56dBµV")], swept=True, det="peak", ldet="peak", yaml="product:\n  frequencies:\n    U3: 500kHz\n", harmonics_of="U3")
        out.append(f"{f0/1e3:.0f}k:{r[0]}")
    print("  punktów", n, out)
print("== Z06: ujemne designMarginDb")
for m in (-3, 0, 3):
    spec = {"project": "b.kicad_pro", "checks": {"harmonic-limits": {"enabled": True, "settings": {"designMarginDb": m, "citation": "x", "spectrum": [{"frequencyHz": 1e6, "level": 52}], "bands": [{"name": "b", "startHz": 5e5, "stopHz": 2e6, "peak": 50}]}}}}
    p = subprocess.run([BIN, "tests", "single-run", "EMCValidator", "--format", "json"], cwd="/dev/shm/emcver-a/work/proba", input=json.dumps(spec), capture_output=True, text=True)
    o = json.loads(p.stdout)
    t = [x for x in o["tests"] if x.get("subtest") == "harmonic-limits"][0]
    print("  rezerwa", m, "->", t["status"], t.get("notes", [])[-1:], [f["message"] for f in o["findings"] if f.get("subtest") == "harmonic-limits"])
r = sl([(1e6, 52)], [("0.99MHz", "1.01MHz", "50dBµV")], det="peak", ldet="peak", bw="100kHz", lbw="100kHz", reserve="-3dB")
print("  SpectrumLimits reserve -3dB:", r)
