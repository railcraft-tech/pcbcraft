"""Z51-Z54: RadioIntegration na małej płytce z modułem U1 i strefą zakazu w footprincie."""
from plyta import *
import subprocess, json
def modul(nazwa,f,b,clk=(35,45),druga=None):
    p=Plyta(nazwa,2,obrys=prostokat(0,0,60,40))
    strefy=[]
    # współrzędne strefy w pliku są bezwzględne (jak w KiCad), wytworzone wprost
    if f: strefy.append(p.strefa_zakazu(["F.Cu"],prostokat(*f)))
    if b: strefy.append(p.strefa_zakazu(["B.Cu"],prostokat(*b)))
    if druga: strefy=[p.strefa_zakazu(["F.Cu","B.Cu"],prostokat(*druga))]
    p.czesc("U1","RF_Module:MOD","MOD",[("1","GND",41,20),("2","+3V3",41,22)],(41,10),strefy=strefy)
    if clk: p.sciezka("CLK","B.Cu",(clk[0],5),(clk[1],5))
    return p
def radio(p,wpisy,**spec):
    p.yaml="product:\n  radio:\n"+"".join("    - { part: U1, %s }\n"%w for w in wpisy)
    r=wyniki(p.test("RadioIntegration",**spec))
    for n in r: wypisz(p.nazwa,n,r[n])
W="name: a, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 0dB"
R=[{"band":"2.4GHz","max":"20dBm","source":"x"}]
def drc(p):
    kat=p.zapisz(); o=kat/"drc.json"
    subprocess.run(["kicad-cli","pcb","drc","--format","json","-o",str(o),str(kat/"board.kicad_pcb")],capture_output=True)
    d=json.loads(o.read_text()); v=[x for x in d["violations"] if "not_allowed" in x["type"] or "keepout" in x["type"].lower()]
    print("      kicad-cli drc:",[ (x["type"],x["description"][:80]) for x in v] or "brak naruszeń strefy")
if __name__=="__main__":
    print("### Z53")
    for n,k in (("rowne",dict(f=(30,0,50,8),b=(30,0,50,8))),("rozne",dict(f=(32,0,50,8),b=(30,0,50,8))),("wspolna",dict(f=None,b=None,druga=(30,0,50,8))),("tylko_wlasna",dict(f=(30,0,50,8),b=None))):
        # sieć CLK na F.Cu, czyli po stronie modułu
        p=modul("Z53_"+n,**k,clk=None); p.sciezka("CLK","F.Cu",(33,4),(49,4)); radio(p,[W],radiated=R); drc(p)
    print("### Z52, Z51: narażenie")
    E=[{"band":"2.4GHz","max":"10W/m2","distance":"20cm","source":"x"}]
    for moc in ("35","20"):
        p=modul(f"Z52_{moc}",None,None,druga=(30,0,50,8),clk=None)
        radio(p,[f"name: a, band: 2.4GHz, power: {moc}dBm, gain: 0dBi, loss: 0dB",f"name: b, band: 2.4GHz, power: {moc}dBm, gain: 0dBi, loss: 0dB"],radiated=R,exposure=E)
    for d in ("1.9cm","2.1cm","3cm"):
        p=modul(f"Z51_{d}",None,None,druga=(30,0,50,8),clk=None)
        radio(p,["name: a, band: 2.4GHz, power: 18dBm, gain: 2dBi, loss: 0dB"],radiated=R,exposure=[{**E[0],"distance":d}])
    print("### Z54: 17 dBm na tor, dwa tory, 2 dBi")
    p=modul("Z54",None,None,druga=(30,0,50,8),clk=None); radio(p,[W],radiated=R)
