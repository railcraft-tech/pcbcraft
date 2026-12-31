from plytka import Board, run, show
S4 = [(0.2, 4.4), (1.1, 4.4), (0.2, 4.4)]
def base(layers=2, planes=None, **kw):
    b = Board(100, 80, layers, **kw)
    b.zone("GND", "B.Cu" if layers == 2 else "In1.Cu").grid("GND", 10)
    if layers > 2: b.zone("GND", "B.Cu")
    return b
def t(name, b, *subs, **kw):
    print("--", name); r = run(b, name, **kw)
    if r: show(r, *subs)
    return r
