"""Z05 (FrequencyResponse i harmonics_of) oraz Z44 (szczyt między punktami siatki) na prawdziwym programie."""
import json, math, os, subprocess, cmath
B = "/dev/shm/emcver-a/target/debug/pcbcraft"; W = "/dev/shm/emcver-a/work/fr"
E = dict(os.environ, TMPDIR="/dev/shm/emcver-a/tmp")
def fr(parts, expect, **more):
    spec = {"project": "b.kicad_pro", "parts": parts, "expect": expect, **more}
    p = subprocess.run([B, "tests", "single-run", "FrequencyResponse", "--format", "json"], input=json.dumps(spec), cwd=W, env=E, capture_output=True, text=True)
    try: return json.loads(p.stdout)
    except Exception: return {"raw": p.stdout[-600:] + p.stderr[-600:]}
def lines(o):
    if "raw" in o: return [o["raw"]]
    s = json.dumps(o, ensure_ascii=False)
    out = []
    def walk(x):
        if isinstance(x, dict):
            if "status" in x and ("name" in x or "label" in x): out.append({k: v for k, v in x.items() if k in ("name", "label", "status", "title", "message", "messages", "detail", "measured", "issues", "value")})
            for v in x.values(): walk(v)
        elif isinstance(x, list):
            for v in x: walk(v)
    walk(o); return out or [s[:800]]
def rlc(f0, Q, L=None, Z0=1.0):
    """szeregowy RLC: źródło - R - L - OUT - C - GND; wzmocnienie na C w rezonansie = Q"""
    w = 2 * math.pi * f0; return {"L": Z0 / w, "C": 1 / (w * Z0), "R": Z0 / Q}
def brief(o):
    if "raw" in o: return o["raw"]
    return [(t["line"], t["status"]) for t in o["tests"]]
def tank(f0, Q, Z0):
    w = 2 * math.pi * f0
    return {"l": {"kind": "inductor", "nets": ["A", "GND"], "value": Z0 / w}, "c": {"kind": "capacitor", "nets": ["A", "GND"], "value": 1 / (w * Z0)}, "r": {"kind": "resistor", "nets": ["A", "GND"], "value": Z0 * Q}}
if __name__ == "__main__":
    print("== Z05: L i C równolegle, rezonans 480 kHz, limit 40 Ω")
    base = {"impedance": "A", "from": "150kHz", "to": "5MHz", "max": "40Ω"}
    for Q, Z0, f in ((70, 3.2, "500kHz"), (22.6, 10, "500kHz"), (10, 10, "500kHz"), (10, 10, "570kHz"), (10, 22, "570kHz")):
        print(f"   Q={Q} Z0={Z0} wpisane {f}:", brief(fr(tank(480e3, Q, Z0), {"cale": base, "harm": {**base, "harmonics_of": f}, "harm480": {**base, "harmonics_of": "480kHz"}})))
    print("== Z44: szeregowy RLC, wzmocnienie w rezonansie = Q; f0 pośrodku siatki albo przesunięte przez `from`; dokładnie 20·log10(Q)")
    N = 200; step = 10 ** (1 / N)
    def series(f0, Q, L):
        w = 2 * math.pi * f0
        return {"v": {"kind": "voltage", "nets": ["IN", "GND"], "value": 0}, "r": {"kind": "resistor", "nets": ["IN", "X"], "value": w * L / Q}, "l": {"kind": "inductor", "nets": ["X", "OUT"], "value": L}, "c": {"kind": "capacitor", "nets": ["OUT", "GND"], "value": 1 / (w * w * L)}}
    for Q in (5, 10, 20, 30, 50, 100, 150):
        worst = 0; row = []
        for shift in (0, .25, .5):
            f0 = 1e5 * step ** (100 + shift)          # 100,5-ty punkt od 100 kHz: najgorszy przypadek
            o = fr(series(f0, Q, 1e-5), {"szczyt": {"gain": "OUT", "source": "v", "from": "100kHz", "to": "1MHz", "max": "200dB"}, "harm": {"gain": "OUT", "source": "v", "harmonics_of": f0, "from": "100kHz", "to": "1MHz", "max": "200dB"}})
            row.append((shift, brief(o)[0][0], brief(o)[1][0]))
        # niezależny rachunek błędu w połowie kroku
        d = step ** .5; g = lambda x: 1 / abs(complex(1 - x * x, x / Q)); peak = max(g(1 + k * 1e-6) for k in range(-20000, 20000))
        # interpolacja w log-log w środku = średnia geometryczna sąsiadów
        print(f"   Q={Q}: dokładnie {20*math.log10(peak):.2f} dB; rachunek: strata szczytu do {20*math.log10(peak/max(g(d),g(1/d))):.2f} dB; program: {row}")
    f0 = 1e5 * step ** 100.5
    for frm in ("100kHz", "100.3kHz", "100.576kHz"):
        print("   Q=100, from", frm, brief(fr(series(f0, 100, 1e-5), {"szczyt": {"gain": "OUT", "source": "v", "from": frm, "to": "1MHz", "max": "38dB"}})))
    print("   Q=100, points 1000", brief(fr(series(f0, 100, 1e-5), {"szczyt": {"gain": "OUT", "source": "v", "from": "100kHz", "to": "1MHz", "max": "38dB"}}, points=1000)))
