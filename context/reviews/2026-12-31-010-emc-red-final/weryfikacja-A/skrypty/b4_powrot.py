"""Z23-Z25, Z35-Z43, Z64, Z65."""
import math
from plytka import Board, run, show
from b1_lib import base, t, S4
FULL = [(0, 0), (100, 0), (100, 80), (0, 80)]
def hole(cx, cy, r, n=24):  # pełna płaszczyzna z okrągłym otworem, jako wielokąt ze szczeliną zerowej szerokości
    c = [(cx + r * math.cos(2 * math.pi * i / n), cy + r * math.sin(2 * math.pi * i / n)) for i in range(n + 1)]
    return [(0, 0), (100, 0), (100, 80), (0, 80), (0, cy), (cx + r * math.cos(math.pi), cy)] + [(cx + r * math.cos(math.pi + 2 * math.pi * i / n), cy + r * math.sin(math.pi + 2 * math.pi * i / n)) for i in range(1, n + 1)] + [(0, cy)]
print("== Z23 przelotka masy bez styku z płaszczyznami")
def z23(kind):
    b = Board(100, 80, 4, stack=S4)
    b.zone("GND", "In1.Cu", FULL, [hole(50.8, 40, 0.7) if kind else FULL]).zone("GND", "In2.Cu", FULL, [hole(50.8, 40, 0.7) if kind else FULL])
    b.via("GND", 90, 70)
    b.track("SPI_CLK", "F.Cu", 30, 40, 50, 40).via("SPI_CLK", 50, 40).track("SPI_CLK", "B.Cu", 50, 40, 30, 41)
    if kind: b.via(kind, 50.8, 40)
    t(f"przelotka obok: {kind}", b, "return-path")
for k in (None, "GND", "AGND"): z23(k)
print("== Z24 GND -> +3V3")
def z24(via, cap):
    b = Board(100, 80, 4, stack=S4)
    b.zone("GND", "In1.Cu").zone("+3V3", "In2.Cu")
    b.track("SPI_CLK", "F.Cu", 30, 40, 50, 40).via("SPI_CLK", 50, 40).track("SPI_CLK", "B.Cu", 50, 40, 30, 41)
    if via: b.via("GND", 50 + via, 40)
    else: b.via("GND", 90, 70)
    if cap:
        b.two("C1", "100nF", "+3V3", "GND", 50, 41.2).via("+3V3", 49.0, 41.6).via("GND", 51, 41.6 if via != 1.56 else 41.9)
    t(f"przelotka masy {via}, kondensator {cap}", b, "return-path")
z24(None, False); z24(0.8, False); z24(1.56, False); z24(None, True)
b = Board(100, 80, 4, stack=S4)
b.zone("GND", "In1.Cu").zone("+3V3", "In2.Cu")
b.track("SPI_CLK", "F.Cu", 30, 40, 50, 40).via("SPI_CLK", 50, 40).track("SPI_CLK", "B.Cu", 50, 40, 30, 41)
b.two("C1", "100nF", "+3V3", "GND", 50.1, 39).via("+3V3", 49.6, 38.5).via("GND", 50.6, 38.56)
t("100 nF 1 mm obok, jego przelotka masy 1,56 mm od sygnału", b, "return-path")
print("== Z25 wspólna dalsza płaszczyzna")
S6 = [(0.1, 4.2), (0.55, 4.4), (0.11, 4.2), (0.55, 4.4), (0.1, 4.2)]
for name, stack in (("0,1/0,55/0,11/0,55/0,1", S6), ("równe 0,2/0,2/0,2", [(0.2, 4.2)] * 5)):
    b = Board(100, 80, 6, stack=stack)
    b.zone("GND", "In1.Cu").zone("GND", "In3.Cu").zone("+3V3", "In4.Cu").via("GND", 90, 70)
    b.track("SPI_CLK", "F.Cu", 30, 40, 50, 40).via("SPI_CLK", 50, 40).track("SPI_CLK", "In2.Cu", 50, 40, 70, 40)
    t(name, b, "return-path")
print("== Z35 siatka próbek; Z36 odległość wobec odstępu")
def tri(rot):
    P = [(0, 0), (13.6, 0), (13.6, 6.3)]
    pass
for size in (30.0,):
    for name, flip in (("położenie 0", False), ("obrót o 180", True)):
        b = Board(40, 40, 2, stack=[(1.5, 4.4)])
        f = (lambda x, y: (40 - x, 40 - y)) if flip else (lambda x, y: (x, y))
        poly = [f(1, 1), f(16.0, 1), f(16.0, 1.9), f(1, 1.9)]       # język 15 x 0,9 mm
        poly2 = poly
        b.zone("GND", "F.Cu", poly2).zone("GND", "B.Cu", poly2).via("GND", *f(1.45, 1.45))
        t("język masy, " + name, b, "via-stitching")
for step in (14, 18, 20, 21):
    b = Board(100, 80, 2, stack=[(1.5, 4.4)]); b.zone("GND", "F.Cu").zone("GND", "B.Cu").grid("GND", step, x0=0.5 * step, y0=0.5 * step)
    t(f"siatka co {step} mm", b, "via-stitching")
