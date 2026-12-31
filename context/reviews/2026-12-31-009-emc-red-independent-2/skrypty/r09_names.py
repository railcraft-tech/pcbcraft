"""T: what a net name does to the verdict."""
from kibo import *
def clock(net):
    # a clock along the edge, through a lonely via, beside an analog input, over a slot, 130 mm long
    b = Board("r09_" + "".join(c if c.isalnum() else "_" for c in net), 4, 150, 50)
    w, h = 149.7, 49.7
    b.zone("GND", "In1.Cu", poly=[(.3, .3), (w, .3), (w, h), (61, h), (61, 5), (60, 5), (60, h), (.3, h)]); b.zone("+3V3", "In2.Cu")
    b.track(net, [(5, 49.6), (120, 49.6)]); b.via(net, 120, 49.6); b.track(net, [(120, 49.6), (120, 30), (135, 30)], "B.Cu"); b.track("ADC_IN", [(20, 49.25), (110, 49.25)])
    b.via("GND", 140, 10)
    b.save(); o = b.run({"emc": b.spec(emc("clock-routing", "return-path", "crosstalk", "board-edge", "decoupling"))})
    st = {t["subtest"]: t["status"] for t in o["tests"] if t["status"] not in ("skipped",)}
    print(f"{net:18}", st)
for n in ("SPI_CLK", "SPI_CLK_3V3", "MCLK_1V8", "I2S_BCLK_1V8", "SPICLK", "DCLK", "PCLK", "HCLK", "SDCLK", "TXC", "RMII_REF_CLK", "RMII_CLK50", "CLKOUT", "CLK_P", "ETH_MDC", "SPI_MOSI"): clock(n)
def pair(p, n, fp="Connector:RJ45"):
    b = Board("r09p_" + "".join(c if c.isalnum() else "_" for c in p), 4, 80, 40); b.zone("GND", "In1.Cu"); b.zone("GND", "In2.Cu")
    b.track(p, [(5, 20), (60, 20)]); b.track(n, [(5, 20.35), (40, 20.35), (40, 30), (60, 30)])
    b.save(); o = b.run({"emc": b.spec(emc("diff-pair-skew", "pair-impedance"))})
    f = [x["message"][:110] for x in o["findings"]]; t = {t["subtest"]: (t["status"], t.get("notes")) for t in o["tests"] if t["status"] != "skipped"}
    print(f"{p:14}{n:14}", t["diff-pair-skew"], f)
for p, n in (("USB_D_P", "USB_D_N"), ("USB_DP", "USB_DM"), ("USBDP", "USBDM"), ("U1D+", "U1D-"), ("USB_D_+", "USB_D_-"), ("ETH_TXP", "ETH_TXN"), ("ETH_TX_P", "ETH_TX_N"), ("TRD0+", "TRD0-"), ("HDMI_CLKP", "HDMI_CLKN"), ("TX0P", "TX0N"), ("Net-(J1-D+)", "Net-(J1-D-)"), ("Net-(J1-D+-PadA6)", "Net-(J1-D--PadA7)"), ("CANH", "CANL"), ("RS485_A", "RS485_B")): pair(p, n)
