"""The same boards moved and turned: does an answer depend on the place on the sheet? Only boards without parts."""
from kibo import *
import re, r01_return_path as _  # noqa: builds r01a..d
def moved(src, dst, dx, dy, deg):
    a = math.radians(deg); f = lambda x, y: (x * math.cos(a) - y * math.sin(a) + dx, x * math.sin(a) + y * math.cos(a) + dy)
    s = open(f"{WORK}/{src}/{src}.kicad_pcb").read()
    m = re.search(r'\(gr_rect \(start (\S+) (\S+)\) \(end (\S+) (\S+)\).*', s); x1, y1, x2, y2 = map(float, m.groups())
    P = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
    s = s.replace(m[0], "\n".join(f'(gr_line (start {p[0]} {p[1]}) (end {q[0]} {q[1]}) (stroke (width 0.1) (type default)) (layer "Edge.Cuts") (uuid "{uuid.uuid4()}"))' for p, q in zip(P, P[1:] + P[:1])))
    s = re.sub(r"\((start|end|at|xy) (-?[\d.]+) (-?[\d.]+)\)", lambda m: "(%s %.6f %.6f)" % (m[1], *f(float(m[2]), float(m[3]))), s)
    d = f"{WORK}/{dst}"; shutil.rmtree(d, ignore_errors=True); shutil.copytree(f"{WORK}/{src}", d)
    shutil.rmtree(d + "/tests"); os.makedirs(d + "/tests/pcbcraft")
    for x in os.listdir(d):
        if x.startswith(src + "."): os.rename(f"{d}/{x}", f"{d}/{dst}." + x.split(".", 1)[1])
    open(f"{d}/{dst}.kicad_pcb", "w").write(s)
    b = Board(dst); return b
def answer(name):
    b = Board(name); o = b.run({"e": b.spec(emc("ground-plane", "via-stitching", "board-edge", "return-path", "crosstalk", "clock-routing", "stackup", "cavity-resonance"))})
    return [f"{t['subtest']} {t['status']}" for t in o["tests"] if t["status"] in ("failed", "warning")] + sorted(re.sub(r"(near|at|fits at) \S+", r"\1 ..", x["message"])[:170] for x in o["findings"]) + [n for t in o["tests"] if t["subtest"] == "cavity-resonance" for n in t.get("notes", [])]
for src in [s for s in ("r01c", "r03a40", "r06_18", "r06_20", "r06_21", "r06row") if os.path.isdir(f"{WORK}/{s}")]:
    if "(footprint" in open(f"{WORK}/{src}/{src}.kicad_pcb").read(): print(src, "has parts, left out"); continue
    print("###", src)
    for dx, dy, deg in ((0, 0, 0), (100.37, 50.73, 0), (101.1, 51.9, 0), (120, 80, 30), (150, 90, 90)):
        moved(src, "r19x", dx, dy, deg); print(f"  moved {dx},{dy} turned {deg}:"); [print("     ", l) for l in answer("r19x")]
