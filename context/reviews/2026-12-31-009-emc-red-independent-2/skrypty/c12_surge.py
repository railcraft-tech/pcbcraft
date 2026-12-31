"""The surge generator of the code, written by hand for ngspice: open and short circuit, through each coupling."""
import subprocess, numpy as np, os, tempfile
def run(series, C, R, load):
    text = f"""* surge
v1 high 0 PWL(0 0 1n 1082)
c1 high wx 6.038u
r0 wx wave 1m
r1 wave 0 25.105
l1 wave b1 10.37u
r2 b1 bent 1m
r3 bent out {series}
r4 out 0 19.8
{f'cc out cx {C}' if C else 'rcc out cx 1m'}
rc cx port {R if R else 1e-3}
{'vs port 0 0' if load == 'short' else f'rl port 0 {load}'}
.tran 20n 300u 0 20n
.control
run
wrdata out.txt {'i(vs)' if load == 'short' else 'v(port)'}
.endc
.end
"""
    d = tempfile.mkdtemp(dir="/dev/shm/emcrev3/tmp"); open(d + "/a.cir", "w").write(text)
    subprocess.run(["ngspice", "-b", "a.cir"], cwd=d, capture_output=True); a = np.loadtxt(d + "/out.txt"); return a[:, 0], a[:, 1]
def times(t, y):
    y = y * np.sign(y[np.argmax(abs(y))]); k = np.argmax(y); p = y[k]
    c = lambda l: np.interp(l * p, y[:k + 1], t[:k + 1])
    fall = t[k + np.argmax(y[k:] <= p / 2)] if (y[k:] <= p / 2).any() else np.nan
    return p, c(.3), c(.9), c(.1), c(.5), fall
os.makedirs("/dev/shm/emcrev3/tmp", exist_ok=True)
print("level 1 kV, source charged to 1082 V")
for name, s, C, R in (("generator alone (0.941 ohm)", .941, None, 0), ("lines, 18 uF", .75, "18u", 1e-3), ("earth, 9 uF + 10 ohm", .941, "9u", 10), ("signal, 0.5 uF + 40 ohm", .941, "0.5u", 40)):
    t, v = run(s, C, R, "1e6"); p, a, b, *_ , h50, fall = times(t, v)
    w = fall - h50
    print(f"{name:30} open: {p:6.0f} V, front 1.67*(t90-t30) {1.67*(b-a)*1e6:.2f} us, half value {(fall-(a-0.6*(b-a)))*1e6:5.1f} us (virtual), width {w*1e6:.1f} us", end="  | ")
    t, i = run(s, C, R, "short"); p, a, b, a10, h50, fall = times(t, i)
    print(f"short: {p:6.1f} A, front 1.25*(t90-t10) {1.25*(b-a10)*1e6:.2f} us, Td=1.18*Tw {1.18*(fall-h50)*1e6:.1f} us, undershoot {min(i*np.sign(p))/p*100:.0f} %")
print("standard: open 1.2 us +-30 %, 50 us +-20 %; short 8 us +-20 %, 20 us +-20 %; 1 kV: 500 A (2 ohm, 18 uF), 83.3 A (12 ohm), 23.8 A (42 ohm); undershoot up to 30 %")
