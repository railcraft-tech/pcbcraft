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

// The connectors on a net, by their references: J1, or a part of KiCad's libraries
// for connectors.
fn connectors(s, net) {
    let found = [];
    for part in s.parts {
        let of_library = [part.symbol, part.footprint].some(|own| `${own}`.starts_with("Connector"));
        if part.dnp || !(of_library || is_numbered(part.ref, "J")) { continue; }
        if s.pins(part.ref).some(|pin| pin.net == net) { found.push(part.ref); }
    }
    found
}

// Whether a reference is these letters and a number.
fn is_numbered(name, letters) {
    name.starts_with(letters) && name.len() > letters.len() && name.sub_string(letters.len(), 1) in "0123456789"
}

// "R", "C", "L", or "FB" for a part whose value says what it does, and () for any
// other.
fn passive(name) {
    ["R", "C", "L", "FB"].find(|own| is_numbered(name, own))
}

// The circuit of these parts with what they are in use. `real` has what somebody
// knows of them, by reference. A bead needs its `value` there when that of the
// schematic is a part number, a fuse its cold resistance, and a diode `forward` and
// `at`. For the rest, a ceramic capacitor gets 5 mΩ, and from 1 uF
// on half of its value, which is what voltage may leave of it. An electrolytic
// gets 0.3 ohms, and a coil 20 mΩ. When neither the symbol nor the footprint
// says which capacitor it is, one from 47 uF on is taken for an electrolytic and
// is in `guessed`. `esl` is for each capacitor, or (). `volts` is the working voltage
// of a circuit where it moves far: then a ceramic has all of its value at 0 V, half
// of it at these volts, and a quarter at twice as many. () for one that stays at its
// voltage.
fn in_use(s, refs, ground, real, esl, volts) {
    let told = #{};
    for name in refs { if !(passive(name) in ["R", "C", "L"]) && real[name] != () { told[name] = real[name]; } }
    let c = s.circuit(refs, #{ ground: ground, real: told });
    let names = c.parts.map(|part| part.name);
    for name in real.keys() { if !(name in names) { throw `${name} is none of the parts here. There are ${names}`; } }
    let assumed = #{};
    let guessed = [];
    for part in c.parts {
        let own = real[part.name] ?? #{};
        if part.kind == "diode" { assumed[part.name] = own; continue; }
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
            own.value = part.value;
            let loses = part.kind == "capacitor" && part.value >= 1e-6 && !big;
            if loses && own.keeps == () {
                if volts == () {
                    own.value = part.value / 2.0;
                } else {
                    own.keeps = #{ "0V": 1 };
                    own.keeps[`${volts}V`] = 0.5;
                    own.keeps[`${2.0 * volts}V`] = 0.25;
                }
            }
        }
        c.set(part.name, own);
        assumed[part.name] = own;
    }
    #{ circuit: c, assumed: assumed, guessed: guessed }
}

// Stops at a part that somebody named and nobody solders: it clamps and joins nothing.
fn fitted(s, name) {
    let part = s.parts.find(|own| own.ref == name);
    if part != () && part.dnp { throw `${name} is not fitted (DNP), so nothing goes through it. Leave it out, or take the variant that has it`; }
}

