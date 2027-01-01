// What a disturbance at a connector does to the circuit behind it: a supply that
// goes away, a discharge of static electricity, a surge, or a burst. Simulates
// the clamp, the filter, and the capacitors at one pin with ngspice.
//
//   pin      the pin of the connector, for example "J1.1". Required
//   events   what happens, by a name of your own, for example
//            {"surge":{"kind":"surge","level":"500V","ohms":2},
//             "dip":{"kind":"dip","to":"0V","for":"1ms"}}. Without it an "esd" of
//            4 kV. An event also takes "time", to look for longer
//   supply   the voltage that the port is fed with, for example "24V". A dip
//            needs it
//   clamps   the clamps of the circuit, by reference: the voltage where it begins
//            to conduct, and what it has at which current, from the datasheet:
//            {"D1":{"breakdown":26.7,"clamp":38.9,"clamp_at":15.4}}. With
//            "both_ways":true it does so in both directions, and "nh" is its way
//            to the ground in nanohenries, in place of that of the board
//   load     what the circuit takes at the port, in amperes (0)
//   real     what the other parts are in use, by reference, for example
//            {"C1":{"keeps":{"0V":1,"24V":0.4,"50V":0.15},"esr":"3mΩ"}}: the
//            share of a ceramic that is left at each voltage. A bead whose value in
//            the schematic is a part number needs its ohms at 100 MHz here:
//            {"FB1":{"value":"600R","resistance":"0.1Ω"}}
//   watch    nets to look at, for example ["VIN","+5V"]. Without it the port and
//            the nets one step behind it
//   ground   the net that everything returns to (GND)
//   picture  1 also gives a picture of each event
//
// The parts are the resistors, capacitors, coils, and beads that are on the net of
// the pin, and those one step behind one of them in the line. What else is on these
// nets, such as a chip, is only named in the notes. The way from a clamp to
// the ground plane is measured on the board and stands in `returns`: at 4 kV it adds
// 15 to 20 V for each nanohenry. Fill the zones and save first. The leads inside
// the clamp are not in it, about 1 nH in a package that has some. `volts` has the
// lowest and the highest voltage of each net with both signs of the pulse. Compare
// them with what the parts stand, and for a clamp the current and the energy with
// its datasheet: beyond the current that it is made for, its voltage is only a
// straight line that goes on. **A pulse lifts a ceramic capacitor far above its
// working voltage, and there it has little left**, so the peak is higher than with
// one share. Without `real` one from 1 uF on counts with all of its value at 0 V,
// half of it at `supply`, and a quarter at twice as much, which is a guess, and
// without `supply` with half of it at every voltage: take the points from the curve
// in the datasheet. A net in `stillMoving` had not come to rest at the
// end, so give the event more `time`. The generators have the waveforms of IEC
// 61000-4-29, -4-2, -4-5, and -4-4, and are no proof that a product passes. What
// an unprotected chip does with the pulse is not in it, and neither is what
// jumps to other nets.

import "real-parts" as parts;

if ARGS.pin == () { throw "pass the pin, for example --arg pin=J1.1"; }
let ground = ARGS.ground ?? "GND";
let s = schematic();
let zero = s.net(ground).net;
let place = ARGS.pin.split(".");
let own = s.pins(place[0]).filter(|pin| `${pin.pin}` == place[1]);
if own.len() == 0 { throw `${place[0]} has no pin ${place[1]}`; }
let port = own[0].net;
if port == () || port == zero { throw `${ARGS.pin} is on ${port ?? "no net"}`; }

// The parts at the pin, and one step behind those in the line.
let nets = [port];
let behind = nets;
let refs = [];
for round in 0..2 {
    let next = nets;
    for part in s.parts {
        let kind = parts::passive(part.ref);
        if part.dnp || part.ref in refs || kind == () { continue; }
        let ends = s.pins(part.ref).map(|pin| pin.net);
        if ends.len() != 2 || !(ends[0] in nets || ends[1] in nets) { continue; }
        // A net that only a capacitor leads to has no voltage of its own.
        if kind == "C" && !ends.all(|end| end == zero || end in nets) { continue; }
        // A part to a supply or another line leads away from the port.
        refs.push(part.ref);
        if kind != "C" { for end in ends { if end != zero && !(end in next) { next.push(end); } } }
    }
    nets = next;
    if round == 0 { behind = nets; }
}
let volts = if ARGS.supply == () { () } else { parts::number(ARGS.supply) };
let taken = parts::in_use(s, refs, ground, ARGS.real ?? #{}, 1e-9, volts);
let c = taken.circuit;

let returns = #{};
for name in (ARGS.clamps ?? #{}).keys() {
    let pins = s.pins(name);
    let foot = pins.filter(|pin| pin.net == zero);
    let line = pins.filter(|pin| pin.net in nets);
    if foot.len() == 0 || line.len() == 0 { throw `${name} is not between ${nets} and ${zero}`; }
    let args = ARGS.clamps[name];
    let nh = args.remove("nh") ?? board().inductance(`${name}.${foot[0].pin}`, zero).nh;
    returns[name] = nh;
    if args.forward == () && args.both_ways != true { args.forward = 0.9; args.at = 1; }
    c.diode(name, [`below ${name}`, line[0].net], args);
    c.inductor(`return ${name}`, [`below ${name}`, zero], #{ value: nh * 1e-9, resistance: "1mΩ" });
}
if (ARGS.load ?? 0) != 0 { c.current("load", [port, zero], ARGS.load); }
// A port that nothing draws from would float.
c.resistor("leak", [port, zero], "1M");

let watch = (ARGS.watch ?? behind).map(|net| s.net(net).net);
let results = #{};
let events = ARGS.events ?? #{ esd: #{ kind: "esd", level: "4kV" } };
for name in events.keys() {
    let signs = if events[name].kind == "dip" { [false] } else { [false, true] };
    let volts = #{};
    let joules = #{};
    let amperes = #{};
    let moving = [];
    let lines = [];
    for turned in signs {
        let args = events[name];
        if ARGS.supply != () { args.supply = ARGS.supply; }
        if turned { args.turned = true; }
        let d = c;
        let look = ();
        let t = ();
        try {
            look = d.disturb([port, zero], args);
            t = d.transient(#{ time: look.time, step: look.step });
        } catch (err) { throw `${name}: ${err.message}`; }
        for net in watch {
            let own = t.signal(net);
            let old = volts[net] ?? #{ min: own.min, max: own.max };
            volts[net] = #{ min: min(old.min, own.min), max: max(old.max, own.max) };
            let is_last = max(own.maxAt, own.minAt) > look.time * 0.99;
            let moved = abs(own.last - t.at(net, look.time * 0.9));
            if is_last && moved > (own.max - own.min) / 100 && !(net in moving) { moving.push(net); }
            lines.push(#{ name: if turned { `${net}, turned` } else { net }, points: t.points(net, 2000) });
        }
        for clamp in returns.keys() {
            joules[clamp] = max(joules[clamp] ?? 0.0, t.energy(clamp));
            let through = t.signal(`I(${clamp})`);
            amperes[clamp] = max(amperes[clamp] ?? 0.0, max(through.max, -through.min));
        }
    }
    results[name] = #{ volts: volts, clampAmperes: amperes, clampJoules: joules, stillMoving: moving };
    if ARGS.picture != () { emit(chart(lines, #{ x: "Time, s", y: "Voltage, V", title: `${name} at ${ARGS.pin}` })); }
}
#{
    port: port,
    parts: refs,
    returns: returns,
    events: results,
    assumed: taken.assumed,
    guessed: taken.guessed,
}
