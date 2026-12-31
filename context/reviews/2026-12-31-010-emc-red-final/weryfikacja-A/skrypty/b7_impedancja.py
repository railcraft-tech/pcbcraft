"""Z31, P12: pair-impedance na parach o zmiennym odstępie i szerokości (Elmer) oraz własny rachunek (metoda momentów)."""
from b1_lib import base, S4
from plytka import run
from e1_sprzezenie import pair
def b4(segs, name, layers=4, stack=S4):
    b = base(layers, stack=stack); x = 10
    for L, w, s in segs:
        y = 20
        b.track("USB_DP", "F.Cu", x, y, x + L, y, w=w).track("USB_DM", "F.Cu", x, y + s + w, x + L, y + s + w, w=w); x += L
    r = run(b, "z31"); print(name, r["pair-impedance"])
    for L, w, s in segs:
        q = pair(w, s, stack[0][0], stack[0][1]); print(f"    własny rachunek (pasek cienki, bez maski): w {w} s {s}: Zróżn = {2*q['Zo']:.1f} om")
print("S4 =", S4)
b4([(40, .2, .2)], "jednolita w 0,2 s 0,2")
b4([(40, .25, .15)], "jednolita w 0,25 s 0,15")
b4([(20, .1, .3), (20, .4, .2)], "połowa wąska, połowa szeroka")
b4([(20, .15, .2), (20, .3, .15)], "połowa / połowa, mniejsza różnica")
b4([(30, .2, .2), (4, .6, .2)], "4 mm szerokiej wstawki")
