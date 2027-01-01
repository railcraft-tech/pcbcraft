// The way from the pins of a chip through each capacitor and back, for a
// converter's hot loop or for decoupling, and the vias at the capacitor and
// in the exposed pad.
//
//   chip   the reference, for example U3. Required
//   nets   only capacitors between these two nets, for example ["VIN","GND"]
//   via    count vias whose edge is at most this far from the pad, in millimetres (1)
//   limit  how many capacitors to list for each pair of nets (4)
//
// `loopMm` is the gap from pin to capacitor plus the gap back, pad edge to pad
// edge. The real track is never shorter, and may be missing: ask
// board_unrouted. Buck: look at VIN and ground. Boost: look at VOUT and ground.

fn gap(a, b) {
    let x = if a.xMin > b.xMax { a.xMin - b.xMax } else if b.xMin > a.xMax { b.xMin - a.xMax } else { 0.0 };
    let y = if a.yMin > b.yMax { a.yMin - b.yMax } else if b.yMin > a.yMax { b.yMin - a.yMax } else { 0.0 };
    (x * x + y * y).sqrt()
}

fn short(x) { (x * 100.0).round() / 100.0 }

// Every pad once, though a pad through the board has a shape on each layer.
fn pads_of(shapes) {
    let seen = [];
    let pads = [];
    for s in shapes {
        if s.net == () { continue; }
        let id = `${s.pad} ${s.window}`;
        if id in seen { continue; }
        seen.push(id);
        pads.push(#{ pad: s.pad, net: s.net, box: s.window, layer: s.layer, area: (s.window.xMax - s.window.xMin) * (s.window.yMax - s.window.yMin) });
    }
    pads
}

// The nearest pin of a net to a pad.
fn nearest(pins, net, box) {
    let best = ();
    for p in pins {
        if p.net != net { continue; }
        let mm = gap(p.box, box);
        if best == () || mm < best.mm { best = #{ pad: p.pad, mm: mm }; }
    }
    best
}

if ARGS.chip == () { throw "pass the chip, for example --arg chip=U3"; }
let b = board();
let within = (ARGS.via ?? 1).to_float();
let limit = ARGS.limit ?? 4;
let outer = [b.layers[0], b.layers[b.layers.len() - 1]];
let pins = pads_of(b.shapes(#{ ref: ARGS.chip, source: "pad", layer: outer }));
let nets = [];
for p in pins { if !(p.net in nets) { nets.push(p.net); } }
if ARGS.nets != () {
    for net in ARGS.nets { if !(net in nets) { throw `${ARGS.chip} has no pin on ${net}. It has ${nets}`; } }
}

let vias = #{};
let pads_by_ref = #{};
for pad in b.shapes(#{source: "pad", layer: outer}) {
    let reference = pad.ref;
    if reference == () || !reference.starts_with("C") { continue; }
    if reference in pads_by_ref { pads_by_ref[reference].push(pad); }
    else { pads_by_ref[reference] = [pad]; }
}
let pairs = #{};
for part in b.parts {
    if part.pads != 2 || !part.ref.starts_with("C") { continue; }
    let pads = pads_of(pads_by_ref[part.ref] ?? []);
    if pads.len() != 2 || pads[0].net == pads[1].net { continue; }
    let wanted = ARGS.nets ?? nets;
    if !(pads[0].net in wanted && pads[1].net in wanted) { continue; }
    let sides = [nearest(pins, pads[0].net, pads[0].box), nearest(pins, pads[1].net, pads[1].box)];
    let row = #{ ref: part.ref, value: part.value, side: part.side, loopMm: short(sides[0].mm + sides[1].mm) };
    for (pad, i) in pads {
        if !(pad.net in vias) { vias[pad.net] = b.shapes(#{ net: pad.net, source: "via", layer: outer[0] }); }
        let near = 0;
        for via in vias[pad.net] { if gap(via.window, pad.box) <= within { near += 1; } }
        row[pad.net] = #{ pin: sides[i].pad, mm: short(sides[i].mm), vias: near };
    }
    let pair = if pads[0].net < pads[1].net { `${pads[0].net} - ${pads[1].net}` } else { `${pads[1].net} - ${pads[0].net}` };
    if pair in pairs { pairs[pair].push(row); } else { pairs[pair] = [row]; }
}
let loops = #{};
for pair in pairs.keys() {
    let rows = pairs[pair];
    rows.sort(|a, b| if a.loopMm < b.loopMm { -1 } else if a.loopMm > b.loopMm { 1 } else { 0 });
    loops[pair] = if rows.len() > limit { rows.extract(0, limit) } else { rows };
}

// The largest pad on the chip's own side is the exposed pad, when it is much
// larger than every other pin. Its number may repeat on the thermal vias.
let side = b.part(ARGS.chip).side;
let own = pads_of(b.shapes(#{ ref: ARGS.chip, source: "pad", layer: if side == "front" { outer[0] } else { outer[1] } }));
let largest = ();
for p in own { if largest == () || p.area > largest.area { largest = p; } }
let second = 0.0;
for p in own { if p.pad != largest.pad && p.area > second { second = p.area; } }
let exposed = ();
if largest != () && own.len() > 4 && largest.area > 3.0 * second {
    let box = largest.box;
    let inside = 0;
    // Vias of the board and holes of the footprint alike.
    for hole in b.shapes(#{ net: largest.net, source: "hole", layer: "drill" }) {
        let at = hole.at;
        if at[0] > box.xMin && at[0] < box.xMax && at[1] > box.yMin && at[1] < box.yMax { inside += 1; }
    }
    exposed = #{ pad: largest.pad, net: largest.net, mm2: short(largest.area), vias: inside };
}
#{ chip: ARGS.chip, side: side, loops: loops, exposedPad: exposed }
