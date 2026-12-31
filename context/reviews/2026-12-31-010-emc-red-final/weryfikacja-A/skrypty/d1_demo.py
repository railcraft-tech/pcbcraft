"""Z07, Z26, Z27: statystyka na płytkach demonstracyjnych KiCada (tylko odczyt). Własny odczyt ścieżek, reguły progów jak w dokumentacji."""
import re, glob, math, sys, os
from collections import defaultdict
SEG = re.compile(r'\(segment\s+\(start ([-\d.]+) ([-\d.]+)\)\s+\(end ([-\d.]+) ([-\d.]+)\)\s+\(width ([\d.]+)\)\s+(?:\(locked yes\)\s+)?\(layer "([^"]+)"\)\s+\(net (?:(\d+)|"((?:[^"\\]|\\.)*)")')
NET = re.compile(r'\(net (\d+) "((?:[^"\\]|\\.)*)"\)')
POWER = re.compile(r'(^|[/_\-])(GND\w*|VSS|VCC\w*|VDD\w*|VBUS|VIN|VBAT|AGND|DGND|PGND|EARTH)($|[_\-])|^[/]?\+|\d+V\d*|\d+V$|GND', re.I)
def load(path):
    s = open(path, encoding="utf8", errors="replace").read()
    nets = dict(NET.findall(s))
    segs = []
    for x1, y1, x2, y2, w, layer, i, n in SEG.findall(s):
        segs.append((float(x1), float(y1), float(x2), float(y2), float(w), layer, n or nets.get(i, i)))
    return s, segs
def overlap(a, b, limit):
    ax, ay, bx, by = a[:4]; L = math.hypot(bx - ax, by - ay)
    if L < 1e-6: return None
    ux, uy = (bx - ax) / L, (by - ay) / L
    M = math.hypot(b[2] - b[0], b[3] - b[1])
    if M < 1e-6 or abs((b[2] - b[0]) * uy - (b[3] - b[1]) * ux) / M > math.sin(math.radians(5)): return None
    p = [(b[0] - ax) * ux + (b[1] - ay) * uy, (b[2] - ax) * ux + (b[3] - ay) * uy]
    d = [abs(-(b[0] - ax) * uy + (b[1] - ay) * ux), abs(-(b[2] - ax) * uy + (b[3] - ay) * ux)]
    gap = min(d) - a[4] / 2 - b[4] / 2
    lo, hi = max(0, min(p)), min(L, max(p))
    return (lo, hi) if hi - lo > 1e-3 and gap < limit else None
def base(n): return re.sub(r'(_?[PN]|[+-]|_?D[PMN])$', '', n)
total = missed = 0; tpairs = 0
if __name__ == "__main__":
    for path in sorted(glob.glob("/usr/share/kicad/demos/**/*.kicad_pcb", recursive=True)):
        s, segs = load(path)
        layers = len(set(re.findall(r'"((?:F|B|In\d+)\.Cu)" (?:signal|power|mixed)', s))) or 2
        long = miss = 0
        for layer in ("F.Cu", "B.Cu"):
            own = [x for x in segs if x[5] == layer and not POWER.search(x[6])]
            cell = 5.0; grid = defaultdict(list)
            for i, a in enumerate(own):
                for cx in range(int(min(a[0], a[2]) // cell) - 0, int(max(a[0], a[2]) // cell) + 1):
                    for cy in range(int(min(a[1], a[3]) // cell), int(max(a[1], a[3]) // cell) + 1): grid[cx, cy].append(i)
            near = defaultdict(lambda: defaultdict(list)); best = defaultdict(float); done = set()
            for (cx, cy), idx in grid.items():
                around = idx + [j for dx, dy in ((1, 0), (0, 1), (1, 1), (1, -1)) for j in grid.get((cx + dx, cy + dy), ())]
                for i in idx:
                    for j in around:
                        if i == j or (min(i, j), max(i, j)) in done: continue
                        a, b = own[i], own[j]
                        if a[6] == b[6]: continue
                        done.add((min(i, j), max(i, j)))
                        limit = 0.6 if layers > 2 else 2 * max(a[4], b[4])
                        if max(abs(a[0] + a[2] - b[0] - b[2]), abs(a[1] + a[3] - b[1] - b[3])) / 2 > (math.hypot(a[2]-a[0], a[3]-a[1]) + math.hypot(b[2]-b[0], b[3]-b[1])) / 2 + 2: continue
                        o = overlap(a, b, limit)
                        if not o: continue
                        key = tuple(sorted((a[6], b[6])))
                        if base(key[0]) == base(key[1]): continue
                        if a[6] == key[0]: near[key][i].append(o)
                        else:
                            r = overlap(b, a, limit)
                            if r: near[key][j].append(r)
                        la, lb = math.hypot(a[2]-a[0], a[3]-a[1]), math.hypot(b[2]-b[0], b[3]-b[1])
                        if la >= 5 and lb >= 5: best[key] = max(best[key], o[1] - o[0])
            for key, per in near.items():
                total_len = 0
                for iv in per.values():
                    iv.sort(); end = -1
                    for lo, hi in iv: total_len += max(0, hi - max(lo, end)); end = max(end, hi)
                if total_len >= 5:
                    long += 1; miss += best[key] < 5
        print(f"{os.path.basename(path):45} warstw {layers:2} odcinków {len(segs):6} par sieci obok siebie >=5 mm: {long:5}, bez odcinka 5 mm: {miss:4}")
        total += long; missed += miss
    print(f"razem {total}, pominięte {missed} = {100 * missed / max(total, 1):.1f} %")
