"""T: harmonics_of with the frequency of the datasheet, and other questions to SpectrumLimits."""
from kibo import *
import math, random
def trace(peaks, start=150e3, stop=30e6, step=4.5e3, floor=30.0, bw=9e3):
    rows, f = [], start
    while f <= stop + 1:
        v = floor + 0.5 * math.sin(f / 7e4)
        for p, l in peaks: v = max(v, l - 3 * ((f - p) / (bw / 2)) ** 2 if abs(f - p) < 4 * bw else floor)
        rows.append((f, v)); f += step
    return rows
LIM = {"source": "47 CFR 15.107(a), 2026-12-28", "detector": "quasi-peak", "bandwidth": "9kHz", "bands": [
    {"from": "150kHz", "to": "500kHz", "limit": ["66dBuV", "56dBuV"]}, {"from": "500kHz", "to": "5MHz", "limit": "56dBuV"}, {"from": "5MHz", "to": "30MHz", "limit": "60dBuV"}]}
AV = {"source": "47 CFR 15.107(a), 2026-12-28", "detector": "average", "bandwidth": "9kHz", "bands": [
    {"from": "150kHz", "to": "500kHz", "limit": ["56dBuV", "46dBuV"]}, {"from": "500kHz", "to": "5MHz", "limit": "46dBuV"}, {"from": "5MHz", "to": "30MHz", "limit": "50dBuV"}]}
def case(name, title, rows, detector="quasi-peak", limits=None, freq="500kHz", unit="dBuV", bw="9kHz", swept=None, header="Frequency (Hz),Level (dBuV)", **more):
    print("###", title)
    b = Board(name, 2, 60, 40); b.zone("GND", "B.Cu"); b.part("U3", 20, 20, [("1", "VIN", -2, 0, .6, 1), ("2", "GND", 2, 0, .6, 1)], "Package_SO:SOIC-8", "BUCK")
    if freq: b.product = f"product:\n  frequencies:\n    U3: {freq}\n"
    d = b.save(sch=True); os.makedirs(d + "/tests/pcbcraft/traces", exist_ok=True)
    open(d + "/tests/pcbcraft/traces/a.csv", "w").write(header + "\n" + "\n".join(f"{f:.1f},{v:.2f}" for f, v in rows) + "\n")
    t = {"file": "traces/a.csv", "unit": unit, "detector": detector, "bandwidth": bw}
    if swept is not None: t["swept"] = swept
    o = b.run({"s": b.spec(type_="SpectrumLimits", trace=t, limits=limits or {"qp": LIM}, **more)})
    for t in o["tests"]: print("  ", t.get("subtest", "(whole test)"), t["status"], "|", " | ".join(t.get("notes", []))[:420])
    for x in o["findings"][:6]: print("     ", x["severity"], x["message"][:260])
    if not o["tests"]: print(b.err[:500])
if __name__ == "__main__":
    pk = lambda f0, l: [(f0 * n, l) for n in range(1, 21)]
    case("r13a", "converter really at 500 kHz, harmonics 12 dB above the limit, harmonics_of U3", trace(pk(500e3, 68)), harmonics_of="U3")
    for f in (498e3, 494e3, 490e3, 485e3, 460e3): case(f"r13b{int(f/1e3)}", f"converter really at {f/1e3:.0f} kHz ({(f/500e3-1)*100:+.1f} %), the same peaks", trace(pk(f, 68)), harmonics_of="U3")
    case("r13c", "485 kHz without harmonics_of", trace(pk(485e3, 68)))
    flat = lambda l, **k: trace([], floor=l, **k)
    print("\n##### edges of the comparison")
    case("r13d", "peak detector 10 dB above a quasi-peak limit (decides nothing)", trace([(1.0e6, 66)]), detector="peak")
    case("r13e", "peak detector below the average limit (passes both)", trace([(1.0e6, 40)], floor=20), detector="peak", limits={"qp": LIM, "av": AV})
    case("r13f", "average trace against quasi-peak limit: below says nothing", trace([(1.0e6, 50)]), detector="average")
    case("r13g", "a line exactly at 500 kHz with 57 dBuV: limit 56 there", trace([(500e3, 57)], start=150e3, step=2.5e3))
    case("r13h", "rows in random order", (lambda r: (random.Random(1).shuffle(r), r)[1])(trace([(1.0e6, 68)])))
    case("r13i", "a hole of 100 kHz in the trace, where the peak would be", [p for p in trace([(1.0e6, 68)]) if not .95e6 < p[0] < 1.05e6])
    case("r13j", "ends at 25 MHz", trace([], stop=25e6))
    case("r13k", "steps of 40 kHz with 9 kHz bandwidth", trace([], step=40e3))
    case("r13l", "unit dBm: -47 dBm = 60 dBuV above 56", [(f, v - 107) for f, v in trace([(1.0e6, 60)])], unit="dBm")
    case("r13m", "1 kHz bandwidth, narrowband 52 dBuV, limit 56 with 9 kHz: 52 + 19 dB may be above", trace([(1.0e6, 52)], step=500, bw=1e3), bw="1kHz")
    case("r13n", "120 kHz bandwidth, 50 dBuV below 56: higher bandwidth can only read more", trace([], floor=50, step=50e3), bw="120kHz")
    case("r13o", "interpolation: 250 kHz limit = 66 - 10*log(250/150)/log(500/150) = 61.76; 62 there", trace([(250.5e3, 62)]))
    case("r13p", "the same with 61.5", trace([(250.5e3, 61.5)]))
