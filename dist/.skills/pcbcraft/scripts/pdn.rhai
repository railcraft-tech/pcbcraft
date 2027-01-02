// Whether a supply stays quiet when a chip suddenly takes more current: the
// impedance of the net over frequency, and the dip after a step. Simulates the
// regulator and the capacitors of one net with ngspice.
//
//   net       the supply, for example +3V3. Required
//   step      by how much the current jumps, for example "0.5A". Required
//   ripple    by how much the voltage may move, for example "100mV". Required
//   bandwidth up to where the regulator follows by itself ("30kHz")
//   ohms      the resistance of its output, with the way to the chip (0.01)
//   rise      how fast the current jumps ("100ns")
//   to        up to where the capacitors on the board have to help ("10MHz")
//   real      what capacitors are in use, by reference, for example
//             {"C1":{"value":"4uF","esr":"3mΩ","esl":"0.8nH"}}
//   ground    the net that everything returns to (GND)
//   picture   1 also gives a picture of the impedance over frequency
//
// `targetOhm` is ripple / step: below it at every frequency, no pattern of
// current makes more ripple than that. Above `to` it is the package and the
// capacitance on the chip that decide, and no capacitor on the board reaches
// there. `above` says between which frequencies the net is too high: at the low
// end more capacitance helps, or a faster regulator, at the high end more small
// capacitors with less inductance. Each capacitor counts with 1 nH, which
// `b.inductance` calculates for a real place on the board. The regulator is a
// coil and a resistor, chosen so that its impedance meets that of the capacitors
// at `bandwidth`: good enough to compare capacitors, and no proof that its loop
// is stable. Without `real` a ceramic capacitor from 1 uF on counts with half of its
// value, and many have less at their voltage: look it up, because the net is higher
// then. `assumed` says what the capacitors were taken for, and `guessed` what
// nobody said: when the net is too high near the bandwidth of the regulator, the
// answer is only as good as that number, so look for it in the datasheet.

import "real-parts" as parts;

if ARGS.net == () || ARGS.step == () || ARGS.ripple == () {
    throw "pass net, step, and ripple, for example --arg net=+3V3 --arg step=0.5A --arg ripple=100mV";
}
fn number(value) { if value.type_of() == "string" { parse_value(value) } else { value.to_float() } }
let ground = ARGS.ground ?? "GND";
let step = number(ARGS.step);
let ripple = number(ARGS.ripple);
let bandwidth = number(ARGS.bandwidth ?? "30kHz");
let s = schematic();
let net = s.net(ARGS.net).net;
let zero = s.net(ground).net;
let refs = parts::capacitors(s, [net], zero);
if refs.len() == 0 { throw `no capacitor from ${net} to ${zero}`; }
let taken = parts::in_use(s, refs, ground, ARGS.real ?? #{}, 1e-9, ());

let c = taken.circuit;
let around = 2.0 * PI() * bandwidth;
let crossing = 1.0 / (around * parts::farads(c));
c.voltage("set point", ["regulator", zero], 0);
c.inductor("regulator", ["regulator", net], #{ value: crossing / around, resistance: ARGS.ohms ?? 0.01 });
c.resistor("its phase margin", ["regulator", net], crossing);

let target = ripple / step;
let points = c.impedance(net, #{ from: "100Hz", to: ARGS.to ?? "10MHz", points: 100 }).points;
let worst = points.reduce(|best, point| if best == () || point.ohm > best.ohm { point } else { best });
// The stretches above the target.
let above = [];
let since = ();
for point in points {
    if point.ohm > target {
        if since == () { since = point.hz; above.push(#{ from: since, to: point.hz }); }
        above[-1].to = point.hz;
    } else { since = (); }
}
if ARGS.picture != () {
    let line = #{ name: net, points: points.map(|point| [point.hz, point.ohm]) };
    emit(chart([line], #{ x: "Frequency, Hz", y: "Impedance, ohm", log: "xy", levels: #{ "target": target } }));
}

let guessed = taken.guessed;
if ARGS.bandwidth == () && above.some(|own| own.from < 3.0 * bandwidth && own.to > bandwidth / 3.0) {
    guessed.push("bandwidth: the regulator follows up to 30 kHz, and the net is too high near there");
}

let rise = number(ARGS.rise ?? "100ns");
c.current("load", [net, zero], #{ step: [0, step], at: rise, rise: rise });
let t = c.transient(#{ time: 5.0 / bandwidth, step: 5.0 / bandwidth / 5000.0 });
let volts = t.signal(net);
#{
    net: net,
    capacitors: refs,
    targetOhm: target,
    worst: worst,
    above: above,
    dipVolts: -volts.min,
    dipAtSeconds: volts.minAt - rise,
    settledVolts: volts.last,
    ok: above.len() == 0 && -volts.min <= ripple,
    assumed: taken.assumed,
    guessed: guessed,
}
