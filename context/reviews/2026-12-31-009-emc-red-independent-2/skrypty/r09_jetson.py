"""How many findings of decoupling on the public demo board come from names of signals."""
import json, re, collections
o = json.load(open("/dev/shm/emcrev3/work/demo_jetson-agx-thor-baseboard.json"))
f = [x for x in o["findings"] if x["subtest"] == "decoupling"]
print("findings", len(f), collections.Counter(x["severity"] for x in f))
named = [re.search(r"on (.*)", x["message"]).group(1) for x in f if "no decoupling capacitor on" in x["message"]]
print("'no decoupling capacitor on ...':", len(named), "on", len(set(named)), "nets:"); print("  ", ", ".join(sorted(set(named))))
print("others:"); [print("  ", x["severity"], x["message"]) for x in f if "no decoupling capacitor on" not in x["message"]]
v, via = collections.Counter(), False
for l in open("/dev/shm/emcrev3/demos/jetson-agx-thor-baseboard/jetson-agx-thor-baseboard.kicad_pcb", encoding="utf8"):
    if re.match(r"\t\(via\s*$", l): via = True
    elif l.startswith("\t)"): via = False
    elif via and (m := re.match(r'\t\t\(net (?:\d+ )?"([^"]*)"\)', l)): v[m.group(1)] += 1
sig = [n for n in v if re.search(r"_\d+V\d*$", n) and re.search(r"(SDA|SCL|SYNC|TX|RX|IRQ|INT|_ID|FLG|PEN|PWM|TACH|LED|DIS|CLK|GPIO|RST)", n)]
print([t for t in o["tests"] if t["subtest"] in ("switching-copper", "converter-loop")])
