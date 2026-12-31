// 8 kV contact and a pin of a chip: 5 pF, and its two protection diodes with 1 ohm to a 3.3 V rail and to ground.
let rows = [];
let one = |name, build, level, rd| {
    let c = circuit();
    c.capacitor("line", ["PORT", "GND"], #{ value: "10pF", esr: "1Ω" });
    c.resistor("leak", ["PORT", "GND"], "10M");
    c.resistor("leak2", ["PIN", "GND"], "10M");
    c = build.call(c);
    c.capacitor("pin", ["PIN", "GND"], #{ value: "5pF", esr: "1Ω" });
    c.voltage("rail", ["+3V3", "GND"], 3.3);
    c.diode("up", ["PIN", "a"], #{ forward: "0.7V", at: "10mA" }); c.resistor("rup", ["a", "+3V3"], rd);
    c.diode("down", ["GND", "b"], #{ forward: "0.7V", at: "10mA" }); c.resistor("rdown", ["b", "PIN"], rd);
    let look = c.disturb(["PORT", "GND"], #{ kind: "esd", level: level });
    let r = c.transient(#{ time: look.time, step: look.step });
    let i = r.signal("I(up)"); let v = r.signal("PORT"); let p = r.signal("PIN");
    rows.push(`${name}, ${level}, diode ${rd} ohm: port ${v.max.round()} V, pin ${p.max.round()} V, current into the chip ${(i.max*10.0).round()/10.0} A, energy in the chip ${(r.energy("rup")*1.0e7).round()/10.0} uJ`);
};
for level in ["8kV", "2kV"] {
  for rd in [1.0, 5.0] {
    one.call("nothing", |c| { c.resistor("way", ["PORT", "PIN"], 0.01); c }, level, rd);
    for own in ["120R", "600R", "1000R", "2200R"] {
        one.call(`bead ${own}`, |c| { c.bead("FB1", ["PORT", "PIN"], #{ value: own, resistance: "0.3Ω" }); c }, level, rd);
    }
    one.call("resistor 100 ohm", |c| { c.resistor("R1", ["PORT", "PIN"], 100); c }, level, rd);
    one.call("clamp 6.8 V, 12 V at 16 A, 1 nH", |c| { c.diode("D1", ["foot", "PORT"], #{ forward: "0.9V", at: "1A", breakdown: "6.8V", clamp: "12V", clamp_at: "16A" }); c.inductor("nh", ["foot", "GND"], #{ value: "1nH", resistance: 0 }); c.resistor("way", ["PORT", "PIN"], 0.1); c }, level, rd);
    one.call("the same clamp and 100 ohm behind it", |c| { c.diode("D1", ["foot", "PORT"], #{ forward: "0.9V", at: "1A", breakdown: "6.8V", clamp: "12V", clamp_at: "16A" }); c.inductor("nh", ["foot", "GND"], #{ value: "1nH", resistance: 0 }); c.resistor("way", ["PORT", "PIN"], 100); c }, level, rd);
  }
}
for row in rows { print(row); }
