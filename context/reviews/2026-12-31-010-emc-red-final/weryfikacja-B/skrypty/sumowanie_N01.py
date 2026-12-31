"""N01: wylewki różnych sieci na jednej warstwie sumują się do „płaszczyzny”; przejście F -> In2 leży poza wszystkimi."""
from powrot_Z23_Z41 import *
S=lambda a,b: prostokat(a,.2,b,79.8)
B=("B.Cu","GND",S(.2,99.8))
for nazwa,wyl in (("jedna_13",[("In1.Cu","GND",S(.2,13.3))]),
                  ("GND13_3V3_13",[("In1.Cu","GND",S(.2,13.3)),("In1.Cu","+3V3",S(86.7,99.8))]),
                  ("piec_szyn_po_6",[("In1.Cu",n,S(a,a+6)) for n,a in (("GND",.2),("+3V3",8),("+5V",16),("+1V8",80),("+12V",90))])):
    p=przejscie("n01_"+nazwa,{},"In2.Cu",wyl=wyl+[B]); krotko(p,"stackup")
