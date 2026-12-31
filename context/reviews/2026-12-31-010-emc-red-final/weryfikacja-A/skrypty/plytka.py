"""Generator małych płytek KiCada (.kicad_pcb/.kicad_sch/.kicad_pro) i uruchamianie na nich EMCValidator.

Uruchamia zbudowany z klonu program `pcbcraft tests single-run`; nic nie zapisuje poza /dev/shm/emcver-a/work.
"""
import json, os, shutil, subprocess, uuid, itertools

BIN = os.environ.get("PCBCRAFT_BIN", "/dev/shm/emcver-a/target/debug/pcbcraft")
WORK = os.environ.get("EMCVER_WORK", "/dev/shm/emcver-a/work")


PRO = {"meta": {"filename": "b.kicad_pro", "version": 3},
       "board": {"design_settings": {"rules": {"min_clearance": 0.1, "min_copper_edge_clearance": 0.2, "min_hole_clearance": 0.2, "min_hole_to_hole": 0.25,
                 "min_through_hole_diameter": 0.2, "min_track_width": 0.1, "min_via_annular_width": 0.1, "min_via_diameter": 0.4}}},
       "net_settings": {"classes": [{"name": "Default", "clearance": 0.2, "track_width": 0.2, "via_diameter": 0.6, "via_drill": 0.3}]}}


def u():
    return str(uuid.uuid4())


