"""Z17, Z24, Z46, N01, N02 na małych płytkach. PCBCRAFT i ROBOCZY jak w weryfikacja-B/skrypty/plyta.py."""
import sys,pathlib; sys.path.insert(0,str(pathlib.Path(__file__).resolve().parents[2]/"weryfikacja-B/skrypty"))
from plyta import Plyta,prostokat,wyniki
def pokaz(p,*n): p.emc(*n)
def zmiana(nazwa,pl,masy=(),kond=False,wer=4,wyl=()):
    p=Plyta(nazwa,wer)
    for w,n in pl.items(): p.wylewka(n,w,prostokat(.2,.2,99.8,79.8))
    for w,n,q in wyl: p.wylewka(n,w,q)
    p.sciezka("SPI_CLK","F.Cu",(20,40),(50,40)); p.przelotka("SPI_CLK",(50,40)); p.sciezka("SPI_CLK","B.Cu",(50,40),(50,70))
    p.czesc("U1","x:SOIC","MCU",[("1","SPI_CLK",20,40),("2","GND",20,43),("3","+3V3",20,37)],(20,40))
    p.czesc("U2","x:SOIC","MEM",[("1","SPI_CLK",50,70),("2","GND",53,70),("3","+3V3",47,70)],(50,70))
    for n,at in masy: p.przelotka(n,at)
    if kond: p.czesc("C1","Capacitor_SMD:C_0402","100nF",[("1","+3V3",50.0,40.9),("2","GND",51.0,40.9)],(50.5,40.9))
    pokaz(p,"return-path","stackup"); print()
P={"In1.Cu":"GND","In2.Cu":"+3V3"}
print("### Z24"); zmiana("z24_nic",P); zmiana("z24_przelotka",P,[("GND",(50.9,40))]); zmiana("z24_kond",P,[("GND",(51.7,40.9)),("+3V3",(49.3,40.9))],True)
print("### N02 (sumowanie wylewek)")
zmiana("n02_gnd13",{"In2.Cu":"GND"},wyl=[("In1.Cu","GND",prostokat(.2,.2,13.2,79.8))])
zmiana("n02_gnd13_3v3_13",{"In2.Cu":"GND"},wyl=[("In1.Cu","GND",prostokat(.2,.2,13.2,79.8)),("In1.Cu","+3V3",prostokat(86.8,.2,99.8,79.8))])
def przej(nazwa,wyl,na="In2.Cu"):
    p=Plyta(nazwa,4)
    for w,n,q in wyl: p.wylewka(n,w,q)
    p.sciezka("SPI_CLK","F.Cu",(20,40),(50,40)); p.przelotka("SPI_CLK",(50,40)); p.sciezka("SPI_CLK",na,(50,40),(50,70))
    pokaz(p,"return-path","stackup"); print()
G=("B.Cu","GND",prostokat(.2,.2,99.8,79.8)); g=("In1.Cu","GND",prostokat(.2,.2,13.2,79.8)); v=("In1.Cu","+3V3",prostokat(86.8,.2,99.8,79.8))
przej("n02b_sama_gnd",[G,g]); przej("n02b_gnd_3v3",[G,g,v])
przej("n02b_piec_szyn",[G]+[("In1.Cu",n,prostokat(.2,1+15*i,60,7.5+15*i)) for i,n in enumerate(("+5V","+3V3","+1V8","+1V2","+12V"))])
print("### N01")
for dx in (0,0.1):
    p=Plyta(f"n01_{dx}",2); p.wylewka("GND","B.Cu",prostokat(.2,.2,99.8,79.8))
    p.czesc("J1","Connector_USB:USB_C","USB",[("1","USB_DP",3,40),("2","GND",3,43)],(3,41))
    p.czesc("D1","Package_TO_SOT_SMD:SOT-23","ESD5V0",[("1","USB_DP",7,40),("2","GND",7,42)],(7,41))
    p.czesc("U1","x:SOIC","MCU",[("1","USB_DP",30,40),("2","GND",30,43)],(30,41))
    p.sciezka("USB_DP","F.Cu",(3,40),(7,40)); p.sciezka("USB_DP","F.Cu",(7,40),(30,40)); p.przelotka("GND",(7+dx,42))
    pokaz(p,"esd-path")
print("### Z17: 0R zamiast koralika")
for r,f in (("FB1","0R"),("R1","0R"),("FB1","600R@100MHz")):
    p=Plyta(f"z17_{r}_{f[:3]}",2); p.wylewka("GND","B.Cu",prostokat(.2,.2,99.8,79.8))
    p.czesc("J1","Connector_JST:JST_XH","IN",[("1","SENS",3,40),("2","GND",3,43)],(3,41))
    p.czesc(r,("Inductor_SMD:L_0603" if r[0]=="F" else "Resistor_SMD:R_0603"),f,[("1","SENS",8,40),("2","SENS_F",9.6,40)],(8.8,40))
    p.czesc("U1","x:SOIC","MCU",[("1","SENS_F",30,40),("2","GND",30,43)],(30,41)); pokaz(p,"io-filtering","port-protection")
print("### N02 pięć szyn po 6,5 %")
for sz in (7.5,8.6):
    p=Plyta(f"n02c_{sz}",4); p.wylewka("GND","B.Cu",prostokat(.2,.2,99.8,79.8))
    for i,n in enumerate(("+5V","+3V3","+1V8","+1V2","+12V")): p.wylewka(n,"In1.Cu",prostokat(.2,1+15*i,60,sz+15*i))
    p.sciezka("SPI_CLK","F.Cu",(20,10),(80,10)); p.przelotka("SPI_CLK",(80,10)); p.sciezka("SPI_CLK","In2.Cu",(80,10),(80,70)); print("  pokrycie", round(5*59.8*(sz-1)/8000*100,1),"%"); pokaz(p,"return-path","stackup")
print("### Z46: ta sama szyna, inny kondensator i dioda")
D=lambda v,a:{"kind":"diode","nets":["VIN24","VOUT"],"forward":v,"at":a}
import concurrent.futures as cf
def bieg(a):
    c,(v,i),n,ev=a
    p=Plyta(f"z46_{c}_{v}_{n}_{ev}",2); p.wylewka("GND","B.Cu",prostokat(.2,.2,99.8,79.8)); p.przelotka("GND",(5,5))
    p.czesc("J1","Connector_JST:JST_XH","IN",[("1","VIN24",3,40),("2","GND",3,42)],(3,41))
    parts={"D1":D(v,i),"C1":{"kind":"capacitor","nets":["VOUT","GND"],"value":c,"esr":"10mΩ","esl":"1nH"},"load":{"kind":"current","nets":["VOUT","GND"],"value":"5mA"}}
    r=wyniki(p.test("PortImmunity",port={"pin":"J1.1","return":"J1.2","supply":"24V"},parts=parts,events={"e":{"kind":"burst","level":"500V","pulses":n,"every":ev}},expect={"wyj":{"signal":"VOUT","max":"36V"}}))
    return a,[(k,w["status"],w["findings"][:1],w["notes"][:1]) for k,w in r.items()]
zad=[(c,d,n,e) for c in("1.1uF","2.2uF") for d in(("0.5V","3A"),("0.9V","1A")) for n,e in((3,"10us"),(75,"10us"),(75,"200us"))]
with cf.ThreadPoolExecutor(6) as ex:
    for a,w in ex.map(bieg,zad): print(a,w)
