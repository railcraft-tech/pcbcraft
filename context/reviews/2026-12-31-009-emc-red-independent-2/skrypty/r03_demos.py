"""T: how often a parallel run on a real board consists of pieces shorter than 5 mm. Public demo boards of KiCad.
Own measure: points every 0.2 mm along each track of an outer layer; for each net pair the length of A that has B beside it
(nearly parallel, edge gap below the limit of the test). 'whole' = that length >= 5 mm; 'by piece' = one pair of segments alone has >= 5 mm."""
import re, sys, math, glob, os, collections
import numpy as np
def read(f):
    name, seg, cur, copper, on = {}, [], None, 0, False
    for l in open(f, encoding="utf8"):
        if cur is None:
            i = l.find("(segment")
            if i < 0:
                if (m := re.match(r'^\s*\(net (\d+) "(.*)"\)\s*$', l)): name[m[1]] = m[2]
                if re.match(r'^\s*\(\d+ "?[^" ]+\.Cu"? ', l): copper += 1
                continue
            cur = l[i:]
        else: cur += l
        if cur.count("(") <= cur.count(")"):
            g = lambda k: re.search(r"\(" + k + r" ([^()]*)\)", cur)[1]
            m = re.search(r'\(net (?:(\d+)|"([^"]*)")', cur)
            if not m: cur = None; continue
            n = name.get(m[1], m[1]) if m[1] else m[2]
            seg.append((n, g("layer").strip('"'), *map(float, g("start").split()), *map(float, g("end").split()), float(g("width")))); cur = None
    return seg, copper
def stack(f):
    t = "".join(l for _, l in zip(range(4000), open(f, encoding="utf8")))
    m = re.search(r'\(layer "F\.Cu"\s*\(type "copper"\).*?\(layer "[^"]*"\s*\(type "[^"]*"\)(.*?)\(layer "(?:In1|B)\.Cu"', t, re.S)
    return sum(float(x) for x in re.findall(r"\(thickness ([\d.]+)", m[1])) if m else None
SKIP = re.compile(r"(^|[/_~{])(A|D|P|S)?GND|VCC|VDD|VSS|VBUS|VIN|VBAT|^\+|/\+|(^|[/_])\d+V\d*($|[/_])|unconnected", re.I)
def pairname(a, b):
    for x, y in (("P", "N"), ("+", "-"), ("DP", "DM"), ("DP", "DN")):
        for p, q in ((a, b), (b, a)):
            if p.endswith(x) and q.endswith(y) and p[:-len(x)] == q[:-len(y)]: return True
    return False
def run(f):
    seg, cu = read(f); h = stack(f) or (1.51 if cu <= 2 else 0.2)
    res, by = collections.defaultdict(float), collections.defaultdict(float)
    for side in ("F.Cu", "B.Cu"):
        S = [s for s in seg if s[1] == side and not SKIP.search(s[0]) and s[0]]
        if not S: continue
        nets = {n: i for i, n in enumerate(dict.fromkeys(s[0] for s in S))}; names = list(nets)
        P, U, W, N, I = [], [], [], [], []
        for k, (n, _, x1, y1, x2, y2, w) in enumerate(S):
            L = math.hypot(x2 - x1, y2 - y1)
            if L < 1e-3: continue
            m = max(1, round(L / 0.2)); t = (np.arange(m) + .5) / m
            P.append(np.c_[x1 + t * (x2 - x1), y1 + t * (y2 - y1)]); U.append(np.tile([(x2 - x1) / L, (y2 - y1) / L, L / m], (m, 1))); W += [w] * m; N += [nets[n]] * m; I += [k] * m
        P, U, W, N, I = np.vstack(P), np.vstack(U), np.array(W), np.array(N), np.array(I)
        reach = 3 * h + W.max(); cell = reach; G = collections.defaultdict(list)
        for i, c in enumerate(map(tuple, np.floor(P / cell).astype(int))): G[c].append(i)
        G = {c: np.array(v) for c, v in G.items()}
        for c, own in G.items():
            near = np.concatenate([G[k] for dx in (-1, 0, 1) for dy in (-1, 0, 1) if (k := (c[0] + dx, c[1] + dy)) in G])
            d = P[near][None] - P[own][:, None]; u = U[own][:, None]
            along, across = d[..., 0] * u[..., 0] + d[..., 1] * u[..., 1], np.abs(d[..., 1] * u[..., 0] - d[..., 0] * u[..., 1])
            par = np.abs(U[own][:, None, 0] * U[near][None, :, 1] - U[own][:, None, 1] * U[near][None, :, 0]) < 0.17
            gap = across - W[own][:, None] / 2 - W[near][None] / 2
            lim = 3 * h if cu > 2 else np.minimum(3 * h, 2 * np.maximum(W[own][:, None], W[near][None]))
            hit = par & (np.abs(along) <= 0.11) & (gap < lim - 1e-6) & (N[own][:, None] != N[near][None])
            a, b = np.nonzero(hit); seen = set()
            for i, j in zip(own[a], near[b]):
                key = (names[N[i]], names[N[j]], side)
                if (i, N[j]) not in seen: seen.add((i, N[j])); res[key] += U[i][2]
                by[key + (I[i], I[j])] += U[i][2]
    one = collections.defaultdict(float)
    for k, v in by.items(): one[k[:3]] = max(one[k[:3]], v)
    whole = {k: v for k, v in res.items() if k[0] < k[1] and v >= 5 and not pairname(k[0], k[1])}
    lost = {k: v for k, v in whole.items() if one[k] < 4.9}
    j = f"/dev/shm/emcrev3/work/demo_{os.path.basename(f)[:-10]}.json"; silent = "?"
    if os.path.exists(j):
        import json
        told = [m["message"] for m in json.load(open(j))["findings"] if "mm between the edges" in m["message"]]
        silent = sum(not any(m.startswith((f"{a} and {b} on", f"{b} and {a} on")) for m in told) for a, b in {k[:2] for k in lost})
    top = sorted(lost.items(), key=lambda x: -x[1])[:4]
    print(f"{os.path.basename(f)[:-10]:32s} layers {cu:2d} h {h:.2f} pairs >= 5 mm: {len(whole):5d}, of these no piece has 5 mm: {len(lost):4d} (net pairs that the tool names on no layer: {silent}); >= 10 mm and no piece has 5 mm: {sum(v >= 10 for v in lost.values()):3d}; longest " + "; ".join(f"{k[0]} | {k[1]} {v:.0f} mm (piece {one[k]:.1f})" for k, v in top[:3]), flush=True)
if __name__ == "__main__":
    from concurrent.futures import ProcessPoolExecutor as Pool
    fs = sorted(glob.glob("/dev/shm/emcrev3/demos/**/*.kicad_pcb", recursive=True), key=os.path.getsize)
    with Pool(8) as p: list(p.map(run, fs))
