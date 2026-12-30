// What the scripts that simulate have in common. It is no script of its own.
// `import "real-parts" as parts;` brings it in.

// The fitted capacitors from any of these nets to the ground, all by full name.
fn capacitors(s, nets, zero) {
    let found = [];
    for part in s.parts {
        if !part.ref.starts_with("C") || part.dnp || part.ref in found { continue; }
        let own = s.pins(part.ref).map(|pin| pin.net);
        if own.len() == 2 && zero in own && nets.some(|net| net in own) { found.push(part.ref); }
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

// "R", "C", "L", or "FB" for a part whose value says what it does, and () for any
// other.
fn passive(name) {
    ["R", "C", "L", "FB"].find(|own| {
        name.starts_with(own) && name.len() > own.len() && name.sub_string(own.len(), 1) in "0123456789"
    })
}

// The circuit of these parts with what they are in use. `real` has what somebody
// knows of them, by reference, and a bead needs its `value` there when that of the
// schematic is a part number. For the rest, a ceramic capacitor gets 5 mΩ, and from 1 uF
// on half of its value, which is what voltage may leave of it. An electrolytic
// gets 0.3 ohms, and a coil 20 mΩ. When neither the symbol nor the footprint
// says which capacitor it is, one from 47 uF on is taken for an electrolytic and
// is in `guessed`. `esl` is for each capacitor, or ().
fn in_use(s, refs, ground, real, esl) {
    let beads = #{};
    for name in refs { if name.starts_with("FB") && real[name] != () { beads[name] = real[name]; } }
    let c = s.circuit(refs, #{ ground: ground, real: beads });
    let names = c.parts.map(|part| part.name);
    for name in real.keys() { if !(name in names) { throw `${name} is none of the parts here. There are ${names}`; } }
    let assumed = #{};
    let guessed = [];
    for part in c.parts {
        let own = real[part.name] ?? #{};
        let big = false;
        if part.kind == "inductor" {
            if own.resistance == () { own.resistance = 0.02; }
        } else if part.kind == "capacitor" {
            big = is_electrolytic(s.parts.find(|own| own.ref == part.name));
            if big == () {
                big = part.value >= 47e-6;
                if big && (own.esr == () || own.value == ()) { guessed.push(`${part.name}: an electrolytic, because of its value`); }
            }
            if own.esr == () { own.esr = if big { 0.3 } else { 0.005 }; }
            if own.esl == () && esl != () { own.esl = esl; }
        }
        if own.value == () {
            let loses = part.kind == "capacitor" && part.value >= 1e-6 && !big;
            own.value = if loses { part.value / 2.0 } else { part.value };
        }
        c.set(part.name, own);
        assumed[part.name] = own;
    }
    #{ circuit: c, assumed: assumed, guessed: guessed }
}

// The farads of all capacitors in a circuit.
fn farads(c) {
    let sum = 0.0;
    for part in c.parts {
        if part.kind == "capacitor" { sum += if part.value.type_of() == "string" { parse_value(part.value) } else { part.value.to_float() }; }
    }
    sum
}

// The two nets of a coil, by full name: the one it was asked about, and the other.
fn sides(s, coil, net) {
    let own = s.net(net).net;
    let ends = s.pins(coil).map(|pin| pin.net);
    if ends.len() != 2 || !(own in ends) { throw `${coil} is between ${ends}, and not on ${own}`; }
    [own, if ends[0] == own { ends[1] } else { ends[0] }]
}
