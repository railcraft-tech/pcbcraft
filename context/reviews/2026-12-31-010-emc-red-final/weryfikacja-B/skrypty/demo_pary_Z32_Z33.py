"""Z32, Z33: zgłoszone pary na płytkach demonstracyjnych: czy sieć się rozgałęzia (więcej niż 2 końce) i czy liczba przelotek połówek się różni."""
from demo_statystyka import sexp,O
import json,glob,collections,math
g=lambda x,k:next((y for y in x if isinstance(y,list) and y[0]==k),None)
for b,f in (("CM5_MINIMA_3","cm5_minima/CM5_MINIMA_3"),("jetson-agx-thor-baseboard",)*2,("vme-wren",)*2):
    if "/" not in f: f=f+"/"+f
    d=sexp(open(f"/usr/share/kicad/demos/{f}.kicad_pcb",encoding="utf8").read()); nety={x[1]:x[2] for x in d if isinstance(x,list) and x[0]=="net" and len(x)>2}
    via=collections.Counter(); pady=collections.Counter()
    for x in d:
        if isinstance(x,list) and x[0]=="via": via[nety.get(g(x,"net")[1],g(x,"net")[1])]+=1
        if isinstance(x,list) and x[0]=="footprint":
            for y in x:
                if isinstance(y,list) and y[0]=="pad" and g(y,"net"): pady[g(y,"net")[-1]]+=1
    w=[x for x in json.load(open(O/(b+".json")))["findings"] if x.get("subtest")=="diff-pair-skew"]
    par=[(x["net"],x["message"].split(" and ")[1].split(" differ")[0],x["severity"],x["message"].split("by ")[1]) for x in w]
    rozg=[p for p in par if max(pady[p[0]],pady[p[1]])>2]; nier=[p for p in par if via[p[0]]!=via[p[1]]]
    print(f"{b}: zgłoszeń {len(par)}; w sieciach z więcej niż dwoma polami {len(rozg)}; z różną liczbą przelotek {len(nier)}"); [print("    ",p,"pól",pady[p[0]],pady[p[1]],"przelotek",via[p[0]],via[p[1]]) for p in (rozg+nier)[:8]]
    # pary przechodzące cicho mimo różnej liczby przelotek
    n=set(nety.values()) or set(via); ci=[a for a in n if a.endswith("_P") and a[:-2]+"_N" in n and via[a]!=via[a[:-2]+"_N"] and a not in {q for p in par for q in p[:2]}]
    print("     par _P/_N z różną liczbą przelotek bez zgłoszenia:",len(ci),ci[:5])
