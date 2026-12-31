"""Z07-Z11, Z17-Z19, Z26-Z30: próby na płytkach z generatora (EMCValidator, ustawienia domyślne)."""
from plytka import Board, run, show

def base(layers=2, **kw):
    b = Board(100, 80, layers, **kw)
    b.zone("GND", "B.Cu" if layers == 2 else "In1.Cu").grid("GND", 10)
    if layers > 2:
        b.zone("GND", "B.Cu")
    return b

def t(name, b, *subs, **kw):
    print("--", name); show(run(b, name, **kw), *subs)

S4 = [(0.2, 4.4), (1.1, 4.4), (0.2, 4.4)]
print("== Z07 podział ścieżki")
for name, cuts in (("1 x 12 mm", 1), ("3 x 4 mm", 3)):
    b = base(4, stack=S4)
    for i in range(cuts):
        L = 12 / cuts
        b.track("SPI_CLK", "F.Cu", 20 + i * L, 20, 20 + (i + 1) * L, 20)
        b.track("ADC_IN", "F.Cu", 20 + i * L, 20.35, 20 + (i + 1) * L, 20.35)
    t(name, b, "crosstalk")
b = base(4, stack=S4)
for i in range(20):
    b.track("SPI_CLK", "F.Cu", 5 + i * 4.5, 20, 5 + (i + 1) * 4.5, 20)
    b.track("ADC_IN", "F.Cu", 5 + i * 4.5, 20.35, 5 + (i + 1) * 4.5, 20.35)
t("90 mm po 4,5 mm", b, "crosstalk")
b = base(4, stack=S4)
b.track("SPI_CLK", "F.Cu", 5, 20, 95, 20)
for i in range(20):
    b.track("ADC_IN", "F.Cu", 5 + i * 4.5, 20.35, 5 + (i + 1) * 4.5, 20.35)
t("90 mm, tylko jedna sieć w kawałkach", b, "crosstalk")
print("== Z08 warstwa wewnętrzna")
b = base(4, stack=S4)
b.track("SPI_CLK", "In2.Cu", 5, 20, 95, 20).track("ADC_IN", "In2.Cu", 5, 20.3, 95, 20.3)
t("In2.Cu 90 mm, odstęp 0,10", b, "crosstalk")
print("== Z09 próg na dwóch warstwach")
for gap in (0.39, 0.41):
    b = base(2, stack=[(1.5, 4.4)])
    b.track("SPI_CLK", "F.Cu", 5, 20, 95, 20).track("ADC_IN", "F.Cu", 5, 20 + 0.2 + gap, 95, 20 + 0.2 + gap)
    t(f"odstęp {gap}", b, "crosstalk")
print("== Z10 DNP")
def ic(b, dnp=False, val="100nF", missing=False):
    if not missing: b.two("C1", val, "+3V3", "GND", 58, 50, dnp=dnp)
    return b.part("U1", "Package_SO:SOIC-8", "MCU", 60, 50, [(1, "+3V3", 0, 0), (2, "GND", 1, 0)])
t("C1 zamontowany", ic(base()), "decoupling")
t("C1 DNP", ic(base(), dnp=True), "decoupling")
t("C1 brak", ic(base(), missing=True), "decoupling")
def usb(b, dnp=False, missing=False):
    b.part("J1", "Connector_USB:USB_C_Receptacle", "USB", 10, 40, [("A6", "USB_DP", 0, 0), ("A7", "USB_DM", 0.5, 0), ("A1", "GND", 1, 0), ("B12", "GND", -1, 0)])
    if not missing:
        b.part("D1", "Package_TO_SOT_SMD:SOT-23-6", "USBLC6-2SC6", 15, 40, [(1, "USB_DP", 0, 0), (3, "USB_DM", 1, 0), (2, "GND", 0.5, 1)], dnp=dnp)
        b.via("GND", 15.5, 41.6).track("GND", "F.Cu", 15.5, 41, 15.5, 41.6)
    b.track("USB_DP", "F.Cu", 10, 40, 15, 40)
    return b.part("U1", "Package_SO:SOIC-8", "MCU", 60, 50, [(1, "USB_DP", 0, 0), (2, "USB_DM", 1, 0), (3, "GND", 2, 0)])
P = "product:\n  ports:\n    J1: {cable: 1.5m}\n"
for name, kw in (("TVS zamontowany", {}), ("TVS DNP", {"dnp": True}), ("TVS brak", {"missing": True})):
    t(name, usb(base(), **kw), "io-filtering", "esd-path", "port-protection", product=P)
print("== Z11 wartość kondensatora")
t("22 pF", ic(base(), val="22pF"), "decoupling")
b = ic(base(), val="100uF"); b.two("C2", "100nF", "+3V3", "GND", 10, 10)
t("100 µF przy pinie, 100 nF 63 mm dalej", b, "decoupling")
t("100 µF sam", ic(base(), val="100uF"), "decoupling")
print("== Z17 FB1 = 0R")
for ref, val in (("FB1", "0R"), ("R1", "0R"), ("FB1", "600R@100MHz")):
    b = base()
    b.part("J1", "Connector_USB:USB_C_Receptacle", "USB", 10, 40, [("A6", "LINE_IN", 0, 0), ("A1", "GND", 1, 0), ("B12", "GND", -1, 0)])
    b.two(ref, val, "LINE_IN", "LINE", 15, 40, fp="Inductor_SMD:L_0402" if ref[0] == "F" else None)
    b.part("U1", "Package_SO:SOIC-8", "MCU", 60, 50, [(1, "LINE", 0, 0), (3, "GND", 2, 0)])
    t(f"{ref}={val}", b, "io-filtering", "port-protection", product=P)
print("== Z18 ekran")
Ps = "product:\n  ports:\n    J1: {cable: 1.5m, shielded: true}\n"
for name, add in (("SHIELD bez niczego", None), ("1 MΩ", ("R1", "1M", {})), ("4,7 nF DNP", ("C1", "4.7nF", {"dnp": True})), ("1 MΩ DNP", ("R1", "1M", {"dnp": True}))):
    b = base()
    b.part("J1", "Connector_USB:USB_C_Receptacle", "USB", 10, 40, [("S1", "SHIELD", 0, 0), ("A1", "GND", 1, 0), ("B12", "GND", -1, 0)])
    if add: b.two(add[0], add[1], "SHIELD", "GND", 15, 40, **add[2])
    t(name, b, "port-protection", product=Ps)
print("== Z19 bez product.ports")
t("bez product.ports", usb(base(), missing=True), "port-protection")
