"""Z32: opóźnienie przelotki; Z34: skutek kilku ps rozsunięcia pary przy HDMI."""
import numpy as np
c=299.792458  # mm/ns
for h in (1.6,1.2,.8):
    for er in (4.0,4.4,5.5): 
        if er==4.4: print(f"Z32: droga pionowa {h} mm, εr {er}: {h*np.sqrt(er)/c*1e3:.1f} ps na jedno przejście, dwa przejścia {2*h*np.sqrt(er)/c*1e3:.1f} ps")
print("     z pojemnością pola przelotki (0,3-0,5 pF na 50 Ohm: +7,5-12 ps na przejście): efektywnie do",round(1.6*np.sqrt(4.4)/c*1e3+.5*25/1,1),"ps")
for f in (225e6,340e6,600e6):
    tb=1/(10*f)*1e12 if f<600e6 else 1/6e9*1e12
    print(f"Z34: zegar TMDS {f/1e6:.0f} MHz (Tbit {tb:.0f} ps): 0,15 Tbit = {.15*tb:.0f} ps, 0,4 Tbit = {.4*tb:.0f} ps")
for ps in (5,20,66):
    print(f"Z34: rozsunięcie {ps} ps = {ps/5.5:.1f} mm na zewnątrz; sygnał współbieżny wobec różnicowego przy 1,125 GHz: {20*np.log10(abs(np.sin(np.pi*1.125e9*ps*1e-12))):.0f} dB")
