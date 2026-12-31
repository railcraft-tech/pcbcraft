"""Wybrane reguły EMCValidator na jednym projekcie. Użycie: PCBCRAFT=… demo.py projekt.kicad_pro reguła…"""
import subprocess,json,sys
import os; P=os.environ["PCBCRAFT"]
wsz=["ground-plane","decoupling","io-filtering","switching-copper","clock-routing","via-stitching","board-edge","return-path","crosstalk","esd-path","port-protection","inductor-leakage","diff-pair-skew","pair-impedance","stackup","cavity-resonance","converter-loop"]
pro,*chce=sys.argv[1:]
r=subprocess.run([P,"tests","single-run","EMCValidator","--format","json"],input=json.dumps({"project":pro,"checks":{k:{"enabled":False} for k in wsz if k not in chce}}),capture_output=True,text=True)
try: d=json.loads(r.stdout)
except Exception: print(r.stdout[:1500],r.stderr[:1500]); sys.exit()
for t in d["tests"]: print("==",t.get("subtest") or t["test"],t["status"],t.get("notes",[])[:4])
for f in d.get("findings",[]): print(f["severity"],(f.get("subtest") or f["test"]),"|",f["message"][:260])
