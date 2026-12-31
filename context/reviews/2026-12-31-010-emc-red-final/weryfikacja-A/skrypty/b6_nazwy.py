"""Z26-Z30, Z32-Z34, Z37, N01."""
from plytka import Board, run, show
from b1_lib import base, t, S4
FULL = [(0, 0), (100, 0), (100, 80), (0, 80)]
def cl(name, d):
    print("-- " + name, {k: v for k, v in d.items()})
print("== Z26 sygnał z napięciem w nazwie")
for net in ("SPI_CLK", "SPI_CLK_3V3", "MCLK_1V8", "I2C_SCL_3V3"):
    b = Board(100, 80, 4, stack=S4); b.zone("GND", "In1.Cu").zone("+3V3", "In2.Cu").via("GND", 90, 70)
    b.track(net, "F.Cu", 20, 0.4, 80, 0.4)
    b.track(net, "F.Cu", 30, 40, 50, 40).via(net, 50, 40).track(net, "B.Cu", 50, 40, 30, 41).track("ADC_IN", "F.Cu", 30, 40.35, 50, 40.35)
    r = run(b, "z26"); cl(net, {k: r[k][0] for k in ("board-edge", "return-path", "crosstalk", "clock-routing")})
for net in ("I2C_SDA_3V3", "UART_TX_1V8", "SPI_CLK"):
    b = base(); b.part("U1", "Package_SO:SOIC-8", "MCU", 60, 50, [(1, net, 0, 0, "PA0", "bidirectional"), (2, "GND", 1, 0, "GND", "power_in"), (3, "+3V3", 0, 1, "VDD", "power_in")]).two("C1", "100nF", "+3V3", "GND", 58, 51)
    r = run(b, "z26b"); cl("decoupling, układ zna piny, " + net, {"decoupling": r["decoupling"]})
print("== Z27 nazwy zegarów i par")
for net in ("SCLK", "SPICLK", "DCLK", "CLKOUT", "CLK_OUT", "PCLK", "LCD_PCLK", "SWCLK", "HSE_IN", "CLKIN", "SPI1_SCK", "TCK", "RMII_REF_CLK", "MDC", "Net-(U1-XTAL1)", "/XI", "OSC32_IN"):
    b = base(); b.track(net, "F.Cu", 5, 20, 95, 20).track(net, "F.Cu", 5, 25, 95, 25)
    r = run(b, "z27"); print("   zegar?", net, r["clock-routing"][0])
for p, n in (("USB_DP", "USB_DM"), ("USB_D+", "USB_D-"), ("USBDP", "USBDM"), ("USB_P", "USB_N"), ("U1D+", "U1D-"), ("D+", "D-"), ("/USB/D+", "/USB/D-"), ("ETH_TXP", "ETH_TXN"), ("ETH_TX_P", "ETH_TX_N"), ("CANH", "CANL"), ("CAN_H", "CAN_L"), ("RS485_A", "RS485_B"), ("Net-(J1-D+)", "Net-(J1-D-)"), ("HDMI_TX0P", "HDMI_TX0N"), ("USB_DP1", "USB_DM1"), ("USB1_DP", "USB1_DN"), ("TD+", "TD-"), ("USB_DP_R", "USB_DM_R")):
    b = base(); b.track(p, "F.Cu", 10, 20, 50, 20).track(n, "F.Cu", 10, 20.4, 40.4, 20.4)
    r = run(b, "z27p"); print("   para?", p, n, r["diff-pair-skew"][0], r["diff-pair-skew"][1], "| przesłuch:", r["crosstalk"][0])
print("== Z28 węzeł przełączający, 20 x 10 mm")
for net in ("SW", "LX", "PH", "SW_NODE", "BUCK_SW", "VSW", "PHASE", "PHASE_A", "3V3_SW", "SW_3V3", "Net-(L1-Pad1)", "Net-(U1-SW)", "SW1", "SWITCH"):
    b = base(); b.rect(net, "F.Cu", 20, 20, 40, 30)
    r = run(b, "z28"); r2 = run(b, "z28n", checks={"switching-copper": {"settings": {"nets": ["SW", "PH", "LX", "VSW", "PHASE", "3V3_SW", "SW_3V3", "L1"]}}})
    print("  ", net, r["switching-copper"][0], r["switching-copper"][1], "| z `nets`:", r2["switching-copper"][0])
