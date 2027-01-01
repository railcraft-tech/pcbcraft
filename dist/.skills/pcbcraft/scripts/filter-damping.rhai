// Whether an input filter can make the converter behind it oscillate. A
// converter takes more current when its input falls, so the impedance of the
// filter has to stay well below volts²/watts. Simulates the coil and the
// capacitors on its two nets with ngspice.
//
//   coil    the inductor of the filter, for example L1. Required
//   net     its net on the side of the converter. Required
//   through the parts between `net` and the converter, such as a fuse and a
//           transistor, and what each has when it is on: {"F1":"0.2Ω","Q1":"50mΩ"}.
//           The capacitors behind them count too, and the converter is at the end
//   volts   the lowest input voltage. Required
//   watts   the input power of the converter. Required
//   real    what the parts are in use, by reference, for example
//           {"L1":{"resistance":"40mΩ"},"C1":{"value":"5uF","esr":"3mΩ"}}
//   ground  the net that everything returns to (GND)
//   picture 1 also gives a picture of the impedance over frequency
//
// `marginDb` is how far the highest impedance lies below that of the converter.
// 6 dB is the least, 10 dB is good. Without `real` a ceramic capacitor counts
// with 5 mΩ, and from 1 uF on with half of its value, which is what voltage may
// leave of it, an electrolytic with 0.3 ohms, and the coil with 20 mΩ: look at
// `assumed`. The symbol or the footprint says which capacitor it is. When they
// do not, one from 47 uF on is taken for an electrolytic and is in `guessed`: a
// big ceramic damps much less than that. The supply counts as ideal, so a long
// cable is one more inductance that this does not see. `notes` names capacitors
// that are left out behind a fuse, a bead, a transistor, or a diode.

import "real-parts" as parts;

if ARGS.coil == () || ARGS.net == () || ARGS.volts == () || ARGS.watts == () {
    throw "pass coil, net, volts, and watts, for example --arg coil=L1 --arg net=VIN --arg volts=10 --arg watts=6";
}

let ground = ARGS.ground ?? "GND";
let s = schematic();
let zero = s.net(ground).net;
let nets = parts::sides(s, ARGS.coil, ARGS.net);
let input = nets[1];
let way = parts::way(s, nets[0], ARGS.through ?? #{}, zero);
let net = way.nets[-1];
let refs = [ARGS.coil] + parts::capacitors(s, [input] + way.nets, zero);
let taken = parts::in_use(s, refs, ground, ARGS.real ?? #{}, (), ());
let c = taken.circuit;
for link in way.links { c.resistor(link.name, link.nets, link.ohms); }
c.voltage("supply", [input, zero], ARGS.volts);

let filter = c.impedance(net, #{ from: "100Hz", to: "10MHz", points: 200 });
let peak = filter.max;
let converter = ARGS.volts.to_float() * ARGS.volts / ARGS.watts;
if ARGS.picture != () {
    let line = #{ name: "filter", points: filter.points.map(|p| [p.hz, p.ohm]) };
    let levels = #{ "converter": converter, "6 dB below": converter / 2.0 };
    emit(chart([line], #{ x: "Frequency, Hz", y: "Impedance, ohm", log: "xy", levels: levels }));
}
let margin = 20.0 * (converter / peak.ohm).log();
#{
    filter: refs,
    peakOhm: peak.ohm,
    peakHz: peak.hz,
    converterOhm: converter,
    marginDb: (margin * 10.0).round() / 10.0,
    ok: margin >= 6.0,
    notes: parts::behind(s, [input] + way.nets, [ARGS.coil] + way.links.map(|link| link.name), zero),
    assumed: taken.assumed,
    guessed: taken.guessed,
}
