"""Z53: jak wyglądają strefy zakazu w footprintach bibliotek KiCada (RF_Module, RF_Antenna)."""
import glob,re
def zony(s):
    for m in re.finditer(r'\(zone\b',s):
        i=m.start(); g=0
        for j in range(i,len(s)):
            g+=(s[j]=="(")-(s[j]==")")
            if g==0: break
        yield s[i:j+1]
licz={"bez strefy":0,"wspolna F+B":0,"osobne rowne":0,"osobne rozne":0,"jednostronna":0}; przyklady={}
for f in sorted(glob.glob("/usr/share/kicad/footprints/RF_Module.pretty/*.kicad_mod")+glob.glob("/usr/share/kicad/footprints/RF_Antenna.pretty/*.kicad_mod")):
    s=open(f).read(); z=[]
    for b in zony(s):
        if "keepout" not in b or not re.search(r"\((tracks|copperpour) not_allowed",b): continue
        l=re.search(r"\(layers? ([^)]*)\)",b).group(1); pts=tuple(re.findall(r"\(xy ([-\d.]+) ([-\d.]+)\)",b))
        z.append((l,pts))
    F={p for l,p in z if "F.Cu" in l or "*.Cu" in l or "F&B" in l}; B={p for l,p in z if "B.Cu" in l or "*.Cu" in l or "F&B" in l}
    k="bez strefy" if not z else "wspolna F+B" if F&B and any(("B.Cu" in l and "F.Cu" in l) or "*.Cu" in l or "F&B" in l for l,_ in z) else "osobne rowne" if F&B else "osobne rozne" if F and B else "jednostronna"
    licz[k]+=1; przyklady.setdefault(k,[]).append(f.split("/")[-1][:-10])
print(licz); [print(k,v[:12]) for k,v in przyklady.items() if k!="bez strefy"]
