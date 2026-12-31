"""Z07-Z09, Z10, Z11, Z20-Z28: próby reguł geometrycznych na wytworzonych płytkach."""
from plyta import *
import copy, sys
def cicha(nazwa, warstwy=4, plaszczyzny=None, przelotki=True, **k):
    p=Plyta(nazwa,warstwy,**k)
    if plaszczyzny is None: plaszczyzny={4:{"In1.Cu":"GND","In2.Cu":"GND"},2:{"B.Cu":"GND"},6:{}}[warstwy]
    for w,n in plaszczyzny.items(): p.wylewka(n,w,prostokat(.2,.2,99.8,79.8))
    if przelotki:
        for x in range(5,100,10):
            for y in range(5,80,10): p.przelotka("GND",(x,y))
    return p
def r(p,*n,**k): return p.emc(*n,**k)

def z07():
    for nazwa,odc in (("jeden12",[(20,32)]),("trzy4",[(20,24),(24,28),(28,32)]),("trzydziesci4",[(10+4.5*i,14.5+4.5*i) for i in range(20)])):
        p=cicha("z07_"+nazwa)
        for a,b in odc: p.sciezka("SPI_CLK","F.Cu",(a,41),(b,41)); 
        for a,b in odc: p.sciezka("ADC_IN","F.Cu",(a,41.3),(b,41.3))
        r(p,"crosstalk")
    # jedna ciągła, druga w kawałkach 4 mm
    p=cicha("z07_mieszana"); p.sciezka("SPI_CLK","F.Cu",(10,41),(90,41))
    for i in range(20): p.sciezka("ADC_IN","F.Cu",(10+4*i,41.3),(14+4*i,41.3))
    r(p,"crosstalk")
def z08():
    p=cicha("z08",4,{"In1.Cu":"GND","B.Cu":"GND"})
    p.sciezka("SPI_CLK","In2.Cu",(5,42),(95,42)); p.sciezka("ADC_IN","In2.Cu",(5,42.3),(95,42.3)); r(p,"crosstalk")
def z09():
    for g in (0.39,0.41,0.61):
        p=cicha(f"z09_{g}",2,wysokosci=[1.5]); p.sciezka("SPI_CLK","F.Cu",(5,42),(95,42)); p.sciezka("ADC_IN","F.Cu",(5,42+g+.2),(95,42+g+.2)); r(p,"crosstalk")
def uklad(p,dnp=False,val="100nF",jest=True):
    p.czesc("U1","Package_SO:SOIC-8","MCU",[("1","+3V3",10.5,40.5),("3","GND",10.5,42)],(10.5,40.5))
    if jest: p.czesc("C1","Capacitor_SMD:C_0402",val,[("1","+3V3",9.2,40.5),("2","GND",8.2,40.5)],(9,40.5),dnp=dnp)
def z10_11():
    for n,k in (("jest",{}),("dnp",{"dnp":True}),("brak",{"jest":False}),("22pF",{"val":"22pF"}),("1pF",{"val":"1pF"}),("100uF",{"val":"100uF"})):
        p=cicha("z10_"+n); uklad(p,**k); r(p,"decoupling")
    p=cicha("z11_daleko"); uklad(p,val="100uF"); p.czesc("C2","Capacitor_SMD:C_0402","100nF",[("1","+3V3",80,60),("2","GND",81,60)],(80,60)); r(p,"decoupling")
    for n,dnp,jest in (("jest",False,True),("dnp",True,True),("brak",False,False)):
        p=cicha("z10_tvs_"+n)
        p.czesc("J1","Connector_USB:USB_C_Receptacle","USB",[("1","USB_DP",3,40),("2","GND",3,42)],(3,41))
        p.czesc("U1","Package_SO:SOIC-8","MCU",[("1","USB_DP",30,40),("2","GND",30,42)],(30,41))
        p.sciezka("USB_DP","F.Cu",(3,40),(30,40))
        if jest:
            p.czesc("D1","Diode_SMD:D_SOD-323","ESD9B5V",[("1","USB_DP",6,40),("2","GND",6,41.5)],(6,40.5),dnp=dnp,symbol="Device:D_TVS"); p.przelotka("GND",(6,42.1)); p.sciezka("GND","F.Cu",(6,41.5),(6,42.1),.4)
        p.yaml="product:\n  ports:\n    J1: { cable: 1.5m }\n"
        r(p,"io-filtering","esd-path","port-protection")
