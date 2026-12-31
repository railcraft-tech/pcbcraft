"""Z26, Z09, Z24...: EMCValidator na kopiach płytek demonstracyjnych; liczba zgłoszeń `decoupling` na sieciach, które nie są zasilaniem."""
import json, os, re, shutil, subprocess, sys, glob
from concurrent.futures import ThreadPoolExecutor
BIN = "/dev/shm/emcver-a/target/debug/pcbcraft"; W = "/dev/shm/emcver-a/work/demo"
def one(path):
    name = os.path.splitext(os.path.basename(path))[0].replace(" ", "_"); d = f"{W}/{name}"
    shutil.rmtree(d, ignore_errors=True); shutil.copytree(os.path.dirname(path), d); os.makedirs(d + "/tests/pcbcraft", exist_ok=True)
    pro = [os.path.basename(p) for p in glob.glob(f"{d}/*.kicad_pro")]
    want = os.path.splitext(os.path.basename(path))[0] + ".kicad_pro"
    if want not in pro: return name, "brak projektu"
    open(d + "/pcbcraft.yaml", "w").write("{}\n")
    json.dump({"type": "EMCValidator", "spec": {"project": "../../" + want}}, open(d + "/tests/pcbcraft/emc.json", "w"))
    try: p = subprocess.run([BIN, "tests", "run", "--name", "emc", "--format", "json"], cwd=d, capture_output=True, text=True, timeout=500, env=dict(os.environ, TMPDIR="/dev/shm/emcver-a/tmp"))
    except subprocess.TimeoutExpired: return name, "za długo"
    try: o = json.loads(p.stdout)
    except Exception: return name, (p.stdout + p.stderr)[:300]
    json.dump(o, open(f"{W}/{name}.json", "w")); return name, {t.get("subtest"): t["status"] for t in o["tests"]}
if __name__ == "__main__":
    os.makedirs(W, exist_ok=True)
    boards = [b for b in sorted(glob.glob("/usr/share/kicad/demos/**/*.kicad_pcb", recursive=True)) if not sys.argv[1:] or re.search(sys.argv[1], b)]
    with ThreadPoolExecutor(3) as ex:
        for n, r in ex.map(one, boards): print(n, r, flush=True)
