"""P12, Z31: impedancja pary z programu (Elmer) wobec własnej metody różnic
skończonych, i linia z dwóch połówek o różnej impedancji."""
from plyta import *
import numpy as np, sys
def fd(w,s,h,t=0.035,er=4.4,d=0.0125,W=None,H=None,maska=None):
    """Impedancja różnicowa pary symetrycznej nad płaszczyzną: połowa przekroju, tryb nieparzysty (ścianka U=0)."""
    W=W or (s/2+w+6*max(h,0.2)); H=H or (h+t+6*max(h,0.2))
    nx,ny=int(round(W/d))+1,int(round(H/d))+1
    X=np.arange(nx)*d; Y=np.arange(ny)*d
    fixed=np.zeros((ny,nx),bool); val=np.zeros((ny,nx))
    fixed[0,:]=fixed[-1,:]=fixed[:,0]=fixed[:,-1]=True
    x0,x1=s/2-1e-9,s/2+w+1e-9; y0,y1=h-1e-9,h+t+1e-9
    m=(X[None,:]>=x0)&(X[None,:]<=x1)&(Y[:,None]>=y0)&(Y[:,None]<=y1); fixed|=m; val[m]=1
    def C(er):
        cell=np.where((Y[:-1]+d/2)[:,None]<h,er,1.0)*np.ones((ny-1,nx-1)) # komórki
        if maska and er>1:  # (na miedzi, obok, eps): lakier otula ścieżkę
            g,b,em=maska; cy=(Y[:-1]+d/2)[:,None]-h; cx=(X[:-1]+d/2)[None,:]
            nad=(cx>x0-g)&(cx<x1+g); cell=np.where((cy>0)&((cy<b)|(nad&(cy<t+g))),em,cell)
        ex=np.zeros((ny,nx-1)); ex[:-1]+=cell/2; ex[1:]+=cell/2  # krawędzie poziome
        ey=np.zeros((ny-1,nx)); ey[:,:-1]+=cell/2; ey[:,1:]+=cell/2
        def A(u):
            r=np.zeros_like(u); g=ex*(u[:,1:]-u[:,:-1]); r[:,:-1]-=g; r[:,1:]+=g
            g=ey*(u[1:]-u[:-1]); r[:-1]-=g; r[1:]+=g; return r
        dg=np.zeros((ny,nx)); dg[:,:-1]+=ex; dg[:,1:]+=ex; dg[:-1]+=ey; dg[1:]+=ey
        u=val.copy(); free=~fixed; r=-A(u)*free; z=r/dg; p=z.copy(); rz=(r*z).sum(); r0=rz
        for _ in range(6000):
            Ap=A(p)*free; a=rz/(p*Ap).sum(); u+=a*p; r-=a*Ap; z=r/dg; n=(r*z).sum()
            if n<1e-14*r0: break
            p=z+n/rz*p; rz=n
        return (u*A(u)).sum()*8.8541878128e-12
    return 2/(299792458.0*np.sqrt(C(er)*C(1.0)))
def para(nazwa,odc,wys,er=4.4,plan=("In1.Cu","In2.Cu"),tol=10,ohms=90,**k):
    p=Plyta(nazwa,4,wysokosci=wys,er=er)
    for w in plan: p.wylewka("GND",w,prostokat(.2,.2,99.8,79.8))
    p.przelotka("GND",(5,5))
    for a,b,w,s in odc:
        for n,z in (("USB_DP",1),("USB_DM",-1)): p.sciezka(n,"F.Cu",(a,40+z*(s+w)/2),(b,40+z*(s+w)/2),w)
    return p.emc("pair-impedance",checks={"pair-impedance":{"enabled":True,"settings":{"tolerancePercent":tol}}},**k)["pair-impedance"]
if __name__=="__main__":
    for w,s,h in ((0.2,0.2,0.2),(0.15,0.15,0.1),(0.3,0.15,0.2),(0.8,0.2,1.51)):
        d=0.0125 if h<1 else 0.05 if False else 0.025
        z=fd(w,s,h,d=d); zm=fd(w,s,h,t=3*0.0125 if d<.02 else 0.0375 if False else 0.025*1.5 if False else (0.0375 if d<.02 else 0.05),d=d,maska=(0.0152,0.0254,3.8)); print(f"różnice skończone w={w} s={s} h={h}: bez lakieru {z:.1f}, z lakierem jak w programie {zm:.1f} om")
        para(f"p12_{w}_{s}_{h}",[(20,80,w,s)],[h,1.0,h])
    # Z31: dwie połówki o różnej szerokości, wynik średni w tolerancji
    for w1,s1,w2,s2 in ((0.12,0.25,0.65,0.25),(0.1,0.3,0.6,0.3),(0.2,0.2,0.4,0.15)):
        for w,s in ((w1,s1),(w2,s2)): print("  fd z lakierem h=0.2",w,s,round(fd(w,s,0.2,t=.0375,maska=(0.0152,0.0254,3.8)),1))
        para(f"z31_{w1}_{w2}",[(20,50,w1,s1),(50,80,w2,s2)],[.2,1.0,.2])
