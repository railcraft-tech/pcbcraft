"""Z06 (ujemna rezerwa), Z37 (radio 2,4 GHz a domyślne 500 MHz), Z05 przy zegarze, liczniki z nazw."""
from reguly_a import *
import re,ast
p=cicha("z06",4)
for m in (0,3,-3,-1): 
    w=p.emc("harmonic-limits",pokaz=False,checks={"harmonic-limits":{"enabled":True,"settings":{"spectrum":[{"frequencyHz":100e6,"level":52}],"bands":[{"name":"b","startHz":30e6,"stopHz":230e6,"peak":50}],"citation":"x","designMarginDb":m}}})
    v=w.get("harmonic-limits") or w; print("Z06 rezerwa",m,":",v["status"],"; ".join(v["findings"]+v["notes"])[:260])
p=cicha("z37b",4); p.czesc("U1","RF_Module:MOD","MOD",[("1","GND",41,20)],(41,10)); p.yaml="product:\n  radio:\n    - { part: U1, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 0dB }\n"; r(p,"via-stitching")
print("λ/20 przy 2,45 GHz: εr 4,4:",round(299.792/2.45/4.4**.5/20,2),"mm; εeff 3,3:",round(299.792/2.45/3.3**.5/20,2),"mm")
t=open("../wyniki/demo_nazwy_pary.txt").read(); 
a=sum(int(x) for x in re.findall(r"zegary_z_nazwy : (\d+)",t)); L=[ast.literal_eval(x) for x in re.findall(r"zegary_pominiete : (\[.*?\])\n",t) if x.endswith("]")]
inne=[x for l in L for x in l if not re.search("REQ|MISO|MOSI|MOD|EXTAL|VDD|P3V3",x)]
print(f"Z27: sieci z CLK/SCK/OSC/XTAL w nazwie {a}; nieuznane za zegar (bez CLKREQ, MISO, zasilania) {len(inne)} (vme-wren policzone osobno, gdy lista była ucięta)")
