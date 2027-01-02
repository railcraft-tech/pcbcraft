// How much of the noise of a converter its input filter keeps from the cable,
// and whether it makes some of it larger. Compares the filter of the schematic
// with a piece of wire in its place, with ngspice.
//
//   coil    the inductor of the filter, for example L1, or its bead. Required
//   net     its net on the side of the converter. Required
//   hz      what the converter switches with, for example "500kHz". Required
//   through the parts between `net` and the converter, such as a fuse and a
//           transistor, and what each has when it is on: {"F1":"0.2Ω","Q1":"50mΩ"}.
//           The noise comes from behind them then. They are there with and without
//           the filter, and the capacitors between them belong to it
//   more    other parts of the filter, for example ["R3","C9"] for a damping
//           branch. Resistors, capacitors, and coils
//   real    what the parts are in use, by reference, for example
//           {"L1":{"resistance":"40mΩ"},"C1":{"value":"5uF","esr":"3mΩ"}}. A
//           bead whose value in the schematic is a part number needs its ohms at
//           100 MHz here: {"FB1":{"value":"600R","resistance":"0.1Ω"}}
//   ohms    the resistance that the noise comes from (1)
//   ground  the net that everything returns to (GND)
//   picture 1 also gives a picture of the effect over frequency
//
// With `net` on the side of the cable every number is wrong, and usually too good.
// `notes` says when that is likely, because a connector is on `net` and none on the
// other side. It also names capacitors that are left out behind a fuse, a bead, a
// transistor, or a diode: when the converter is there, they keep back most of the noise.
//
// A number of `db` below 0 means less noise with the filter. `worst` is the
// highest one of all frequencies: far above 0 it is a resonance that nothing
// damps, and it hurts when a converter works there, also at light load or while
// it starts. `harmonics` are the first ten of the converter. At the cable there
// are 50 ohms, as in a measurement. The capacitors on the side of the converter
// are there with and without the filter. Noise that both wires carry in the same
// direction is not in it, and neither is what couples past the coil on the board:
// above some 10 MHz that decides, so no real filter reaches such numbers there.
// Without `real` a ceramic capacitor from 1 uF on counts with half of its value.
// Many have less at their voltage, and then the filter keeps less back.
// `assumed` and `guessed` say what the parts were taken for.

import "real-parts" as parts;

if ARGS.coil == () || ARGS.net == () || ARGS.hz == () {
    throw "pass coil, net, and hz, for example --arg coil=L1 --arg net=VIN --arg hz=500kHz";
}
let ground = ARGS.ground ?? "GND";
let hz = if ARGS.hz.type_of() == "string" { parse_value(ARGS.hz) } else { ARGS.hz.to_float() };
let s = schematic();
let zero = s.net(ground).net;
let nets = parts::sides(s, ARGS.coil, ARGS.net);
let beside = nets[0];
let outside = nets[1];
let way = parts::way(s, beside, ARGS.through ?? #{}, zero);
let inside = way.nets[-1];
let notes = [];
let plugs = parts::connectors(s, beside);
if plugs.len() > 0 && parts::connectors(s, outside).len() == 0 {
    notes.push(`${beside} has the connector ${plugs[0]}, and ${outside} has none. That looks like the side of the cable: pass net=${outside} when the converter is there`);
}
let filter = [ARGS.coil];
filter.append(parts::capacitors(s, [outside] + way.nets.filter(|net| net != inside), zero));
for name in ARGS.more ?? [] { if !(name in filter) { filter.push(name); } }
let own = parts::capacitors(s, [inside], zero).filter(|name| !(name in filter));
notes.append(parts::behind(s, [outside] + way.nets, filter + way.links.map(|link| link.name), zero));
let taken = parts::in_use(s, filter + own, ground, ARGS.real ?? #{}, 1e-9, ());

let c = taken.circuit;
for link in way.links { c.resistor(link.name, link.nets, link.ohms); }
c.voltage("noise", ["inside the converter", zero], 0);
c.resistor("noise source", ["inside the converter", inside], ARGS.ohms ?? 1);
// The network that a measurement puts between supply and product: 50 uH to a
// supply that is quiet, and 100 nF to a receiver of 50 ohms.
c.inductor("feed", [outside, zero], #{ value: "50uH", resistance: "0.1Ω" });
c.capacitor("coupling", [outside, "receiver"], #{ value: "100nF", esr: "20mΩ", esl: "1nH" });
c.resistor("receiver", ["receiver", zero], 50);

let per_decade = 200;
let from = 1.0e4;
let to = if hz * 10.0 > 3.0e7 { hz * 10.0 } else { 3.0e7 };
let sweep = #{ from: from, to: to, points: per_decade };
let base = c.without(filter).gain("noise", "receiver", sweep).points;
let effect = [];
for (point, index) in c.gain("noise", "receiver", sweep).points {
    effect.push(#{ hz: point.hz, db: point.db - base[index].db });
}
let worst = effect.reduce(|best, point| if best == () || point.db > best.db { point } else { best });
let harmonics = [];
for number in 1..=10 {
    let place = ((hz * number / from).log() * per_decade).round().to_int();
    if place >= 0 && place < effect.len() { harmonics.push(#{ hz: hz * number, db: effect[place].db }); }
}
if ARGS.picture != () {
    let line = #{ name: "with the filter", points: effect.map(|point| [point.hz, point.db]) };
    let levels = #{ "without": 0 };
    emit(chart([line], #{ x: "Frequency, Hz", y: "Effect, dB", log: "x", levels: levels }));
}
let tenths = |db| (db * 10.0).round() / 10.0;
#{
    filter: filter,
    worst: #{ hz: worst.hz, db: tenths.call(worst.db) },
    harmonics: harmonics.map(|own| #{ hz: own.hz, db: tenths.call(own.db) }),
    ok: worst.db < 0.5 && harmonics.all(|own| own.db < 0.0),
    notes: notes,
    assumed: taken.assumed,
    guessed: taken.guessed,
}