print("== Z37 radio 2,4 GHz a 500 MHz")
b = Board(100, 80, 2, stack=[(1.5, 4.4)]); b.zone("GND", "F.Cu").zone("GND", "B.Cu").grid("GND", 18)
b.part("U1", "RF_Module:ESP32", "ESP32", 50, 40, [(1, "GND", 0, 0)])
t("z product.radio", b, "via-stitching", product="product:\n  radio:\n    - {part: U1, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 0dB}\n")
print("== Z38 płaszczyzny rozłączne w rzucie; Z39 obrót")
b = Board(100, 80, 4, stack=S4); b.rect("GND", "In1.Cu", 0, 0, 45, 80).rect("+3V3", "In2.Cu", 55, 0, 100, 80)
t("GND lewa, +3V3 prawa połowa", b, "cavity-resonance", "stackup")
b = Board(100, 80, 4, stack=S4); b.zone("GND", "In1.Cu").zone("+3V3", "In2.Cu")
t("pełne", b, "cavity-resonance")
for ang in (0, 30):
    a = math.radians(ang); R = lambda x, y: (60 + x * math.cos(a) - y * math.sin(a), 60 + x * math.sin(a) + y * math.cos(a))
    o = [R(-30, -20), R(30, -20), R(30, 20), R(-30, 20)]
    b = Board(120, 120, 4, stack=S4, outline=o); b.zone("GND", "In1.Cu", o).zone("+3V3", "In2.Cu", o)
    t(f"60 x 40 mm obrócone o {ang}", b, "cavity-resonance")
print("== Z40 stackup sześciu warstw")
S = [(0.1, 4.2), (0.5, 4.4), (0.2, 4.2), (0.5, 4.4), (0.1, 4.2)]
for name, p in (("S/GND/S/S/+3V3/S", "+3V3"), ("S/GND/S/S/GND/S", "GND")):
    b = Board(100, 80, 6, stack=S); b.zone("GND", "In1.Cu").zone(p, "In4.Cu").via("GND", 5, 5)
    t(name, b, "stackup")
print("== Z41 wylewka na 26 %")
b = Board(100, 80, 4, stack=S4); b.rect("GND", "In1.Cu", 0, 0, 26, 80).rect("GND", "In2.Cu", 0, 0, 26, 80).via("GND", 5, 5)
b.track("SPI_CLK", "F.Cu", 50, 40, 90, 40)
t("26 %", b, "stackup", "return-path", "ground-plane", "clock-routing")
b = Board(100, 80, 4, stack=S4); b.rect("GND", "In1.Cu", 0, 0, 26, 80).via("GND", 5, 5)
b.track("SPI_CLK", "F.Cu", 50, 40, 70, 40).via("SPI_CLK", 70, 40).track("SPI_CLK", "In2.Cu", 70, 40, 90, 40)
t("26 % tylko In1; zegar F -> In2 daleko od wylewki", b, "stackup", "return-path")
print("== Z42 krawędź"); 
for gap in (0.55, 0.65):
    b = base(4, stack=S4); b.track("SPI_CLK", "F.Cu", 20, gap + 0.1, 80, gap + 0.1)
    t(f"zegar {gap} mm od krawędzi, h 0,2", b, "board-edge")
print("== Z43 kwarc w product.frequencies")
for key in ("SYSCK", "Y1"):
    b = Board(100, 80, 4, stack=S4); b.zone("GND", "In1.Cu").zone("GND", "In2.Cu").via("GND", 5, 5)
    b.track("SYSCK", "F.Cu", 10, 40, 90, 40).two("Y1", "25MHz", "SYSCK", "XO", 10, 40, fp="Crystal:Crystal_SMD_3225")
    t(f"{key}: 25MHz", b, "clock-routing", product=f"product:\n  frequencies:\n    {key}: 25MHz\n")
print("== Z64 zacisk z jedną przelotką")
for layers, stack, name in ((2, [(1.6, 4.4)], "2 warstwy, 1,6 mm dielektryka"), (2, [(1.51, 4.4)], "2 warstwy, płytka 1,6 mm (1,51 dielektryka)"), (2, None, "2 warstwy bez stackupu"), (4, S4, "4 warstwy")):
    for nv in (1, 2):
        b = base(layers, stack=stack)
        b.part("J1", "Connector_USB:USB_C", "USB", 10, 45, [("A6", "USB_DP", 0, 0), ("A1", "GND", 1, 0)])
        b.part("D1", "Package_TO_SOT_SMD:SOT-23-6", "USBLC6-2SC6", 17, 41, [(1, "USB_DP", 0, 0), (2, "GND", 1, 0)])
        for i in range(nv): b.via("GND", 18, 41.0 if nv == 1 else 40.75 + 0.5 * i, size=0.45, drill=0.2)
        t(f"{name}, {nv} przelotka w polu", b, "esd-path")
print("== Z65 wysokość do sąsiedniej warstwy, która nie jest płaszczyzną")
b = Board(100, 80, 4, stack=[(0.2, 4.4), (1.1, 4.4), (0.2, 4.4)]); b.zone("GND", "In2.Cu").via("GND", 5, 5)
b.track("SPI_CLK", "F.Cu", 20, 20, 80, 20).track("ADC_IN", "F.Cu", 20, 20.85, 80, 20.85)
t("In1 bez płaszczyzny, masa 1,3 mm niżej, odstęp 0,65", b, "crosstalk", "board-edge", "stackup", "clock-routing")
