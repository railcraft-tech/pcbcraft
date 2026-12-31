"""Z24, Z25: impedancja między płaszczyznami a kondensator; podział prądu powrotnego; Z05 tolerancje; Z60; P10; P17; Z32; Z34."""
import math
e0 = 8.854e-12; mu = 4e-7 * math.pi; er = 4.4
print("Z24: płaszczyzny co 1,1 mm (er 4,4), pole płytki -> |Z| = 1/(wC) (poniżej rezonansu)")
for a, b in ((30, 30), (50, 50), (100, 80), (160, 100)):
    C = er * e0 * a * b * 1e-6 / 1.1e-3
    print(f"  {a}x{b} mm: C {C*1e12:.0f} pF, 30 MHz {1/(2*math.pi*30e6*C):.1f} om, 100 MHz {1/(2*math.pi*100e6*C):.1f} om, f10 {299.792458/(2*max(a,b)*1e-3*math.sqrt(er))*1e-3*1e3:.0f} MHz")
for L in (.8, 1.5, 2.5):
    z = lambda f: abs(complex(.01, 2 * math.pi * f * L * 1e-9 - 1 / (2 * math.pi * f * 100e-9)))
    print(f"  100 nF z {L} nH: 30 MHz {z(30e6):.2f}, 100 MHz {z(100e6):.2f}, 250 MHz {z(250e6):.2f}, 500 MHz {z(500e6):.1f} om")
print("Z25: udział prądu w płaszczyźnie: wariant 0,55/0,11 mm:", round(.55 / .66 * 100, 1), "% w bliższej")
print("Z60: E = 1,257e-6*f*L*I/r (przewód krótki, z odbiciem od ziemi pominiętym):", end=" ")
E = 1.257e-6 * 100e6 * 1 * 5e-6 / 10; print(f"{E*1e6:.0f} uV/m = {20*math.log10(E*1e6):.1f} dBuV/m; fala lambda/2 (3 m) najgorszy kierunek 60*I/r = {20*math.log10(60*5e-6/10*1e6):.1f}")
def eeff(w, h): return (er + 1) / 2 + (er - 1) / 2 / math.sqrt(1 + 12 * h / w)
print("P10: opóźnienie ps/mm")
for w, h in ((.2, .2), (.35, .2), (.2, .1), (.2, 1.5), (.5, 1.5)): print(f"  mikropasek w {w} h {h}: {math.sqrt(eeff(w,h))/.299792458:.2f} (bez maski); er 4,4 wewnątrz: {math.sqrt(4.4)/.299792458:.2f}; er 4,0: {math.sqrt(4.0)/.299792458:.2f}")
print("P17: tr*c/(2*sqrt(er)) dla 1 ns:", round(1e-9 * 3e8 / 2 / math.sqrt(4.4) * 1000, 1), "mm; USB 480: tr 500 ps, 1/6 -> z er 4,4:", round(500e-12 * 3e8 / math.sqrt(4.4) / 6 * 1000, 1), "mm, z 5,5 ps/mm:", round(500 / 5.5 / 6, 1), "mm")
print("Z32: 1,6 mm przelotki x 7 ps/mm =", 1.6 * 7, "ps na przejście; pojemność i skrócenie pól pominięte")
print("Z34: Tbit:", [(f, round(1e6 / f / 10, 0), round(.15e6 / f / 10, 0), round(.4e6 / f / 10, 0)) for f in (74.25, 148.5, 225, 340, 594)], "(MHz, Tbit, 0,15 Tbit nadajnik, 0,4 Tbit odbiornik w ps)")
print("P11: 1,5 mm przy 0,7 nH/mm =", 1.05, "nH; di/dt: 30 A w 0,8 ns ->", round(30 * .8 / .8, 1), "V/nH (10-90 %); szczytowe pochodne wyżej; 2 A/5 ns x 6 nH =", 2 / 5 * 6, "V")
