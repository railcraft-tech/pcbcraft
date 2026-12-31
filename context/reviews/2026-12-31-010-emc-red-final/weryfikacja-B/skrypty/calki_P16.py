"""P16: wzory dokładne na odcinkach prostych wobec całkowania bardzo gęstą siatką."""
import numpy as np
rng=np.random.default_rng(3); blad=[0,0]
for _ in range(200):
    t=np.cumsum(rng.random(12)); u=rng.normal(size=12)*10; i=rng.normal(size=12)
    dt=np.diff(t); rms=np.sqrt((dt*(u[:-1]**2+u[:-1]*u[1:]+u[1:]**2)/3).sum()/(t[-1]-t[0]))
    en=(dt*(2*(u[:-1]*i[:-1]+u[1:]*i[1:])+u[:-1]*i[1:]+u[1:]*i[:-1])/6).sum()
    # Gauss-Legendre 3 punkty na każdym odcinku jest dokładny dla wielomianów do stopnia 5
    x,w=np.polynomial.legendre.leggauss(3); s=(x+1)/2
    U=u[:-1,None]*(1-s)+u[1:,None]*s; I=i[:-1,None]*(1-s)+i[1:,None]*s
    blad[0]=max(blad[0],abs(rms-np.sqrt(((U**2)@w/2*dt).sum()/(t[-1]-t[0])))); blad[1]=max(blad[1],abs(en-((U*I)@w/2*dt).sum()))
print("największa różnica: RMS %.1e, energia %.1e"%tuple(blad))
