// How high the voltage goes when a supply is plugged in: the cable is an
// inductance, and the ceramic capacitors behind the connector do not damp it.
// Simulates the capacitors of one net, and what is behind it, with ngspice.
//
//   net     the net behind the connector, for example VIN. Required
//   volts   what the supply gives, the highest it can. Required
//   cable   its length in metres, both wires together count once (1)
//   real    what capacitors are in use, by reference, for example
//           {"C1":{"keeps":{"0V":1,"12V":0.5,"25V":0.2},"esr":"3mΩ"},"C5":{"esr":"0.3Ω"}}
//   more    the parts between this net and the next ones, for example ["F1","FB1"].
//           The capacitors behind them count too, and `behind` has the peak of each
//           of these nets. A fuse needs its cold resistance from the datasheet:
//           {"F1":{"value":"0.3Ω"}} in `real`, and a bead with a part number its
//           ohms at 100 MHz, {"FB1":{"value":"600R","resistance":"0.1Ω"}}
//   clamps  the clamps on these nets, by reference, from the datasheet:
//           {"D1":{"breakdown":26.7,"clamp":38.9,"clamp_at":15.4}}. Their way to
//           the ground comes from the board, or from "nh" in nanohenries.
//           `clampAmperes` has the highest current of each: above `clamp_at` its
//           voltage is only a straight line that goes on
//   ground  the net that everything returns to (GND)
//   limit   what the most sensitive part on the net stands, for the picture
//   picture 1 also gives a picture of both curves
//
// `asBuilt` is the net as it is. `damped` has an electrolytic capacitor of 47 uF
// and 0.35 ohms beside it, to see whether one would help. A ceramic capacitor
// begins with all of its capacitance and loses it while the voltage rises. That
// makes the peak higher than with the value at `volts`: the current grows in the
// large capacitance, and then flows into a small one. So without `real` a ceramic
// counts with 5 mΩ, and one from 1 uF on with all of its value at 0 V, half of it
// at `volts`, and a quarter at twice as much. **That is a guess**: take the points
// from the curve in the datasheet, and go beyond `volts` with them, because the
// peak does. An electrolytic counts with 0.3 ohms and all of its value. The symbol
// or the footprint says which one it is. When they do not, one from 47 uF on is
// taken for an electrolytic and is in `guessed`: a big ceramic does not damp like
// that, so the peak is higher than the answer. `assumed` has all values. **Without
// `more` and `clamps` the answer is for the net alone**: a chip behind a fuse, a
// resistor, or a clamp sees less. A MOSFET between connector and net is not in it.

import "real-parts" as parts;

if ARGS.net == () || ARGS.volts == () { throw "pass the net and the voltage, for example --arg net=VIN --arg volts=20"; }
let ground = ARGS.ground ?? "GND";
let metres = (ARGS.cable ?? 1).to_float();
let s = schematic();
let net = s.net(ARGS.net).net;
let zero = s.net(ground).net;
// The parts in the line in any order, each on a net that is known by then.
let nets = [net];
let waiting = ARGS.more ?? [];
for name in waiting { parts::fitted(s, name); }
while waiting.len() > 0 {
    let next = waiting.filter(|name| s.pins(name).some(|pin| pin.net in nets));
    if next.len() == 0 { throw `${waiting} are on none of the nets ${nets}`; }
    for name in next { for pin in s.pins(name) { if pin.net != zero && !(pin.net in nets) { nets.push(pin.net); } } }
    waiting = waiting.filter(|name| !(name in next));
}
let refs = ARGS.more ?? [];
for name in parts::capacitors(s, nets, zero) { if !(name in refs) { refs.push(name); } }
if !refs.some(|name| parts::passive(name) == "C") { throw `no capacitor from ${net} to ${zero}`; }
let volts = parts::number(ARGS.volts);
let taken = parts::in_use(s, refs, ground, ARGS.real ?? #{}, (), volts);
let clamped = parts::with_clamps(taken.circuit, s, ARGS.clamps ?? #{}, nets, zero);
let clamps = clamped.returns.keys();
let c = clamped.circuit;
// A pair of wires of 0.5 mm²: 0.7 uH and 70 mΩ for each metre there and back.
c.voltage("supply", ["source", ground], #{ step: [0, ARGS.volts], at: "1us", rise: "100ns" });
c.resistor("wire", ["source", "cable"], 0.02 + 0.07 * metres);
c.inductor("cable", ["cable", ARGS.net], #{ value: 0.7e-6 * metres, resistance: 0 });
// Without any load the charge would stay for ever.
c.resistor("leak", [ARGS.net, ground], "10k");

fn look(c, net, behind, clamps) {
    // Some ten periods of the ringing.
    let time = 1e-6 + 60.0 * (parse_value(`${c.parts.find(|p| p.name == "cable").value}H`) * parts::farads(c)).sqrt();
    let t = c.transient(#{ time: time });
    let volts = t.signal(net);
    let answer = #{ peakVolts: volts.max, peakAtSeconds: volts.maxAt, peakAmperes: t.signal("I(wire)").max };
    if behind.len() > 0 { answer.behind = #{}; }
    for own in behind { answer.behind[own] = t.signal(own).max; }
    if clamps.len() > 0 { answer.clampAmperes = #{}; }
    for own in clamps { answer.clampAmperes[own] = max(0.0, -t.signal(`I(${own})`).min); }
    #{
        answer: answer,
        points: t.points(net, 2000),
        time: time,
    }
}

let damped = c;
damped.capacitor("extra", [ARGS.net, ground], #{ value: "47uF", esr: 0.35 });
let behind = nets.filter(|own| own != net);
let as_built = look(c, ARGS.net, behind, clamps);
let damped = look(damped, ARGS.net, behind, clamps);
if ARGS.picture != () {
    // With more capacitance it takes longer: the first part of it is enough.
    let end = as_built.time;
    let lines = [
        #{ name: "as built", points: as_built.points },
        #{ name: "damped", points: damped.points.filter(|point| point[0] <= end) },
    ];
    let args = #{ x: "Time, s", y: `${ARGS.net}, V`, title: `${ARGS.volts} V plugged in, ${metres} m of cable` };
    if ARGS.limit != () { args.levels = #{ "limit": ARGS.limit }; }
    emit(chart(lines, args));
}
#{
    net: ARGS.net,
    volts: ARGS.volts,
    asBuilt: as_built.answer,
    damped: damped.answer,
    assumed: taken.assumed,
    guessed: taken.guessed,
}
