"""Druga, niezależna rachuba różnicy par: najkrótszy czas między polami, przelotki jako osobne węzły na każdej warstwie."""
import sys,re,math,heapq,collections,itertools
sys.path.insert(0,str(__import__("pathlib").Path(__file__).resolve().parents[1]/"rozstrzygniecia/skrypty"))
from sciezki import sexp,one
def stack(b):
    st=one(one(b,"setup"),"stackup"); z=0; own={}
    for l in st[1:]:
        if not isinstance(l,list) or l[0]!="layer": continue
        t=one(l,"thickness"); t=float(t[1]) if t else 0
        if l[1].endswith(".Cu"): own[l[1]]=(z,z+t); z+=t
        elif one(l,"type") and "ask" not in one(l,"type")[1] and "ilk" not in one(l,"type")[1] and "aste" not in one(l,"type")[1]:
            z+=t if t else 0
            # kilka arkuszy w jednym wpisie
            ts=[float(x[1]) for x in l if isinstance(x,list) and x[0]=="thickness"]; z+=sum(ts[1:])
    return own
def licz(f,pary):
    b=sexp(open(f,encoding="utf8").read()); lay=stack(b); cu=list(lay)
    nets={y[1]:y[2] for y in b if isinstance(y,list) and y[0]=="net" and len(y)>2}
    def nn(y):
        n=one(y,"net"); return "" if not n else (n[2] if len(n)>2 else nets.get(n[1],n[1]))
    out=(cu[0],cu[-1]); import os; TZ,TW=map(float,os.environ.get("T","5.5,7").split(",")); tempo=lambda l:TZ if l in out else TW
    chce={n for p in pary for n in p}; N=collections.defaultdict(lambda:{"s":[],"v":[],"p":[]})
    for y in b:
        if not isinstance(y,list): continue
        if y[0] in("segment","arc") and nn(y) in chce:
            P=[tuple(map(float,one(y,k)[1:3])) for k in (("start","mid","end") if y[0]=="arc" else ("start","end"))]
            N[nn(y)]["s"]+= [(a,c,one(y,"layer")[1],float(one(y,"width")[1])) for a,c in zip(P,P[1:])]
        elif y[0]=="via" and nn(y) in chce: N[nn(y)]["v"].append((tuple(map(float,one(y,"at")[1:3])),float(one(y,"size")[1])/2))
        elif y[0]=="footprint":
            at=list(map(float,one(y,"at")[1:])); rot=math.radians(at[2] if len(at)>2 else 0)
            ref=next((p[2] for p in y if isinstance(p,list) and p[0]=="property" and p[1]=="Reference"),"?")
            for p in y:
                if isinstance(p,list) and p[0]=="pad" and nn(p) in chce:
                    px,py=map(float,one(p,"at")[1:3]); sz=list(map(float,one(p,"size")[1:3]))
                    X=at[0]+px*math.cos(rot)+py*math.sin(rot); Y=at[1]-px*math.sin(rot)+py*math.cos(rot)
                    N[nn(p)]["p"].append((ref,p[1],(X,Y),max(sz)/2,cu if p[2]=="thru_hole" else [l for l in one(p,"layers")[1:] if l.endswith(".Cu")]))
    def czasy(net):
        d=N[net]; g=collections.defaultdict(list)
        def e(a,c,w): g[a].append((c,w)); g[c].append((a,w))
        pkt=[]  # (punkt, warstwa, wezel, promien)
        for i,(a,c,l,w) in enumerate(d["s"]):
            # punkty na odcinku: konce oraz rzuty innych elementow
            na=[(0.0,("s",i,0))]; L=math.dist(a,c)
            for j,(a2,c2,l2,w2) in enumerate(d["s"]):
                if j!=i and l2==l:
                    for k,q in ((0,a2),(1,c2)):
                        t=0 if L==0 else max(0,min(1,((q[0]-a[0])*(c[0]-a[0])+(q[1]-a[1])*(c[1]-a[1]))/L/L))
                        r=(a[0]+t*(c[0]-a[0]),a[1]+t*(c[1]-a[1]))
                        if math.dist(q,r)<=w/2+1e-6: n=("t",i,j,k); na.append((t*L,n)); e(n,("s",j,k),0)
            for j,(q,rad) in enumerate(d["v"]):
                t=0 if L==0 else max(0,min(1,((q[0]-a[0])*(c[0]-a[0])+(q[1]-a[1])*(c[1]-a[1]))/L/L)); r=(a[0]+t*(c[0]-a[0]),a[1]+t*(c[1]-a[1]))
                if math.dist(q,r)<=rad: n=("tv",i,j); na.append((t*L,n)); e(n,("v",j,l),0)
            na.append((L,("s",i,1))); na.sort(key=lambda x:x[0])
            for (x,n1),(y,n2) in zip(na,na[1:]): e(n1,n2,(y-x)*tempo(l))
            for k,(ref,num,q,rad,ls) in enumerate(d["p"]):
                if l in ls:
                    for z,pt in ((0,a),(1,c)):
                        if math.dist(q,pt)<=rad: e(("p",k),("s",i,z),math.dist(q,pt)*tempo(l))
        for j,_ in enumerate(d["v"]):
            for l1,l2 in zip(cu,cu[1:]): e(("v",j,l1),("v",j,l2),(lay[l2][0]-lay[l1][1])*TW)
        res={}
        for k,(ref,num,*_ ) in enumerate(d["p"]):
            D={("p",k):0}; h=[(0,0,("p",k))]; c=itertools.count(1)
            while h:
                x,_,n=heapq.heappop(h)
                if x>D[n]: continue
                for m,w in g[n]:
                    if x+w<D.get(m,1e18): D[m]=x+w; heapq.heappush(h,(x+w,next(c),m))
            for q,(r2,n2,*_ ) in enumerate(d["p"]):
                if r2!=ref and ("p",q) in D: res[(f"{ref}.{num}",f"{r2}.{n2}")]=D[("p",q)]
        return res
    for P,Q in pary:
        A,B=czasy(P),czasy(Q); print(P)
        for (x,y),t in sorted(A.items(),key=lambda i:-i[1]):
            for (u,v),s in B.items():
                if u.split(".")[0]==x.split(".")[0] and v.split(".")[0]==y.split(".")[0] and x<y and abs(t-s)<80:
                    print(f"   {x}->{y} / {u}->{v}: {abs(t-s):.1f} ps ({t:.0f} i {s:.0f})")
D="/usr/share/kicad/demos/"
import glob
J=glob.glob(D+"jetson*/*.kicad_pcb")[0]; C=glob.glob(D+"**/CM5*.kicad_pcb",recursive=True)[0]
licz(C,[("/USB_C.D_P","/USB_C.D_N"),("/CM5/USB2P.D_P","/CM5/USB2P.D_N")])
licz(J,[("/Recovery USB/USB0.D+","/Recovery USB/USB0.D-"),("/SoM_IO2/USB1.D+","/SoM_IO2/USB1.D-"),("/USB Hub/USBC3_D+","/USB Hub/USBC3_D-"),("/USB Hub/USBC4_D+","/USB Hub/USBC4_D-")])
