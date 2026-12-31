"""Z61, Z64, Z65: dalsze próby reguł geometrycznych."""
from reguly_a import *
def z64():
    def tvs(nazwa,warstwy,vias,gora=False,wys=None):
        p=cicha(nazwa,warstwy,przelotki=False,**({"wysokosci":wys} if wys else {}))
        if gora: p.wylewka("GND","F.Cu",[(10,30),(20,30),(20,50),(10,50)])
        p.czesc("J1","Connector_USB:USB_C_Receptacle","USB",[("1","USB_DP",3,40),("2","GND",3,44)],(3,41))
        p.czesc("U1","Package_SO:SOIC-8","MCU",[("1","USB_DP",30,40),("2","GND",30,42)],(30,41)); p.sciezka("USB_DP","F.Cu",(3,40),(30,40))
        p.czesc("D1","Diode_SMD:D_SOD-323","ESD9B5V",[("1","USB_DP",6,40),("2","GND",6,41.5)],(6,40.5),symbol="Device:D_TVS")
        for v in vias:
            p.przelotka("GND",v)
            if v!=(6,41.5): p.sciezka("GND","F.Cu",(6,41.5),v,.4)
        r(p,"esd-path")
    tvs("z64_2w_1w_padzie",2,[(6,41.5)]); tvs("z64_2w_1obok",2,[(6,42.1)]); tvs("z64_2w_2obok",2,[(5.5,42.1),(6.5,42.1)])
    tvs("z64_2w_3",2,[(5.4,41.5),(6.6,41.5),(6,42.1)]); tvs("z64_2w_1mm",2,[(6,42.1)],wys=[.9]); tvs("z64_4w_1obok",4,[(6,42.1)])
def z65():
    # F/sygnał/GND/B: 0,2 mm do warstwy bez płaszczyzny, prawdziwa masa 1,265 mm niżej
    p=cicha("z65",4,{"In2.Cu":"GND"}); p.sciezka("SPI_CLK","F.Cu",(5,42),(95,42)); p.sciezka("ADC_IN","F.Cu",(5,43),(95,43)); r(p,"crosstalk","board-edge","stackup")
    p=cicha("z65_plaszcz",4,{"In1.Cu":"GND","In2.Cu":"GND"}); p.sciezka("SPI_CLK","F.Cu",(5,42),(95,42)); p.sciezka("ADC_IN","F.Cu",(5,43),(95,43)); r(p,"crosstalk","stackup")
def z61():
    p=cicha("z61",4); p.sciezka("DATA0","F.Cu",(20,42),(60,42)); r(p)
if __name__=="__main__":
    for n in sys.argv[1:] or ("z61","z64","z65"): print("###",n); globals()[n]()
