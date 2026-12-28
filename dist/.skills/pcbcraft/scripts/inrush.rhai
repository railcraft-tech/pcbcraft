// The current while the capacitors of a net charge, for the fuse, the contacts,
// and the MOSFET that switches it on. Simulates them with ngspice.
//
//   net     the net that is switched on, for example VBAT_SW. Required
//   volts   the voltage in front of it. Required
//   ohms    everything in series: source, cable, fuse, switch (0.1)
//   ramp    the time in which a soft start lets the voltage rise, for example
//           "5ms". Without it a contact closes at once
//   more    capacitance that is not in the schematic, for example "470uF"
//   ground  the net that everything returns to (GND)
//   picture 1 also gives a picture of the voltage and the current
//
// `i2t` is for the fuse, in A²s. `switchJoules` is what the soft start has to
// take in: compare it with the safe operating area of the MOSFET for the time of
// the ramp. The capacitors count with their full value, which is the worst case
// here, and what the load takes meanwhile is not in it.

if ARGS.net == () || ARGS.volts == () { throw "pass the net and the voltage, for example --arg net=VBAT_SW --arg volts=12"; }
let ground = ARGS.ground ?? "GND";
let volts = ARGS.volts.to_float();
let ohms = (ARGS.ohms ?? 0.1).to_float();
let s = schematic();
let full = [s.net(ARGS.net).net, s.net(ground).net];
let refs = [];
for part in s.parts {
    if !part.ref.starts_with("C") || part.dnp || part.ref in refs { continue; }
    let nets = s.pins(part.ref).map(|pin| pin.net);
    if nets.len() == 2 && full[0] in nets && full[1] in nets { refs.push(part.ref); }
}
if refs.len() == 0 && ARGS.more == () { throw `no capacitor from ${ARGS.net} to ${ground}`; }
let c = s.circuit(refs, #{ ground: ground });
let farads = 0.0;
for part in c.parts { farads += part.value; }
if ARGS.more != () {
    c.capacitor("more", [ARGS.net, ground], ARGS.more);
    farads += parse_value(`${ARGS.more}`);
}
// Not even a contact closes in no time.
let ramp = if ARGS.ramp == () { 1e-7 } else { parse_value(`${ARGS.ramp}`) };
c.voltage("supply", ["source", ground], #{ step: [0, volts], rise: ramp });
c.resistor("series", ["source", ARGS.net], ohms);
c.resistor("leak", [ARGS.net, ground], "1M");

let t = c.transient(#{ time: ramp + 12.0 * ohms * farads });
let amperes = t.signal("I(series)");
let there = t.crossings(ARGS.net, 0.9 * volts);
let charge = amperes.mean * t.time;
if ARGS.picture != () { emit(t.chart([ARGS.net, "I(series)"])); }
#{
    capacitors: refs,
    farads: farads,
    peakAmperes: amperes.max,
    i2t: amperes.rms * amperes.rms * t.time,
    secondsTo90Percent: if there.len() > 0 { there[0].time } else { () },
    // What the source gives at its full voltage, less what comes out of the ramp.
    switchJoules: if ARGS.ramp == () { () } else { volts * charge + t.energy("supply") },
}
