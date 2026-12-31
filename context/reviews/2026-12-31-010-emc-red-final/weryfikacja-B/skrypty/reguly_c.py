"""Z26-Z30, Z32-Z43: próby reguł geometrycznych na wytworzonych płytkach."""
from reguly_a import *
import math
def krotko(p,*n,**k):
    w=p.emc(*n,pokaz=False,**k)
    for x in n: v=w.get(x) or {"status":"brak","findings":[],"notes":[]}; print(f"  {p.nazwa} {x}: {v['status']}", "; ".join(v["findings"]+v["notes"])[:230])
def z26():
    for net in ("SPI_CLK","SPI_CLK_3V3","MCLK_1V8","SPI_MOSI","SPI_MOSI_3V3"):
        p=cicha("z26_"+net,4,przelotki=False); p.przelotka("GND",(5,5)); p.sciezka(net,"F.Cu",(20,.4),(60,.4)); p.sciezka(net,"F.Cu",(20,40),(50,40)); p.przelotka(net,(50,40)); p.sciezka(net,"B.Cu",(50,40),(50,70)); p.sciezka("ADC_IN","F.Cu",(20,40.3),(48,40.3))
        krotko(p,"board-edge","return-path","crosstalk")
def z27():
    for net in ("SPI_CLK","SPICLK","DCLK","CLKOUT","CLK_OUT","SPI1_SCK","SCLK1","HSE_IN","MCO","SWCLK","I2S_BCK","TCK","ETH_REFCLK","CK_P"):
        p=cicha("z27_"+net,4); p.sciezka(net,"F.Cu",(5,60),(95,60)); p.sciezka(net,"F.Cu",(95,60),(95,20)); krotko(p,"clock-routing")
    for a,b in (("USB_DP","USB_DM"),("USB_D+","USB_D-"),("USB_P","USB_N"),("USBDP","USBDM"),("U1D+","U1D-"),("ETH_TXP","ETH_TXN"),("ETH_TX_P","ETH_TX_N"),("CANH","CANL"),("CAN_H","CAN_L"),("CAN_P","CAN_N"),("RS485_A","RS485_B"),("Net-(J1-D+)","Net-(J1-D-)"),("USB_D_P","USB_D_N"),("HDMI_D0+","HDMI_D0-")):
        p=cicha("z27p_"+"".join(c for c in a if c.isalnum()),4); p.sciezka(a,"F.Cu",(20,40),(60,40)); p.sciezka(b,"F.Cu",(20,40.4),(50.3,40.4)); krotko(p,"diff-pair-skew")
def z28():
    for net in ("SW","LX","VSW","PHASE","3V3_SW","SW_3V3","BUCK_SW","SW1","PH","Net-(L1-Pad1)","Net-(U1-SW)","SWITCH","VLX"):
        p=cicha("z28_"+"".join(c for c in net if c.isalnum()),4); p.wylewka(net,"F.Cu",prostokat(20,20,40,28)); krotko(p,"switching-copper")
    for net,nn in (("3V3_SW",["3V3_SW"]),("3V3_SW",["SW"]),("VSW",["VSW"])):
        p=cicha("z28n_"+net,4); p.wylewka(net,"F.Cu",prostokat(20,20,40,28)); print("  nets=",nn,end=""); krotko(p,"switching-copper",checks={"switching-copper":{"enabled":True,"settings":{"nets":nn}}})
def z29():
    p=cicha("z29",4); p.wylewka("SW","F.Cu",prostokat(20,20,30,28)); p.sciezka("SW","F.Cu",(20.8,24),(29.2,24),3.33); krotko(p,"switching-copper")
def z30():
    for v,fp in (("10uH","Inductor_SMD:L_4x4"),("10uH Shielded","Inductor_SMD:L_4x4"),("10uH Unshielded","Inductor_SMD:L_4x4"),("10uH","Inductor_SMD:L_Unshielded_4x4"),("10uH","Inductor_SMD:L_Bourns_SRP4020TA")):
        p=cicha("z30_"+"".join(c for c in v+fp[14:] if c.isalnum()),4)
        p.czesc("U3","Package_TO_SOT_SMD:SOT-23-6","BUCK",[("1","GND",20,20,{"nazwa":"GND","typ":"power_in"}),("2","SW",20,21,{"nazwa":"SW","typ":"output"}),("3","+12V",20,22,{"nazwa":"VIN","typ":"power_in"}),("4","FB",21,20,{"nazwa":"FB","typ":"input"})],(20,20))
        p.czesc("L1",fp,v,[("1","SW",25,21),("2","+3V3",28,21)],(26,21)); p.czesc("Y1","Crystal:Crystal_3225","8MHz",[("1","XIN",31,21),("2","GND",32,21)],(31.5,21))
        krotko(p,"converter-loop","inductor-leakage")
def z32():
    p=cicha("z32",4)
    p.sciezka("PCIE_TX_P","F.Cu",(20,40),(60,40)); 
    p.sciezka("PCIE_TX_N","F.Cu",(20,40.4),(30,40.4)); p.przelotka("PCIE_TX_N",(30,40.4)); p.sciezka("PCIE_TX_N","B.Cu",(30,40.4),(50,40.4)); p.przelotka("PCIE_TX_N",(50,40.4)); p.sciezka("PCIE_TX_N","F.Cu",(50,40.4),(60,40.4)); krotko(p,"diff-pair-skew")
