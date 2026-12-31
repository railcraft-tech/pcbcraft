"""Z44: zaniżenie wąskiego szczytu; Z05: rezonans obok nominalnej harmonicznej w FrequencyResponse."""
from odpornosc_Z46_Z67 import plyta
from plyta import *
import numpy as np
d=10**(1/400)-1
print("Z44 rachunek: najgorsze zaniżenie w połowie drogi między punktami, 200 punktów na dekadę")
for Q in (5,10,20,30,50,70,100,150): print(f"  Q={Q}: {10*np.log10(1+(Q*((1+d)-1/(1+d)))**2):.2f} dB")
for L,C,R,co in ((4.7e-6,5e-6,.045,"filtr 4,7 uH (40 mOhm) + 10 uF przy napięciu (5 mOhm)"),(10e-6,1e-6,.055,"10 uH (50 mOhm) + 1 uF (5 mOhm)"),(2.2e-6,.1e-6,.06,"2,2 uH + 100 nF, bez obciążenia")):
    print(f"  dobroć: {co}: {np.sqrt(L/C)/R:.0f}")
def bieg(nazwa,parts,exp,freq=None,**k):
    p=plyta(nazwa); 
    if freq: p.yaml="product:\n  frequencies:\n    J1: %s\n"%freq
    r=wyniki(p.test("FrequencyResponse",parts=parts,expect={"x":exp},**k))
    for n in r: wypisz(nazwa,n,r[n])
def rlc(f0,Q,Rp):   # obwód równoległy, impedancja w rezonansie = Rp
    w=2*np.pi*f0; L=Rp/(Q*w); C=Q/(Rp*w)
    return {"L1":{"kind":"inductor","nets":["VIN24","GND"],"value":f"{L*1e9:.6f}nH"},"C1":{"kind":"capacitor","nets":["VIN24","GND"],"value":f"{C*1e9:.6f}nF"},"R1":{"kind":"resistor","nets":["VIN24","GND"],"value":f"{Rp}Ω"}}
print("Z44 program: impedancja szczytowa 100 Ohm przy 500 kHz, `from` dobrane tak, że 500 kHz wypada w połowie między punktami albo na punkcie")
for Q in (20,50,150):
    for co,start in (("polowa",500e3/10**(100.5/200)),("punkt",500e3/10**(100/200))):
        bieg(f"Z44_Q{Q}_{co}",rlc(500e3,Q,100),{"impedance":"VIN24","harmonics_of":"J1","from":f"{start:.4f}Hz","to":"2MHz","max":"80Ω"},"500kHz")
print("Z05: rezonans 480 kHz, 226 Ohm, limit 40 Ohm")
for h in ({"harmonics_of":"J1"},{}):
    for Q in (10,30): bieg(f"Z05_FR_{'harm' if h else 'calosc'}_Q{Q}",rlc(480e3,Q,226),{"impedance":"VIN24",**h,"from":"150kHz","to":"30MHz","max":"40Ω"},"500kHz")
print("Z05: większa dobroć"); 
for Q in (60,80): bieg(f"Z05_FR_harm_Q{Q}",rlc(480e3,Q,226),{"impedance":"VIN24","harmonics_of":"J1","from":"150kHz","to":"30MHz","max":"40Ω"},"500kHz")
print("Z44: Q=150, przesuwanie `from` (szczyt 100 Ohm)")
for k in np.linspace(0,1,6)[:-1]: bieg(f"Z44_przes_{k:.1f}",rlc(500e3,150,100),{"impedance":"VIN24","harmonics_of":"J1","from":f"{150e3*10**(k/200):.3f}Hz","to":"2MHz","max":"99Ω"},"500kHz")
for n in (1000,): bieg(f"Z44_{n}pkt",rlc(500e3,150,100),{"impedance":"VIN24","harmonics_of":"J1","from":"150kHz","to":"2MHz","max":"99Ω"},"500kHz",points=n)
