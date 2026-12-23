// A DCC decoder connector on the board against its pin table: which net is on
// which function, contacts that belong together, the pitch, and whether the
// numbering is mirrored.
//
//   ref    the connector, for example J1. Required
//   type   21mtc, plux22, next18, next18s, or e24. Required
//
// Tables: NEM 658, 660, 662, and 664, editions of 2025. `power` switches a load
// to ground, `logic` gives at most 0.5 mA.

const TABLES = #{
    "21mtc": #{ pins: 22, pitch: 1.27, key: "11", rows: "loop", logic: [1, 2, 3, 4, 5, 6, 13, 17], join: [], names: [
        "GPIO_A / AUX7", "GPIO_B / AUX8", "AUX6", "AUX4", "ZBCLK / GPIO_C / AUX9", "ZBDATA / GPIO_D / AUX10", "F0_r", "F0_f",
        "LS_A", "LS_B", "key", "VCC", "AUX3", "AUX2", "AUX1", "U+", "AUX5", "MOTOR-", "MOTOR+", "GND", "TRACK_LEFT", "TRACK_RIGHT"] },
    "plux22": #{ pins: 22, pitch: 1.27, key: "11", rows: "zigzag", logic: [1, 3, 4], join: [], names: [
        "GPIO_C / AUX10", "AUX3", "ZBCLK / GPIO_A / AUX8", "ZBDATA / GPIO_B / AUX9", "GND", "CAP+", "F0_f", "MOTOR+", "U+", "MOTOR-",
        "key", "TRACK_RIGHT", "F0_r", "TRACK_LEFT", "LS_A", "AUX1", "LS_B", "AUX2", "AUX4", "AUX5", "AUX6", "AUX7"] },
    "next18": #{ pins: 18, pitch: (), key: (), rows: "loop", logic: [4, 7, 13, 16], join: [["1", "18"], ["9", "10"], ["6", "15"], ["5", "14"]], names: [
        "TRACK_RIGHT", "MOTOR+", "AUX1", "ZBCLK / GPIO_A / AUX3", "GND", "U+", "AUX6", "F0_f", "TRACK_LEFT", "TRACK_LEFT",
        "MOTOR-", "AUX2", "ZBDATA / GPIO_B / AUX4", "GND", "U+", "AUX5", "F0_r", "TRACK_RIGHT"] },
    "next18s": #{ pins: 18, pitch: (), key: (), rows: "loop", logic: [4, 13], join: [["1", "18"], ["9", "10"], ["6", "15"], ["5", "14"]], names: [
        "TRACK_RIGHT", "MOTOR+", "AUX1", "ZBCLK / GPIO_A / AUX3", "GND", "U+", "LS_B", "F0_f", "TRACK_LEFT", "TRACK_LEFT",
        "MOTOR-", "AUX2", "ZBDATA / GPIO_B / AUX4", "GND", "U+", "LS_A", "F0_r", "TRACK_RIGHT"] },
    "e24": #{ pins: 24, pitch: (), key: (), rows: "loop", logic: [19, 20, 21, 23, 24], join: [["3", "22"], ["4", "5"], ["6", "7"], ["X1A", "X1B"], ["X2A", "X2B"]], names: [
        "LS_B", "LS_A", "GND", "MOTOR-", "MOTOR-", "MOTOR+", "MOTOR+", "CAP+", "F0_f", "F0_r", "AUX1", "AUX2",
        "AUX8", "AUX7", "AUX6", "AUX5", "U+", "VCC", "GPIO_C / AUX10", "AUX4", "AUX3", "U_", "ZBCLK / GPIO_A / AUX12", "ZBDATA / GPIO_B / AUX11"] },
};

fn between(a, b) { ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt() }

// The AUX number in a net name, or 0. AUX1 and AUX10 are different ones.
fn aux_of(name) {
    let text = name.to_upper();
    let at = text.index_of("AUX");
    if at < 0 { return 0; }
    let digits = "";
    for c in text.sub_string(at + 3) {
        if c == '_' && digits == "" { continue; }
        if !(c in "0123456789") { break; }
        digits += c;
    }
    if digits == "" { 0 } else { parse_int(digits) }
}

if ARGS.ref == () || ARGS.type == () { throw "pass the connector and its type, for example --arg ref=J1 --arg type=21mtc"; }
let table = global::TABLES[ARGS.type.to_lower()];
if table == () { throw `type is one of ${global::TABLES.keys()}`; }
if ARGS.type.to_lower() == "e24" { table.names[21] = "GND"; }

