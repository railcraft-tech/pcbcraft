"""Statystyka na publicznych płytkach demonstracyjnych KiCada: werdykty reguł, nazwy sieci (Z26-Z28), równoległe pary (Z07), warstwy odniesienia (Z24)."""
import json,glob,re,math,collections,pathlib,sys
from plyta import ROBOCZY
O=ROBOCZY.parent/"demo"
def sexp(s):   # szybki rozbiór tylko potrzebnych wyrażeń najwyższego poziomu
    tok=re.compile(r'"(?:\\.|[^"\\])*"|[()]|[^\s()]+'); stos=[[]]
    for m in tok.finditer(s):
        t=m.group()
        if t=="(": stos.append([])
        elif t==")": x=stos.pop(); stos[-1].append(x)
        else: stos[-1].append(t[1:-1] if t[0]=='"' else t)
    return stos[0][0]
def plytka(f):
    s=open(f,encoding="utf8").read(); d=sexp(s); nety={x[1]:x[2] for x in d if isinstance(x,list) and x[0]=="net" and len(x)>2}
    g=lambda x,k:next((y for y in x if isinstance(y,list) and y[0]==k),None)
    nazwa=lambda n: nety.get(n,n)
    war=[x[1] for x in g(d,"layers")[1:] if x[1].endswith(".Cu")]
    seg=[]; stref=collections.defaultdict(float)
    for x in d:
        if not isinstance(x,list): continue
        if x[0]=="segment": a,b=g(x,"start"),g(x,"end"); seg.append((nazwa(g(x,"net")[1]),g(x,"layer")[1],float(a[1]),float(a[2]),float(b[1]),float(b[2]),float(g(x,"width")[1])))
        if x[0]=="zone" and not g(x,"keepout"):
            n=(g(x,"net_name") or ["",""])[1] or nazwa((g(x,"net") or ["",""])[1])
            for p in x:
                if isinstance(p,list) and p[0]=="filled_polygon":
                    q=[(float(z[1]),float(z[2])) for z in g(p,"pts")[1:] if z[0]=="xy"]
                    stref[(g(p,"layer")[1],n)]+=abs(sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(q,q[1:]+q[:1])))/2
    return nety,war,seg,stref
if __name__=="__main__":
    pl=[p for p in sorted(glob.glob("/usr/share/kicad/demos/**/*.kicad_pcb",recursive=True)) if "unrouted" not in p]
    print("### werdykty reguł"); razem=collections.Counter()
    for p in pl:
        j=json.loads((O/(pathlib.Path(p).stem+".json")).read_text())
        if "tests" not in j: print(pathlib.Path(p).stem,str(j)[:200]); continue
        st={t.get("subtest"):t["status"] for t in j["tests"]}
        for k,v in st.items(): razem[(k,v)]+=1
        print(f"  {pathlib.Path(p).stem[:28]:28s}"," ".join(f"{k}:{v[0]}" for k,v in st.items() if v not in("skipped",)))
    for k in sorted({k for k,_ in razem}): print("  ",k,{v:c for (q,v),c in razem.items() if q==k})
