"""Z64: esd-path na płytkach 1,6 mm z jedną/dwiema przelotkami przy zacisku, różne odległości przelotki od pola."""
from plytka import Board, run
from b1_lib import base, S4
for layers, stack, name in ((2, [(1.6, 4.4)], "dielektryk 1,60"), (2, [(1.51, 4.4)], "płytka 1,6 (dielektryk 1,51)"), (2, None, "bez stackupu"), (4, S4, "4 warstwy")):
    for d in (0.0, 0.45, 0.6, 0.8, 1.2):
        for nv in (1, 2):
            b = base(layers, stack=stack)
            b.part("J1", "Connector_USB:USB_C", "USB", 10, 45, [("A6", "USB_DP", 0, 0), ("A7", "X", 0.5, 0), ("A1", "GND", 1, 0)])
            b.part("D1", "Package_TO_SOT_SMD:SOT-23-6", "USBLC6-2SC6", 17, 41, [(1, "USB_DP", 0, 0), (2, "GND", 1, 0)])
            for i in range(nv):
                y = 41 + d if i == 0 else 41 - d - (0.01 if d == 0 else 0)
                x = 18 if d else 18 + 0.25 * i
                b.via("GND", x, y)
                if d: b.track("GND", "F.Cu", 18, 41, 18, y, w=0.3)
            r = run(b, "z64")["esd-path"]
            print(f"{name}; środek przelotki {d} mm od środka pola; przelotek {nv}: {r[0]} {r[1]}")
