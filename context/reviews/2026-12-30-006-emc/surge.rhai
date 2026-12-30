// needs: ngspice
// E05. IEC 61000-4-5 context only. A triangular source checks energy
// integration and polarity. It is not a calibrated combination-wave generator.
let results = [];
for step in ["100ns", "50ns"] {
    for peak in [20, -20] {
        let c = circuit();
        c.voltage("drive", ["src","GND"], #{ points: [
            [0,0], ["1us",0], ["11us",peak], ["31us",0]
        ] });
        c.resistor("sourceR", ["src","port"], 2);
        c.resistor("load", ["port","GND"], 8);
        let t = c.transient(#{ time: "40us", step: step });
        results.push(#{ step: step, sourceV: peak, portV: t.at("port","11us"),
                        currentA: t.at("I(load)","11us"), energyJ: t.energy("load") });
    }
}
results
