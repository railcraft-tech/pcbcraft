"""P01-P03: przebiegi zakłóceń. Stałe przepisane z dom/circuit/disturbance.rs,
porównanie ze wzorem Heidlera z IEC 61000-4-2:2008 i kształtem z 61000-4-4;
udar policzony w ngspice z generatora takiego jak w programie."""
import numpy as np, subprocess, tempfile, pathlib, os
D=[(1.1e-9,2e-9,16.6),(12e-9,37e-9,9.3)]
def pulse(t,r,d):
    n=1.8; pk=np.exp(-(r/d)*(n*d/r)**(1/n)); s=(t/r)**n; return s/(1+s)*np.exp(-t/d)/pk
t=np.arange(0,200e-9,0.01e-9)
i=sum(a*pulse(t,r,d) for r,d,a in D)
def rise(t,y):
    k=y.argmax(); p=y[k]; a=np.interp(.1*p,y[:k],t[:k]); b=np.interp(.9*p,y[:k],t[:k]); return b-a,a
def heidler(t,I1,I2,t1,t2,t3,t4,n):
    k1=np.exp(-(t1/t2)*(n*t2/t1)**(1/n)); k2=np.exp(-(t3/t4)*(n*t4/t3)**(1/n))
    a=(t/t1)**n; b=(t/t3)**n
    return I1/k1*a/(1+a)*np.exp(-t/t2)+I2/k2*b/(1+b)*np.exp(-t/t4)
s=heidler(t,16.6,9.3,1.1e-9,2e-9,12e-9,37e-9,1.8)  # parametry normy dla 4 kV
r,t10=rise(t,i)
print("P01 szczyt",i.max(),"A; narastanie",r*1e9,"ns; 30 ns:",np.interp(30e-9,t,i),"60 ns:",np.interp(60e-9,t,i),
      "; od t10:",np.interp(t10+30e-9,t,i),np.interp(t10+60e-9,t,i),"; ladunek uC",np.trapezoid(i,t)*1e6,"; max roznica wobec wzoru normy",abs(i-s).max())
b=.92*pulse(t,3.5e-9,51e-9)
r,_=rise(t,b); hi=t[b>=b.max()/2]
print("P02 seria: szczyt",b.max(),"narastanie",r*1e9,"ns; szerokosc 50%",(hi[-1]-hi[0])*1e9,"ns")
def udar(volts,series,C,R,load,koniec="120u"):
    net=f"""udar
V1 high 0 PWL(0 0 1n {volts*1.082})
Cs high wave0 6.038u
Rs wave0 wave 1m
Rt wave 0 25.105
Lf wave b0 10.37u
Rl b0 bent 1m
Rse bent out {series}
Rac out 0 19.8
Cc out n0 {C}
Rc n0 port {R}
{load}
.tran 20n {koniec} 0 20n
.control
run
wrdata OUT v(port) i(Vm)
.endc
.end
"""
    d=pathlib.Path(tempfile.mkdtemp(dir=os.environ.get("TMPDIR","/dev/shm/emcver-b/tmp"))); o=d/"o.txt"
    (d/"n.cir").write_text(net.replace("OUT",str(o)))
    subprocess.run(["ngspice","-b",str(d/"n.cir")],capture_output=True)
    a=np.loadtxt(o); return a[:,0],a[:,1],a[:,3]
def ksztalt(t,y,k):
    y=np.abs(y); m=y.argmax(); p=y[m]; lo=.3 if k=="u" else .1
    a=np.interp(lo*p,y[:m+1],t[:m+1]); b=np.interp(.9*p,y[:m+1],t[:m+1])
    T1=(1.67 if k=="u" else 1.25)*(b-a)
    a50=np.interp(.5*p,y[:m+1],t[:m+1]); z=t[m:][y[m:]>=.5*p][-1]
    # 61000-4-5:2014: Tf=1,67*T(30-90) dla U, 1,25*T(10-90) dla I; Td=Tw (U), 1,18*Tw (I)
    return p,T1*1e6,(z-a50)*1e6*(1 if k=="u" else 1.18)
for n,se,C,R,om in (("2 om",0.75,18e-6,1e-3,2),("12 om",0.941,9e-6,10,12),("42 om",0.941,0.5e-6,40,42)):
    t1,v,_=udar(1000,se,C,R,"Vm port x 0\nRo x 0 1meg")
    t2,_,i2=udar(1000,se,C,R,"Vm port x 0\nRo x 0 1u")
    pv,fv,dv=ksztalt(t1,v,"u"); pi_,fi,di=ksztalt(t2,i2,"i")
    print(f"P03/Z45 {n}: jalowo {pv:.0f} V {fv:.2f}/{dv:.1f} us; zwarcie {pi_:.1f} A (1000/{om}={1000/om:.1f}) {fi:.2f}/{di:.1f} us; opornosc {pv/pi_:.2f} om")
