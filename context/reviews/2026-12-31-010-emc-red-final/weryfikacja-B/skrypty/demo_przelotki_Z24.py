"""Z24: na czterowarstwowych płytkach demonstracyjnych z parą masa/zasilanie w środku: przelotki sygnałów F<->B, masa w 1 mm, kondensator zasilanie-masa w 3 mm."""
from demo_statystyka import sexp
from demo_nazwy_pary import masa,zas,zegar
import math
g=lambda x,k:next((y for y in x if isinstance(y,list) and y[0]==k),None)
for f in ("video/video","kit-dev-coldfire-xilinx_5213/kit-dev-coldfire-xilinx_5213","openair-max/One-Air-Max","tiny_tapeout/tinytapeout-demo"):
    d=sexp(open(f"/usr/share/kicad/demos/{f}.kicad_pcb",encoding="utf8").read()); nety={x[1]:x[2] for x in d if isinstance(x,list) and x[0]=="net" and len(x)>2}; N=lambda n:nety.get(n,n)
    v=[];konce={};gnd=[];kond=[]
    for x in d:
        if not isinstance(x,list): continue
        if x[0]=="via": v.append((N(g(x,"net")[1]),float(g(x,"at")[1]),float(g(x,"at")[2])))
        if x[0] in("segment","arc"):
            for k in("start","end"): konce.setdefault((N(g(x,"net")[1]),round(float(g(x,k)[1]),2),round(float(g(x,k)[2]),2)),set()).add(g(x,"layer")[1])
        if x[0]=="footprint":
            a=[float(z) for z in g(x,"at")[1:]]; r=math.radians(a[2] if len(a)>2 else 0); ref=next((y[2] for y in x if isinstance(y,list) and y[0]=="property" and y[1]=="Reference"),""); ps=[]
            for y in x:
                if isinstance(y,list) and y[0]=="pad" and g(y,"net"):
                    q=g(y,"at"); X,Y=float(q[1]),float(q[2]); n=g(y,"net")[-1]; P=(n,a[0]+X*math.cos(r)+Y*math.sin(r),a[1]-X*math.sin(r)+Y*math.cos(r)); ps.append(P)
                    if y[2]=="thru_hole" and masa(n): gnd.append(P[1:])
            if ref[:1]=="C" and ref[1:2].isdigit() and len(ps)==2 and any(masa(p[0]) for p in ps) and any(zas(p[0]) for p in ps): kond.append(tuple(sum(p[i] for p in ps)/2 for i in(1,2)))
    gnd+=[z[1:] for z in v if masa(z[0])]
    bl=lambda p,l:min((math.dist(p,q) for q in l),default=99)
    sy=[z for z in v if z[0] and not masa(z[0]) and not zas(z[0]) and {"F.Cu","B.Cu"}<=konce.get((z[0],round(z[1],2),round(z[2],2)),set())]
    a=[(bl(z[1:],gnd)<1,bl(z[1:],kond)<3) for z in sy]
    print(f"{f.split('/')[-1]:30s} przelotek F<->B {len(sy)} (zegary {sum(zegar(z[0]) for z in sy)}); masa <1 mm, brak kondensatora <3 mm: {a.count((True,False))}; masa i kondensator {a.count((True,True))}; kondensator bez masy <1 mm: {a.count((False,True))}; nic {a.count((False,False))}")
