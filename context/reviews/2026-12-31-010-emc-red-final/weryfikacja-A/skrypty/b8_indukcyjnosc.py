"""P11, P12: indukcyjność ścieżki i przelotki z programu wobec własnego rachunku; impedancja pary i linii z poprawką na grubość miedzi."""
import subprocess, os, math, json
import plytka
from b1_lib import base, S4
from e1_sprzezenie import cap, pair, C0
B = plytka.BIN; E = dict(os.environ, TMPDIR="/dev/shm/emcver-a/tmp")
def ask(b, src, name="l"):
    plytka.run(b, name); d = os.path.join(plytka.WORK, name)
    p = subprocess.run([B, "script", "run", "-e", src], cwd=d, env=E, capture_output=True, text=True); return (p.stdout + p.stderr).strip()
def lper(w, h): return 1 / (C0 ** 2 * cap([(0, w)], h, 1.0)[0, 0]) * 1e6   # nH/mm
def track(L, w, layers, stack):
    b = base(layers, stack=stack); b.two("C1", "100nF", "+3V3", "GND", 20, 20).track("GND", "F.Cu", 20.5, 20, 20.5 + L, 20, w=w).via("GND", 20.5 + L, 20); return b
Q = 'let r = board().inductance("C1.2", "GND"); [r.nh, r.tracksNh, r.viasNh]'
teff = lambda w, t=.035, h=.2: w + t / math.pi * (1 + math.log(2 * h / t if w > h / (2 * math.pi) else 4 * math.pi * w / t))
for layers, stack, h in ((4, S4, .2), (2, [(1.5, 4.4)], 1.5)):
    for w in (.2, .5):
        got = [json.loads(ask(track(L, w, layers, stack), Q, "l")) for L in (3, 8, 18)]
        print(f"h {h} w {w}: program nH dla 3/8/18 mm: {[round(g[0],2) for g in got]}, z tego ścieżka {(got[2][1]-got[1][1])/10:.3f} nH/mm; własny rachunek {lper(w,h):.3f} (pasek cienki), {lper(teff(w,h=h),h):.3f} (z grubością); przelotka {got[0][2]:.2f} nH")
def via(h, d): return .2 * h * (math.log(4 * h / d) - 1 + d / (2 * h))
print("przelotka 1,5 mm, otwór 0,3: odcinek pionowy nad płaszczyzną z odbiciem", round(via(1.5, .3), 2), "nH, wzór podręcznikowy 0,2h(ln(4h/d)+1):", round(.2 * 1.5 * (math.log(20) + 1), 2), "nH")
print("ścieżka w 0,2 nad masą 1,5 mm:", round(lper(.2, 1.5), 2), "nH/mm; w 0,5:", round(lper(.5, 1.5), 2), "; nad masą 0,2 mm w 0,2:", round(lper(.2, .2), 2))
print("== impedancja: program (Elmer) wobec metody momentów z efektywną szerokością (t = 35 um)")
for w, s in ((.2, .2), (.25, .15)):
    dw = teff(w) - w; print(f"para w {w} s {s}: cienki {2*pair(w, s, .2)['Zo']:.1f}, z grubością {2*pair(w+dw, s-dw, .2)['Zo']:.1f} om")
