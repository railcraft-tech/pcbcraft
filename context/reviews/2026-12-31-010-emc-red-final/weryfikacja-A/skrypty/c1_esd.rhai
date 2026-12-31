// Z12, Z13, P01, P14: prąd i ładunek w wejściu układu przy ESD 8 kV; wrażliwość na rezystancję diod układu i na nasycenie koralika
let S = #{};
fn chip(c, ohms) {
    c.voltage("rail", ["+3V3", "GND"], 3.3);
    c.diode("up", ["PIN", "s1"], #{ forward: 0.7, at: "10mA" });
    c.resistor("rup", ["s1", "+3V3"], ohms);
    c.diode("down", ["s2", "PIN"], #{ forward: 0.7, at: "10mA" });
    c.resistor("rdown", ["GND", "s2"], ohms);
    c
}
fn look(c, name, time) {
    let l = c.disturb(["PORT", "GND"], #{ kind: "esd", level: "8kV", time: time });
    let t = c.transient(#{ time: l.time, step: l.step });
    let i = t.signal("I(up)");
    let q = i.mean * t.time;
    let e = t.energy("up") + t.energy("rup");
    print(`${name}: szczyt ${i.max} A, ładunek ${q * 1e6} uC, energia układu ${e * 1e6} uJ, V(PIN) max ${t.signal("PIN").max} V`);
}
for ohms in [0.5, 1.0, 5.0, 20.0] {
    print(`-- układ: diody + ${ohms} om`);
    let c = circuit(); c.resistor("w", ["PORT", "PIN"], 0.001); c = chip(c, ohms); look(c, "bez ochrony", "2us");
    for b in ["120R", "600R", "2200R"] {
        let c = circuit(); c.bead("FB1", ["PORT", "PIN"], #{ value: b, resistance: "0.2Ω" }); c = chip(c, ohms); look(c, `koralik ${b} liniowy`, "3us");
    }
    let c = circuit(); c.bead("FB1", ["PORT", "PIN"], #{ value: "60R", resistance: "0.2Ω" }); c = chip(c, ohms); look(c, "koralik 600R nasycony do 10 %", "3us");
    for r in [10, 100, 1000] {
        let c = circuit(); c.resistor("R1", ["PORT", "PIN"], r); c.capacitor("C1", ["PIN", "GND"], #{ value: "100nF", esr: "20mΩ", esl: "1nH" }); c = chip(c, ohms); look(c, `R ${r} -> C 100n przy układzie`, "5us");
        let c = circuit(); c.capacitor("C1", ["PORT", "GND"], #{ value: "100nF", esr: "20mΩ", esl: "1nH" }); c.resistor("R1", ["PORT", "PIN"], r); c = chip(c, ohms); look(c, `C 100n przy złączu -> R ${r}`, "5us");
        let c = circuit(); c.resistor("R1", ["PORT", "PIN"], r); c = chip(c, ohms); look(c, `sam R ${r}`, "5us");
    }
    let c = circuit(); c.diode("D1", ["GND", "PORT"], #{ forward: 0.9, at: 1, breakdown: 6.0, clamp: 12.0, clamp_at: 16.0 }); c.resistor("w", ["PORT", "PIN"], 0.001); c = chip(c, ohms); look(c, "TVS 6 V / 12 V@16 A", "2us");
}
// kształt: prąd w zwarcie
let c = circuit(); c.resistor("w", ["PORT", "GND"], 0.001);
let l = c.disturb(["PORT", "GND"], #{ kind: "esd", level: "4kV" });
let t = c.transient(#{ time: l.time, step: l.step });
let i = t.signal("I(w)");
print(`P01 zwarcie 4 kV: szczyt ${i.max} A w ${i.maxAt} s; 30 ns ${t.at("I(w)", "30ns")}; 60 ns ${t.at("I(w)", "60ns")}; ładunek ${i.mean * t.time * 1e6} uC`);
let up = t.crossings("I(w)", i.max * 0.1)[0].time; let hi = t.crossings("I(w)", i.max * 0.9)[0].time;
print(`P01 narastanie 10-90 %: ${(hi - up) * 1e9} ns; 30 ns od 10 %: ${t.at("I(w)", 30e-9 + up)}; 60 ns: ${t.at("I(w)", 60e-9 + up)}`);
// HBM 2 kV: 100 pF, 1,5 kom
let c = circuit(); c.capacitor("cb", ["a", "GND"], #{ value: "100pF", esr: "0.01Ω", start: 2000 }); c.resistor("rb", ["a", "PIN"], 1500); c = chip(c, 1.0);
let t = c.transient(#{ time: "2us", step: "0.5ns" }); let i = t.signal("I(up)");
print(`HBM 2 kV: szczyt ${i.max} A, ładunek ${i.mean * t.time * 1e6} uC, energia ${(t.energy("up") + t.energy("rup")) * 1e6} uJ`);
