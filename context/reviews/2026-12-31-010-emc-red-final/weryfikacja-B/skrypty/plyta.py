"""Wytwarza małe projekty KiCada do prób i uruchamia na nich pcbcraft.

Użycie: from plyta import Plyta, prostokat; zmienne PCBCRAFT i ROBOCZY mówią,
gdzie jest program i katalog na projekty."""
import json, os, subprocess, uuid, pathlib

PCBCRAFT = os.environ.get("PCBCRAFT", "/dev/shm/emcver-b/target/debug/pcbcraft")
ROBOCZY = pathlib.Path(os.environ.get("ROBOCZY", "/dev/shm/emcver-b/work"))


PROJEKT = {
    "board": {"design_settings": {"rules": {"min_clearance": 0.0, "min_connection": 0.0, "min_copper_edge_clearance": 0.1,
        "min_hole_clearance": 0.1, "min_hole_to_hole": 0.2, "min_microvia_diameter": 0.2, "min_microvia_drill": 0.1,
        "min_through_hole_diameter": 0.2, "min_track_width": 0.05, "min_via_annular_width": 0.05, "min_via_diameter": 0.3}}},
    "meta": {"filename": "board.kicad_pro", "version": 3},
    "net_settings": {"classes": [{"name": "Default", "clearance": 0.1, "track_width": 0.2, "via_diameter": 0.6, "via_drill": 0.3,
        "diff_pair_gap": 0.2, "diff_pair_width": 0.2, "microvia_diameter": 0.3, "microvia_drill": 0.1, "bus_width": 12, "wire_width": 6}],
        "meta": {"version": 4}}}


def u():
    return str(uuid.uuid4())


