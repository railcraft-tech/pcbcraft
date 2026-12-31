"""b.inductance against the inductance per length of a line over a plane, from own finite differences: L' = Z*sqrt(er_eff)/c with er = 1 as well."""
from kibo import *
from c16_impedance import pair
def ask(name, layers, w, L):
    b = Board(name, layers, 60, 40); b.zone("GND", "In1.Cu" if layers == 4 else "B.Cu")
    b.part("U1", 10, 20, [("1", "GND", 0, 0, .3, .3)], "Test:Pad", "X"); b.track("GND", [(10, 20), (10 + L, 20)], width=w); b.via("GND", 10 + L, 20)
    d = b.save(); r = subprocess.run([BIN, "script", "run", "-"], input='let r = board().inductance("U1.1", "GND"); [r.nh, r.tracksNh, r.viasNh]', cwd=d, capture_output=True, text=True)
    return json.loads(r.stdout) if r.stdout.strip().startswith("[") else (r.stdout + r.stderr)[:300]
for layers, h, w in ((4, 0.21, 0.2), (4, 0.21, 0.5), (2, 1.51, 0.2), (2, 1.51, 0.5)):
    a, b = ask("c17a", layers, w, 10), ask("c17b", layers, w, 20)
    if isinstance(a, str): print(a); break
    step = 0.005 if h < 1 else 0.02
    z, e = pair(w, 0, 0.035 if h < 1 else 0.04, h, 1.0, single=True, step=step, pad=2.2 if h < 1 else 9, top=1.8 if h < 1 else 8)
    print(f"{layers} layers h {h} w {w}: pcbcraft 10 mm {a}, 20 mm {b}: {(b[0]-a[0])/10:.3f} nH/mm; own {z/299792458*1e9/1e3:.3f} nH/mm", flush=True)