class Board:
    def __init__(self, w=100, h=80, layers=2, stack=None, outline=None):
        self.w, self.h = w, h
        self.layers = ["F.Cu"] + [f"In{i}.Cu" for i in range(1, layers - 1)] + ["B.Cu"]
        self.stack = stack            # lista (grubość mm, εr) między warstwami miedzi
        self.outline = outline or [(0, 0), (w, 0), (w, h), (0, h)]
        self.items, self.nets, self.symbols, self.wires = [], {"": 0}, [], {}

    def net(self, name):
        if name not in self.nets:
            self.nets[name] = len(self.nets)
        return self.nets[name]

    def track(self, net, layer, x1, y1, x2, y2, w=0.2):
        self.items.append(f'(segment (start {x1:.6f} {y1:.6f}) (end {x2:.6f} {y2:.6f}) (width {w}) (layer "{layer}") (net {self.net(net)}) (uuid "{u()}"))')
        return self

    def path(self, net, layer, pts, w=0.2):
        for a, b in zip(pts, pts[1:]):
            self.track(net, layer, *a, *b, w=w)
        return self

    def via(self, net, x, y, size=0.6, drill=0.3, span=("F.Cu", "B.Cu")):
        self.items.append(f'(via (at {x:.6f} {y:.6f}) (size {size}) (drill {drill}) (layers "{span[0]}" "{span[1]}") (net {self.net(net)}) (uuid "{u()}"))')
        return self

    def grid(self, net, step, x0=None, y0=None, x1=None, y1=None, **kw):
        x0 = step / 2 if x0 is None else x0
        y0 = step / 2 if y0 is None else y0
        x1 = self.w if x1 is None else x1
        y1 = self.h if y1 is None else y1
        x = x0
        while x < x1:
            y = y0
            while y < y1:
                self.via(net, x, y, **kw)
                y += step
            x += step
        return self

    def zone(self, net, layer, pts=None, fills=None):
        """fills: lista wielokątów miedzi; domyślnie jeden równy obrysowi strefy."""
        pts = pts or [(0.0, 0.0), (self.w, 0.0), (self.w, self.h), (0.0, self.h)]
        fills = fills or [pts]
        p = lambda q: "(pts " + " ".join(f"(xy {x:.6f} {y:.6f})" for x, y in q) + ")"
        f = "".join(f'(filled_polygon (layer "{layer}") {p(q)})' for q in fills)
        self.items.append(f'(zone (net {self.net(net)}) (net_name "{net}") (layer "{layer}") (uuid "{u()}") (hatch edge 0.5) (connect_pads (clearance 0.2)) (min_thickness 0.2) (fill yes (thermal_gap 0.3) (thermal_bridge_width 0.3)) (polygon {p(pts)}) {f})')
        return self

    def rect(self, net, layer, x0, y0, x1, y1):
        return self.zone(net, layer, [(x0, y0), (x1, y0), (x1, y1), (x0, y1)])

    def part(self, ref, fp, value, x, y, pads, dnp=False, symbol="Device:X", extra="", back=False):
        """pads: (numer, sieć, dx, dy[, nazwa pinu, typ pinu, 'th'])"""
        s = []
        for pad in pads:
            num, net, dx, dy, *more = pad
            pin = f'(pinfunction "{more[0]}")' if len(more) > 0 and more[0] else ""
            typ = f'(pintype "{more[1]}")' if len(more) > 1 and more[1] else ""
            netpart = f'(net {self.net(net)} "{net}")' if net else ""
            side = "B" if back else "F"
            if len(more) > 2 and more[2] == "th":
                s.append(f'(pad "{num}" thru_hole circle (at {dx} {dy}) (size 1.2 1.2) (drill 0.7) (layers "*.Cu" "*.Mask") {netpart} {pin} {typ} (uuid "{u()}"))')
            else:
                s.append(f'(pad "{num}" smd rect (at {dx} {dy}) (size 0.5 0.5) (layers "{side}.Cu" "{side}.Mask") {netpart} {pin} {typ} (uuid "{u()}"))')
        attr = "(attr smd dnp)" if dnp else "(attr smd)"
        side = "B" if back else "F"
        self.items.append(f'(footprint "{fp}" (layer "{side}.Cu") (uuid "{u()}") (at {x} {y}) (property "Reference" "{ref}" (at 0 0) (layer "{side}.SilkS") (uuid "{u()}")) (property "Value" "{value}" (at 0 0) (layer "{side}.Fab") (uuid "{u()}")) {attr} {extra} {"".join(s)})')
        self.wires[ref] = {str(p[0]): p[1] for p in pads}
        self.symbols.append((ref, value, symbol, fp, dnp, [str(p[0]) for p in pads]))
        return self

    def two(self, ref, value, n1, n2, x, y, fp=None, pitch=1.0, **kw):
        fp = fp or {"C": "Capacitor_SMD:C_0402", "R": "Resistor_SMD:R_0402", "L": "Inductor_SMD:L_0805"}.get(ref[0], "X:Y")
        return self.part(ref, fp, value, x, y, [(1, n1, -pitch / 2, 0), (2, n2, pitch / 2, 0)], **kw)

    def pcb(self):
        inner = " ".join(f'({i * 2 + 2 if i else 0} "{n}" signal)' if n != "B.Cu" else '(2 "B.Cu" signal)' for i, n in enumerate(self.layers))
        # KiCad 9: F.Cu 0, B.Cu 2, In1 4, In2 6 ...
        inner = " ".join(f'({0 if n == "F.Cu" else 2 if n == "B.Cu" else 2 + 2 * int(n[2:-3])} "{n}" signal)' for n in self.layers)
        stack = ""
        if self.stack:
            rows = ['(layer "F.Mask" (type "Top Solder Mask") (thickness 0.01))']
            for i, n in enumerate(self.layers):
                rows.append(f'(layer "{n}" (type "copper") (thickness 0.035))')
                if i < len(self.stack):
                    t, er = self.stack[i]
                    kind = "core" if i % 2 else "prepreg"
                    rows.append(f'(layer "dielectric {i + 1}" (type "{kind}") (thickness {t}) (material "FR4") (epsilon_r {er}) (loss_tangent 0.02))')
            rows.append('(layer "B.Mask" (type "Bottom Solder Mask") (thickness 0.01))')
            stack = "(stackup " + " ".join(rows) + ' (copper_finish "None") (dielectric_constraints no))'
        o = self.outline
        edge = "".join(f'(gr_line (start {a[0]:.6f} {a[1]:.6f}) (end {b[0]:.6f} {b[1]:.6f}) (stroke (width 0.05) (type solid)) (layer "Edge.Cuts") (uuid "{u()}"))' for a, b in zip(o, o[1:] + o[:1]))
        body = "\n".join(self.items)
        nets = "".join(f'(net {i} "{n}")' for n, i in self.nets.items())
        thick = (sum(t for t, _ in self.stack) + 0.035 * len(self.layers) + 0.02) if self.stack else 1.6
        return f'''(kicad_pcb (version 20241229) (generator "pcbnew") (generator_version "9.0")
(general (thickness {thick:.3f}) (legacy_teardrops no)) (paper "A3")
(layers {inner} (9 "F.Adhes" user) (11 "B.Adhes" user) (13 "F.Paste" user) (15 "B.Paste" user) (5 "F.SilkS" user) (7 "B.SilkS" user) (1 "F.Mask" user) (3 "B.Mask" user) (25 "Edge.Cuts" user) (31 "F.CrtYd" user) (29 "B.CrtYd" user) (35 "F.Fab" user) (33 "B.Fab" user))
(setup {stack} (pad_to_mask_clearance 0))
{nets}
{body}
{edge}
)'''

    def sch(self, labels=False):
        libs, parts = {}, []
        for i, (ref, value, symbol, fp, dnp, pins) in enumerate(self.symbols):
            key = f"{symbol}__{ref}"
            name = key.split(":")[1]
            ps = "".join(f'(pin passive line (at 0 {-2.54 * j:.2f} 0) (length 1) (name "{n}" (effects (font (size 1 1)))) (number "{n}" (effects (font (size 1 1)))))' for j, n in enumerate(dict.fromkeys(pins)))
            libs[key] = f'(symbol "{symbol}" (exclude_from_sim no) (in_bom yes) (on_board yes) (property "Reference" "{ref[0]}" (at 0 0 0)) (property "Value" "x" (at 0 0 0)) (symbol "{symbol.split(":")[1]}_1_1" {ps}))'
            x, y = 20 + 25.4 * (i % 14), 20 + 25.4 * (i // 14)
            parts.append(f'(symbol (lib_id "{symbol}") (at {x} {y} 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp {"yes" if dnp else "no"}) (uuid "{u()}") (property "Reference" "{ref}" (at {x} {y} 0)) (property "Value" "{value}" (at {x} {y} 0)) (property "Footprint" "{fp}" (at {x} {y} 0)) (instances (project "b" (path "/ROOT" (reference "{ref}") (unit 1)))))')
            for j, n in enumerate(dict.fromkeys(pins)):
                if labels and self.wires[ref].get(n):
                    parts.append(f'(global_label "{self.wires[ref][n]}" (shape passive) (at {x} {y + 2.54 * j:.2f} 180) (effects (font (size 1 1))) (uuid "{u()}"))')
        seen, lib = set(), []
        for (ref, value, symbol, *_), text in zip(self.symbols, libs.values()):
            if symbol not in seen:
                seen.add(symbol)
                lib.append(text)
        root = "11111111-1111-1111-1111-111111111111"
        return f'(kicad_sch (version 20250114) (generator "eeschema") (generator_version "9.0") (uuid "{root}") (paper "A2") (lib_symbols {"".join(lib)}) {"".join(parts).replace("/ROOT", "/" + root)} (sheet_instances (path "/" (page "1"))))'


def run(board, name, product="", checks=None, only=None, keep=False, show=True, labels=False):
    """Zapisuje projekt, uruchamia EMCValidator i zwraca {podtest: (stan, [teksty])}."""
    d = os.path.join(WORK, name.replace("/", "_").replace(" ", "_"))
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(os.path.join(d, "tests/pcbcraft"))
    open(os.path.join(d, "b.kicad_pcb"), "w").write(board.pcb())
    open(os.path.join(d, "b.kicad_sch"), "w").write(board.sch(labels))
    open(os.path.join(d, "b.kicad_pro"), "w").write(json.dumps(PRO))
    open(os.path.join(d, "pcbcraft.yaml"), "w").write(product or "{}\n")
    spec = {"project": "../../b.kicad_pro"}
    if checks:
        spec["checks"] = checks
    open(os.path.join(d, "tests/pcbcraft/emc.json"), "w").write(json.dumps({"type": "EMCValidator", "spec": spec}))
    return single(d, "emc", only, show, name)


def single(d, test, only=None, show=True, name=""):
    p = subprocess.run([BIN, "tests", "run", "--name", test, "--format", "json"], cwd=d, capture_output=True, text=True, timeout=300)
    try:
        out = json.loads(p.stdout)
    except json.JSONDecodeError:
        print("BŁĄD", name, p.returncode, p.stdout[:800], p.stderr[:1500])
        return None
    return simplify(out)


def simplify(out):
    """{podtest: (stan, [komunikaty], [uwagi])}"""
    r = {}
    for t in out["tests"]:
        key = t.get("subtest") or t["test"]
        r[key] = [t["status"], [], t.get("notes", [])]
    for f in out["findings"]:
        key = f.get("subtest") or f["test"]
        r.setdefault(key, ["?", [], []])[1].append(f"{f['severity']}: {f['message']}")
    return r


def show(r, *names):
    for n in names or r:
        if n in r:
            s, f, notes = r[n]
            print(f"  {n}: {s}")
            for t in f + ["uwaga: " + x for x in notes]:
                print("     ", t[:260])
