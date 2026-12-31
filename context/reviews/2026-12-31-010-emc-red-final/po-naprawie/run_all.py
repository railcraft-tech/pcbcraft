"""run_all.py <program> <out.json> [check…]: EMCValidator on every KiCad demo, eight at a time."""
import glob, json, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
program, out, *only = sys.argv[1:]
CHECKS = ["ground-plane","decoupling","io-filtering","switching-copper","converter-loop","clock-routing","via-stitching","board-edge","return-path","crosstalk","esd-path","port-protection","inductor-leakage","diff-pair-skew","pair-impedance","stackup","cavity-resonance"]
off = {"pair-impedance", "converter-loop"} if not only else set(CHECKS) - set(only)
def one(pro):
    spec = {"project": pro, "checks": {name: {"enabled": False} for name in off}}
    start = time.time()
    done = subprocess.run([program, "tests", "single-run", "EMCValidator", "--format", "json"], input=json.dumps(spec), capture_output=True, text=True)
    try: data = json.loads(done.stdout)
    except Exception: return pro, {"error": (done.stdout + done.stderr)[:600]}
    return pro, {"seconds": round(time.time() - start, 1), "tests": data["tests"], "findings": data.get("findings", [])}
pros = sorted(p for p in glob.glob("/usr/share/kicad/demos/**/*.kicad_pro", recursive=True) if glob.glob(p[:-4] + "_pcb"))
with ThreadPoolExecutor(8) as pool: found = dict(pool.map(one, pros))
json.dump(found, open(out, "w"), indent=1)
