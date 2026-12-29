// Boards or drafts side by side: vias and track length of each net, how many
// pads have a place for a via, and how far each supply pin is from its nearest
// capacitor.
//
//   boards  board files, for example ["old/a.kicad_pcb","a.kicad_pcb"] (the board of the project)
//   drafts  changes to try on the first board: a name and a list as d.items() gives it for each,
//           for example {"C104 moved":[{"kind":"move","ref":"C104","at":[20,31.5]}]}
//   nets    only these nets, for example ["3V3","GND"]
//   chips   the parts whose supply pins count (all that start with U or IC)
//   ground  the ground net (the one with the most pads on the first board)
//   limit   how many rows of each table to list (20)
//
// Every list of numbers has one for each of `columns`, and () where a board does
// not have that net or pin. The tables have only rows that differ, those with
// the largest difference first; a via counts like a millimetre there. A supply
// pin is one on a net with a capacitor to ground. Its distance goes from pad edge
// to pad edge, also to the other side of the board. `viaPlaces` leaves all tracks out,
// so it is about the placement alone.

fn short(x) { (x * 100.0).round() / 100.0 }

fn list(value) { if type_of(value) == "array" { value } else { [value] } }

fn gap(a, b) {
    let x = if a.xMin > b.xMax { a.xMin - b.xMax } else if b.xMin > a.xMax { b.xMin - a.xMax } else { 0.0 };
    let y = if a.yMin > b.yMax { a.yMin - b.yMax } else if b.yMin > a.yMax { b.yMin - a.yMax } else { 0.0 };
    (x * x + y * y).sqrt()
}

fn middle(a, b) { [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0] }

fn between(a, b) { ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt() }

// The way along the middle of a track, from the outline around it: a side, a
// round end, the other side, and the other end. A track without length is a dot.
fn length(sides) {
    if sides == () { return 0.0; }
    let from = middle(sides[2].to, sides[3].to);
    let to = middle(sides[0].to, sides[1].to);
    if sides[0].kind != "arc" { return between(from, to); }
    let via = middle(sides[0].mid, sides[2].mid);
    between(from, via) + between(via, to)
}

