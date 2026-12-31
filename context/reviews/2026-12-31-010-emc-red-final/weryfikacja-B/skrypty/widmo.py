"""P04, P06, P07, Z01-Z06: próby SpectrumLimits i harmonic-limits na działającym programie."""
import json, numpy as np, sys
from plyta import *
def widmo(nazwa, punkty, limity, det="peak", rbw="9kHz", wdet="peak", wrbw="9kHz", swept=False, yaml="", unit="dBµV", **spec):
    kat = ROBOCZY / nazwa; kat.mkdir(parents=True, exist_ok=True)
    (kat/"t.csv").write_text("Hz,"+"level\n"+"".join(f"{f:.6f},{l}\n" for f,l in punkty))
    (kat/"pcbcraft.yaml").write_text(yaml)
    factors = spec.pop("factors", None); pliki = spec.pop("pliki", {})
    for n,p in pliki.items(): (kat/n).write_text("Hz,dB\n"+"".join(f"{f:.3f},{l}\n" for f,l in p))
    tr = {"file":"t.csv","unit":unit,"detector":det,"bandwidth":rbw}
    if swept: tr["swept"]=True
    if factors: tr["factors"]=factors
    r = uruchom(kat,"SpectrumLimits",{"trace":tr,"limits":{"own":{"source":"proba","detector":wdet,"bandwidth":wrbw,
        "bands":[{"from":a,"to":b,"limit":l} for a,b,l in limity]}},**spec})
    w=wyniki(r)
    for n,t in w.items():
        t["notes"]=[x for x in t["notes"] if any(k in x for k in ("smallest","only","counted")) or n=="BLAD"]
        wypisz(nazwa,n,t)
    return w
if __name__=="__main__":
    rng=lambda a,b,s,l=40.: [(f,l) for f in np.arange(a,b+s/2,s)]
    # P07 zwykłe użycie
    slope=[("150kHz","500kHz",["66dBµV","56dBµV"]),("500kHz","5MHz","56dBµV"),("5MHz","30MHz","60dBµV")]
    f=np.arange(150e3,30e6+1,4e3)
    lim=lambda x: np.where(x<500e3,66-10*np.log10(x/150e3)/np.log10(500/150),np.where(x<=5e6,56,60))
    for d,n in ((-0.01,"P07_pod"),(+0.01,"P07_nad")):
        l=np.full_like(f,30.); k=np.argmin(abs(f-300e3)); l[k]=lim(f[k])+d
        widmo(n,list(zip(f,np.round(l,6))),slope); 
    print("   limit(300 kHz) z rachunku:",float(lim(np.array(302e3))), "dla", f[k])
    p=[(x,30.) for x in f if not 1e6<x<1.02e6]; widmo("P07_luka",p,slope)
    widmo("P07_krok_za_duzy",[(x,30.) for x in np.arange(150e3,30e6,10e3)],slope)
    # P06
    for lvl in (55.9,56.5,57.0): widmo(f"P06_{lvl}",[(x,lvl if abs(x-1.002e6)<1 else 30.) for x in f],[("150kHz","30MHz","56dBµV")],rbw="10kHz",wrbw="9kHz")
    # P04
    widmo("P04_dBm",[(1e6,-50.9897)],[("0.999MHz","1.001MHz","56dBµV")],unit="dBm")
    # Z01
    pts=[(4.996e6+i*4e3,58. if i==1 else 30.) for i in range(3)]
    b=[("500kHz","5MHz","56dBµV"),("5MHz","30MHz","60dBµV")]
    widmo("Z01_szeroko",pts,b,**{"from":"4.996MHz","to":"5.004MHz"})
    widmo("Z01_od_granicy",pts,b,**{"from":"5MHz","to":"5.004MHz"})
    widmo("Z01_do_granicy_60",pts,[("500kHz","5MHz","60dBµV"),("5MHz","30MHz","56dBµV")],**{"from":"4.996MHz","to":"5MHz"})
    # Z02
    widmo("Z02_swept",[(1e6,49.),(2e6,49.)],[("1MHz","2MHz","50dBµV")],swept=True,factors={"sonda":{"file":"s.csv"}},pliki={"s.csv":[(1e6,0),(1.5e6,10),(2e6,0)]})
    widmo("Z02_gladka_3dB_dek",[(1e6,49.),(1.05e6,49.)],[("1MHz","1.05MHz","50dBµV")],swept=True,factors={"sonda":{"file":"s.csv"}},pliki={"s.csv":[(1e6,0),(1e7,3)]})
    # Z03
    widmo("Z03",[(100.,40.)],[("45Hz","55Hz","50dBµV"),("95Hz","105Hz","50dBµV"),("145Hz","155Hz","50dBµV")],rbw="120Hz",wrbw="120Hz",harmonics_of="50Hz")
    widmo("Z03_RBW5",[(100.,40.)],[("45Hz","55Hz","50dBµV"),("95Hz","105Hz","50dBµV"),("145Hz","155Hz","50dBµV")],rbw="5Hz",wrbw="5Hz",harmonics_of="50Hz")
    # Z05
    for fr in (500e3,495e3,490e3,485e3,475e3):
        g=np.arange(150e3,30e6+1,4e3); l=np.full_like(g,40.)
        for n in range(1,62):
            l=np.maximum(l,68-0.0*n-60*np.minimum(1,(abs(g-n*fr)/9e3)**2))
        widmo(f"Z05_{fr/1e3:.0f}",list(zip(g,np.round(l,3))),[("150kHz","30MHz","56dBµV")],yaml="",harmonics_of="500kHz")
    # Z04 na programie
    f=np.arange(30e6,31e6+1,20e3)
    for B,n in ((100e3,"100"),(120e3,"120")):
        l=np.maximum(20,57-6*((f-29.94e6)*2/B)**2); widmo("Z04_"+n,list(zip(f,np.round(l,3))),[("30MHz","31MHz","50dBµV")],rbw=n+"kHz",wrbw="120kHz")
    f=np.arange(30e6,33e6+1,100e3); l=np.maximum(20,80-6*((f-29.7e6)*2/1e6)**2); widmo("Z04_1M_dodatkowo",list(zip(f,np.round(l,3))),[("30MHz","33MHz","50dBµV")],rbw="1MHz",wrbw="120kHz")
    # Z05 tylko 5 harmonicznych ponad limitem
    for fr in (500e3,490e3,485e3):
        g=np.arange(150e3,30e6+1,4e3); l=np.full_like(g,40.)
        for n in range(1,6): l=np.maximum(l,68-60*np.minimum(1,(abs(g-n*fr)/9e3)**2))
        for h in ({"harmonics_of":"500kHz"},{}):
            w=widmo(f"Z05b_{fr/1e3:.0f}_{'harm' if h else 'calosc'}",list(zip(g,np.round(l,3))),[("150kHz","30MHz","56dBµV")],**h)
