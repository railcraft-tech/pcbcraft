"""Z12-Z19 i Z48: port-protection (oraz io-filtering) na obwodach J1 -> części -> U1."""
from reguly_a import *
def port(nazwa,czesci,siec_ukladu,pin="IN",yaml="    J1: { cable: 1.5m }\n",fp="Connector_JST:JST_XH",jdod=(),reguly=("port-protection",)):
    p=cicha("pp_"+nazwa,4)
    p.czesc("J1",fp,"IN",[("1",pin,5,30),("2","GND",5,32),*jdod],(5,30))
    p.czesc("U1","Package_SO:SOIC-8","MCU",[("1",siec_ukladu,40,30),("2","GND",40,33),("3","+3V3",42,30)],(40,30))
    for i,c in enumerate(czesci):
        ref,val,a,b=c[:4]; k=c[4] if len(c)>4 else {}
        x=9+3*i; p.czesc(ref,k.pop("fp","Resistor_SMD:R_0402"),val,[("1",a,x,30),("2",b,x+1,30)],(x,30),**k)
    if yaml is not None: p.yaml="product:\n  ports:\n"+yaml if yaml else ""
    w=p.emc(*reguly,pokaz=False)
    for r_ in reguly: v=w[r_]; print(f"  {nazwa:34s} {r_}: {v['status']}","; ".join(v["findings"]+[n for n in v["notes"] if "bare" not in n])[:240])
if __name__=="__main__":
    print("### Z12, Z17"); 
    port("koralik",[("FB1","600R@100MHz","IN","A")],"A"); port("koralik_BLM",[("FB1","BLM18AG601SN1","IN","A")],"A")
    port("FB_0R",[("FB1","0R","IN","A")],"A",reguly=("port-protection","io-filtering")); port("R_0R",[("R1","0R","IN","A")],"A",reguly=("port-protection","io-filtering"))
    print("### Z13"); port("R10_C100n",[("R1","10","IN","A"),("C1","100nF","A","GND")],"A"); port("C100n_R10",[("C1","100nF","IN","GND"),("R1","10","IN","A")],"A"); port("R4R7_C100n",[("R1","4R7","IN","A"),("C1","100nF","A","GND")],"A"); port("R10_C47n",[("R1","10","IN","A"),("C1","47nF","A","GND")],"A")
    print("### Z14"); port("R10k_do_3V3_bez_C",[("R1","10k","IN","+3V3")],"+3V3"); port("R33_do_VCCIO_bez_C",[("R1","33","IN","VCCIO")],"VCCIO"); port("R0_do_3V3",[("R1","0R","IN","+3V3")],"+3V3"); port("R33_do_A",[("R1","33","IN","A")],"A")
    port("podciaganie_i_uklad",[("R1","10k","IN","+3V3")],"IN")
    print("### Z15"); port("R100_C_nieczytelny",[("R1","100","IN","A"),("C1","C_ESD","A","GND")],"A"); port("R100_C10p",[("R1","100","IN","A"),("C1","10pF","A","GND")],"A"); port("R100_C_DNPtekst",[("R1","100","IN","A"),("C1","DNP","A","GND")],"A"); port("bezR_C_nieczytelny",[("C1","C_ESD","IN","GND")],"IN")
    print("### Z16")
    port("R1_0R_R2_10k",[("R1","0R","IN","A"),("R2","10k","IN","A"),("C1","100nF","A","GND")],"A"); port("R1_10k_R2_0R",[("R1","10k","IN","A"),("R2","0R","IN","A"),("C1","100nF","A","GND")],"A")
    print("### Z18"); y="    J1: { cable: 1.5m, shielded: true }\n"
    for n,c in (("nic",[]),("1M",[("R9","1M","SHLD","GND")]),("C_DNP",[("C9","1nF","SHLD","GND",{"dnp":True})]),("R0",[("R9","0R","SHLD","GND")]),("uklad",[("U9","MCU2","SHLD","GND")])):
        port("ekran_"+n,[("D1","ESD9B5V","IN","GND",{"symbol":"Device:D_TVS"}),*c],"IN",yaml=y,jdod=[("SH","SHLD",5,34,{"nazwa":"SHIELD"})])
    print("### Z19"); port("bez_ports",[],"IN",yaml="")
    print("### Z48"); 
    for k in ("2m","5m","30m","31m"): port("kabel_"+k,[("D1","ESD9B5V","IN","GND",{"symbol":"Device:D_TVS"})],"IN",yaml=f"    J1: {{ cable: {k} }}\n")
