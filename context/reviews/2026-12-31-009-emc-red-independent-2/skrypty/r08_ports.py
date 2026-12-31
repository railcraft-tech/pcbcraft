"""T: what port-protection takes for a protection."""
from kibo import *
def two(b, ref, a, c, x, y, fp, val, dnp=False): b.part(ref, x, y, [("1", a, -.5, 0, .5, .5), ("2", c, .5, 0, .5, .5)], fp, val, dnp=dnp)
def case(name, title, build, ports="J1: { cable: 2m }", pins=None):
    print("###", title)
    b = Board(name, 2, 60, 40); b.zone("GND", "B.Cu")
    b.part("J1", 8, 10, pins or [("1", "SENSE_EXT", 0, 0, 1.7, 1.7, 1.0), ("2", "GND", 0, 2.54, 1.7, 1.7, 1.0)], "Connector_PinHeader_2.54mm:PinHeader_1x02", "Conn")
    build(b)
    b.part("U1", 30, 20, [("1", "+3V3", -2, 0, .6, 1), ("2", "GND", 2, 0, .6, 1), ("3", "SENSE", 0, 2, .6, 1)], "Package_SO:SOIC-8", "MCU")
    b.product = f"product:\n  ports:\n    {ports}\n"
    b.save(sch=True); b.run({"emc": b.spec(emc("port-protection", "io-filtering"))}); b.human(["port-protection", "io-filtering"]); return b
F = "Resistor_SMD:R_0603"; C = "Capacitor_SMD:C_0603"; L = "Inductor_SMD:L_0603"
case("r08a", "a ferrite bead alone, FB1 = 600R@100MHz", lambda b: two(b, "FB1", "SENSE_EXT", "SENSE", 14, 10, L, "600R@100MHz"))
case("r08b", "the place of a bead with a bridge: FB1 = 0R", lambda b: two(b, "FB1", "SENSE_EXT", "SENSE", 14, 10, L, "0R"))
case("r08c", "a bead with 0 ohm written as a resistor: R1 = 0R", lambda b: two(b, "R1", "SENSE_EXT", "SENSE", 14, 10, F, "0R"))
case("r08d", "R1 = 'NTC' (cannot be read) and C1 = 10pF", lambda b: (two(b, "R1", "SENSE_EXT", "SENSE", 14, 10, F, "NTC"), two(b, "C1", "SENSE", "GND", 18, 12, C, "10pF")))
case("r08e", "R1 = 100R and C1 = '10p?' (cannot be read)", lambda b: (two(b, "R1", "SENSE_EXT", "SENSE", 14, 10, F, "100R"), two(b, "C1", "SENSE", "GND", 18, 12, C, "TBD")))
case("r08f", "R1 = 100R and C1 = 10pF", lambda b: (two(b, "R1", "SENSE_EXT", "SENSE", 14, 10, F, "100R"), two(b, "C1", "SENSE", "GND", 18, 12, C, "10pF")))
sh = [("1", "SENSE_EXT", 0, 0, 1.7, 1.7, 1.0), ("2", "GND", 0, 2.54, 1.7, 1.7, 1.0), ("SH", "SHIELD", 0, 5.08, 1.7, 1.7, 1.0)]
esd = lambda b: b.part("D1", 12, 12, [("1", "SENSE_EXT", 0, 0, .5, .5), ("2", "GND", 1, 0, .5, .5)], "Diode_SMD:D_SOD-323_TVS", "PESD5V0", symbol="D")
def shield(b, *parts):
    esd(b); two(b, "R9", "SENSE_EXT", "SENSE", 14, 15, F, "100R")
    for p in parts: two(b, *p)
S = "J1: { cable: 2m, shielded: true }"
case("r08g", "shield to ground only through 1 MOhm, its capacitor not fitted", lambda b: shield(b, ("R2", "SHIELD", "GND", 10, 20, F, "1M"), ("C2", "SHIELD", "GND", 12, 22, C, "10nF", True)), S, sh)
case("r08h", "shield to ground only through a capacitor that is not fitted", lambda b: shield(b, ("C2", "SHIELD", "GND", 12, 22, C, "10nF", True)), S, sh)
