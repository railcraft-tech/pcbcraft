"""Own calculation of the waveforms with the constants of the code, against the numbers of the standards."""
import numpy as np
def pulse(t, rise, decay, n=1.8):
    k = np.exp(-(rise / decay) * (n * decay / rise) ** (1 / n)); s = (t / rise) ** n
    return s / (1 + s) * np.exp(-t / decay) / k
t = np.arange(0, 400e-9, 0.01e-9)
i = 16.6 * pulse(t, 1.1e-9, 2e-9) + 9.3 * pulse(t, 12e-9, 37e-9)
def cross(x, y, level, frm=0, up=True):
    y2 = y[frm:]; k = np.argmax(y2 >= level) if up else np.argmax(y2 <= level); return x[frm + k]
pk = np.argmax(i[:2000])
print(f"ESD 4 kV: peak {i[pk]:.2f} A at {t[pk]*1e9:.2f} ns (standard 15 A +-15 %), rise 10-90 % {(cross(t,i,.9*i[pk])-cross(t,i,.1*i[pk]))*1e9:.2f} ns (0.8 +-25 %)")
t10 = cross(t, i, .1 * i[pk])
for ns, want in ((30, 8), (60, 4)): print(f"   {ns} ns after the 10 % point: {np.interp(t10+ns*1e-9, t, i):.2f} A (standard {want} A +-30 %)")
print(f"   charge to 200 ns {np.trapezoid(i[t<200e-9], t[t<200e-9])*1e6:.3f} uC, 150 pF * 4 kV = {150e-12*4e3*1e6:.2f} uC; at 8 kV {2*np.trapezoid(i[t<200e-9], t[t<200e-9])*1e6:.2f} uC; peak dI/dt at 8 kV {2*np.gradient(i,t).max()/1e9:.1f} A/ns -> V per nH")
v = 0.92 * pulse(t, 3.5e-9, 51e-9); pk = np.argmax(v)
half = [cross(t, v, .5 * v[pk]), cross(t, v, .5 * v[pk], pk, False)]
print(f"burst: peak {v[pk]:.3f} of the level at {t[pk]*1e9:.1f} ns, rise {(cross(t,v,.9*v[pk])-cross(t,v,.1*v[pk]))*1e9:.2f} ns (5 +-30 %), width {(half[1]-half[0])*1e9:.1f} ns (50 +-30 %)")
print("   0.92/k: the factor stands before pulse/k_EFT, as in IEC 61000-4-4")
