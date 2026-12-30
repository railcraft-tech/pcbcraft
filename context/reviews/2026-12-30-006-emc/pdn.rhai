// needs: ngspice
// E02. Internal impedance budget. No direct IEC compliance criterion.
let results = [];
for cap in ["100uF", "50uF"] {
    let c = circuit();
    c.voltage("supply", ["src", "GND"], 3.3);
    c.resistor("path", ["src", "pin"], "50mΩ");
    c.capacitor("local", ["pin", "GND"], #{ value: cap, esr: 0 });
    c.current("load", ["pin", "GND"], #{ step: [0, 0.5], at: "1us", rise: "1ns" });
    let z = c.impedance("pin", #{ from: "1kHz", to: "1MHz", points: 200 });
    let t = c.transient(#{ time: "60us", step: "10ns" });
    results.push(#{ cap: cap, at10kHzOhm: z.points.find(|p| abs(p.hz-10000.0)<1).ohm,
                    at6usV: t.at("pin","6us"), settledV: t.signal("pin").last });
}
results
