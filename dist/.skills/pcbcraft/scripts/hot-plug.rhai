// How high the voltage goes when a supply is plugged in: the cable is an
// inductance, and the ceramic capacitors behind the connector do not damp it.
// Simulates the capacitors of one net with ngspice.
//
//   net     the net behind the connector, for example VIN. Required
//   volts   what the supply gives, the highest it can. Required
//   cable   its length in metres, both wires together count once (1)
//   real    what capacitors are at this voltage, by reference, for example
//           {"C1":{"value":"4uF","esr":"3mΩ"},"C5":{"esr":"0.3Ω"}}
//   ground  the net that everything returns to (GND)
//   limit   what the most sensitive part on the net stands, for the picture
//   picture 1 also gives a picture of both curves
//
// `asBuilt` is the net as it is. `damped` has an electrolytic capacitor of 47 uF
// and 0.35 ohms beside it, to see whether one would help. Less capacitance means
// a higher peak, and ceramics lose much of theirs under voltage. So without
// `real` a ceramic counts with 5 mΩ, and from 1 uF on with half of its value. An
// electrolytic counts with 0.3 ohms and all of it. The symbol or the footprint
// says which one it is. When they do not, one from 47 uF on is taken for an
// electrolytic and is in `guessed`: a big ceramic does not damp like that, so
// the peak is higher than the answer. `assumed` has all values. A fuse, a
// ferrite bead, or a MOSFET between connector and net is not in it.

if ARGS.net == () || ARGS.volts == () { throw "pass the net and the voltage, for example --arg net=VIN --arg volts=20"; }
let ground = ARGS.ground ?? "GND";
let metres = (ARGS.cable ?? 1).to_float();
let real = ARGS.real ?? #{};

// The capacitors from a net to the ground.
fn capacitors(s, net, ground) {
    let full = [s.net(net).net, s.net(ground).net];
    let found = [];
    for part in s.parts {
        if !part.ref.starts_with("C") || part.dnp || part.ref in found { continue; }
        let nets = s.pins(part.ref).map(|pin| pin.net);
        if nets.len() == 2 && full[0] in nets && full[1] in nets { found.push(part.ref); }
    }
    found
}

// Whether a capacitor is an electrolytic, by the names of KiCad's libraries. ()
// when they do not say it.
fn is_electrolytic(part) {
    let footprint = `${part.footprint}`;
    if `${part.symbol}`.contains("Polarized") || footprint.contains(":CP_") || footprint.contains(":C_Elec") { return true; }
    if footprint.contains(":C_") { return false; }
}

let s = schematic();
let refs = capacitors(s, ARGS.net, ground);
if refs.len() == 0 { throw `no capacitor from ${ARGS.net} to ${ground}`; }
for name in real.keys() { if !(name in refs) { throw `${name} is no capacitor from ${ARGS.net} to ${ground}. There are ${refs}`; } }
let c = s.circuit(refs, #{ ground: ground });
let assumed = #{};
let guessed = [];
for part in c.parts {
    let own = real[part.name] ?? #{};
    let big = is_electrolytic(s.parts.find(|own| own.ref == part.name));
    if big == () {
        big = part.value >= 47e-6;
        if big && (own.esr == () || own.value == ()) { guessed.push(`${part.name}: an electrolytic, because of its value`); }
    }
    if own.esr == () { own.esr = if big { 0.3 } else { 0.005 }; }
    if own.value == () { own.value = if part.value >= 1e-6 && !big { part.value / 2.0 } else { part.value }; }
    c.set(part.name, own);
    assumed[part.name] = own;
}
// A pair of wires of 0.5 mm²: 0.7 uH and 70 mΩ for each metre there and back.
c.voltage("supply", ["source", ground], #{ step: [0, ARGS.volts], at: "1us", rise: "100ns" });
c.resistor("wire", ["source", "cable"], 0.02 + 0.07 * metres);
c.inductor("cable", ["cable", ARGS.net], #{ value: 0.7e-6 * metres, resistance: 0 });
// Without any load the charge would stay for ever.
c.resistor("leak", [ARGS.net, ground], "10k");

fn look(c, net) {
    let farads = 0.0;
    for part in c.parts { if part.kind == "capacitor" { farads += if part.value.type_of() == "string" { parse_value(part.value) } else { part.value }; } }
    // Some ten periods of the ringing.
    let time = 1e-6 + 60.0 * (parse_value(`${c.parts.find(|p| p.name == "cable").value}H`) * farads).sqrt();
    let t = c.transient(#{ time: time });
    let volts = t.signal(net);
    #{
        answer: #{ peakVolts: volts.max, peakAtSeconds: volts.maxAt, peakAmperes: t.signal("I(wire)").max },
        points: t.points(net, 2000),
        time: time,
    }
}

let damped = c;
damped.capacitor("extra", [ARGS.net, ground], #{ value: "47uF", esr: 0.35 });
let as_built = look(c, ARGS.net);
let damped = look(damped, ARGS.net);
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
    assumed: assumed,
    guessed: guessed,
}
