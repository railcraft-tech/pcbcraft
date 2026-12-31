"""Z07, Z24, Z26-Z28 na płytkach demonstracyjnych: własny rozbiór plików i własne odtworzenie reguł nazw."""
from demo_statystyka import plytka
import glob,re,math,collections,pathlib,multiprocessing as mp,json
lisc=lambda n:next((x for x in reversed(n.split("/")) if x.strip()),n)
QU="EN ENABLE SHDN PG PGOOD POK PWRGD DET DETECT SENSE SNS FB MON CTRL CTL ADC FLT FAULT ALERT OK SEL".split()
CLK="CLK CLOCK SCLK MCLK BCLK REFCLK SCK XTAL OSC XIN XOUT".split()
def slowa(n): return [x.upper() for x in re.split(r"[^0-9A-Za-z]+",lisc(n)) if x]
def zegar(n): return any(p==t or (p.startswith(t) and p[len(t):len(t)+1].isdigit()) for p in slowa(n) for t in CLK)
def masa(n): return any("GND" in t or t in("0V","GROUND","EARTH") or re.fullmatch(r"[ADP]?VSS(A|D|IO|Q|\d*)",t) for t in slowa(n))
def tok(n): return [x.strip(".").upper() for x in re.split(r"[^0-9A-Za-z.]+",lisc(n)) if x.strip(".")]
def zas(n):
    if masa(n): return False
    t=tok(n)
    if any(re.sub(r"\d+$","",x) in QU for x in t): return False
    return lisc(n).strip().startswith("+") or any(re.fullmatch(r"(PP|[VPN])?\d+(\.\d+V|V\d*)[A-Z]{0,3}",x) and not re.fullmatch(r"0V0*",x) or re.match(r"[ADP]?(VCC|VDD|VEE)",x) or re.fullmatch(r"[ADP]?V?(VIN|VBUS|VBAT|VSYS|VMOT|IN|BUS)(T|\d*)",x) and "V" in x for x in t)
def para(n):
    for a,b in(("_P","_N"),("_DP","_DM"),("_DP","_DN"),("_D+","_D-")):
        if n.endswith(a): return n[:-len(a)]+b
    return None
def rownolegle(seg,skok=.6):   # pary sieci sygnałowych na warstwach zewnętrznych: suma długości biegu obok siebie i najdłuższy odcinek
    S=[s for s in seg if s[1] in("F.Cu","B.Cu") and s[0] and not masa(s[0]) and not zas(s[0]) and math.hypot(s[4]-s[2],s[5]-s[3])>.05]
    siat=collections.defaultdict(list); K=3.
    for i,s in enumerate(S):
        for x in range(int(min(s[2],s[4])//K)-0,int(max(s[2],s[4])//K)+1):
            for y in range(int(min(s[3],s[5])//K),int(max(s[3],s[5])//K)+1): siat[(s[1],x,y)].append(i)
    par=collections.defaultdict(float); naj=collections.defaultdict(float); widz=set()
    for l in siat.values():
        for q,i in enumerate(l):
            for j in l[q+1:]:
                if S[i][0]==S[j][0] or (i,j) in widz: continue
                widz.add((i,j)); a,b=S[i],S[j]; L=math.hypot(a[4]-a[2],a[5]-a[3]); ux,uy=(a[4]-a[2])/L,(a[5]-a[3])/L; M=math.hypot(b[4]-b[2],b[5]-b[3])
                if abs(ux*(b[5]-b[3])-uy*(b[4]-b[2]))/M>.02: continue
                d=abs(ux*(b[3]-a[3])-uy*(b[2]-a[2]))-(a[6]+b[6])/2
                if d>=skok or d<=0: continue
                p,r=sorted((ux*(b[2]-a[2])+uy*(b[3]-a[3]),ux*(b[4]-a[2])+uy*(b[5]-a[3]))); w=min(L,r)-max(0,p)
                if w>0: k=(a[1],)+tuple(sorted((a[0],b[0]))); par[k]+=w; naj[k]=max(naj[k],w if min(L,M)>=5 else 0)
    return {k:(par[k],naj[k]) for k in par}
def jedna(f):
    nety,war,seg,stref=plytka(f); n=[x for x in {s[0] for s in seg}|{b for _,b in stref} if x]
    o={"plytka":pathlib.Path(f).stem,"warstw":len(war)}
    zl=[x for x in n if re.search("CLK|CLOCK|SCK|XTAL|OSC",lisc(x).upper())]
    o["zegary_z_nazwy"]=len(zl); o["zegary_pominiete"]=sorted(lisc(x) for x in zl if not zegar(x) or zas(x))
    dod=[]
    for x in n:
        L=lisc(x).upper()
        for a,b in(("DP","DM"),("DP","DN"),("D+","D-"),("P","N"),("H","L"),("+","-"),("_P","_N")):
            for m in re.finditer(re.escape(a),L):
                y=lisc(x)[:m.start()]+(b if lisc(x)[m.start()].isupper() or not a[0].isalpha() else b.lower())+lisc(x)[m.end():]
                if re.search(r"USB|D[+-]|TX|RX|CAN|485|ETH|HDMI|LVDS|PCIE|CLK|DP|TD|RD|MDI|SS|CSI|DSI",L) and y!=lisc(x) and x[:len(x)-len(lisc(x))]+y in nety.values(): dod.append((lisc(x),y))
    o["pary"]=len({frozenset(p) for p in dod}); o["pary_pominiete"]=sorted({p for p in dod if not(para(p[0])==p[1]) and not (p[0].endswith("+") and p[1].endswith("-"))})
    o["napiecie_w_sygnale"]=sorted(lisc(x) for x in n if zas(x) and re.search(r"SCL|SDA|CLK|TX|RX|IRQ|INT|SPI|MISO|MOSI|PWM|TACH|UART|GPIO|RST|RESET|_ID|LED|BOOT|PHASE|_SW\b|ISET|SYNC|FLG|DIS|PEN|BAD",lisc(x).upper()))
    o["wezly_sw"]=sorted(lisc(x) for x in n if re.search(r"(^|[^A-Z])(V?SW|LX|PH|PHASE|VLX)\d*([^A-Z0-9]|$)",lisc(x).upper()))
    o["plaszczyzny"]={w:sorted(((round(a),k) for (l,k),a in stref.items() if l==w),reverse=True)[:2] for w in war}
    r=rownolegle(seg); d5=[v for v in r.values() if v[0]>=5]; o["pary_rown_5mm"]=len(d5); o["bez_odcinka_5mm"]=sum(v[1]==0 for v in d5); o["bez_5mm_a_ponad_10"]=sum(v[1]==0 and v[0]>=10 for v in d5)
    return o
if __name__=="__main__":
    pl=[p for p in sorted(glob.glob("/usr/share/kicad/demos/**/*.kicad_pcb",recursive=True)) if "unrouted" not in p]
    with mp.Pool(6) as p: w=p.map(jedna,pl,chunksize=1)
    for o in w:
        print("###",o["plytka"],"warstw",o["warstw"]); 
        for k,v in o.items():
            if k not in("plytka","warstw") and v: print("   ",k,":",str(v)[:900])
    a,b,c=(sum(o[k] for o in w) for k in("pary_rown_5mm","bez_odcinka_5mm","bez_5mm_a_ponad_10")); print(f"RAZEM Z07: par sieci biegnących obok siebie >=5 mm (odstęp <0,6 mm): {a}; bez odcinka >=5 mm: {b} ({b/a*100:.1f} %); z nich ponad 10 mm: {c}")
