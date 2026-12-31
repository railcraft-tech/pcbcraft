"""Z09: przesłuch zbliżny dwóch mikropasków (nasycony, linie dopasowane) z trybu parzystego i nieparzystego: Kb = (Zp-Zn)/(Zp+Zn)/2."""
import inspect, impedancja_P12_Z31 as m, numpy as np
src=inspect.getsource(m.fd).replace("def fd(","def fdx(parz,").replace("    val[m]=1","    val[m]=1").replace("; val[m]=1","; val[m]=1\n    if parz: fixed[1:-1,0]=m[1:-1,0]")
src=src.replace("return 2/(299792458.0*np.sqrt(C(er)*C(1.0)))","c1,c0=C(er),C(1.0); return 1/(299792458.0*np.sqrt(c1*c0)),c1,c0")
exec(src,{"np":np,**vars(m)},globals())
def nex(w,s,h,d):
    (zp,cp,cp0),(zn,cn,cn0)=[fdx(p,w,s,h,t=max(d,.035) if d<.05 else d,d=d,W=s/2+w+8*h,H=8*h) for p in (True,False)]
    lp,ln=1/cp0,1/cn0; lm=(lp-ln)/(lp+ln); cm=(cn-cp)/(cn+cp)
    return zp,zn,lm,cm,(lm+cm)/4
print("   w    odstęp   h   | Zparz  Znieparz | Lm/L  Cm/C | NEXT %")
for w,s,h,d,op in ((.2,.4,1.5,.05,"2 warstwy, granica 2W"),(.2,.4,1.5,.025,"to samo, gęstsza siatka"),(.3,.6,1.5,.05,"2 warstwy, W=0,3, granica 2W"),(.2,4.5,1.5,.05,"2 warstwy, odstęp 3h"),(.2,.6,.2,.0125,"4 warstwy, granica 3h=0,6"),(.15,.3,.1,.0125,"4 warstwy h=0,1, granica 3h"),(.2,.4,.2,.0125,"4 warstwy, odstęp 2W=2h")):
    zp,zn,lm,cm,k=nex(w,s,h,d); print(f"  {w:4.2f}  {s:4.2f}  {h:4.2f} | {zp:6.1f} {zn:6.1f} | {lm:.3f} {cm:.3f} | {k*100:5.1f}   {op}")
for tr in (1,3,10):
    td=.0063*90; print(f"  2 warstwy, 90 mm (Td={td:.2f} ns), zbocze {tr} ns: mnożnik krótkiej linii {min(1,2*td/tr):.2f}")
