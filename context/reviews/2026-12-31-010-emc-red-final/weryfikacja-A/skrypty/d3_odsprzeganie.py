"""Z26: tylko sprawdzenie `decoupling` na dużej płytce demonstracyjnej jetson-agx-thor-baseboard (pozostałe sprawdzenia wyłączone)."""
import collections, json, os, re, shutil, subprocess
A = "/dev/shm/emcver-a"; d = f"{A}/work/jet3"
shutil.rmtree(d, ignore_errors=True)
src = subprocess.run("find /usr/share/kicad/demos -name jetson-agx-thor-baseboard.kicad_pro", shell=True, capture_output=True, text=True).stdout.split()[0]
shutil.copytree(os.path.dirname(src), d); os.makedirs(d + "/tests/pcbcraft", exist_ok=True); open(d + "/pcbcraft.yaml", "w").write("{}\n")
names = re.findall(r'"([\w-]+)": \{\s*"enabled": true', open(f"{A}/src/docs/user-guide/tests/EMCValidator.md").read())
json.dump({"type": "EMCValidator", "spec": {"project": "../../jetson-agx-thor-baseboard.kicad_pro", "checks": {n: {"enabled": False} for n in names if n != "decoupling"}}}, open(d + "/tests/pcbcraft/emc.json", "w"))
p = subprocess.run([f"{A}/target/debug/pcbcraft", "tests", "run", "--name", "emc", "--format", "json"], cwd=d, capture_output=True, text=True, env=dict(os.environ, TMPDIR=f"{A}/tmp"))
fs = json.loads(p.stdout)["findings"]; no = [f for f in fs if "no decoupling capacitor" in f["message"]]
nets = collections.Counter(f["net"] for f in no)
kind = lambda n: "węzeł przetwornicy" if re.search(r"_(SW|BOOT|PHASE)$", n) else "sygnał/ustawienie" if re.search(r"SDA|SCL|I2C|TX|RX|FAN|VSYNC|DIS|ISET|FLG|IRQ|INT|LED|PEN|_ID|USBC", n) else "inne"
print("zgłoszeń", len(fs), "| bez kondensatora", len(no), "na", len(nets), "sieciach")
for k in ("węzeł przetwornicy", "sygnał/ustawienie", "inne"):
    x = [n for n in nets if kind(n) == k]; print(k, "| sieci", len(x), "| zgłoszeń", sum(nets[n] for n in x)); print("   ", ", ".join(sorted(x)))
print("pozostałe zgłoszenia:"); [print("   ", f["severity"], f["message"]) for f in fs if f not in no]
