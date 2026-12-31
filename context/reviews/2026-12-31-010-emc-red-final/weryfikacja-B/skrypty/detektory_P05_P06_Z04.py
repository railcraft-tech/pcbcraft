"""P05: porządek detektorów na obwiedniach losowych i impulsowych (detektor quasi-peak: ładowanie Tc, rozładowanie Td, wskazanie
skalowane do sinusa). P06/Z04: granica pasma dla filtrów Gaussa o szerokości B przy -6 dB."""
import numpy as np
rng=np.random.default_rng(1)
def det(e,dt,Tc,Td):
    v=0.; 
    for _ in range(3):           # okresowo do stanu ustalonego: rozwiązanie z bisekcji na bilansie ładunku (V stałe, Td>>okres)
        pass
    lo,hi=0.,e.max()
    for _ in range(80):
        v=(lo+hi)/2; (lo,hi)=(v,hi) if np.maximum(e-v,0).mean()/Tc>v/Td else (lo,v)
    return dict(pk=e.max(),qp=v*(Tc+Td)/Td,av=e.mean(),rms=np.sqrt((e**2).mean()))
zle=0; znaki=set()
for Tc,Td in ((45e-3,.5),(1e-3,.16),(1e-3,.55)):
    for _ in range(3000):
        n=20000; kind=rng.integers(3)
        if kind==0: e=np.abs(rng.normal(size=n)+1j*rng.normal(size=n))
        elif kind==1: e=(rng.random(n)<10**rng.uniform(-4,0)).astype(float)+1e-9
        else: e=1+rng.random()*np.sin(np.arange(n)*.01)
        d=det(e,1,Tc,Td)
        t=1e-9*d["pk"]
        if d["qp"]>d["pk"]+t or d["av"]>d["qp"]+t or d["av"]>d["rms"]+t or d["rms"]>d["pk"]+t: zle+=1
        znaki.add(np.sign(d["qp"]-d["rms"]))
print("P05: naruszeń porządku",zle,"z 9000; znaki quasi-peak minus RMS:",sorted(znaki))
# granica: suma tonów o losowych fazach, szczyt obwiedni wąsko i szeroko, maksimum po częstotliwości
def H(f,B): return 10**(-6*(2*f/B)**2/20)
B1,B2=100e3,120e3; worst=-9; worst_pkt=-9
fs=np.arange(-600e3,600e3,10e3); t=np.linspace(0,2e-4,4000)
for _ in range(150):
    k=rng.integers(1,30); f=rng.uniform(-200e3,200e3,k); a=rng.random(k)*np.exp(2j*np.pi*rng.random(k)*rng.integers(0,2))
    E=np.exp(2j*np.pi*np.outer(f,t))
    p=[np.array([np.abs((a*H(f-x,B))@E).max() for x in fs]) for B in (B1,B2)]
    worst=max(worst,20*np.log10(p[1].max()/p[0].max()))
    ok=p[1]>p[1].max()*1e-3; worst_pkt=max(worst_pkt,(20*np.log10(p[1][ok]/p[0][ok])).max())
print(f"P06: największa różnica maksimów po częstotliwości {worst:.3f} dB (granica {20*np.log10(B2/B1):.3f}); największa w jednym punkcie {worst_pkt:.1f} dB")
for B in (100e3,120e3): print(f"Z04: ton 57 dBuV, 60 kHz za końcem zakresu, RBW {B/1e3:.0f} kHz: odczyt na końcu {57-6*(60e3*2/B)**2:.2f} dBuV")
for off in (100e3,300e3,500e3): print(f"Z04 b: ton L, {off/1e3:.0f} kHz obok, RBW 1 MHz czyta L-{6*(2*off/1e6)**2:.1f} dB; 120 kHz L-{6*(2*off/120e3)**2:.0f}; `failed` gdy L > limit + {6*(2*off/1e6)**2+20*np.log10(1e6/120e3):.1f} dB")
