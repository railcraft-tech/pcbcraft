"""Z33: droga między polami w ps (warstwy zewnętrzne i wewnętrzne osobno) wobec sumy całej miedzi. Użycie: ps.py płytka 5.5,7.0 pary…"""
import sciezki,sys,io,contextlib,re
zew,wew=5.5,7.0
src=open(__file__.replace("ps.py","sciezki.py")).read().replace('seg[nn(y)].append((a,c,one(y,"layer")[1],L,','seg[nn(y)].append((a,c,one(y,"layer")[1],L*(ZEW if one(y,"layer")[1] in("F.Cu","B.Cu") else WEW),')
f,ZL,pary=sys.argv[1],sys.argv[2],sys.argv[3:]
a,b=map(float,ZL.split(",")); g={"__name__":"x","ZEW":a,"WEW":b}; exec(compile(src,"s","exec"),g)
for w in pary:
    p,n,ha,la,hb,lb,h2,l2=w.split(";")
    with contextlib.redirect_stdout(io.StringIO()): o=g["main"](f,"^"+re.escape(p)+"$|^"+re.escape(n)+"$")
    P,N=o[p],o[n]
    print(p.split("/")[-1],"suma",round(abs(P[0]-N[0]),1),"ps; rzad A",round(P[2][f"{ha}"]-N[2][f"{la}"],1),"ps; rzad B",round(P[2][hb]-N[2][lb],1),"ps")
