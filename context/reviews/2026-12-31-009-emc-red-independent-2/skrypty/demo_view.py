import json, sys, glob
sub = sys.argv[1]; n = int(sys.argv[2]) if len(sys.argv) > 2 else 4
for f in sorted(glob.glob("/dev/shm/emcrev3/work/demo_*.json")):
    o = json.load(open(f)); t = next((t for t in o["tests"] if t["subtest"] == sub), None)
    fs = [x for x in o["findings"] if x["subtest"] == sub]
    print("==", f.split("demo_")[1][:-5], t["status"], len(fs), "|", "; ".join(t.get("notes", []))[:200])
    for x in fs[:n]: print("   ", x.get("severity", x.get("status")), x["message"][:230])