print("== Z29 ścieżka w strefie")
b = base(); b.rect("SW", "F.Cu", 20, 20, 30, 28); r = run(b, "z29"); print("   strefa 80 mm²:", r["switching-copper"][:2])
b.track("SW", "F.Cu", 21, 22, 29, 22, w=2).track("SW", "F.Cu", 22, 25, 28, 25, w=2); r = run(b, "z29"); print("   + 28 mm² ścieżek w środku:", r["switching-copper"][:2])
print("== Z30 dławik 'Shielded'")
for val, cap in (("10uH", False), ("10uH Shielded", False), ("10uH Unshielded", False), ("10uH", True)):
    b = base()
    b.part("U1", "Package_SO:SOIC-8", "TPS54331", 40, 40, [(1, "+12V", 0, 0, "VIN", "power_in"), (2, "GND", 0, 1, "GND", "power_in"), (3, "Net-(U1-SW)", 3, 0, "SW", "power_out"), (4, "FB", 3, 1, "VSENSE", "input")])
    b.part("L1", "Inductor_SMD:L_10x10", val, 50, 40, [(1, "Net-(U1-SW)", -4, 0), (2, "+5V", 4, 0)]).two("C2", "22uF", "+5V", "GND", 56, 42)
    b.two("Y1", "16MHz", "XIN", "XOUT", 50, 46, fp="Crystal:Crystal_SMD_3225")
    if cap: b.two("C1", "10uF", "+12V", "GND", 39, 40.5, fp="Capacitor_SMD:C_0805")
    r = run(b, "z30"); print("  ", val, "C1" if cap else "bez C wejściowego", "| converter-loop", r["converter-loop"], "| inductor-leakage", r["inductor-leakage"][:2])
print("== Z32, Z33, Z34 skew")
def sk(name, f, p="PCIE_TX_P", n="PCIE_TX_N", layers=4):
    b = base(layers, stack=S4 if layers == 4 else None); f(b, p, n); r = run(b, "z32"); print("  ", name, r["diff-pair-skew"][:2])
sk("P: F, N: F-B-F, te same długości", lambda b, p, n: b.track(p, "F.Cu", 10, 20, 50, 20).track(n, "F.Cu", 10, 20.4, 20, 20.4).via(n, 20, 20.4).track(n, "B.Cu", 20, 20.4, 40, 20.4).via(n, 40, 20.4).track(n, "F.Cu", 40, 20.4, 50, 20.4))
sk("USB, odgałęzienie 6 mm do punktu pomiarowego", lambda b, p, n: b.track(p, "F.Cu", 10, 20, 50, 20).track(n, "F.Cu", 10, 20.4, 50, 20.4).track(n, "F.Cu", 30, 20.4, 30, 26.4), "USB_DP", "USB_DM")
sk("USB, prawdziwa różnica 6 mm ukryta odgałęzieniem drugiej linii", lambda b, p, n: b.track(p, "F.Cu", 10, 20, 56, 20).track(n, "F.Cu", 10, 20.4, 50, 20.4).track(n, "F.Cu", 30, 20.4, 30, 26.4), "USB_DP", "USB_DM")
sk("HDMI różnica 1 mm", lambda b, p, n: b.track(p, "F.Cu", 10, 20, 51, 20).track(n, "F.Cu", 10, 20.4, 50, 20.4), "HDMI_CLK_P", "HDMI_CLK_N")
print("== Z37")
b = Board(100, 80, 2, stack=[(1.5, 4.4)]); b.zone("GND", "F.Cu").zone("GND", "B.Cu").grid("GND", 10)
b.part("U1", "RF_Module:ESP32", "ESP32", 50, 40, [(1, "GND", 0, 0)])
print("   siatka 10 mm, radio 2,4 GHz:", run(b, "z37", product="product:\n  radio:\n    - {part: U1, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 0dB}\n")["via-stitching"])
print("== N01 przelotka dokładnie w środku pola zacisku liczona dwa razy")
for dx in (0.0, 0.01, 0.1):
    b = base(2, stack=[(1.6, 4.4)])
    b.part("J1", "Connector_USB:USB_C", "USB", 10, 45, [("A6", "USB_DP", 0, 0), ("A7", "X", .5, 0), ("A1", "GND", 1, 0)])
    b.part("D1", "Package_TO_SOT_SMD:SOT-23-6", "USBLC6-2SC6", 17, 41, [(1, "USB_DP", 0, 0), (2, "GND", 1, 0)]).via("GND", 18 + dx, 41)
    r = run(b, "n01", checks={"esd-path": {"settings": {"groundMm": 0.1}}}); print("   przesunięcie", dx, r["esd-path"][1])
