"""T: parts that nobody fits count as filter, capacitor, and clamp."""
from kibo import *
def cap(ref, n1, x, y, value="100nF", dnp=False): return (ref, x, y, [("1", n1, -0.5, 0, 0.5, 0.5), ("2", "GND", 0.5, 0, 0.5, 0.5)], "Capacitor_SMD:C_0402_1005Metric", value, dnp)
def case(name, dnp, sch=True):
    b = Board(name, 2, 60, 40); b.zone("GND", "B.Cu")
    usb = [("A4", "VBUS", -2.4, 0, .3, 1), ("A6", "USB_DP", -.5, 0, .3, 1), ("A7", "USB_DM", .5, 0, .3, 1), ("B12", "GND", 3.2, 0, .3, 1), ("A5", "CC1", -1.25, 0, .3, 1), ("A1", "GND", -3.2, 0, .3, 1), ("A8", "SBU1", 1.25, 0, .3, 1)]
    b.part("J1", 10, 5, usb, "Connector_USB:USB_C_Receptacle", "USB-C")
    b.part("D1", 10, 10, [("1", "USB_DP", -.95, .5, .6, .5), ("2", "GND", 0, .5, .6, .5), ("3", "USB_DM", .95, .5, .6, .5)], "Package_TO_SOT_SMD:SOT-143_TVS", "TPD2E001", dnp=dnp, symbol="D")
    b.via("GND", 10, 11.2); b.track("GND", [(10, 10.5), (10, 11.2)], width=.4)
    b.part("U1", 30, 20, [("1", "+3V3", -2, 0, .6, 1), ("2", "GND", 2, 0, .6, 1), ("3", "USB_DP", 0, 2, .6, 1), ("4", "USB_DM", 1, 2, .6, 1)], "Package_SO:SOIC-8", "MCU", types={"1": "power_in", "2": "power_in"})
    ref, x, y, pads, fp, val, _ = cap("C1", "+3V3", 28, 21.5); b.part(ref, x, y, pads, fp, val, dnp=dnp)
    b.via("GND", 29.3, 21.5); b.via("GND", 32, 21.5)
    b.product = "product:\n  ports:\n    J1: { cable: 2m }\n"
    b.save(sch=sch); b.run({"emc": b.spec(emc("decoupling", "io-filtering", "esd-path", "port-protection"))}); b.human(["decoupling", "io-filtering", "esd-path", "port-protection"]); return b
print("### clamp D1 and capacitor C1 fitted"); case("r07a", False)
print("### the same, D1 and C1 not fitted (DNP in schematic and board)"); case("r07b", True)