def prostokat(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


class Plyta:
    def __init__(self, nazwa, warstwy=2, wysokosci=None, er=4.4, obrys=None, stos=True):
        self.nazwa = nazwa
        self.warstwy = ["F.Cu"] + [f"In{i}.Cu" for i in range(1, warstwy - 1)] + ["B.Cu"]
        self.wysokosci = wysokosci or {2: [1.51], 4: [0.2, 1.065, 0.2], 6: [0.1, 0.55, 0.11, 0.55, 0.1]}[warstwy]
        self.er, self.stos = er, stos
        self.obrys = obrys or prostokat(0, 0, 100, 80)
        self.sieci = [""]
        self.kawalki, self.czesci, self.yaml = [], [], ""

    def net(self, nazwa):
        if nazwa not in self.sieci:
            self.sieci.append(nazwa)
        return f'{self.sieci.index(nazwa)}'

    def sciezka(self, net, warstwa, a, b, w=0.2):
        self.kawalki.append(f'(segment (start {a[0]} {a[1]}) (end {b[0]} {b[1]}) (width {w}) (layer "{warstwa}") (net {self.net(net)}) (uuid "{u()}"))')

    def przelotka(self, net, at, d=0.6, dr=0.3):
        self.kawalki.append(f'(via (at {at[0]} {at[1]}) (size {d}) (drill {dr}) (layers "F.Cu" "B.Cu") (net {self.net(net)}) (uuid "{u()}"))')

    def wylewka(self, net, warstwa, punkty, wypelniona=True):
        pts = " ".join(f"(xy {x} {y})" for x, y in punkty)
        wyp = f'(filled_polygon (layer "{warstwa}") (pts {pts}))' if wypelniona else ""
        self.kawalki.append(
            f'(zone (net {self.net(net)}) (net_name "{net}") (layer "{warstwa}") (uuid "{u()}") (hatch edge 0.5) '
            f'(connect_pads yes (clearance 0.1)) (min_thickness 0.1) (fill yes (thermal_gap 0.2) (thermal_bridge_width 0.3)) (polygon (pts {pts})) {wyp})')

    def strefa_zakazu(self, warstwy, punkty):
        return self._keepout(warstwy, punkty)

    def _keepout(self, warstwy, punkty):
        pts = " ".join(f"(xy {x} {y})" for x, y in punkty)
        ws = " ".join(f'"{w}"' for w in warstwy)
        return (f'(zone (net 0) (net_name "") (layers {ws}) (uuid "{u()}") (hatch edge 0.5) (connect_pads (clearance 0)) (min_thickness 0.1) '
                f'(keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed)) '
                f'(fill (thermal_gap 0.2) (thermal_bridge_width 0.3)) (polygon (pts {pts})))')

    def czesc(self, ref, footprint, value, pady, at=(0, 0), dnp=False, symbol=None, strefy=()):
        """pady: (numer, sieć, x, y[, {w,h,tht,typ,nazwa}]) względem płytki"""
        self.czesci.append(dict(ref=ref, footprint=footprint, value=value, pady=pady, at=at, dnp=dnp, symbol=symbol, strefy=strefy))

    def _footprint(self, c):
        x0, y0 = c["at"]
        attr = "(attr smd" + (" dnp" if c["dnp"] else "") + ")"
        out = [f'(footprint "{c["footprint"]}" (layer "F.Cu") (uuid "{u()}") (at {x0} {y0})',
               f'(property "Reference" "{c["ref"]}" (at 0 0 0) (layer "F.SilkS") (uuid "{u()}") (effects (font (size 1 1) (thickness 0.15))))',
               f'(property "Value" "{c["value"]}" (at 0 0 0) (layer "F.Fab") (uuid "{u()}") (effects (font (size 1 1) (thickness 0.15))))', attr]
        for p in c["pady"]:
            num, net, x, y = p[:4]
            o = p[4] if len(p) > 4 else {}
            w, h = o.get("w", 0.5), o.get("h", 0.5)
            typ = f' (pinfunction "{o["nazwa"]}")' if o.get("nazwa") else ""
            typ += f' (pintype "{o["typ"]}")' if o.get("typ") else ""
            netp = f' (net {self.net(net)} "{net}")' if net else ""
            if o.get("tht"):
                out.append(f'(pad "{num}" thru_hole circle (at {x-x0:.6f} {y-y0:.6f}) (size {w} {h}) (drill {w*0.6:.3f}) (layers "*.Cu" "*.Mask"){netp}{typ} (uuid "{u()}"))')
            else:
                out.append(f'(pad "{num}" smd rect (at {x-x0:.6f} {y-y0:.6f}) (size {w} {h}) (layers "F.Cu" "F.Mask" "F.Paste"){netp}{typ} (uuid "{u()}"))')
        out += list(c["strefy"])
        out.append(")")
        return "\n".join(out)

    def zapisz(self):
        kat = ROBOCZY / self.nazwa
        kat.mkdir(parents=True, exist_ok=True)
        czesci = [self._footprint(c) for c in self.czesci]
        nety = "\n".join(f'(net {i} "{n}")' for i, n in enumerate(self.sieci))
        n = len(self.warstwy)
        numery = {"F.Cu": 0, "B.Cu": 2, **{f"In{i}.Cu": 2 + 2 * i for i in range(1, 30)}}
        lay = "\n".join(f'({numery[w]} "{w}" signal)' for w in self.warstwy)
        lay += '\n(5 "F.SilkS" user) (7 "B.SilkS" user) (1 "F.Mask" user) (3 "B.Mask" user) (13 "F.Paste" user) (15 "B.Paste" user) (25 "Edge.Cuts" user) (31 "F.CrtYd" user) (35 "F.Fab" user)'
        st = ""
        if self.stos:
            st = '(stackup (layer "F.Mask" (type "Top Solder Mask") (thickness 0.01))'
            for i, w in enumerate(self.warstwy):
                st += f' (layer "{w}" (type "copper") (thickness 0.035))'
                if i < n - 1:
                    st += f' (layer "dielectric {i+1}" (type "{"core" if i % 2 else "prepreg"}") (thickness {self.wysokosci[i]}) (material "FR4") (epsilon_r {self.er}) (loss_tangent 0.02))'
            st += ' (layer "B.Mask" (type "Bottom Solder Mask") (thickness 0.01)) (copper_finish "None") (dielectric_constraints no))'
        edge = []
        o = self.obrys
        for a, b in zip(o, o[1:] + o[:1]):
            edge.append(f'(gr_line (start {a[0]} {a[1]}) (end {b[0]} {b[1]}) (stroke (width 0.05) (type default)) (layer "Edge.Cuts") (uuid "{u()}"))')
        gr = sum(self.wysokosci) + 0.035 * n + 0.02
        pcb = (f'(kicad_pcb (version 20241229) (generator "pcbnew") (generator_version "9.0") (general (thickness {gr:.4f}) (legacy_teardrops no)) (paper "A4")\n'
               f'(layers {lay})\n(setup {st} (pad_to_mask_clearance 0))\n{nety}\n' + "\n".join(czesci) + "\n" + "\n".join(edge) + "\n" + "\n".join(self.kawalki) + "\n)")
        (kat / "board.kicad_pcb").write_text(pcb)
        (kat / "board.kicad_pro").write_text(json.dumps(PROJEKT))
        root = u()
        sym, inst = [], []
        for i, c in enumerate(self.czesci):
            lib = c["symbol"] or "x:" + "".join(ch for ch in c["ref"] if ch.isalpha())
            X, Y = 25.4 + 50.8 * (i % 12), 25.4 + 101.6 * (i // 12)
            widziane, piny = set(), []
            for pad in c["pady"]:
                if pad[0] in widziane or not pad[0]: continue
                widziane.add(pad[0]); piny.append(pad)
            pin = "".join(f'(pin {(p[4] if len(p) > 4 else {}).get("typ", "passive")} line (at 0 {-2.54*k:.2f} 180) (length 2.54) (name "{(p[4] if len(p) > 4 else {}).get("nazwa", "~")}" (effects (font (size 1 1)))) (number "{p[0]}" (effects (font (size 1 1)))))'
                          for k, p in enumerate(piny))
            sym.append(f'(symbol "S{i}" (exclude_from_sim no) (in_bom yes) (on_board yes) (property "Reference" "{c["ref"][0]}" (at 0 0 0) (effects (font (size 1 1)))) (property "Value" "x" (at 0 0 0) (effects (font (size 1 1)))) (symbol "S{i}_1_1" {pin}))')
            inst.append(f'(symbol (lib_name "S{i}") (lib_id "{lib}") (at {X:.2f} {Y:.2f} 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp {"yes" if c["dnp"] else "no"}) (uuid "{u()}") '
                       f'(property "Reference" "{c["ref"]}" (at 0 0 0) (effects (font (size 1.27 1.27)))) (property "Value" "{c["value"]}" (at 0 0 0) (effects (font (size 1.27 1.27)))) '
                       f'(property "Footprint" "{c["footprint"]}" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes))) '
                       + "".join(f'(pin "{p[0]}" (uuid "{u()}"))' for p in piny) +
                       f'(instances (project "board" (path "/{root}" (reference "{c["ref"]}") (unit 1)))))')
            for k, p in enumerate(piny):
                if p[1]:
                    inst.append(f'(global_label "{p[1]}" (shape passive) (at {X:.2f} {Y+2.54*k:.2f} 180) (effects (font (size 1.27 1.27)) (justify right)) (uuid "{u()}"))')
                else:
                    inst.append(f'(no_connect (at {X:.2f} {Y+2.54*k:.2f}) (uuid "{u()}"))')
        sch = [f'(kicad_sch (version 20250114) (generator "eeschema") (generator_version "9.0") (uuid "{root}") (paper "A4") (lib_symbols {"".join(sym)})', *inst]
        sch.append(f'(sheet_instances (path "/" (page "1"))))')
        (kat / "board.kicad_sch").write_text("\n".join(sch))
        (kat / "pcbcraft.yaml").write_text(self.yaml)
        return kat

    def test(self, typ="EMCValidator", **spec):
        kat = self.zapisz()
        return uruchom(kat, typ, {"project": "board.kicad_pro", **spec})

    def emc(self, *nazwy, checks=None, pokaz=True):
        linie = wyniki(self.test("EMCValidator", checks=checks or {}))
        for n in (nazwy or linie) if pokaz else ():
            wypisz(self.nazwa, n, linie.get(n))
        return linie


def wyniki(r):
    """{nazwa podtestu: {status, notes, findings}}"""
    if "tests" not in r:
        return {"BLAD": {"status": "blad", "notes": [json.dumps(r)[:1500]], "findings": []}}
    out = {}
    for t in r["tests"]:
        n = t.get("subtest") or t["test"]
        st = t["status"] + (" (bez wyniku)" if t.get("noResult") else "")
        fs = [f for f in r.get("findings", []) if (f.get("subtest") or f["test"]) == n]
        if st == "passed" and fs:
            st = "passed+uwagi"
        out[n] = {"status": st, "line": t.get("line"), "notes": t.get("notes", []),
                  "findings": [f"{f['severity']}: {f['message']}" for f in fs]}
    return out


def wypisz(plyta, nazwa, w):
    if w is None:
        print(f"[{plyta}] {nazwa}: brak w wyniku"); return
    print(f"[{plyta}] {nazwa}: {w['status']}" + (f" | {w['line']}" if w.get("line") and w["line"] != nazwa else ""))
    for x in w["findings"]: print("      ", x)
    for x in w["notes"]: print("       uwaga:", x)


def uruchom(kat, typ, spec):
    r = subprocess.run([PCBCRAFT, "tests", "single-run", typ, "--format", "json"], input=json.dumps(spec),
                       cwd=kat, capture_output=True, text=True)
    try:
        return json.loads(r.stdout)
    except json.JSONDecodeError:
        return {"blad": r.stdout + r.stderr}
