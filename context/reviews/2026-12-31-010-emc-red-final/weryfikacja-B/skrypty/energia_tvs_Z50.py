"""Z50: energia impulsu w diodzie zabezpieczającej w stosunku do P_szczyt * czas z karty."""
import numpy as np
def rlc820():
    # tłumiona sinusoida (generator hybrydowy na zwarciu) dopasowana do czoła 8 us i półszczytu 20 us; ujemna część osobno
    t=np.arange(0,120e-6,2e-8); naj=None
    for a in np.linspace(1e4,1.6e5,76):
        for w in np.linspace(4e4,2.2e5,91):
            i=np.exp(-a*t)*np.sin(w*t); i/=i.max(); k=i.argmax()
            t1=np.interp(.1,i[:k+1],t[:k+1]); t9=np.interp(.9,i[:k+1],t[:k+1]); front=1.25*(t9-t1)
            o=t1-.1*(t9-t1)/.8; j=k+np.argmax(i[k:]<.5); td=t[j]-o
            e=(front/8e-6-1)**2+(td/20e-6-1)**2
            if naj is None or e<naj[0]: naj=(e,i.copy(),front,td)
    return t,naj
t,(e,i,f,td)=rlc820(); print(f"8/20: czoło {f*1e6:.2f} us, półszczyt {td*1e6:.2f} us, przeregulowanie ujemne {i.min():.2f}")
def exp2(tr,th):   # podwójna wykładnicza tr/th (czoło 10-90*1.25, półszczyt)
    t=np.geomspace(1e-9,20*th,20000); t=np.r_[0,t]; naj=None
    for a in np.linspace(.9,1.05,16)*np.log(2)/th:
        for b in np.geomspace(.3/tr,8/tr,120):
            i=np.exp(-a*t)-np.exp(-b*t); 
            if i.max()<=0: continue
            i/=i.max(); k=i.argmax()
            fr=1.25*(np.interp(.9,i[:k+1],t[:k+1])-np.interp(.1,i[:k+1],t[:k+1])); h=np.interp(-.5,-i[k:],t[k:]); er=(fr/tr-1)**2+(h/th-1)**2
            if naj is None or er<naj[0]: naj=(er,i.copy(),fr,h)
    return t,naj
for nazwa,(t,i,T) in {"8/20 (tylko dodatnia część)":(t,np.maximum(i,0),20e-6),"10/1000":((lambda r:(r[0],r[1][1],1e-3))(exp2(10e-6,1e-3)))}.items():
    for u in (1.0,.8,.65):      # napięcie przebicia do napięcia ograniczania przy prądzie szczytowym
        v=(u+(1-u)*i)*(i>1e-6); E=np.trapezoid(v*i,t)
        print(f"{nazwa}: Vbr/Vc={u}: energia/(P_szczyt*T) = {E/T:.2f}; dla 1 kW i 20 us: {E/T*20:.1f} mJ")
