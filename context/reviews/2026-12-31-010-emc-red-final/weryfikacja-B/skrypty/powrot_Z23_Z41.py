"""Z23 (powtórka: przelotka GND w otworze płaszczyzn), Z24, Z41 (płaszczyzna 26 %) dla return-path; do tego DRC KiCada."""
from reguly_a import *
from reguly_c import krotko
import subprocess,json
def przejscie(nazwa,plaszcz,na="B.Cu",masy=(),otwor=None,kond=None,wys=None,wer=4,wyl=None):
    p=cicha(nazwa,wer,{},False,**({"wysokosci":wys} if wys else {}))
    for w,n in plaszcz.items():
        if otwor: # wąski kanał łączy otwór z krawędzią, pole otworu to otwor
            a,b,c,d=otwor; p.wylewka(n,w,[(.2,.2),(99.8,.2),(99.8,79.8),(a+.01,79.8),(a+.01,d),(c,d),(c,b),(a,b),(a,79.8),(.2,79.8)])
        else: p.wylewka(n,w,prostokat(.2,.2,99.8,79.8))
    for w,n,q in wyl or (): p.wylewka(n,w,q)
    p.sciezka("SPI_CLK","F.Cu",(20,40),(50,40)); p.przelotka("SPI_CLK",(50,40)); p.sciezka("SPI_CLK",na,(50,40),(50,70))
    for v in masy: p.przelotka(*v)
    if kond: p.czesc("C1","Capacitor_SMD:C_0402","100nF",[("1","+3V3",kond,40.8),("2","GND",kond+.9,40.8)],(kond,40.8))
    krotko(p,"return-path"); return p
if __name__=="__main__":
    G={"In1.Cu":"GND","In2.Cu":"GND"}
    przejscie("z23b_brak",G); przejscie("z23b_z_otworem_bez_masy",G,otwor=(50.4,39,52,41))
    p=przejscie("z23b_masa_w_otworze",G,masy=[("GND",(50.9,40))],otwor=(50.4,39,52,41))
    kat=p.zapisz(); subprocess.run(["kicad-cli","pcb","drc","--severity-all","--format","json","-o",str(kat/"d.json"),str(kat/"board.kicad_pcb")],capture_output=True)
    d=json.loads((kat/"d.json").read_text()); print("    DRC KiCada:",sorted({v["type"] for v in d["violations"]+d["unconnected_items"]}))
    przejscie("z23b_AGND",G,masy=[("AGND",(50.9,40))]); przejscie("z23b_CHASSIS_GND",G,masy=[("CHASSIS_GND",(50.9,40))])
    # Z24: kondensator z własnymi przelotkami przy samym przejściu
    P={"In1.Cu":"GND","In2.Cu":"+3V3"}
    przejscie("z24b_nic",P); przejscie("z24b_sama_przelotka",P,masy=[("GND",(50.9,40))])
    przejscie("z24b_kond_z_przelotkami",P,masy=[("GND",(51.56,40)),("+3V3",(49.4,40.8))],kond=50.0)
    # Z41: F -> In2 wspólna In1 z masą tylko na 26 % płytki, przejście poza nią
    for n,x in (("26",26),("24",24)):
        przejscie("z41b_"+n,{},"In2.Cu",wyl=[("In1.Cu","GND",prostokat(.2,.2,x,79.8)),("B.Cu","GND",prostokat(.2,.2,99.8,79.8))])
