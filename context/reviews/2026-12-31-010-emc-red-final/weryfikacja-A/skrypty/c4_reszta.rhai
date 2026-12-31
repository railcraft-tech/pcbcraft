// P03: czoło napięcia 1,67*(t90-t30); Z50: energia w diodzie dla 8/20 i 10/1000; P16: całka i wartość skuteczna wobec rachunku
for ohms in [2, 12, 42] {
    let c = circuit(); c.resistor("w", ["PORT", "GND"], 1000000.0);
    let l = c.disturb(["PORT", "GND"], #{ kind: "surge", level: "1kV", ohms: ohms });
    let t = c.transient(#{ time: l.time, step: l.step });
    let m = t.signal("PORT").max;
    print(`czoło napięcia ${ohms} om: ${1.67 * (t.crossings("PORT", m * 0.9)[0].time - t.crossings("PORT", m * 0.3)[0].time)} s`);
}
// P16: piła 0-2 V/1 us na 1 om: wartość skuteczna 2/sqrt(3) = 1.154701, energia 4/3 W * 10 us = 13.3333 uJ
let c = circuit(); c.voltage("v", ["A", "GND"], #{ points: [[0.0, 0.0], [1e-6, 2.0], [2e-6, 0.0], [3e-6, 2.0], [4e-6, 0.0]] }); c.resistor("r", ["A", "GND"], 1);
let t = c.transient(#{ time: "4us", step: "50ns" });
print(`P16 trójkąt: skuteczna ${t.signal("A").rms} (dokładnie 1.154701), energia ${t.energy("r") * 1e6} uJ (dokładnie 5.333333), średnia ${t.signal("A").mean}`);
