"""Z33: prawdziwa różnica długości po najkrótszej drodze miedzi od układu do każdego pola złącza USB-C, wobec sumy całej miedzi."""
from demo_statystyka import sexp
import math,heapq,itertools
g=lambda x,k:next((y for y in x if isinstance(y,list) and y[0]==k),None)
def dane(d,net,nety):
    seg=[];via=[];pady=[]
    for x in d:
        if not isinstance(x,list): continue
        if x[0] in("segment","arc") and nety.get(g(x,"net")[1],g(x,"net")[1])==net:
            a,b=[tuple(map(float,g(x,k)[1:3])) for k in("start","end")]; L=math.dist(a,b)
            if x[0]=="arc":
                m=tuple(map(float,g(x,"mid")[1:3])); L=math.dist(a,m)+math.dist(m,b)
            seg.append((a,b,g(x,"layer")[1],L))
        if x[0]=="via" and nety.get(g(x,"net")[1],g(x,"net")[1])==net: via.append((tuple(map(float,g(x,"at")[1:3])),float(g(x,"size")[1])/2))
        if x[0]=="footprint":
            a=[float(z) for z in g(x,"at")[1:]]; r=math.radians(a[2] if len(a)>2 else 0); ref=next((y[2] for y in x if isinstance(y,list) and y[0]=="property" and y[1]=="Reference"),"")
            for y in x:
                if isinstance(y,list) and y[0]=="pad" and g(y,"net") and g(y,"net")[-1]==net:
                    q=g(y,"at"); X,Y=map(float,q[1:3]); s=max(map(float,g(y,"size")[1:3]))/2; lay=g(y,"layers")[1:]
                    pady.append((ref,y[1],(a[0]+X*math.cos(r)+Y*math.sin(r),a[1]-X*math.sin(r)+Y*math.cos(r)),s,[l for l in lay if l.endswith(".Cu")]))
    return seg,via,pady
def odl(p,a,b):
    L=math.dist(a,b); t=0 if L==0 else max(0,min(1,((p[0]-a[0])*(b[0]-a[0])+(p[1]-a[1])*(b[1]-a[1]))/L/L)); q=(a[0]+t*(b[0]-a[0]),a[1]+t*(b[1]-a[1])); return math.dist(p,q),t
def drogi(seg,via,pady):
    E={}; 
    def e(u,v,w): E.setdefault(u,[]).append((v,w)); E.setdefault(v,[]).append((u,w))
    pkt=[(("s",i,0),a,l,.02) for i,(a,b,l,_) in enumerate(seg)]+[(("s",i,1),b,l,.02) for i,(a,b,l,_) in enumerate(seg)]+[(("v",i),c,None,r) for i,(c,r) in enumerate(via)]+[(("p",r,n,k),c,ls,s) for k,(r,n,c,s,ls) in enumerate(pady)]
    for i,(a,b,l,L) in enumerate(seg):
        na=[(0,("s",i,0)),(1,("s",i,1))]
        for k,c,ls,r in pkt:
            if k[:2]==("s",i): continue
            if ls is not None and l not in(ls if isinstance(ls,list) else [ls]) and "*.Cu" not in(ls or []): continue
            q,t=odl(c,a,b)
            if q<=r: na.append((t,k))
        na.sort(key=lambda z:z[0])
        for (t,u),(s,v) in zip(na,na[1:]): e(u,v,(s-t)*L)
    def dj(s):
        D={s:0}; h=[(0,s)]
        c=itertools.count(); h=[(0,next(c),s)]
        while h:
            x,_,u=heapq.heappop(h)
            if x>D.get(u,9e9): continue
            for v,w in E.get(u,[]):
                if x+w<D.get(v,9e9)-1e-12: D[v]=x+w; heapq.heappush(h,(x+w,next(c),v))
        return D
    return dj,[k for k,*_ in pkt if k[0]=="p"]
for f,par in (("cm5_minima/CM5_MINIMA_3",[("/CM5/USB2P.D_P","/CM5/USB2P.D_N"),("/USB_C.D_P","/USB_C.D_N")]),("jetson-agx-thor-baseboard/jetson-agx-thor-baseboard",[("/Recovery USB/USB0.D+","/Recovery USB/USB0.D-"),("/USB Debug, PD/USBC0_D_P","/USB Debug, PD/USBC0_D_N"),("/USB Hub/USBC4_D+","/USB Hub/USBC4_D-")])):
    d=sexp(open(f"/usr/share/kicad/demos/{f}.kicad_pcb",encoding="utf8").read()); nety={x[1]:x[2] for x in d if isinstance(x,list) and x[0]=="net" and len(x)>2}
    for a,b in par:
        print("##",a)
        for n in (a,b):
            seg,via,pady=dane(d,n,nety); dj,ps=drogi(seg,via,pady); suma=sum(s[3] for s in seg)
            zl=[p for p in ps if p[1][0]=="J"]; cz=sorted({p[1] for p in ps if p[1][0]!="J"}); 
            w={}
            for z in zl:
                D=dj(z)
                for p in ps:
                    if p[1][0]!="J" and p in D: w.setdefault(p[1]+"."+p[2],[]).append((z[2],round(D[p],2)))
            print(f"   {n.split('/')[-1]}: suma miedzi {suma:.2f} mm; drogi złącze->część: {w}")
