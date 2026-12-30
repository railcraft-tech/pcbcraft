// A 50 ohm line on an outer layer: length, width, vias, the gap to the ground
// beside it, and the largest distance between the ground vias along each side.
//
//   net        the line. Required
//   ground     the ground net (GND)
//   frequency  highest frequency in MHz (2450). It sets the goal for the vias
//   er         dielectric constant (4.4)
//   near       how far from the line a ground via still counts, in millimetres (2.5)
//
// Left and right are seen in the direction of `from` to `to`.

let STEP = 0.1;

fn middle(a, b) { [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0] }
fn between(a, b) { ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt() }
fn short(x) { (x * 100.0).round() / 100.0 }
fn key(p) { `${(p[0] * 1000.0).round().to_int()},${(p[1] * 1000.0).round().to_int()}` }

// The distance from `at` along the unit vector `to` until an edge, or `far`.
fn ray(edges, at, to, far) {
    let best = far;
    for e in edges {
        let dx = e[2] - e[0];
        let dy = e[3] - e[1];
        let d = to[0] * dy - to[1] * dx;
        if d == 0.0 { continue; }
        let u = ((e[0] - at[0]) * to[1] - (e[1] - at[1]) * to[0]) / d;
        if u < 0.0 || u > 1.0 { continue; }
        let t = ((e[0] - at[0]) * dy - (e[1] - at[1]) * dx) / d;
        if t > 0.0 && t < best { best = t; }
    }
    best
}

if ARGS.net == () { throw "pass the line, for example --arg net=RF_OUT"; }
let b = board();
let ground = ARGS.ground ?? "GND";
let near = (ARGS.near ?? 2.5).to_float();
let goal = 299792.458 / (ARGS.frequency ?? 2450).to_float() / (ARGS.er ?? 4.4).to_float().sqrt() / 20.0;
let far = 3.0;

let pieces = [];
let widths = #{};
let total = 0.0;
for t in b.shapes(#{ source: "track", net: ARGS.net }) {
    let s = t.occupied.segments;
    let p = #{ a: middle(s[2].to, s[3].to), b: middle(s[0].to, s[1].to), via: (), layer: t.layer, width: t.width };
    if s[0].kind == "arc" { p.via = middle(s[0].mid, s[2].mid); }
    pieces.push(p);
    let size = if p.via == () { between(p.a, p.b) } else { between(p.a, p.via) + between(p.via, p.b) };
    total += size;
    let name = `${t.layer} ${t.width}`;
    widths[name] = (widths[name] ?? 0.0) + size;
}
if pieces.len() == 0 { throw `${ARGS.net} has no track`; }
for name in widths.keys() { widths[name] = short(widths[name]); }

// Lines from pad to pad. A part in the line, as in a matching network, ends one.
let ends = #{};
for (p, n) in pieces {
    for end in [`${p.layer} ${key(p.a)}`, `${p.layer} ${key(p.b)}`] {
        if end in ends { ends[end].push(n); } else { ends[end] = [n]; }
    }
}
let used = [];
used.pad(pieces.len(), false);
let lines = [];
for n in 0..pieces.len() {
    if used[n] { continue; }
    let layer = pieces[n].layer;
    let first = ends[`${layer} ${key(pieces[n].a)}`].len() == 2;
    let second = ends[`${layer} ${key(pieces[n].b)}`].len() == 2;
    if first && second { continue; }
    let at = if first { pieces[n].b } else { pieces[n].a };
    let points = [at];
    let current = n;
    loop {
        used[current] = true;
        let p = pieces[current];
        let next = if key(p.a) == key(at) { p.b } else { p.a };
        if p.via != () { points.push(p.via); }
        points.push(next);
        at = next;
        let onward = ends[`${layer} ${key(at)}`];
        if onward.len() != 2 { break; }
        current = if onward[0] == current { onward[1] } else { onward[0] };
        if used[current] { break; }
    }
    lines.push(#{ layer: layer, width: pieces[n].width, points: points });
}

let vias = b.shapes(#{ source: "via", net: ground, layer: b.layers[0] });
let result = [];
for line in lines {
    let box = #{ xMin: 1e9, xMax: -1e9, yMin: 1e9, yMax: -1e9 };
    for p in line.points {
        if p[0] - far < box.xMin { box.xMin = p[0] - far; }
        if p[0] + far > box.xMax { box.xMax = p[0] + far; }
        if p[1] - far < box.yMin { box.yMin = p[1] - far; }
        if p[1] + far > box.yMax { box.yMax = p[1] + far; }
    }
    let edges = [];
    for z in b.shapes(#{ source: ["zone", "graphic", "track", "pad", "via"], net: ground, layer: line.layer, window: box }) {
        let o = z.occupied;
        if o.kind == "circle" { continue; }
        let last = o.start;
        for s in o.segments {
            if (last[0] > box.xMin || s.to[0] > box.xMin) && (last[0] < box.xMax || s.to[0] < box.xMax)
                && (last[1] > box.yMin || s.to[1] > box.yMin) && (last[1] < box.yMax || s.to[1] < box.yMax) {
                edges.push([last[0], last[1], s.to[0], s.to[1]]);
            }
            last = s.to;
        }
    }
    // Gaps to the ground on each side, and where along the line each via lies.
    let half = line.width / 2.0;
    let gaps = [[], []];
    let marks = [[0.0], [0.0]];
    let along = 0.0;
    for k in 1..line.points.len() {
        let a = line.points[k - 1];
        let c = line.points[k];
        let size = between(a, c);
        if size < 0.001 { continue; }
        let u = [(c[0] - a[0]) / size, (c[1] - a[1]) / size];
        // Y points down on the board, so this is the left side.
        let left = [u[1], -u[0]];
        let count = (size / STEP).ceiling().to_int();
        for m in 0..count {
            let f = (m.to_float() + 0.5) / count * size;
            let at = [a[0] + u[0] * f, a[1] + u[1] * f];
            gaps[0].push(ray(edges, at, left, far) - half);
            gaps[1].push(ray(edges, at, [-left[0], -left[1]], far) - half);
        }
        for via in vias {
            let d = [via.at[0] - a[0], via.at[1] - a[1]];
            let f = d[0] * u[0] + d[1] * u[1];
            if f < 0.0 || f > size { continue; }
            let side = d[0] * left[0] + d[1] * left[1];
            if side.abs() - half > near { continue; }
            marks[if side > 0.0 { 0 } else { 1 }].push(along + f);
        }
        along += size;
    }
    let row = #{ layer: line.layer, widthMm: line.width, lengthMm: short(along), from: line.points[0], to: line.points[line.points.len() - 1] };
    for (name, i) in ["left", "right"] {
        let list = gaps[i];
        list.sort();
        let at = marks[i];
        at.push(along);
        at.sort();
        let widest = 0.0;
        for n in 1..at.len() { if at[n] - at[n - 1] > widest { widest = at[n] - at[n - 1]; } }
        row[name] = #{
            groundGapMm: #{ least: short(list[0]), middle: short(list[list.len() / 2]), most: if list[list.len() - 1] >= far - half - 0.001 { "none" } else { short(list[list.len() - 1]) } },
            vias: at.len() - 2,
            widestViaGapMm: short(widest),
        };
    }
    result.push(row);
}
#{
    net: ARGS.net,
    lengthMm: short(total),
    tracks: widths,
    vias: b.shapes(#{ source: "via", net: ARGS.net, layer: b.layers[0] }).len(),
    pads: b.pads(ARGS.net).map(|p| `${p.ref}.${p.pad}`),
    viaGoalMm: short(goal),
    lines: result,
}
