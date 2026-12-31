"""Independent of pcbcraft: distances straight from the .kicad_pcb text."""
import re,sys,math,glob
def parse(t):
    st=[[]]
    for m in re.finditer(r'"((?:[^"\\]|\\.)*)"|([()])|([^\s()"]+)',t):
        if m.group(2)=='(': st.append([])
        elif m.group(2)==')': x=st.pop(); st[-1].append(x)
        else: st[-1].append(m.group(1) if m.group(1) is not None else m.group(3))
    return st[0][0]
def kids(n,k): return [x for x in n if isinstance(x,list) and x and x[0]==k]
def one(n,k): r=kids(n,k); return r[0] if r else None
def netname(n,nets):
    x=one(n,'net')
    if not x: return None
    return x[2] if len(x)>2 else nets.get(x[1],x[1])
def load(name):
    p=glob.glob(f'/usr/share/kicad/demos/**/{name}.kicad_pcb',recursive=True)[0]
    b=parse(open(p,encoding='utf8').read()); return b,{x[1]:x[2] for x in kids(b,'net') if len(x)>2}
def seg(p,a,b):
    dx,dy=b[0]-a[0],b[1]-a[1]; l=dx*dx+dy*dy
    t=0 if l==0 else max(0,min(1,((p[0]-a[0])*dx+(p[1]-a[1])*dy)/l))
    return math.hypot(p[0]-a[0]-t*dx,p[1]-a[1]-t*dy)
f=lambda n,k:(tuple(map(float,one(n,k)[1:3])))
# 1. farthest ground copper on multichannel_mixer
for name,at in (('multichannel_mixer',(90.02,154.14)),('StickHub',None)):
    b,nets=load(name); G=[]
    names=set()
    for v in kids(b,'via'):
        n=netname(v,nets); 
        if n and re.search(r'GND',n): G.append((f(v,'at'),float(one(v,'size')[1])/2,'via'))
    for fp in kids(b,'footprint'):
        a=one(fp,'at'); x,y=float(a[1]),float(a[2]); r=math.radians(float(a[3]) if len(a)>3 else 0)
        for pad in kids(fp,'pad'):
            n=netname(pad,nets)
            if pad[2]=='thru_hole' and n and re.search(r'GND',n):
                pa=one(pad,'at'); px,py=float(pa[1]),float(pa[2])
                G.append(((x+px*math.cos(r)+py*math.sin(r),y-px*math.sin(r)+py*math.cos(r)),0,'pad'))
    # every corner of every filled ground polygon
    worst=(0,)
    for z in kids(b,'zone'):
        n=one(z,'net_name'); n=n[1] if n else netname(z,nets)
        if not n or not re.search('GND',n): continue
        for fl in kids(z,'filled_polygon'):
            for q in kids(one(fl,'pts'),'xy'):
                p=(float(q[1]),float(q[2])); d=min(math.hypot(p[0]-g[0][0],p[1]-g[0][1]) for g in G)
                if d>worst[0]: worst=(round(d,2),p)
    print(name,len(G),'ground vias and pads; farthest corner of a fill:',worst)
    if at: print('   at',at,round(min(math.hypot(at[0]-g[0][0],at[1]-g[0][1]) for g in G),2))
# 2. CM5: nearest edge of two nets
b,nets=load('CM5_MINIMA_3'); E=[]
for k in ('gr_line','gr_arc','gr_rect','gr_circle'):
    for g in kids(b,k):
        if one(g,'layer')[1]!='Edge.Cuts': continue
        if k=='gr_line': E.append((f(g,'start'),f(g,'end')))
        elif k=='gr_arc':
            (x1,y1),(x2,y2),(x3,y3)=f(g,'start'),f(g,'mid'),f(g,'end')
            d=2*(x1*(y2-y3)+x2*(y3-y1)+x3*(y1-y2)); ux=((x1*x1+y1*y1)*(y2-y3)+(x2*x2+y2*y2)*(y3-y1)+(x3*x3+y3*y3)*(y1-y2))/d; uy=((x1*x1+y1*y1)*(x3-x2)+(x2*x2+y2*y2)*(x1-x3)+(x3*x3+y3*y3)*(x2-x1))/d
            r=math.hypot(x1-ux,y1-uy); a=[math.atan2(y-uy,x-ux) for x,y in((x1,y1),(x2,y2),(x3,y3))]
            s=(a[2]-a[0])%(2*math.pi)
            if (a[1]-a[0])%(2*math.pi)>s: s-=2*math.pi
            P=[(ux+r*math.cos(a[0]+s*i/40),uy+r*math.sin(a[0]+s*i/40)) for i in range(41)]; E+=list(zip(P,P[1:]))
        else: print('other edge',k)
for net in ('/CM5/PCIE_PI.CLK_N','/CM5/PCIE_PI.CLK_P','/USB_C.D_N','/USB_C.D_P','/CM5/ETH_PI.TRD3_N'):
    best=[]
    for s in kids(b,'segment'):
        if netname(s,nets)!=net or one(s,'layer')[1] not in('F.Cu','B.Cu'): continue
        a,c=f(s,'start'),f(s,'end'); w=float(one(s,'width')[1]); n=max(1,int(math.dist(a,c)/.05))
        for i in range(n+1):
            p=(a[0]+(c[0]-a[0])*i/n,a[1]+(c[1]-a[1])*i/n)
            d=min(seg(p,*e) for e in E)-w/2; best.append((round(d,2),tuple(round(v,2) for v in p),one(s,'layer')[1]))
    print(net,min(best) if best else None)
