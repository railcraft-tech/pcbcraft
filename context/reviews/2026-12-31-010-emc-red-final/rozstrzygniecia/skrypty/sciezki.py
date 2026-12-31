"""Własna rachuba do Z33: suma długości wszystkich ścieżek sieci wobec najkrótszej drogi między polami dwóch części."""
import sys,re,heapq,math,collections,itertools
def sexp(s):
    tok=re.finditer(r'"((?:[^"\\]|\\.)*)"|([()])|([^\s()"]+)',s); st=[[]]
    for m in tok:
        if m.group(2)=="(": st.append([])
        elif m.group(2)==")": x=st.pop(); st[-1].append(x)
        else: st[-1].append(m.group(1) if m.group(1) is not None else m.group(3))
    return st[0][0]
def one(x,k):
    for y in x:
        if isinstance(y,list) and y and y[0]==k: return y
def main(f,wzor):
    b=sexp(open(f,encoding="utf8").read()); nets={}
    for y in b:
        if isinstance(y,list) and y[0]=="net": nets[y[1]]=y[2] if len(y)>2 else y[1]
    def nn(y):
        n=one(y,"net"); 
        if not n: return ""
        return n[2] if len(n)>2 else nets.get(n[1],n[1])
    seg=collections.defaultdict(list); via=collections.defaultdict(list); pad=collections.defaultdict(list)
    for y in b:
        if not isinstance(y,list): continue
        if y[0] in("segment","arc"):
            a=tuple(map(float,one(y,"start")[1:3])); c=tuple(map(float,one(y,"end")[1:3])); L=math.dist(a,c)
            if y[0]=="arc":
                m=tuple(map(float,one(y,"mid")[1:3])); 
                A,B,C=math.dist(m,c),math.dist(a,c),math.dist(a,m); s=(A+B+C)/2; ar=math.sqrt(max(s*(s-A)*(s-B)*(s-C),0))
                if ar>1e-9:
                    R=A*B*C/(4*ar); cosm=(A*A+C*C-B*B)/(2*A*C); th=2*(math.pi-math.acos(max(-1,min(1,cosm)))); L=R*th
            seg[nn(y)].append((a,c,one(y,"layer")[1],L,float(one(y,"width")[1])))
        elif y[0]=="via": via[nn(y)].append((tuple(map(float,one(y,"at")[1:3])),float(one(y,"size")[1])/2))
        elif y[0]=="footprint":
            at=list(map(float,one(y,"at")[1:])); rot=math.radians(at[2] if len(at)>2 else 0)
            ref=next((p[2] for p in y if isinstance(p,list) and p[0]=="property" and p[1]=="Reference"),"?")
            for p in y:
                if isinstance(p,list) and p[0]=="pad" and nn(p):
                    px,py=map(float,one(p,"at")[1:3]); sz=list(map(float,one(p,"size")[1:3]))
                    X=at[0]+px*math.cos(rot)+py*math.sin(rot); Y=at[1]-px*math.sin(rot)+py*math.cos(rot)
                    th=p[2]=="thru_hole"; pad[nn(p)].append((ref,p[1],(X,Y),max(sz)/2,None if th else [l for l in one(p,"layers")[1:] if l.endswith(".Cu")]))
    out={}
    for n in sorted(seg):
        if not re.search(wzor,n): continue
        S=seg[n]; N=len(S)*2; g=collections.defaultdict(list)
        pts=[(s[0],s[2],s[4]) for s in S for _ in (0,)]; pts=[]
        for s in S: pts+= [(s[0],s[2],s[4]),(s[1],s[2],s[4])]
        for i,s in enumerate(S): g[2*i].append((2*i+1,s[3])); g[2*i+1].append((2*i,s[3]))
        for i,j in itertools.combinations(range(N),2):
            if pts[i][1]==pts[j][1] and math.dist(pts[i][0],pts[j][0])<=max(pts[i][2],pts[j][2])/2: g[i].append((j,0)); g[j].append((i,0))
        # koniec ścieżki na boku innej (trójnik)
        k=N
        for i in range(N):
            for q,s in enumerate(S):
                if q==i//2 or s[2]!=pts[i][1]: continue
                a,c=s[0],s[1]; L=math.dist(a,c)
                if L==0: continue
                t=((pts[i][0][0]-a[0])*(c[0]-a[0])+(pts[i][0][1]-a[1])*(c[1]-a[1]))/L/L
                if 0<t<1 and math.dist(pts[i][0],(a[0]+t*(c[0]-a[0]),a[1]+t*(c[1]-a[1])))<=s[4]/2:
                    g[i]+= [(2*q,t*s[3]),(2*q+1,(1-t)*s[3])]; g[2*q].append((i,t*s[3])); g[2*q+1].append((i,(1-t)*s[3]))
        for v,r in via[n]:
            for i in range(N):
                if math.dist(pts[i][0],v)<=r: g[k].append((i,0)); g[i].append((k,0))
            k+=1
        P={}
        for ref,num,xy,r,ly in pad[n]:
            for i in range(N):
                if math.dist(pts[i][0],xy)<=r and (ly is None or pts[i][1] in ly or "*.Cu" in ly): g[k].append((i,0)); g[i].append((k,0))
            for v,rv in via[n]: pass
            P.setdefault(ref,[]).append((num,k)); k+=1
        def dj(s):
            D={s:0}; h=[(0,s)]
            while h:
                d,x=heapq.heappop(h)
                if d>D[x]: continue
                for y,w in g[x]:
                    if d+w<D.get(y,1e9): D[y]=d+w; heapq.heappush(h,(d+w,y))
            return D
        drogi={}
        for a,c in itertools.combinations(sorted(P),2):
            for na,ka in P[a]:
                D=dj(ka)
                for nc,kc in P[c]:
                    if kc in D: drogi[f"{a}.{na}-{c}.{nc}"]=round(D[kc],2)
        out[n]=(round(sum(s[3] for s in S),2),len(via[n]),drogi); print(n,"suma",out[n][0],"mm, przelotek",len(via[n]),"drogi",drogi)
    return out
if __name__=="__main__": main(sys.argv[1],sys.argv[2])