let b = board();
let part = b.part(ARGS.ref);
let net = #{};
let at = #{};
for pad in part.pads { net[pad.pad] = pad.net ?? ""; at[pad.pad] = pad.at; }
let warnings = [];
let rows = [];
let names = #{};
for (name, i) in table.names { names[(i + 1).to_string()] = name; }
if ARGS.type.to_lower() == "e24" {
    for id in ["X1A", "X1B"] { names[id] = "TRACK_LEFT"; }
    for id in ["X2A", "X2B"] { names[id] = "TRACK_RIGHT"; }
}
let order = [];
for i in 1..(table.pins + 1) { order.push(i.to_string()); }
for id in names.keys() { if !(id in order) { order.push(id); } }
for id in order {
    let name = names[id];
    if !(id in net) {
        if id != table.key { warnings.push(`no pad ${id} (${name})`); }
        continue;
    }
    let kind = if name == "key" { "key" } else if id.len() < 3 && parse_int(id) in table.logic { "logic" }
        else if name.starts_with("AUX") || name.starts_with("F0") { "power" } else { "" };
    rows.push(#{ pin: id, function: name, kind: kind, net: net[id], at: at[id] });
    if name == "key" && net[id] != "" && !net[id].starts_with("unconnected-") { warnings.push(`pin ${id} is the key and has the net ${net[id]}`); }
    let own = aux_of(net[id]);
    if own > 0 {
        let fits = false;
        for each in name.split("/") { if aux_of(each) == own { fits = true; } }
        if !fits { warnings.push(`pin ${id} is ${name} and has the net ${net[id]}`); }
    }
    let upper = net[id].to_upper();
    if name != "GND" && (upper == "GND" || upper.ends_with("/GND")) { warnings.push(`pin ${id} is ${name} and is on GND`); }
}
for id in net.keys() { if !(id in names) && net[id] != "" { rows.push(#{ pin: id, function: "not in the table", kind: "", net: net[id], at: at[id] }); } }
for pair in table.join {
    if pair[0] in net && pair[1] in net && net[pair[0]] != net[pair[1]] {
        warnings.push(`pins ${pair[0]} and ${pair[1]} are both ${names[pair[0]]} and have the nets ${net[pair[0]]} and ${net[pair[1]]}`);
    }
}

// Pin 1, the next pin of its row, the end of that row, and the pin opposite 1.
// A 21MTC connector has no pad at the end of the row, because it is the key.
let half = table.pins / 2;
let steps = if table.rows != "zigzag" && !(half.to_string() in at) { half - 2 } else { half - 1 };
let ids = if table.rows == "zigzag" { ["1", "3", (1 + 2 * steps).to_string(), "2"] } else { ["1", "2", (1 + steps).to_string(), table.pins.to_string()] };
let turn = ();
let pitch = ();
if ids.all(|id| id in at) {
    let along = [at[ids[2]][0] - at[ids[0]][0], at[ids[2]][1] - at[ids[0]][1]];
    let across = [at[ids[3]][0] - at[ids[0]][0], at[ids[3]][1] - at[ids[0]][1]];
    let row = between(at[ids[0]], at[ids[2]]);
    let next = between(at[ids[0]], at[ids[1]]);
    let skew = (along[0] * across[0] + along[1] * across[1]).abs() / (row * between(at[ids[0]], at[ids[3]]));
    if skew > 0.02 || (row - next * steps).abs() > 0.1 {
        warnings.push(`the pads are not numbered like this connector: ${ids[0]}, ${ids[1]}, and ${ids[2]} have to lie in one row, and ${ids[3]} opposite ${ids[0]}`);
    } else {
        // Y points down in the file, so a negative product is counter-clockwise from the front.
        turn = if (along[0] * across[1] - along[1] * across[0] < 0.0) == (part.side == "front") { "counter-clockwise" } else { "clockwise" };
        pitch = (next * 1000.0).round() / 1000.0;
        if table.pitch != () && (pitch - table.pitch).abs() > 0.01 { warnings.push(`the pitch is ${pitch} mm and has to be ${table.pitch} mm`); }
    }
} else {
    warnings.push(`the direction of the numbers is not known: it needs the pads ${ids}`);
}
#{ ref: ARGS.ref, type: ARGS.type, side: part.side, pitchMm: pitch, numberingSeenFromItsSide: turn, warnings: warnings, pins: rows.map(|r| `${r.pin}  ${r.function}  ${r.kind}  ${r.net}  ${r.at}`) }
