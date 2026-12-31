"""Z24: impedancja między płaszczyznami GND i +3V3 w miejscu przelotki sygnału (model wnękowy, suma modów), bez i z kondensatorami. Z25: podział prądu."""
import numpy as np
mu=4e-7*np.pi; e0=8.854e-12
def Z(f,a,b,h,pts,er=4.4,tan=.02,N=60,w=.8e-3):
    om=2*np.pi*f; k2=(om**2)*mu*e0*er*(1-1j*(tan+np.sqrt(2/(om*mu*5.8e7))/h))
    m=np.arange(N)[:,None]; n=np.arange(N)[None,:]; kx=m*np.pi/a; ky=n*np.pi/b
    c=np.where(m==0,1,2)*np.where(n==0,1,2)
    s=np.sinc(kx*w/2/np.pi)*np.sinc(ky*w/2/np.pi)
    F=[np.cos(kx*x)*np.cos(ky*y)*s for x,y in pts]; D=kx**2+ky**2-k2; P=len(pts); M=np.zeros((P,P),complex)
    for i in range(P):
        for j in range(i,P): M[i,j]=M[j,i]=(1j*om*mu*h/(a*b))*(c*F[i]*F[j]/D).sum()
    return M
def wej(f,a,b,h,via,kond,C=100e-9,L=1e-9,R=.02):
    M=Z(f,a,b,h,[via]+kond)
    if not kond: return abs(M[0,0])
    zc=R+1j*(2*np.pi*f*L-1/(2*np.pi*f*C)); Y=np.linalg.inv(M[1:,1:]+zc*np.eye(len(kond)))
    return abs(M[0,0]-M[0,1:]@Y@M[1:,0])
h=1.065e-3
for a,b in ((.1,.08),(.05,.05)):
    v=(a*.5,b*.5); siatka=[(a*x,b*y) for x in (.2,.4,.6,.8) for y in (.25,.75)]
    print(f"płytka {a*1e3:.0f} x {b*1e3:.0f} mm, h 1,065 mm; |Z| w miejscu przelotki, Ohm")
    print("   MHz | bez kondensatorów | jeden 100 nF 1 mm obok (1 nH) | jeden 10 mm dalej | 8 rozłożonych na płytce")
    for f in (30e6,100e6,250e6,500e6,1000e6):
        print(f"  {f/1e6:5.0f} | {wej(f,a,b,h,v,[]):8.2f} | {wej(f,a,b,h,v,[(v[0]+1e-3,v[1])]):8.2f} | {wej(f,a,b,h,v,[(v[0]+1e-2,v[1])]):8.2f} | {wej(f,a,b,h,v,siatka):8.2f}")
print("sama przelotka GND łączy GND z GND, a nie z +3V3: |Z| zostaje jak w kolumnie „bez kondensatorów”")
d1,d2=.11,.55; print(f"Z25: warstwa sygnału 0,11 mm nad GND i 0,55 mm pod GND: udział bliższej płaszczyzny {d2/(d1+d2)*100:.0f} %")
