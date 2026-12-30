// needs: ngspice
// E06. IEC 61000-4-4 context only. Slow synthetic pulses isolate the memory
// of the victim RC. They do not model a calibrated EFT generator or clamp.
let results = [];
for step in ["10ns", "5ns"] {
    for period in ["40us", "4us"] {
        let c = circuit();
        c.voltage("train", ["src","GND"], #{ pulse: [0,1], at: "1us",
                   width: "1us", period: period, rise: "1ns" });
        c.resistor("feed", ["src","pin"], "1kΩ");
        c.capacitor("input", ["pin","GND"], #{ value: "10nF", esr: 0 });
        let t = c.transient(#{ time: "12us", step: step });
        results.push(#{ step: step, period: period, peakV: t.signal("pin").max,
                        crossings: t.crossings("pin",0.15) });
    }
}
results
