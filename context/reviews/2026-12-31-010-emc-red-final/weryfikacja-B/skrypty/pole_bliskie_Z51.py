"""Z51: dokładne pole dipola (prąd sinusoidalny, wzory zamknięte) wobec S = EIRP/(4 pi r²), E = sqrt(30 EIRP)/r; duża apertura; Z52 i Z60."""
import numpy as np
c=299792458.; f=2.45e9; k=2*np.pi*f/c; lam=c/f; eta=376.73
def dipol(L,rho,z):   # prąd I0 sin(k(L/2-|z'|)), I0=1; zwraca |E|, Re S (wektor)
    R1=np.hypot(rho,z-L/2); R2=np.hypot(rho,z+L/2); r=np.hypot(rho,z); C=np.cos(k*L/2)
    e=lambda R:np.exp(-1j*k*R)
    Ez=-1j*eta/(4*np.pi)*(e(R1)/R1+e(R2)/R2-2*C*e(r)/r)
    Er=1j*eta/(4*np.pi*rho)*((z-L/2)*e(R1)/R1+(z+L/2)*e(R2)/R2-2*z*C*e(r)/r)
    H=1j/(4*np.pi*rho)*(e(R1)+e(R2)-2*C*e(r))
    S=np.hypot((-Ez*np.conj(H)).real,(Er*np.conj(H)).real)/2
    return np.sqrt((abs(Ez)**2+abs(Er)**2)/2),S,abs(H)/np.sqrt(2)
def eirp(L):
    R=1e3*lam; E,S,_=dipol(L,R,0.); return 4*np.pi*R*R*S
print("dipol: odległość od najbliższego punktu przewodu; wartości = najgorszy punkt / wzór pola dalekiego")
for L in (.02*lam,.25*lam,.499*lam):
    for d in (.0199,.03,.05,.1,.2):
        z=np.linspace(-L/2-d,L/2+d,1501); 
        zz=np.abs(z)-L/2; rho=np.where(zz<=0,d,np.sqrt(np.maximum(d*d-zz**2,1e-9)))
        ok=rho>1e-3; E,S,H=dipol(L,rho[ok],z[ok]); P=eirp(L)
        print(f"  L={L/lam:.2f} lam, d={d*100:4.1f} cm: E {E.max()/(np.sqrt(30*P)/d):.2f}x, H {H.max()*eta/(np.sqrt(30*P)/d):.2f}x, gęstość mocy {S.max()/(P/(4*np.pi*d*d)):.2f}x")
print("jednorodna apertura kołowa D, oś: gęstość rzeczywista / wzór pola dalekiego")
for D in (.3,.6):
    A=np.pi*D*D/4
    for d in (.2,.5,1,2*D*D/lam):
        r=np.linspace(0,D/2,40001); R=np.sqrt(d*d+r*r)
        I=np.trapezoid(np.exp(-1j*k*R)/R*(1+d/R)/2*r,r)*2*np.pi/lam; S=abs(I)**2/A   # P=1 W, E^2/eta
        print(f"  D={D*100:.0f} cm, d={d:.2f} m: {S/(A/lam**2/d**2):.3f}")
for dbm in (20,23,35):
    s=10**((dbm-30)/10)/(4*np.pi*.04); print(f"Z52: {dbm} dBm w 20 cm: {s:.3f} W/m² = {s/10*100:.1f} % limitu; dwa nadajniki {s/5*100:.1f} %; suma=100 % w {np.sqrt(2*10**((dbm-30)/10)/(40*np.pi))*100:.1f} cm, jeden w {np.sqrt(10**((dbm-30)/10)/(40*np.pi))*100:.1f} cm")
E=1.26e-6*100e6*5e-6*1/10; print(f"Z60: E = {E*1e6:.0f} uV/m = {20*np.log10(E*1e6):.1f} dBuV/m")
