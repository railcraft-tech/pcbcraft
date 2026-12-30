// needs: ngspice
// E03. IEC 61000-4-29 context only. The 4.5 V threshold is a design choice.
// Synthetic DC interruption at the port. The diode keeps the storage capacitor
// from feeding the source during the interruption. The load stays at 200 mA.
let results = [];
for step in ["1us", "500ns"] {
    for cap in ["470uF", "1000uF"] {
        let c = circuit();
        c.voltage("supply", ["src", "GND"], #{ points: [
            [0, 5.35], ["1ms", 5.35], ["1.001ms", 0], ["3.001ms", 0], ["3.002ms", 5.35]
        ] });
        c.resistor("lead", ["src", "input"], "0.25Ω");
        c.diode("block", ["input", "5V_OUT"], #{ forward: 0.3, at: 0.2 });
        c.capacitor("hold", ["5V_OUT", "GND"], #{ value: cap, esr: "50mΩ" });
        c.current("load", ["5V_OUT", "GND"], 0.2);
        let t = c.transient(#{ time: "6ms", step: step });
        results.push(#{ step: step, capacitance: cap, initialV: t.signal("5V_OUT").first,
                        minV: t.signal("5V_OUT").min, crossings: t.crossings("5V_OUT", 4.5),
                        rechargePeakA: t.signal("I(lead)").max });
    }
}
results
