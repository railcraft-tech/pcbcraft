"""Z46, Z47, Z62, Z66, Z67: PortImmunity na małej płytce; obwód podany w `parts`."""
from plyta import *
import sys
def plyta(nazwa,siec="VIN24"):
    p=Plyta(nazwa,2); p.wylewka("GND","B.Cu",prostokat(.2,.2,99.8,79.8)); p.przelotka("GND",(5,5))
    p.czesc("J1","Connector_JST:JST_XH","IN",[("1",siec,3,40),("2","GND",3,42)],(3,41)); return p
def bieg(nazwa,parts,event,expect,siec="VIN24",supply="24V"):
    p=plyta(nazwa,siec); port={"pin":"J1.1","return":"J1.2"}
    if supply: port["supply"]=supply
    r=wyniki(p.test("PortImmunity",port=port,parts=parts,events={"e":event},expect=expect))
    for n in r: wypisz(nazwa,n,r[n])
D={"kind":"diode","nets":["VIN24","VOUT"],"forward":"0.9V","at":"1A"}
if __name__=="__main__":
    obw={"D1":D,"C1":{"kind":"capacitor","nets":["VOUT","GND"],"value":"2.2uF","esr":"10mΩ","esl":"1nH"},"load":{"kind":"current","nets":["VOUT","GND"],"value":"5mA"}}
    lim={"wyj":{"signal":"VOUT","max":"36V"}}
    for n,e in (("domyslnie",{}),("75_100k",{"pulses":75,"every":"10us"}),("75_5k",{"pulses":75,"every":"200us"})):
        bieg("Z46_"+n,obw,{"kind":"burst","level":"500V",**e},lim)
    # to samo z większym kondensatorem i obciążeniem: kiedy zjawisko znika
    for c,i in (("22uF","5mA"),("2.2uF","100mA"),("10uF","50mA")):
        o={**obw,"C1":{**obw["C1"],"value":c},"load":{**obw["load"],"value":i}}
        bieg(f"Z46_{c}_{i}",o,{"kind":"burst","level":"500V","pulses":75,"every":"10us"},lim)
    # energia w diodzie zabezpieczającej na linii sygnałowej
    tvs={"D2":{"kind":"diode","nets":["GND","LINE"],"forward":"0.9V","at":"1A","breakdown":"6.8V","clamp":"12V","clamp_at":"16A"},"R1":{"kind":"resistor","nets":["LINE","GND"],"value":"10kΩ"}}
    tz={**tvs,"D2":{**tvs["D2"],"nets":["GND","VIN24"],"breakdown":"26.7V","clamp":"38.9V","clamp_at":"15.4A"},"R1":{"kind":"resistor","nets":["VIN24","GND"],"value":"1kΩ"}}
    for n in (3,75): bieg(f"Z46_energia_{n}",tz,{"kind":"burst","level":"500V","pulses":n},{"e":{"energy":"D2","max":"1mJ"}})
    # Z67: pojemność klamry na linii z rezystorem 1k i 100 pF
    rc={"R1":{"kind":"resistor","nets":["LINE","PIN"],"value":"1kΩ"},"C1":{"kind":"capacitor","nets":["PIN","GND"],"value":"1nF"},"R2":{"kind":"resistor","nets":["PIN","GND"],"value":"100kΩ"}}
    for c in (None,"100pF","1nF"):
        bieg(f"Z67_{c}",rc,{"kind":"burst","level":"500V",**({"coupling":c} if c else {})},{"p":{"signal":"PIN","max":"30V"}},siec="LINE",supply=None)
    # Z66: zapad jako zwarcie; z diodą szeregową odpowiada przerwie
    bez={"C1":{**obw["C1"],"nets":["VIN24","GND"],"value":"100uF"},"load":{**obw["load"],"nets":["VIN24","GND"],"value":"20mA"}}
    zd={"D1":D,"C1":{**obw["C1"],"value":"100uF"},"load":{**obw["load"],"value":"20mA"}}
    bieg("Z66_bez_diody",bez,{"kind":"dip","for":"1ms"},{"r":{"signal":"VIN24","min":"9V"}})
    bieg("Z66_z_dioda",zd,{"kind":"dip","for":"1ms"},{"r":{"signal":"VOUT","min":"9V"}})
