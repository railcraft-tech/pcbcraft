// needs: ngspice
// E04. IEC 61000-4-2 context only. This is a path sensitivity check.
// Synthetic injected current. No gun, arc, enclosure, IC clamp or IEC severity level.
// The 5 pF input stands for a sensitive pin measured against local GND.
let results = [];
for step in ["10ps", "5ps"] {
    for inductance in ["0.5nH", "2nH", "5nH"] {
        let c = circuit();
        c.current("injection", ["GND", "port"], #{ points: [
            [0, 0], ["1ns", 0], ["2ns", 2], ["5ns", 2], ["25ns", 0]
        ] });
        c.diode("tvs", ["return", "port"], #{ forward: 0.9, at: 1, breakdown: 6,
            clamp: 8, clamp_at: 2, capacitance: "20pF" });
        c.inductor("loop", ["return", "GND"], #{ value: inductance, resistance: "50mΩ" });
        c.resistor("series", ["port", "pin"], 33);
        c.resistor("bias", ["pin", "GND"], "100kΩ");
        c.capacitor("input", ["pin", "GND"], #{ value: "5pF", esr: "1Ω" });
        let t = c.transient(#{ time: "40ns", step: step });
        results.push(#{ step: step, inductance: inductance,
                        pinMaxV: t.signal("pin").max,
                        tvsMaxV: t.signal(["port", "return"]).max,
                        pinAt4nsV: t.at("pin", "4ns") });
    }
}
results