// Vias and track length of every net.
fn copper(b) {
    let nets = #{};
    for net in b.nets { nets[net.name] = #{ vias: 0, mm: 0.0 }; }
    for track in b.shapes(#{ source: "track" }) {
        if track.net == () { continue; }
        // One without pads.
        if !(track.net in nets) { nets[track.net] = #{ vias: 0, mm: 0.0 }; }
        nets[track.net].mm += length(track.occupied.segments);
    }
    // A via has a shape on each of its layers.
    let seen = #{};
    for via in b.shapes(#{ source: "via" }) {
        let key = `${via.net} ${via.at}`;
        if key in seen || !(via.net in nets) { continue; }
        seen[key] = true;
        nets[via.net].vias += 1;
    }
    nets
}

// The nearest capacitor to ground of every supply pin.
fn supply_pins(b, chips, ground) {
    let capacitors = #{};
    let parts = [];
    for part in b.parts {
        if part.ref in chips || (chips.is_empty() && (part.ref.starts_with("U") || part.ref.starts_with("IC"))) {
            parts.push(part.ref);
        }
        if part.pads != 2 || !part.ref.starts_with("C") { continue; }
        let pads = b.shapes(#{ ref: part.ref, source: "pad" });
        if !pads.some(|pad| pad.net == ground) { continue; }
        for pad in pads {
            if pad.net == () || pad.net == ground { continue; }
            if !(pad.net in capacitors) { capacitors[pad.net] = []; }
            capacitors[pad.net].push(#{ ref: part.ref, box: pad.window });
        }
    }
    let pins = #{};
    for chip in parts {
        for pad in b.shapes(#{ ref: chip, source: "pad" }) {
            if !(pad.net in capacitors) { continue; }
            let pin = `${chip}.${pad.pad}`;
            for own in capacitors[pad.net] {
                let mm = gap(pad.window, own.box);
                if !(pin in pins) || mm < pins[pin].mm { pins[pin] = #{ net: pad.net, ref: own.ref, mm: mm }; }
            }
        }
    }
    pins
}

// How many pads have a place for a via. The project has to say how wide a track is.
fn via_places(b, nets) {
    let ask = #{ tracks: false, limit: 0 };
    if nets != () { ask.nets = nets; }
    let answer = ();
    try { answer = b.via_places(ask).total; } catch (err) { answer = #{ problem: err.message }; }
    answer
}

// From the smallest to the largest number. One that is missing counts as zero.
fn spread(numbers) {
    let least = ();
    let most = ();
    for number in numbers {
        let own = (number ?? 0).to_float();
        if least == () || own < least { least = own; }
        if most == () || own > most { most = own; }
    }
    most - least
}

// The names that any of the maps has.
fn names(maps) {
    let all = #{};
    for own in maps { all += own; }
    all.keys()
}

fn largest(rows, limit) {
    let rows = rows.filter(|row| row.differs > 0.005);
    rows.sort(|a, b| if a.differs > b.differs { -1 } else if a.differs < b.differs { 1 } else { 0 });
    for i in 0..rows.len() { rows[i].remove("differs"); }
    #{ differ: rows.len(), rows: if rows.len() > limit { rows.extract(0, limit) } else { rows } }
}

let boards = list(ARGS.boards ?? []);
let first = if boards.is_empty() { board() } else { board(boards[0]) };
let columns = if boards.is_empty() { ["board"] } else { boards };
let all = if boards.is_empty() { [first] } else { boards.map(|path| board(path)) };
let drafts = ARGS.drafts ?? #{};
for name in drafts.keys() {
    columns.push(name);
    all.push(first.draft(drafts[name]).as_board());
}
if all.len() < 2 { throw "pass two files in boards, or a draft in drafts"; }

let ground = ARGS.ground;
if ground == () {
    let most = 0;
    for net in first.nets { if net.pads > most { most = net.pads; ground = net.name; } }
}
let wanted = if ARGS.nets == () { () } else { list(ARGS.nets) };
let limit = ARGS.limit ?? 20;
let copper = all.map(|b| copper(b));
let pins = all.map(|b| supply_pins(b, list(ARGS.chips ?? []), ground));

let nets = [];
for name in names(copper) {
    if wanted != () && !(name in wanted) { continue; }
    let vias = copper.map(|own| own[name]?.vias);
    let mm = copper.map(|own| if name in own { short(own[name].mm) } else { () });
    nets.push(#{ net: name, vias: vias, lengthMm: mm, differs: spread(vias) + spread(mm) });
}
let ways = [];
for pin in names(pins) {
    let own = pins.map(|own| own[pin]);
    let net = own.find(|own| own != ()).net;
    if wanted != () && !(net in wanted) { continue; }
    let mm = own.map(|own| if own == () { () } else { short(own.mm) });
    ways.push(#{ pin: pin, net: net, mm: mm, capacitor: own.map(|own| own?.ref), differs: spread(mm) });
}
let totals = [];
for (b, i) in all {
    let vias = 0;
    let mm = 0.0;
    for net in nets { vias += net.vias[i] ?? 0; mm += net.lengthMm[i] ?? 0.0; }
    let far = ways.filter(|way| way.mm[i] != ()).map(|way| way.mm[i]);
    totals.push(#{
        board: columns[i],
        vias: vias,
        lengthMm: short(mm),
        viaPlaces: via_places(b, wanted),
        supplyPins: far.len(),
        capacitorMm: if far.is_empty() { () } else {
            #{ mean: short(far.reduce(|sum, mm| sum + mm, 0.0) / far.len()), most: far.reduce(|most, mm| if mm > most { mm } else { most }, 0.0) }
        },
    });
}
#{ columns: columns, ground: ground, totals: totals, nets: largest(nets, limit), supplyPins: largest(ways, limit) }
