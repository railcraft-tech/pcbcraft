// Whether an input filter can make the converter behind it oscillate. A
// converter takes more current when its input falls, so the impedance of the
// filter has to stay well below volts²/watts. Simulates the coil and the
// capacitors on its two nets with ngspice.
//
//   coil    the inductor of the filter, for example L1. Required
//   net     its net on the side of the converter. Required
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
// cable is one more inductance that this does not see.

if ARGS.coil == () || ARGS.net == () || ARGS.volts == () || ARGS.watts == () {
    throw "pass coil, net, volts, and watts, for example --arg coil=L1 --arg net=VIN --arg volts=10 --arg watts=6";
}

// Whether a capacitor is an electrolytic, by the names of KiCad's libraries. ()
// when they do not say it.
fn is_electrolytic(part) {
    let footprint = `${part.footprint}`;
    if `${part.symbol}`.contains("Polarized") || footprint.contains(":CP_") || footprint.contains(":C_Elec") { return true; }
    if footprint.contains(":C_") { return false; }
}

let ground = ARGS.ground ?? "GND";
let real = ARGS.real ?? #{};
let s = schematic();
let net = s.net(ARGS.net).net;
let zero = s.net(ground).net;
let ends = s.pins(ARGS.coil).map(|pin| pin.net);
if ends.len() != 2 || !(net in ends) { throw `${ARGS.coil} is between ${ends}, and not on ${net}`; }
let input = if ends[0] == net { ends[1] } else { ends[0] };

let refs = [ARGS.coil];
for part in s.parts {
    if !part.ref.starts_with("C") || part.dnp || part.ref in refs { continue; }
    let nets = s.pins(part.ref).map(|pin| pin.net);
    if nets.len() == 2 && zero in nets && (net in nets || input in nets) { refs.push(part.ref); }
}
for name in real.keys() { if !(name in refs) { throw `${name} is no part of the filter. There are ${refs}`; } }
let c = s.circuit(refs, #{ ground: ground });
let assumed = #{};
let guessed = [];
for part in c.parts {
    let own = real[part.name] ?? #{};
    let big = false;
    if part.kind == "inductor" {
        if own.resistance == () { own.resistance = 0.02; }
    } else {
        big = is_electrolytic(s.parts.find(|own| own.ref == part.name));
        if big == () {
            big = part.value >= 47e-6;
            if big && (own.esr == () || own.value == ()) { guessed.push(`${part.name}: an electrolytic, because of its value`); }
        }
        if own.esr == () { own.esr = if big { 0.3 } else { 0.005 }; }
    }
    if own.value == () {
        let loses = part.kind == "capacitor" && part.value >= 1e-6 && !big;
        own.value = if loses { part.value / 2.0 } else { part.value };
    }
    c.set(part.name, own);
    assumed[part.name] = own;
}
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
    assumed: assumed,
    guessed: guessed,
}
