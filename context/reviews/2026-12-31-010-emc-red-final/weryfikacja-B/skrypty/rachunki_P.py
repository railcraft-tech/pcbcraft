"""Niezależne rachunki do P01-P17 (bez kodu programu, poza przepisanymi stałymi)."""
import numpy as np
c=299792458.0
print("P17: tr*c/(2 sqrt er)=", [round(tr*1e-9*c/(2*np.sqrt(er))*1000,1) for tr,er in ((1,4.4),(0.5,4.4))], "mm (1 ns, 0,5 ns; er 4,4)")
for er in (2.8,3.0,3.3,4.4):
    v=c/np.sqrt(er); print("  USB HS 500 ps/6: er_eff",er,"->",round(v*500e-12/6*1000,1),"mm")
print("P14: Q=8kV*150pF=",8e3*150e-12*1e6,"uC; na 1 uF",8e3*150e-12/1e-6,"V")
print("P13: EIRP 17+2-1=",18,"; S=10 W/m2 odpowiada E=",np.sqrt(10*120*np.pi),"V/m (Z0=120pi),",np.sqrt(10*376.73))
P=10**((18-30)/10); print("   r(10 W/m2, 18 dBm)=",np.sqrt(P/(4*np.pi*10))*100,"cm; r(61 V/m)=",np.sqrt(30*P)/61*100,"cm")
print("P04: 0 dBm/50 =",10*np.log10(1e-3*50/1e-12),"dBuV; 75 om",10*np.log10(1e-3*75/1e-12))
print("P08: lambda/20 500 MHz er4.4:",c/500e6/np.sqrt(4.4)/20*1000,"mm; 125 MHz:",c/125e6/np.sqrt(4.4)/20*1000)
print("P10: opoznienie: mikropasek er_eff:",[(e,round(np.sqrt(e)/c*1e9,2)) for e in (2.7,2.9,3.1,3.3)],"ps/mm; wewnatrz er",[(e,round(np.sqrt(e)/c*1e9,2)) for e in (3.9,4.2,4.4,4.6)])
# P11 indukcyjność ścieżki (wolna, nad płaszczyzną) i przelotki
mu0=4e-7*np.pi
def mikropasek_L(w,h):   # Hammerstad, er=1 -> L=Z0/c
    k=w/h
    z=60*np.log(8/k+k/4) if k<=1 else 120*np.pi/(k+1.393+0.667*np.log(k+1.444))
    return z/c*1e6 # nH/mm
if __name__=="__main__":
  for w,h in ((0.2,0.2),(0.3,0.2),(0.5,0.2),(0.2,1.5),(0.3,1.5),(0.5,1.5),(1,1.5)): print("  L mikropasek w",w,"h",h,":",round(mikropasek_L(w,h),2),"nH/mm")
def przel(h,d): return 0.2*h*(np.log(4*h/d)+1) # nH, mm
def przel2(h,d): return 0.2*h*(np.log(4*h/d)-0.75)
for h,d in ((1.6,0.3),(0.2,0.3),(1.6,0.2)): print("  przelotka h",h,"d",d,"JG:",round(przel(h,d)/h,2),"nH/mm; Rosa -0,75:",round(przel2(h,d)/h,2))
def petla(a,b,r): # prostokąt a x b, promień drutu r (mm)
    d=np.hypot(a,b); return 0.4*(a*np.log(2*a/r)+b*np.log(2*b/r)+2*d-a*np.arcsinh(a/b)-b*np.arcsinh(b/a)-1.75*(a+b))
for a,b in ((2,1),(3,2),(5,3)): print("  petla",a,"x",b,"r=0.15:",round(petla(a,b,0.15),2),"nH, obwod",2*(a+b),"->",round(petla(a,b,0.15)/(2*(a+b)),2),"nH/mm")
print("  2 A/5 ns*6 nH=",2/5e-9*6e-9,"V")
print("P05: detektory - lektura; P06:",20*np.log10(120/100),20*np.log10(10/9))
# P09
for a,b in ((100,80),(60,40)):
    print("P09",a,b,[round(c/(2*np.sqrt(4.4))*np.hypot(m/a,n/b)*1e3/1e6,1) for m,n in ((1,0),(0,1),(1,1))],"MHz")