def z20_21():
    def zegar(nazwa,warstwy,net,warstwa,wyl,odc=((20,40),(80,40)),**k):
        p=Plyta(nazwa,warstwy,**k)
        for w,n,pk in wyl: p.wylewka(n,w,pk)
        p.przelotka("GND",(5,5)); p.sciezka(net,warstwa,*odc); r(p,"clock-routing",*(["ground-plane"] if warstwy==2 else []))
    cala=prostokat(.2,.2,99.8,79.8); lewa=prostokat(.2,.2,49,79.8); prawa=prostokat(51,.2,99.8,79.8)
    szcz=[(.2,.2),(99.8,.2),(99.8,79.8),(.2,79.8),(.2,41),(72.5,41),(72.5,39),(.2,39)]
    zegar("z20_2w_przeciecie",2,"SPI_CLK","F.Cu",[("B.Cu","GND",lewa),("B.Cu","GND",prawa)])
    zegar("z20_2w_szczelina",2,"SPI_CLK","F.Cu",[("B.Cu","GND",szcz)])
    zegar("z20_2w_bez_masy",2,"SPI_CLK","F.Cu",[])
    zegar("z20_4w_przeciecie",4,"SPI_CLK","F.Cu",[("In1.Cu","GND",lewa),("In1.Cu","GND",prawa),("In2.Cu","GND",cala)])
    zegar("z21_4w_mosi",4,"SPI_MOSI","F.Cu",[("In1.Cu","GND",lewa),("In1.Cu","GND",prawa),("In2.Cu","GND",cala)])
    zegar("z21_4w_wewn",4,"SPI_CLK","In2.Cu",[("In1.Cu","GND",lewa),("In1.Cu","GND",prawa),("B.Cu","GND",lewa),("B.Cu","GND",prawa)])
    # 40% na zewnątrz, w poprzek szczeliny
    p=Plyta("z21_4w_40proc",4); p.wylewka("GND","In1.Cu",lewa); p.wylewka("GND","In1.Cu",prawa); p.wylewka("GND","B.Cu",cala)
    p.sciezka("SPI_CLK","F.Cu",(38,40),(62,40)); p.przelotka("SPI_CLK",(62,40)); p.sciezka("SPI_CLK","In2.Cu",(62,40),(98,40)); r(p,"clock-routing")
def z22():
    for n,pk in ((2,[(0.2,49),(51,99.8)]),(3,[(0.2,30),(32,60),(62,99.8)]),(4,[(0.2,25),(26,50),(51,75),(76,99.8)])):
        p=Plyta(f"z22_{n}",2)
        for a,b in pk: p.wylewka("GND","B.Cu",prostokat(a,.2,b,79.8))
        r(p,"ground-plane")
def z23_25():
    def przejscie(nazwa,warstwy,plaszcz,na,net="SPI_CLK",**dod):
        p=cicha(nazwa,warstwy,{},False,**({"wysokosci":dod["wys"]} if "wys" in dod else {}))
        for w,n in plaszcz.items():
            # otwór w płaszczyźnie wokół (52,40) gdy ma nie dotykać
            if dod.get("dziura"): p.wylewka(n,w,[(.2,.2),(99.8,.2),(99.8,79.8),(.2,79.8),(.2,40.001),(51,40.001),(51,42),(56,42),(56,38),(51,38),(51,39.999),(.2,39.999)])
            else: p.wylewka(n,w,prostokat(.2,.2,99.8,79.8))
        p.sciezka(net,"F.Cu",(20,40),(50,40)); p.przelotka(net,(50,40)); p.sciezka(net,na,(50,40),(50,70))
        for v in dod.get("masy",[]): p.przelotka(*v)
        if dod.get("kond"): x=dod["kond"]; p.czesc("C1","Capacitor_SMD:C_0402","100nF",[("1","+3V3",x,40.8),("2","GND",x+.9,40.8)],(x,40.8))
        r(p,"return-path")
    pl={"In1.Cu":"GND","In2.Cu":"GND"}
    przejscie("z23_brak",4,pl,"B.Cu"); przejscie("z23_jest",4,pl,"B.Cu",masy=[("GND",(50.9,40))])
    przejscie("z23_niedotyka",4,pl,"B.Cu",masy=[("GND",(51.9,40))],dziura=True,wys=[.2,1.0,.2])
    przejscie("z23_niedotyka_08",4,pl,"B.Cu",masy=[("GND",(50.8,40))],dziura=True)
    przejscie("z23_AGND",4,pl,"B.Cu",masy=[("AGND",(50.8,40))])
    pz={"In1.Cu":"GND","In2.Cu":"+3V3"}
    przejscie("z24_sama_przelotka",4,pz,"B.Cu",masy=[("GND",(50.9,40))])
    przejscie("z24_kond",4,pz,"B.Cu",masy=[("GND",(51.56,40))],kond=50.3)
    p6={"In1.Cu":"GND","In3.Cu":"GND","In4.Cu":"+3V3"}
    przejscie("z25",6,p6,"In2.Cu",wys=[.1,.55,.11,.55,.1])
    p6b={"In1.Cu":"GND","In3.Cu":"GND"}
if __name__=="__main__":
    for n in sys.argv[1:] or ("z07","z08","z09","z10_11","z20_21","z22","z23_25"): print("###",n); globals()[n]()
