"""Small generator of KiCad projects for reproducing findings. Lengths in mm."""
import json, os, subprocess, uuid, math, shutil, sys
BIN = os.environ.get("PCBCRAFT", "/dev/shm/emcrev3/target/release/pcbcraft")
WORK = os.environ.get("WORK", "/dev/shm/emcrev3/work")
LAYERS = {2: ["F.Cu", "B.Cu"], 4: ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"],
          6: ["F.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "B.Cu"]}
IDS = {"F.Cu": 0, "B.Cu": 2, "In1.Cu": 4, "In2.Cu": 6, "In3.Cu": 8, "In4.Cu": 10}

class Board:
    def __init__(self, name, layers=2, w=60, h=40, stack=None, cu=0.035):
        self.name, self.w, self.h = name, w, h
        self.layers = LAYERS[layers]
        # heights of the insulation, top to bottom
        self.stack = stack or {2: [1.51], 4: [0.2104, 1.065, 0.2104], 6: [0.1, 0.55, 0.11, 0.55, 0.1]}[layers]
        self.cu, self.nets, self.items, self.parts = cu, [""], [], []
        self.product, self.checks, self.n = None, None, 0
    def uid(self):
        self.n += 1
        return str(uuid.uuid5(uuid.NAMESPACE_OID, f"{self.name}{self.n}"))
    def net(self, name):
        if name not in self.nets: self.nets.append(name)
        return self.nets.index(name)
    def track(self, net, pts, layer="F.Cu", width=0.2):
        for (x1, y1), (x2, y2) in zip(pts, pts[1:]):
            self.items.append(f'(segment (start {x1:.6f} {y1:.6f}) (end {x2:.6f} {y2:.6f}) (width {width}) (layer "{layer}") (net {self.net(net)}) (uuid "{self.uid()}"))')
    def via(self, net, x, y, size=0.6, drill=0.3):
        self.items.append(f'(via (at {x} {y}) (size {size}) (drill {drill}) (layers "F.Cu" "B.Cu") (net {self.net(net)}) (uuid "{self.uid()}"))')
    def zone(self, net, layer, box=None, poly=None, fill=True, clearance=0.2, prio=0):
        if poly is None:
            x1, y1, x2, y2 = box or (0.3, 0.3, self.w - 0.3, self.h - 0.3)
            poly = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
        pts = " ".join(f"(xy {x} {y})" for x, y in poly)
        filled = f'(filled_polygon (layer "{layer}") (pts {pts}))' if fill else ""
        self.items.append(f'(zone (net {self.net(net)}) (net_name "{net}") (layer "{layer}") (uuid "{self.uid()}") (hatch edge 0.5) (priority {prio}) (connect_pads yes (clearance {clearance})) (min_thickness 0.2) (fill yes (thermal_gap 0.3) (thermal_bridge_width 0.3)) (polygon (pts {pts})) {filled})')
    def part(self, ref, x, y, pads, footprint="Test:Part", value="", layer="F.Cu", attr="smd", symbol=None, dnp=False, types=None):
        """pads: list of (number, net, dx, dy, w, h) for SMD, or with a 7th drill for plated holes"""
        self.parts.append(dict(ref=ref, pads=pads, value=value, symbol=symbol or ref.rstrip("0123456789"), dnp=dnp, footprint=footprint, types=types or {}))
        path = self.uid()
        self.parts[-1]["uuid"] = path
        out = [f'(footprint "{footprint}" (layer "{layer}") (uuid "{self.uid()}") (at {x} {y})',
               f'(property "Reference" "{ref}" (at 0 -2 0) (layer "F.SilkS") (uuid "{self.uid()}") (effects (font (size 1 1) (thickness 0.15))))',
               f'(property "Value" "{value}" (at 0 2 0) (layer "F.Fab") (uuid "{self.uid()}") (effects (font (size 1 1) (thickness 0.15))))',
               f'(path "/{path}")', f'(attr {attr}{" dnp" if dnp else ""})']
        for p in pads:
            num, net, dx, dy, w, h = p[:6]
            n = f'(net {self.net(net)} "{net}")' if net else ""
            if len(p) > 6:
                out.append(f'(pad "{num}" thru_hole circle (at {dx} {dy}) (size {w} {h}) (drill {p[6]}) (layers "*.Cu" "*.Mask") {n} (uuid "{self.uid()}"))')
            else:
                side = "B" if layer == "B.Cu" else "F"
                out.append(f'(pad "{num}" smd rect (at {dx} {dy}) (size {w} {h}) (layers "{side}.Cu" "{side}.Paste" "{side}.Mask") {n} (uuid "{self.uid()}"))')
        out.append(")")
        self.items.append("\n".join(out))
    def text(self):
        lay = " ".join(f'({IDS[l]} "{l}" signal)' for l in self.layers)
        lay += ' (5 "F.SilkS" user) (7 "B.SilkS" user) (1 "F.Mask" user) (3 "B.Mask" user) (13 "F.Paste" user) (15 "B.Paste" user) (25 "Edge.Cuts" user) (35 "F.Fab" user) (33 "B.Fab" user) (31 "F.CrtYd" user) (29 "B.CrtYd" user)'
        st = []
        for i, l in enumerate(self.layers):
            st.append(f'(layer "{l}" (type "copper") (thickness {self.cu}))')
            if i < len(self.stack):
                kind = "prepreg" if len(self.layers) > 2 and i % 2 == 0 else "core"
                st.append(f'(layer "dielectric {i+1}" (type "{kind}") (thickness {self.stack[i]}) (material "FR4") (epsilon_r 4.4) (loss_tangent 0.02))')
        thick = sum(self.stack) + self.cu * len(self.layers)
        nets = "\n".join(f'(net {i} "{n}")' for i, n in enumerate(self.nets))
        return "\n".join(['(kicad_pcb (version 20241229) (generator "pcbnew") (generator_version "9.0")',
            f'(general (thickness {thick:.4f}) (legacy_teardrops no)) (paper "A4") (layers {lay})',
            f'(setup (stackup {" ".join(st)} (copper_finish "None") (dielectric_constraints no)) (pad_to_mask_clearance 0) (allow_soldermask_bridges_in_footprints no))',
            nets, *self.items,
            f'(gr_rect (start 0 0) (end {self.w} {self.h}) (stroke (width 0.1) (type default)) (fill no) (layer "Edge.Cuts") (uuid "{self.uid()}"))', "(embedded_fonts no))"])
    def schematic(self):
        root = str(uuid.uuid5(uuid.NAMESPACE_OID, self.name))
        libs, syms, labels = {}, [], []
        x = 50.8
        for part in self.parts:
            pins = [(p[0], p[1]) for p in part["pads"]]
            seen, uniq = set(), []
            for num, net in pins:
                if num and num not in seen:
                    seen.add(num); uniq.append((num, net))
            lib = f'T:{part["symbol"]}_{part["ref"]}' if part["symbol"] in ("U", "J", "D", "Q") or len(uniq) != 2 else f'T:{part["symbol"]}'
            if part["symbol"] not in ("U", "J", "D", "Q", "R", "C", "L", "FB", "RV", "F", "Y"):
                lib = f'T:{part["symbol"]}'
            name = lib.split(":")[1]
            body = "".join(f'(pin {part["types"].get(n, "passive")} line (at 0 {-2.54*i:.2f} 0) (length 2.54) (name "{part.get("names", {}).get(n, n)}" (effects (font (size 1.27 1.27)))) (number "{n}" (effects (font (size 1.27 1.27)))))' for i, (n, _) in enumerate(uniq))
            libs[lib] = f'(symbol "{lib}" (exclude_from_sim no) (in_bom yes) (on_board yes) (property "Reference" "{part["symbol"][:2]}" (at 0 0 0) (effects (font (size 1.27 1.27)))) (property "Value" "{name}" (at 0 0 0) (effects (font (size 1.27 1.27)))) (property "Footprint" "" (at 0 0 0) (effects (font (size 1.27 1.27)) hide)) (symbol "{name}_1_1" {body}))'
            y = 25.4
            u = part["uuid"]
            syms.append(f'(symbol (lib_id "{lib}") (at {x:.2f} {y:.2f} 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp {"yes" if part["dnp"] else "no"}) (uuid "{u}") (property "Reference" "{part["ref"]}" (at {x:.2f} {y-5:.2f} 0) (effects (font (size 1.27 1.27)))) (property "Value" "{part["value"]}" (at {x:.2f} {y-3:.2f} 0) (effects (font (size 1.27 1.27)))) (property "Footprint" "{part["footprint"]}" (at {x:.2f} {y:.2f} 0) (effects (font (size 1.27 1.27)) hide)) {" ".join(f"""(pin "{n}" (uuid "{self.uid()}"))""" for n, _ in uniq)} (instances (project "{self.name}" (path "/{root}" (reference "{part["ref"]}") (unit 1)))))')
            for i, (n, net) in enumerate(uniq):
                py = y + 2.54 * i
                if net:
                    labels.append(f'(global_label "{net}" (shape input) (at {x:.2f} {py:.2f} 180) (effects (font (size 1.27 1.27)) (justify right)) (uuid "{self.uid()}"))')
                else:
                    labels.append(f'(no_connect (at {x:.2f} {py:.2f}) (uuid "{self.uid()}"))')
            x += 25.4
        return f'(kicad_sch (version 20250114) (generator "eeschema") (generator_version "9.0") (uuid "{root}") (paper "A0") (lib_symbols {" ".join(libs.values())}) {" ".join(labels)} {" ".join(syms)} (sheet_instances (path "/" (page "1"))) (embedded_fonts no))'
    def save(self, sch=False, refill=False):
        d = os.path.join(WORK, self.name)
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(os.path.join(d, "tests/pcbcraft"))
        base = os.path.join(d, self.name)
        open(base + ".kicad_pcb", "w").write(self.text())
        open(base + ".kicad_pro", "w").write(json.dumps({"board": {"design_settings": {"rules": {"min_clearance": 0.1}}}, "meta": {"filename": self.name + ".kicad_pro", "version": 3}, "net_settings": {"classes": [{"name": "Default", "clearance": 0.2, "track_width": 0.2, "via_diameter": 0.6, "via_drill": 0.3}], "meta": {"version": 4}}, "schematic": {}, "sheets": [], "text_variables": {}}))
        if sch: open(base + ".kicad_sch", "w").write(self.schematic())
        if refill:
            r = subprocess.run(["kicad-cli", "pcb", "drc", "--refill-zones", "--save-board", "-o", d + "/drc.json", "--format", "json", base + ".kicad_pcb"], capture_output=True, text=True)
            if r.returncode not in (0, 5): sys.exit(f"kicad-cli: {r.stdout}{r.stderr}")
        if self.product: open(d + "/pcbcraft.yaml", "w").write(self.product)
        return d
    def spec(self, checks=None, type_="EMCValidator", **more):
        s = {"type": type_, "spec": {"project": f"../../{self.name}.kicad_pro", **more}}
        if checks is not None: s["spec"]["checks"] = checks
        return s
    def run(self, specs, only=None, verbose=True):
        """specs: {file: spec}. Returns the parsed JSON."""
        d = os.path.join(WORK, self.name)
        for name, spec in specs.items():
            json.dump(spec, open(f"{d}/tests/pcbcraft/{name}.json", "w"), indent=1, ensure_ascii=False)
        r = subprocess.run([BIN, "tests", "run", "--format", "json"], cwd=d, capture_output=True, text=True)
        try: out = json.loads(r.stdout)
        except Exception: print("exit", r.returncode, r.stdout[-3000:], r.stderr[-3000:]); raise
        self.err = r.stderr
        return out
    def human(self, only=(), width=400):
        d = os.path.join(WORK, self.name)
        r = subprocess.run([BIN, "tests", "run"], cwd=d, capture_output=True, text=True)
        lines, keep = (r.stdout + r.stderr).splitlines(), []
        on = not only
        for l in lines:
            if l and not l.startswith(" "): on = not only or any(o in l for o in only)
            if on: keep.append(l[:width])
        print("\n".join(keep)); print("exit code", r.returncode)

def emc(*names, **settings):
    """All other checks off."""
    ALL = "ground-plane decoupling io-filtering switching-copper converter-loop clock-routing via-stitching board-edge return-path crosstalk esd-path port-protection inductor-leakage diff-pair-skew pair-impedance stackup cavity-resonance".split()
    out = {n: {"enabled": n in names} for n in ALL}
    for n in names:
        if n.replace("-", "_") in settings: out[n]["settings"] = settings[n.replace("-", "_")]
    return out