def z33():
    p=cicha("z33_odgal",4); p.sciezka("USB_DP","F.Cu",(20,40),(60,40)); p.sciezka("USB_DM","F.Cu",(20,40.4),(60,40.4)); p.sciezka("USB_DP","F.Cu",(40,40),(40,34)); krotko(p,"diff-pair-skew")
    p=cicha("z33_znosi",4); p.sciezka("USB_DP","F.Cu",(20,40),(60,40)); p.sciezka("USB_DM","F.Cu",(20,40.4),(54,40.4)); p.sciezka("USB_DM","F.Cu",(40,40.4),(40,46.4)); krotko(p,"diff-pair-skew")
def z35():
    # masa w dwóch warstwach, jedna przelotka; najdalszy narożnik leży raz na siatce 2 mm, raz poza nią
    for n,odw in (("a",False),("b",True)):
        X,Y=11.9,9.13; v=(0,0); t=(lambda x,y:(50-x,40-y)) if odw else (lambda x,y:(20+x,20+y))
        p=Plyta("z35_"+n,2,wysokosci=[1.51]); 
        for w in ("F.Cu","B.Cu"): p.wylewka("GND",w,[t(*q) for q in ((0,0),(X,0),(X,Y),(0,Y))])
        p.przelotka("GND",t(.35,.35)); krotko(p,"via-stitching")
    print("  prawdziwa odległość:",round(math.hypot(11.9-.35,9.13-.35),2))
def z36():
    for s in (14,18,20,22):
        p=Plyta(f"z36_{s}",4,obrys=prostokat(0,0,5*s,4*s))
        for w in ("In1.Cu","In2.Cu"): p.wylewka("GND",w,prostokat(0.2,.2,5*s-.2,4*s-.2))
        for i in range(5):
            for j in range(4): p.przelotka("GND",(s*(i+.5),s*(j+.5)))
        krotko(p,"via-stitching")
def z37():
    p=cicha("z37",4,przelotki=False)
    for x in range(10,100,18):
        for y in range(8,80,16): p.przelotka("GND",(x,y))
    p.czesc("U1","RF_Module:MOD","MOD",[("1","GND",41,20)],(41,10)); p.yaml="product:\n  radio:\n    - { part: U1, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 0dB }\n"; krotko(p,"via-stitching")
def z38():
    p=Plyta("z38",4); p.wylewka("GND","In1.Cu",prostokat(.2,.2,40,79.8)); p.wylewka("+3V3","In2.Cu",prostokat(60,.2,99.8,79.8)); krotko(p,"cavity-resonance","stackup")
def z39():
    for k in (0,30):
        a=math.radians(k); R=lambda x,y:(60+x*math.cos(a)-y*math.sin(a),60+x*math.sin(a)+y*math.cos(a))
        o=[R(*q) for q in ((-30,-20),(30,-20),(30,20),(-30,20))]; w=[R(*q) for q in ((-29.8,-19.8),(29.8,-19.8),(29.8,19.8),(-29.8,19.8))]
        p=Plyta(f"z39_{k}",4,obrys=o); [p.wylewka("GND",x,w) for x in ("In1.Cu","In2.Cu")]; krotko(p,"cavity-resonance")
def z40():
    c=prostokat(.2,.2,99.8,79.8)
    for n,pl in (("GND_3V3",{"In1.Cu":"GND","In4.Cu":"+3V3"}),("GND_GND",{"In1.Cu":"GND","In4.Cu":"GND"}),("SGSSPS_dolna",{"In1.Cu":"GND","In3.Cu":"GND","In4.Cu":"+3V3"})):
        p=Plyta("z40_"+n,6)
        for w,s in pl.items(): p.wylewka(s,w,c)
        krotko(p,"stackup")
def z41():
    for n,pl in (("26proc",[("In1.Cu","GND",prostokat(.2,.2,26,79.8))]),("24proc",[("In1.Cu","GND",prostokat(.2,.2,24,79.8))]),("dwie13",[("In1.Cu","GND",prostokat(.2,.2,13.3,79.8)),("In1.Cu","+3V3",prostokat(20,.2,33.3,79.8))])):
        p=Plyta("z41_"+n,4); [p.wylewka(s,w,q) for w,s,q in pl]; p.wylewka("GND","In2.Cu",prostokat(.2,.2,99.8,79.8))
        # przelotka F->In2 niemożliwa bez warstwy sygnałowej: przejście F->B, w miejscu bez In1
        p.sciezka("SPI_CLK","F.Cu",(60,40),(80,40)); p.przelotka("SPI_CLK",(80,40)); p.sciezka("SPI_CLK","B.Cu",(80,40),(80,60)); krotko(p,"stackup","return-path")
def z42():
    for d in (.5,.7,2):
        p=cicha(f"z42_{d}",4); p.sciezka("SPI_CLK","F.Cu",(20,d+.1),(60,d+.1)); krotko(p,"board-edge")
def z43():
    for n,y in (("brak",""),("net","    SYSCK: 25MHz\n"),("Y1","    Y1: 25MHz\n")):
        p=cicha("z43_"+n,4); p.czesc("Y1","Crystal:Crystal_3225","25MHz",[("1","SYSCK",20,60),("2","OSCOUTX",22,60)],(21,60)); p.sciezka("SYSCK","F.Cu",(20,60),(95,60)); p.sciezka("SYSCK","F.Cu",(95,60),(95,20))
        if y: p.yaml="product:\n  frequencies:\n"+y
        krotko(p,"clock-routing")
if __name__=="__main__":
    for n in sys.argv[1:] or [k for k in globals() if k[0]=="z" and k[1:].isdigit() and 26<=int(k[1:])<=43]: print("###",n); globals()[n]()
