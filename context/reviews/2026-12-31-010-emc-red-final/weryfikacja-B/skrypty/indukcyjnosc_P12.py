"""P12: indukcyjność drogi do płaszczyzny z programu wobec wzorów (Hammerstad dla ścieżki, przelotka nad płaszczyzną)."""
from plyta import *
import numpy as np
from rachunki_P import mikropasek_L, przel
def mL(w,h,t=.035): 
    we=w+t/np.pi*(1+np.log(2*h/t)); return mikropasek_L(we,h)
for warstwy,wys in ((4,[.2,1.0,.2]),(2,[1.51])):
    for L,w in ((3,.2),(10,.2),(10,.5),(20,.3)):
        p=Plyta(f"ind_{warstwy}_{L}_{w}",warstwy,wysokosci=wys)
        for k in ({4:("In1.Cu","In2.Cu"),2:("B.Cu",)}[warstwy]): p.wylewka("GND",k,prostokat(.2,.2,99.8,79.8))
        p.czesc("D1","Diode_SMD:D_SOD-323","ESD9B5V",[("1","A",40,38),("2","GND",40,40,{"w":.3,"h":.3})],(40,40),symbol="Device:D_TVS")
        p.sciezka("GND","F.Cu",(40,40),(40+L,40),w); p.przelotka("GND",(40+L,40))
        kat=p.zapisz()
        r=subprocess.run([PCBCRAFT,"script","run","-e",'let r=board().inductance("D1.2","GND"); `${r.nh} ${r.tracksNh} ${r.viasNh}`'],cwd=kat,capture_output=True,text=True)
        h=wys[0]; print(f"{warstwy}w L={L} w={w}: program {r.stdout.strip()[-60:]} {r.stderr.strip()[-200:]} | wzór ścieżki {mL(w,h)*(L-.3):.2f} nH + przelotka ~{przel(h,.3):.2f} (JG)")
