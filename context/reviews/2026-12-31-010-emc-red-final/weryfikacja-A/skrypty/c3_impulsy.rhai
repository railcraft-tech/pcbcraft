// P02, P03, Z45: kształty generatorów w zwarcie, w obciążenie 50 i 1000 om i na rozwartych zaciskach
fn shape(t, sig, what, tr_k, td_k) {
    let s = t.signal(sig); let m = s.max;
    let a = t.crossings(sig, m * 0.1)[0].time; let b = t.crossings(sig, m * 0.9)[0].time;
    let h1 = t.crossings(sig, m * 0.5)[0].time;
    let falls = t.crossings(sig, m * 0.5); let h2 = falls[falls.len() - 1].time;
    if falls.len() > 1 { h2 = falls[1].time; }
    print(`${what}: szczyt ${m}, 10-90 % ${b - a} s, czas czoła ${(b - a) * tr_k} s, połowa-połowa ${h2 - h1} s, czas trwania (x${td_k}) ${(h2 - h1) * td_k} s, min ${s.min}`);
}
print("== udar 1 kV: rozwarcie (1 Mom) i zwarcie (1 mom)");
for ohms in [2, 12, 42] {
    let c = circuit(); c.resistor("w", ["PORT", "GND"], 1000000.0);
    let l = c.disturb(["PORT", "GND"], #{ kind: "surge", level: "1kV", ohms: ohms, time: "150us" });
    let t = c.transient(#{ time: l.time, step: l.step });
    shape(t, "PORT", `rozwarcie ${ohms} om`, 1.67, 1.0);
    let c = circuit(); c.resistor("w", ["PORT", "GND"], 0.001);
    let l = c.disturb(["PORT", "GND"], #{ kind: "surge", level: "1kV", ohms: ohms, time: "150us" });
    let t = c.transient(#{ time: l.time, step: l.step });
    shape(t, "I(w)", `zwarcie ${ohms} om`, 1.25, 1.18);
}
print("== seria 1 kV: jeden impuls");
for ohms in [50, 1000, 1000000] {
    let c = circuit(); c.resistor("w", ["PORT", "GND"], ohms);
    let l = c.disturb(["PORT", "GND"], #{ kind: "burst", level: "1kV", pulses: 1, coupling: "33nF" });
    let t = c.transient(#{ time: l.time, step: l.step });
    shape(t, "PORT", `seria, obciążenie ${ohms} om`, 1.0, 1.0);
}
print("== P02: 75 impulsów w całej serii (100 kHz), 1000 om, klamra 33 nF");
let c = circuit(); c.resistor("w", ["PORT", "GND"], 1000);
let l = c.disturb(["PORT", "GND"], #{ kind: "burst", level: "1kV", pulses: 75, coupling: "33nF" });
print(l);
