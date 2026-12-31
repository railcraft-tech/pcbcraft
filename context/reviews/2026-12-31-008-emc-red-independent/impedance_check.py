#!/usr/bin/env python3
"""Impedancja z Elmera (pcbcraft impedance, HEAD) wobec wzorow: Hammerstad-Jensen z poprawka
na grubosc miedzi i metoda momentow 2-D (paski bez grubosci). H 0,1 mm, er 4,5, miedz 0,035 mm."""
import importlib.util, io, contextlib, os, numpy as np
s = importlib.util.spec_from_file_location("x", os.path.join(os.path.dirname(os.path.abspath(__file__)), "crosstalk_2d.py"))
x = importlib.util.module_from_spec(s)
with contextlib.redirect_stdout(io.StringIO()): s.loader.exec_module(x)
h, er, t = .1, 4.5, .035
dw = t / np.pi * (1 + np.log(2 * h / t))
print(f"linia 0,2 mm: HJ bez grubosci {x.hj(.2,h,er):.1f}, z poprawka na grubosc {x.hj(.2+dw,h,er):.1f} om; Elmer z soldermaska 43,7 om")
def zdiff(w, g):
    c, c0 = x.cap([(0, w), (w + g, 2*w + g)], h, er), x.cap([(0, w), (w + g, 2*w + g)], h, 1)
    odd = lambda m: m[0, 0] - m[0, 1]
    return 2 / (x.C0 * np.sqrt(odd(c) * odd(c0)))
print(f"para 0,15/0,2 mm: bez grubosci {zdiff(.15,.2):.1f}, z poszerzeniem o {dw:.3f} mm {zdiff(.15+dw,.2-dw):.1f} om")
for w, h2 in ((.2, .2), (.15, .1), (.3, 1.5)):
    c, c0 = x.cap([(0, w)], h2, 4.4)[0, 0], x.cap([(0, w)], h2, 1)[0, 0]
    print(f"opoznienie na zewnatrz W {w} H {h2}: {1e9*np.sqrt(c/c0)/x.C0:.2f} ps/mm (kod 5,5); wewnatrz er 4,4: {1e9*np.sqrt(4.4)/x.C0:.2f} ps/mm (kod 7); L' {1e6/(x.C0**2*c0):.2f} nH/mm (esd-path przyjmuje 0,7)")
