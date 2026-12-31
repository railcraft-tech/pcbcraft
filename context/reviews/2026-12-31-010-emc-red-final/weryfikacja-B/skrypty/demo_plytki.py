"""Uruchamia EMCValidator (bez pair-impedance) na publicznych płytkach demonstracyjnych KiCada; wyniki JSON w katalogu roboczym."""
import subprocess,json,glob,sys,pathlib,concurrent.futures as cf
from plyta import PCBCRAFT,ROBOCZY,wyniki
O=ROBOCZY.parent/"demo"; O.mkdir(exist_ok=True)
def f(pcb):
    p=pathlib.Path(pcb); pro=p.with_suffix(".kicad_pro")
    r=subprocess.run([PCBCRAFT,"tests","single-run","EMCValidator","--format","json"],input=json.dumps({"project":str(pro),"checks":{"pair-impedance":{"enabled":False}}}),cwd=O,capture_output=True,text=True)
    (O/(p.stem+".json")).write_text(r.stdout or json.dumps({"blad":r.stderr})); return p.stem,(r.stderr or "")[:200]
if __name__=="__main__":
    pl=[p for p in sorted(glob.glob("/usr/share/kicad/demos/**/*.kicad_pcb",recursive=True)) if "unrouted" not in p]
    with cf.ThreadPoolExecutor(5) as ex:
        for n,e in ex.map(f,pl): print(n,e)
