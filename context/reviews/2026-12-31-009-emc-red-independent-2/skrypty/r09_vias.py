"""Vias of signals whose name ends with a voltage, on the public demo board; return-path and crosstalk leave them out."""
import re, collections
f = "/dev/shm/emcrev3/demos/jetson-agx-thor-baseboard/jetson-agx-thor-baseboard.kicad_pcb"
name, v, on = {}, collections.Counter(), None
seg = collections.Counter()
for l in open(f, encoding="utf8"):
    s = l.strip()
    if (m := re.match(r'^\t\(net (\d+) "(.*)"\)$', l.rstrip("\n"))): name[m[1]] = m[2]
    if s in ("(via", "(segment"): on = s
    elif on and (m := re.match(r'\(net (?:(\d+)|"([^"]*)")', s)):
        (v if on == "(via" else seg)[name.get(m[1], m[1]) if m[1] else m[2]] += 1; on = None
sig = sorted(n for n in v if re.search(r"_\d+V\d*$", n) and re.search(r"(SDA|SCL|SYNC|TX|RX|IRQ|INT|_ID|FLG|PEN|PWM|TACH|LED|DIS|CLK|GPIO|RST|I2C)", n))
print("vias in all:", sum(v.values()), " signal nets with a voltage at the end:", len(sig), " their vias:", sum(v[n] for n in sig)); print(sig)
