"""Z20-Z25, Z35-Z43, Z64, Z65: masa, powrót prądu, zszywanie, krawędź, układ warstw."""
import math
from plytka import Board, run, show
from b1_lib import base, t, S4
FULL = [(0, 0), (100, 0), (100, 80), (0, 80)]
def slot(x0, y0, x1, y1):   # wielokąt płytki ze szczeliną (wycięcie od krawędzi y0)
    return [(0, 0), (x0, 0), (x0, y1), (x1, y1), (x1, 0), (100, 0), (100, 80), (0, 80)]
print("== Z20 zegar nad przerwą, dwie warstwy")
def two(gnd_fills, name):
    b = Board(100, 80, 2, stack=[(1.5, 4.4)])
    if gnd_fills: b.zone("GND", "B.Cu", FULL, gnd_fills)
    b.via("GND", 5, 70).track("SPI_CLK", "F.Cu", 20, 20, 80, 20)
    t(name, b, "clock-routing", "ground-plane", "return-path")
two([FULL], "pełna masa")
two([slot(49, 0, 51, 45)], "szczelina 2 x 45 mm w poprzek zegara")
two([[(0, 0), (49, 0), (49, 80), (0, 80)], [(51, 0), (100, 0), (100, 80), (51, 80)]], "masa przecięta na dwie części")
two([[(0, 40), (100, 40), (100, 80), (0, 80)]], "zegar całkiem bez masy pod spodem")
print("== Z21 cztery warstwy, szczelina w In1")
def four(net, layer, fills=None, extra=None, name=""):
    b = Board(100, 80, 4, stack=S4)
    b.zone("GND", "In1.Cu", FULL, fills or [slot(49, 0, 51, 45)]).zone("GND", "In2.Cu", FULL, fills or [slot(49, 0, 51, 45)])
    b.via("GND", 5, 70)
    if extra: extra(b)
    b.track(net, layer, 20, 20, 80, 20)
    t(name, b, "clock-routing", "return-path", "stackup")
four("SPI_CLK", "F.Cu", name="zegar na F.Cu")
four("SPI_MOSI", "F.Cu", name="SPI_MOSI na F.Cu")
four("USB_DP", "F.Cu", extra=lambda b: b.track("USB_DM", "F.Cu", 20, 20.4, 80, 20.4), name="para USB na F.Cu")
b = Board(100, 80, 6, stack=[(0.1, 4.2), (0.5, 4.4), (0.2, 4.2), (0.5, 4.4), (0.1, 4.2)])
for l in ("In1.Cu", "In3.Cu"): b.zone("GND", l, FULL, [slot(49, 0, 51, 45)])
b.via("GND", 5, 70).track("SPI_CLK", "In2.Cu", 20, 20, 80, 20)
t("zegar na In2.Cu między dwiema przeciętymi masami", b, "clock-routing")
b = Board(100, 80, 6, stack=[(0.1, 4.2), (0.5, 4.4), (0.2, 4.2), (0.5, 4.4), (0.1, 4.2)])
b.zone("GND", "In1.Cu", FULL, [slot(49, 0, 51, 45)]).zone("GND", "In3.Cu").zone("GND", "In4.Cu")
b.via("GND", 5, 70).track("SPI_CLK", "F.Cu", 35, 20, 64, 20).track("SPI_CLK", "In2.Cu", 64, 20, 95, 20).via("SPI_CLK", 64, 20).via("GND", 64.8, 20)
t("48 % na F.Cu nad szczeliną", b, "clock-routing")
print("== Z22 wyspy masy")
for n in (1, 2, 3, 4):
    b = Board(100, 80, 2)
    w = 100 / n
    b.zone("GND", "B.Cu", FULL, [[(i * w + .5, 0), ((i + 1) * w - .5, 0), ((i + 1) * w - .5, 80), (i * w + .5, 80)] for i in range(n)])
    t(f"{n} części", b, "ground-plane")
