"""Z12, Z13: co dochodzi do układu przy wyładowaniu stykowym. Dwa modele źródła: pistolet RC (150 pF/330 Ohm + gałąź szybka) i prąd wymuszony."""
import subprocess,tempfile,pathlib,numpy as np,concurrent.futures as cf
TMP="/dev/shm/emcver-b/tmp"
def ngspice(obwod,koniec="1.5u",krok="0.05n"):
    d=pathlib.Path(tempfile.mkdtemp(dir=TMP)); o=d/"o.txt"
    (d/"n.cir").write_text(f"esd\n{obwod}\n.options reltol=1e-3 method=gear\n.tran {krok} {koniec} 0 {krok} uic\n.control\nrun\nwrdata {o} i(Vchip) v(chip) i(Vin)\n.endc\n.end\n")
    r=subprocess.run(["ngspice","-b",str(d/"n.cir")],capture_output=True,text=True)
    a=np.loadtxt(o); return a[:,0],a[:,1],a[:,3],a[:,5]
def zrodlo(kv):  # 150 pF/330 Ohm/3 uH: wolna część; 9 pF/320 Ohm: szczyt początkowy 3,75 A/kV
    return f"""C1 a 0 150p ic={kv*1e3}
R1 a b 330
L1 b g 0.6u
C2 c 0 9p ic={kv*1e3}
R2 c d 320
L2 d g 0.05u
Vin g port 0"""
UKLAD="""Vchip chip k 0
Dg 0 k DD
Dp k vz DD
Rz vz vdd {r}
Rg 0 0x 1u
Vdd vdd 0 3.3
.model DD D(Is=1e-12 N=1 Rs=0.05)
Rpd port 0 10meg
Rpx chip 0 10meg"""
BEAD=lambda z:f"Lb port m {z/600*1.0}u\nRb port m {z}\nCb port m 1p\nRdc m chip 0.2"
SIEC={"bez ochrony":"Rx port chip 0.01",**{f"koralik {z} Ohm":BEAD(z) for z in (120,600,2200)},
 "R 10 -> C 100n":"Rs port chip 10\nLc chip e 0.7n\nRe e f 10m\nCc f 0 100n","R 100 -> C 100n":"Rs port chip 100\nLc chip e 0.7n\nRe e f 10m\nCc f 0 100n","R 1k -> C 100n":"Rs port chip 1k\nLc chip e 0.7n\nRe e f 10m\nCc f 0 100n",
 "C 100n -> R 10":"Lc port e 0.7n\nRe e f 10m\nCc f 0 100n\nRs port chip 10","C 100n -> R 100":"Lc port e 0.7n\nRe e f 10m\nCc f 0 100n\nRs port chip 100","C 1u (bez R)":"Lc port e 0.7n\nRe e f 5m\nCc f 0 1u\nRx port chip 0.01","TVS 8V/0,5 Ohm":"Dt port tv DT\nLt tw 0 0.7n\nRt tv tx 0.5\nVt tx tw 6.8\n.model DT D(Is=1e-12 Rs=0.01)\nRx port chip 0.01"}
def jeden(a):
    n,kv,r=a; t,i,v,w=ngspice(zrodlo(kv)+"\n"+SIEC[n]+"\n"+UKLAD.format(r=r))
    return f"  {kv} kV, układ {r} Ohm | {n:20s}: szczyt w układ {i.max():6.2f} A, ładunek {np.trapezoid(np.maximum(i,0),t)*1e6:5.2f} uC, energia w układzie {np.trapezoid(np.maximum(i,0)*np.maximum(v,0),t)*1e6:6.1f} uJ, prąd w pin {w.max():5.1f} A"
if __name__=="__main__":
    for kv in (4,8):
        t,i,_,w=ngspice(zrodlo(kv)+"\nRx port chip 0.01\nVchip chip k 0\nRk k 0 2\nRp port 0 10meg")
        p=w.argmax(); print(f"  źródło {kv} kV na 2 Ohm: szczyt {w.max():.1f} A, narastanie {(np.interp(.9*w.max(),w[:p+1],t[:p+1])-np.interp(.1*w.max(),w[:p+1],t[:p+1]))*1e9:.2f} ns, 30 ns {np.interp(30e-9,t,w):.1f} A, 60 ns {np.interp(60e-9,t,w):.1f} A")
    z=[(n,kv,r) for kv,r in ((8,1),(4,1),(8,3),(8,5)) for n in SIEC]
    with cf.ThreadPoolExecutor(8) as ex:
        for x in ex.map(jeden,z): print(x)
    t=np.arange(0,2e-6,1e-10); print(f"  HBM 2 kV: szczyt {2000/1500:.2f} A, ładunek 0.20 uC")