// The circuit with clamps, and how far each of them is from the ground plane, in
// nanohenries: by the board, or `nh` of the clamp. `nets` are those that one can be
// on.
fn with_clamps(c, s, clamps, nets, zero) {
    let returns = #{};
    for name in clamps.keys() {
        fitted(s, name);
        let pins = s.pins(name);
        let foot = pins.filter(|pin| pin.net == zero);
        let line = pins.filter(|pin| pin.net in nets);
        if foot.len() == 0 || line.len() == 0 { throw `${name} is not between ${nets} and ${zero}`; }
        let args = clamps[name];
        let nh = args.remove("nh") ?? board().inductance(`${name}.${foot[0].pin}`, zero).nh;
        returns[name] = nh;
        if args.forward == () && args.both_ways != true { args.forward = 0.9; args.at = 1; }
        c.diode(name, [`below ${name}`, line[0].net], args);
        c.inductor(`return ${name}`, [`below ${name}`, zero], #{ value: nh * 1e-9, resistance: "1mΩ" });
    }
    #{ circuit: c, returns: returns }
}

// The farads of all capacitors in a circuit. One that loses by the voltage counts
// as it is at 0 V.
fn farads(c) {
    let sum = 0.0;
    for part in c.parts {
        if part.kind != "capacitor" { continue; }
        let share = if part.keeps == () || part.keeps.type_of() == "map" { 1 } else { part.keeps };
        sum += number(part.value) * share;
    }
    sum
}

// A number, or what a text such as "10uF" says.
fn number(value) {
    if value.type_of() == "string" { parse_value(value) } else { value.to_float() }
}

// The two nets that a part joins: those of its pins, or of the switch in a transistor
// with more of them. () for any other part.
fn ends(s, name, zero) {
    let pins = s.pins(name);
    if pins.len() > 2 { pins = pins.filter(|pin| pin.name in ["D", "S", "IN", "OUT", "VIN", "VOUT"]); }
    let nets = [];
    for pin in pins { if pin.net != () && !(pin.net in nets) { nets.push(pin.net); } }
    if nets.len() == 2 && !(zero in nets) { nets }
}

// The way from `net` to the converter. `through` has the parts on it in any order, and
// what each of them has when it is on: {"F1": "0.2Ω"}. `nets` begins with `net`, and
// each of `links` is a part between two of them.
fn way(s, net, through, zero) {
    let nets = [net];
    let links = [];
    let waiting = through.keys();
    for name in waiting { fitted(s, name); }
    while waiting.len() > 0 {
        let here = nets[-1];
        let next = waiting.find(|name| here in (ends(s, name, zero) ?? []));
        if next == () { throw `none of ${waiting} leads on from ${here}`; }
        let over = ends(s, next, zero).find(|own| own != here);
        if over in nets { throw `${next} leads back to ${over}`; }
        links.push(#{ name: next, nets: [here, over], ohms: through[next] });
        nets.push(over);
        waiting = waiting.filter(|name| name != next);
    }
    #{ nets: nets, links: links }
}

// Whether a part joins `net` with its other net when everything is on: a fuse, a bead,
// a transistor, less than an ohm, or a diode that conducts from here on. A coil does
// not: behind it is the converter.
fn leads_on(s, part, net) {
    if ["F", "FB", "Q"].some(|own| is_numbered(part.ref, own)) { return true; }
    if is_numbered(part.ref, "D") { return s.pins(part.ref).some(|pin| pin.net == net && pin.name == "A"); }
    let is_small = false;
    if is_numbered(part.ref, "R") { try { is_small = parse_value(part.value) < 1.0; } catch { } }
    is_small
}

// What to say of the capacitors that such parts join with the last of `nets`, and that
// nobody counts. `known` are the parts that somebody does.
fn behind(s, nets, known, zero) {
    let seen = nets;
    let waiting = [#{ net: nets[-1], through: [] }];
    let notes = [];
    let all = s.parts.filter(|part| !part.dnp && !(part.ref in known));
    while waiting.len() > 0 {
        let here = waiting.remove(0);
        if here.through.len() > 0 {
            let found = capacitors(s, [here.net], zero);
            if found.len() > 0 {
                let given = "";
                for name in here.through { given += `${if given == "" { "" } else { "," }}"${name}":"…"`; }
                notes.push(`${listed(found)} on ${here.net} are behind ${listed(here.through)}, and not in this answer. When the converter is there, pass through={${given}} with the resistance of each when it is on`);
            }
        }
        for part in all {
            if !leads_on(s, part, here.net) { continue; }
            let own = ends(s, part.ref, zero) ?? [];
            if !(here.net in own) { continue; }
            let over = own.find(|net| net != here.net);
            if over in seen { continue; }
            seen.push(over);
            waiting.push(#{ net: over, through: here.through + [part.ref] });
        }
    }
    notes
}

// C2, C3
fn listed(names) {
    names.reduce(|text, name| if text == () { name } else { `${text}, ${name}` })
}

// The two nets of a coil, by full name: the one it was asked about, and the other.
fn sides(s, coil, net) {
    fitted(s, coil);
    let own = s.net(net).net;
    let ends = s.pins(coil).map(|pin| pin.net);
    if ends.len() != 2 || !(own in ends) { throw `${coil} is between ${ends}, and not on ${own}`; }
    [own, if ends[0] == own { ends[1] } else { ends[0] }]
}
