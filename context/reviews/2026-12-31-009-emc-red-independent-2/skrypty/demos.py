"""EMCValidator with default settings on the demo boards of KiCad."""
import glob, json, os, subprocess, sys, time
BIN = "/dev/shm/emcrev3/target/release/pcbcraft"
root = "/dev/shm/emcrev3/demos"
rows = {}
for pro in sorted(glob.glob(root + "/**/*.kicad_pro", recursive=True)):
    pcb = pro.replace(".kicad_pro", ".kicad_pcb")
    if not os.path.exists(pcb): continue
    d = os.path.dirname(pro); name = os.path.basename(pro)[:-10]
    os.makedirs(d + "/tests/emc_" + name, exist_ok=True)
    checks = {"pair-impedance": {"enabled": False}}
    json.dump({"type": "EMCValidator", "spec": {"project": "../../" + name + ".kicad_pro", "checks": checks}}, open(f"{d}/tests/emc_{name}/emc.json", "w"))
    t = time.time()
    r = subprocess.run([BIN, "tests", "run", "tests/emc_" + name, "--format", "json"], cwd=d, capture_output=True, text=True)
    try: out = json.loads(r.stdout)
    except Exception: print(name, "no JSON", r.returncode, (r.stdout + r.stderr)[-300:]); continue
    json.dump(out, open(f"/dev/shm/emcrev3/work/demo_{name}.json", "w"), indent=1)
    st = {t["subtest"]: t["status"] for t in out["tests"]}
    rows[name] = st
    print(name, f"{time.time()-t:.1f}s", {k: v for k, v in st.items() if v not in ("passed", "skipped")})
