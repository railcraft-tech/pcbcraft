"""Z56: widmo trapezu 5 MHz/1 ns i 50 MHz/4 ns (ta sama amplituda, wypełnienie 50 %): obwiednia i dokładne harmoniczne w oknach."""
import numpy as np
A=3.3
def obw(f,f0,tr): return 2*A*f0/(np.pi*f)*np.minimum(1,1/(np.pi*tr*f))
def lin(f0,tr,d=.5):
    n=np.arange(1,int(1e9/f0)+1); tr=tr/.8 if False else tr
    return n*f0,2*A*d*abs(np.sinc(n*d)*np.sinc(n*tr*f0))
for f in (30e6,80e6,150e6,318e6,500e6,1e9): print(f"{f/1e6:.0f} MHz: obwiednia 50 MHz/4 ns wyżej o {20*np.log10(obw(f,50e6,4e-9)/obw(f,5e6,1e-9)):.1f} dB")
for d in (.5,.48):
    f1,a1=lin(5e6,1e-9,d); f2,a2=lin(50e6,4e-9,d)
    for lo,hi in ((30e6,230e6),(230e6,1e9)):
        m=lambda f,a: a[(f>=lo)&(f<=hi)].max()*1e3
        x,y=m(f1,a1),m(f2,a2); print(f"wypełnienie {d}: najwyższa linia {lo/1e6:.0f}-{hi/1e6:.0f} MHz: 5 MHz/1 ns {x:.1f} mV, 50 MHz/4 ns {y:.1f} mV, różnica {20*np.log10(y/x):.1f} dB")
