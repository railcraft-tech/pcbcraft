// needs: ngspice
// E05. IEC 61000-4-5 context only. Can one network give both surge waves?
// The usual generator discharges a charged capacitor. With `start` every other
// capacitor would be empty too, and the board not at rest. So the capacitor is
// empty here and a step stands behind it, which is the same for the output.
// The values are those of a textbook network, not of a calibrated generator.
fn generator(c, out, volts) {
    c.voltage("step", ["hv", "GND"], #{ points: [[0, 0], ["1us", 0], ["1.001us", volts]] });
    c.capacitor("store", ["hv", "a"], #{ value: "6.038uF", esr: 0, esl: 0 });
    c.resistor("tail", ["a", "GND"], 25.105);
    c.inductor("front", ["a", "b"], #{ value: "10.37uH", resistance: 0 });
    c.resistor("series", ["b", out], 0.941);
    c.resistor("across", [out, "GND"], 19.8);
    c
}

// The time between two shares of the peak on the way up, and between the halves.
fn shape(t, signal, unit, low, high) {
    let peak = t.signal(signal).max;
    let first = |share| t.crossings(signal, `${peak * share}${unit}`)[0].time;
    let half = t.crossings(signal, `${peak * 0.5}${unit}`);
    #{ peak: peak, riseUs: (first.call(high) - first.call(low)) * 1e6,
       halfWidthUs: (half[1].time - half[0].time) * 1e6, min: t.signal(signal).min }
}

let c = generator(circuit(), "port", 1082);
c.resistor("load", ["port", "GND"], 1e6);
let open = shape(c.transient(#{ time: "120us", step: "20ns" }), "port", "V", 0.3, 0.9);
c.set("load", #{ value: 0.001 });
let short = shape(c.transient(#{ time: "120us", step: "20ns" }), "I(load)", "A", 0.1, 0.9);

// The same generator on a port that is fed with 24 V.
let c = generator(circuit(), "out", 541);
c.capacitor("coupling", ["out", "port"], #{ value: "18uF", esr: 0, esl: 0 });
c.voltage("supply", ["src", "GND"], 24);
c.inductor("decoupling", ["src", "port"], #{ value: "1.5mH", resistance: "50mΩ" });
c.resistor("load", ["port", "GND"], 100);
let t = c.transient(#{ time: "120us", step: "20ns" });
#{
    open: open, short: short, ohms: open.peak / short.peak,
    frontUs: open.riseUs / 0.6, shortFrontUs: short.riseUs * 1.25,
    fed: #{ restV: t.at("port", "0.9us"), maxV: t.signal("port").max },
}
