"""Z01-Z06, P04-P07: próby na SpectrumLimits i harmonic-limits (pcbcraft tests single-run)."""
import json, os, subprocess, math, sys
BIN = os.environ.get("PCBCRAFT_BIN", "/dev/shm/emcver-a/target/debug/pcbcraft")
D = "/dev/shm/emcver-a/work/widmo"
os.makedirs(D, exist_ok=True)
open(D + "/pcbcraft.yaml", "w").write("{}\n")


def sl(points, bands, det="peak", bw="9kHz", ldet="quasi-peak", lbw="9kHz", swept=False, unit="dBµV", factors=None, yaml="{}\n", **more):
    open(D + "/t.csv", "w").write("\n".join(f"{f},{l}" for f, l in points) + "\n")
    open(D + "/pcbcraft.yaml", "w").write(yaml)
    tr = {"file": "t.csv", "unit": unit, "detector": det, "bandwidth": bw}
    if swept: tr["swept"] = True
    if factors: tr["factors"] = factors
    spec = {"trace": tr, "limits": {"l": {"source": "x", "detector": ldet, "bandwidth": lbw,
            "bands": [{"from": a, "to": b, "limit": c} for a, b, c in bands]}}, **more}
    p = subprocess.run([BIN, "tests", "single-run", "SpectrumLimits", "--format", "json"], cwd=D, input=json.dumps(spec), capture_output=True, text=True)
    try:
        o = json.loads(p.stdout)
    except Exception:
        return "BŁĄD", p.stdout[:300] + p.stderr[:400]
    t = o["tests"][0]
    m = [f["severity"] + ("/noResult" if f.get("noResult") else "") + ": " + f["message"] for f in o["findings"]]
    n = [x for x in t.get("notes", []) if "smallest" in x or "only" in x or "harmonic" in x]
    return t["status"] + (" (bez wyniku)" if t.get("noResult") else ""), m, n


def say(name, r):
    print(f"{name}: {r[0]}")
    for part in r[1:]:
        for t in (part if isinstance(part, list) else [part]):
            print("    ", t[:230])


if __name__ == "__main__":
    print("== Z01 granica pasm a from/to")
    B = [("500kHz", "5MHz", "56dBµV"), ("5MHz", "30MHz", "60dBµV")]
    pts = [(4.996e6 + i * 1e3, 30) for i in range(9)]
    pts[4] = (5e6, 58)
    say("4,996-5,004", sl(pts, B, det="quasi-peak", **{"from": "4.996MHz", "to": "5.004MHz"}))
    say("5,000-5,004", sl(pts, B, det="quasi-peak", **{"from": "5MHz", "to": "5.004MHz"}))
    say("4,996-5,000", sl(pts, B, det="quasi-peak", **{"from": "4.996MHz", "to": "5MHz"}))
    print("== Z02 współczynnik między punktami przy swept")
    open(D + "/k.csv", "w").write("1000000,0\n1500000,10\n2000000,0\n")
    say("swept", sl([(1e6, 49), (2e6, 49)], [("1MHz", "2MHz", "50dBµV")], swept=True, factors={"k": {"file": "k.csv"}}))
    print("== Z03 harmonics_of i szerokie RBW")
    H = [("45Hz", "55Hz", "50dBµV"), ("95Hz", "105Hz", "50dBµV"), ("145Hz", "155Hz", "50dBµV")]
    say("RBW 120 Hz", sl([(100, 40)], H, bw="120Hz", lbw="120Hz", ldet="peak", harmonics_of="50Hz"))
    say("RBW 10 Hz", sl([(100, 40)], H, bw="10Hz", lbw="10Hz", ldet="peak", harmonics_of="50Hz"))
    say("RBW 90 Hz", sl([(100, 40)], H, bw="90Hz", lbw="90Hz", ldet="peak", harmonics_of="50Hz"))
    for f in (250e3, 500e3):
        # realistyczny: 150 kHz-30 MHz, RBW 9 kHz, ślad swept 1000 punktów: czy sąsiednia harmoniczna może być zaliczona cudzym punktem?
        n = 401
        tr = [(150e3 * (200 ** (i / (n - 1))), 40) for i in range(n)]
        say(f"swept 401 pkt, {f/1e3:.0f} kHz", sl(tr, [("150kHz", "30MHz", "50dBµV")], swept=True, harmonics_of=f))
    print("== Z05 tolerancja oscylatora w harmonics_of (RBW 9 kHz, punkty co 4 kHz)")
    for f0 in (500e3, 495.6e3, 495e3, 490e3, 487e3, 485e3, 480e3):
        tr = []
        f = 150e3
        while f <= 5e6:
            k = max(1, round(f / f0)); d = abs(f - k * f0)
            tr.append((f, 68 if d <= 4.5e3 else 30)); f += 4e3
        r = sl(tr, [("150kHz", "5MHz", "56dBµV")], det="quasi-peak", yaml="product:\n  frequencies:\n    U3: 500kHz\n", harmonics_of="U3")
        print(f"   prawdziwe {f0/1e3:.1f} kHz: {r[0]}; {len(r[1])} zgł.; {r[2][:1]}")
    r = sl(tr, [("150kHz", "5MHz", "56dBµV")], det="quasi-peak", yaml="product:\n  frequencies:\n    U3: 500kHz\n")
    print("   480 kHz bez harmonics_of:", r[0], len(r[1]))
    print("== P04 jednostki")
    for v, un, z in ((0, "dBm", None), (1, "V", None), (1, "mV", None), (1, "µV", None)):
        r = sl([(1e6, v)], [("0.99MHz", "1.01MHz", "200dBµV")], unit=un, det="peak", ldet="peak", bw="100kHz", lbw="100kHz")
        print("  ", v, un, r[2][:1])
    print("== P07 log interpolacja: 66..56 dBµV 150..500 kHz w 273,86 kHz = 61")
    say("środek geometryczny", sl([(273861.3, 60)], [("150kHz", "500kHz", ["66dBµV", "56dBµV"])], det="peak", ldet="peak", bw="1MHz", lbw="1MHz"))
    say("luka", sl([(1e6, 40), (1.01e6, 40)], [("1MHz", "1.01MHz", "50dBµV")]))
    say("bez luki 4,5 kHz", sl([(1e6 + 4.5e3 * i, 40) for i in range(4)], [("1MHz", "1.0135MHz", "50dBµV")]))
    say("stopień, swept", sl([(4.9e6, 58), (5.1e6, 58)], B, swept=True, det="peak", ldet="peak", **{"from": "4.9MHz", "to": "5.1MHz"}))
