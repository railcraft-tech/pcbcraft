// Tracks that cross a gap in the plane beside their layer, and how far the
// return current has to go around that gap.
//
//   net      one net or a list. Default: every net without a pour of its own
//   detour   report gaps that cost more than this many millimetres (2)
//   reach    how far around a gap to look for a way, in millimetres (12)
//   fill     a layer is a plane when its pours cover this share of the board (0.25)
//   share    a net belongs to the plane, or has a pour of its own, from this share (0.05)
//   limit    how many findings to return (25)
//   picture  true: also a picture of the worst gap
//
// Reads the pours as they were last filled. Fill the zones and save first.
// Between two planes the nearer one counts, by the stackup in the board file.
// `alsoOver` names the farther one when it is whole along the gap: copper of one
// net, with no hole that costs more than `detour`. Then the return current goes
// on there, on a longer way through the board but without a loop around the gap,
// so the `status` is "warning". Everything else is "failed" and comes first. Two
// planes at about the same distance count as one, and so do both when the
// stackup is missing: then a gap in only one of them is not reported.
// `near` lists what lies in the plane at the gap. Ground beside the track on
// its own layer is not counted, though it carries a part of the return current.
// Not found: a track that runs along the edge of a gap without crossing it.

let STEP = 0.1;
let CELL = 0.2;

fn area(points) {
    let twice = 0.0;
    let last = points[points.len() - 1];
    for p in points {
        twice += last[0] * p[1] - p[0] * last[1];
        last = p;
    }
    twice.abs() / 2.0
}

fn corners(outline) {
    if outline.kind == "circle" {
        let points = [];
        for i in 0..12 {
            let angle = i.to_float() * PI() / 6.0;
            points.push([outline.center[0] + outline.radius * angle.cos(), outline.center[1] + outline.radius * angle.sin()]);
        }
        return points;
    }
    let points = [outline.start];
    for s in outline.segments {
        if s.kind == "arc" { points.push(s.mid); }
        points.push(s.to);
    }
    points
}

// `this` is a plane: rows of spans `x0, x1, net`, one row for each STEP.
fn add(points, net, step) {
    let crossings = #{};
    let last = points[points.len() - 1];
    for p in points {
        let a = last;
        let b = p;
        last = p;
        if a[1] == b[1] { continue; }
        if a[1] > b[1] { let t = a; a = b; b = t; }
        let slope = (b[0] - a[0]) / (b[1] - a[1]);
        let row = ((a[1] - this.y) / step - 0.5).ceiling().to_int();
        if row < 0 { row = 0; }
        loop {
            let y = this.y + (row + 0.5) * step;
            if y >= b[1] || row >= this.rows.len() { break; }
            let key = row.to_string();
            let x = a[0] + (y - a[1]) * slope;
            if key in crossings { crossings[key].push(x); } else { crossings[key] = [x]; }
            row += 1;
        }
    }
    for key in crossings.keys() {
        let xs = crossings[key];
        xs.sort();
        let row = parse_int(key);
        let i = 0;
        while i + 1 < xs.len() {
            if xs[i + 1] - xs[i] > 0.001 {
                this.rows[row].push(xs[i]);
                this.rows[row].push(xs[i + 1]);
                this.rows[row].push(net);
            }
            i += 2;
        }
    }
}

// The net of the plane at a point, or -1 over a gap. `keep` wins where two overlap.
fn net_at(x, y, step, keep) {
    let row = ((y - this.y) / step).floor().to_int();
    if row < 0 || row >= this.rows.len() { return -1; }
    let spans = this.rows[row];
    let found = -1;
    let i = 0;
    while i < spans.len() {
        if spans[i] <= x && x <= spans[i + 1] {
            if spans[i + 2] == keep { return keep; }
            found = spans[i + 2];
        }
        i += 3;
    }
    found
}

// Copper of `net` all the way from a to b, a short straight line.
fn joined(a, b, net, step) {
    for i in 1..5 {
        let f = i / 5.0;
        if this.net_at(a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, step, net) != net { return false; }
    }
    true
}

// Marks in `copper` where `this` plane has the net, at every half cell.
fn mark(copper, base, x0, y0, wide, high, half, net, step) {
    for r in 0..high {
        let row = ((y0 + r * half - this.y) / step).floor().to_int();
        if row < 0 || row >= this.rows.len() { continue; }
        let spans = this.rows[row];
        let i = 0;
        while i < spans.len() {
            if spans[i + 2] == net {
                let first = ((spans[i] - x0) / half).ceiling().to_int();
                let last = ((spans[i + 1] - x0) / half).floor().to_int();
                if first < 0 { first = 0; }
                if last >= wide { last = wide - 1; }
                for k in (base + r * wide + first)..(base + r * wide + last + 1) { copper[k] = true; }
            }
            i += 3;
        }
    }
    copper
}

// The shortest way from a to b through copper of `net` in these planes, or -1
// within `reach`. `vias` are the places where the way may change the plane.
fn way(sheets, vias, a, b, net, reach, step, cell) {
    // The grid starts at a, so that every way starts on copper.
    let left = ((reach + if a[0] > b[0] { a[0] - b[0] } else { 0.0 }) / cell).ceiling().to_int();
    let up = ((reach + if a[1] > b[1] { a[1] - b[1] } else { 0.0 }) / cell).ceiling().to_int();
    let x0 = a[0] - left * cell;
    let y0 = a[1] - up * cell;
    let w = left + ((reach + if b[0] > a[0] { b[0] - a[0] } else { 0.0 }) / cell).ceiling().to_int() + 1;
    let h = up + ((reach + if b[1] > a[1] { b[1] - a[1] } else { 0.0 }) / cell).ceiling().to_int() + 1;
    // Half cells, or a step jumps over a narrow slot.
    let wide = 2 * w - 1;
    let layer = wide * (2 * h - 1);
    let copper = [];
    copper.pad(layer * sheets.len(), false);
    for l in 0..sheets.len() {
        copper = sheets[l].mark(copper, l * layer, x0, y0, wide, 2 * h - 1, cell / 2.0, net, step);
    }
    let hops = [];
    if sheets.len() > 1 {
        hops.pad(w * h, false);
        for v in vias {
            let x = ((v[0] - x0) / cell).round().to_int();
            let y = ((v[1] - y0) / cell).round().to_int();
            if x >= 0 && y >= 0 && x < w && y < h { hops[y * w + x] = true; }
        }
    }
    let seen = [];
    seen.pad(w * h * sheets.len(), false);
    let most = ((4.0 * reach + 8.0) / cell).to_int() * 2;
    let waves = [];
    for i in 0..(most + 4) { waves.push([]); }
    for l in 0..sheets.len() { if copper[l * layer + 2 * up * wide + 2 * left] { waves[0].push([left, up, l]); } }
    let steps = [[1, 0, 2], [-1, 0, 2], [0, 1, 2], [0, -1, 2], [1, 1, 3], [1, -1, 3], [-1, 1, 3], [-1, -1, 3]];
    let cost = 0;
    while cost < most {
        for c in waves[cost] {
            let l = c[2];
            let index = (l * h + c[1]) * w + c[0];
            if seen[index] { continue; }
            seen[index] = true;
            let here = [x0 + c[0] * cell, y0 + c[1] * cell];
            if (here[0] - b[0]).abs() <= cell && (here[1] - b[1]).abs() <= cell && sheets[l].joined(here, b, net, step) {
                return cost * cell / 2.0;
            }
            if hops.len() > 0 && hops[c[1] * w + c[0]] { waves[cost + 1].push([c[0], c[1], 1 - l]); }
            for s in steps {
                let x = c[0] + s[0];
                let y = c[1] + s[1];
                if x < 0 || y < 0 || x >= w || y >= h || seen[(l * h + y) * w + x] { continue; }
                if !copper[l * layer + 2 * y * wide + 2 * x] || !copper[l * layer + (2 * c[1] + s[1]) * wide + 2 * c[0] + s[0]] { continue; }
                waves[cost + s[2]].push([x, y, l]);
            }
        }
        waves[cost] = [];
        cost += 1;
    }
    -1.0
}

// The net of `this` plane when a return current can follow these points in it,
// else -1. A hole that costs no more than `detour` does not count, such as that
// of a via. `starts` and `stops` say that the track itself starts or stops there.
fn net_along(points, starts, stops, detour, step, cell) {
    let net = -1;
    let last = points[0];
    let hole = false;
    for p in points {
        let here = this.net_at(p[0], p[1], step, net);
        if here < 0 { hole = true; continue; }
        if net >= 0 && here != net { return -1; }
        if hole {
            let cost = between(last, p);
            if net >= 0 {
                let around = way([this], [], last, p, net, detour + 1.0, step, cell);
                if around < 0.0 { return -1; }
                cost = around - cost;
            } else if !starts { return -1; }
            if cost > detour { return -1; }
        }
        net = here;
        last = p;
        hole = false;
    }
    if hole && (!stops || between(last, points[points.len() - 1]) > detour) { return -1; }
    net
}

// Where a net goes through the board.
fn holes(b, net) { b.shapes(#{ source: "hole", layer: "drill", net: net }).map(|s| s.at) }

// The height of each copper layer from the stackup in the board file, or `()`.
fn heights(text, layers) {
    let at = text.index_of("(stackup");
    if at < 0 { return (); }
    let result = #{};
    let height = 0.0;
    let parts = text.sub_string(at, 20000).split("(layer \"");
    parts.remove(0);
    for part in parts {
        let name = part.split("\"")[0];
        let thick = 0.0;
        let values = part.split("(thickness ");
        values.remove(0);
        for v in values { thick += parse_float(v.split(")")[0].split(" ")[0]); }
        if name in layers { result[name] = height; } else if result.len() > 0 { height += thick; }
        if result.len() == layers.len() { return result; }
    }
    ()
}

fn key(p) { `${(p[0] * 1000.0).round().to_int()},${(p[1] * 1000.0).round().to_int()}` }

fn middle(a, b) { [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0] }

fn between(a, b) { ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt() }

fn short(x) { (x * 10.0).round() / 10.0 }

let b = board();
let box = b.outline;
if box == () { throw "the board has no outline on Edge.Cuts"; }
let detour = (ARGS.detour ?? 2).to_float();
let reach = (ARGS.reach ?? 12).to_float();
let fill = (ARGS.fill ?? 0.25).to_float();
let share = (ARGS.share ?? 0.05).to_float();
let limit = ARGS.limit ?? 25;
let board_area = (box.xMax - box.xMin) * (box.yMax - box.yMin);

// The planes, and the nets that have a pour.
let names = [];
let planes = #{};
let poured = [];
for layer in b.layers {
    let zones = [];
    let sizes = #{};
    // Somebody can draw a plane as a shape with a net, too.
    for zone in b.shapes(#{ source: ["zone", "graphic"], layer: layer }) {
        if zone.net == () { continue; }
        let points = corners(zone.occupied);
        sizes[zone.net] = (sizes[zone.net] ?? 0.0) + area(points);
        zones.push([points, zone.net]);
    }
    // Teardrops and small patches are zones too. They are no plane.
    let nets = [];
    let total = 0.0;
    for net in sizes.keys() {
        if sizes[net] < share * board_area { continue; }
        nets.push(net);
        total += sizes[net];
        if !(net in poured) { poured.push(net); }
    }
    if total < fill * board_area { continue; }
    let plane = #{ y: box.yMin, rows: [], nets: nets, share: total / board_area };
    let count = ((box.yMax - box.yMin) / STEP).ceiling().to_int();
    for i in 0..count { plane.rows.push([]); }
    for net in nets { if !(net in names) { names.push(net); } }
    for zone in zones {
        if zone[1] in nets { plane.add(zone[0], names.index_of(zone[1]), STEP); }
    }
    for part in b.shapes(#{ source: ["track", "via", "pad"], layer: layer, net: nets }) {
        plane.add(corners(part.occupied), names.index_of(part.net), STEP);
    }
    planes[layer] = plane;
}
if planes.len() == 0 { throw `no layer has pours over ${fill * 100} % of the board. Fill the zones (B in KiCad) and save.`; }

let wanted = ARGS.net;
if wanted == () {
    wanted = [];
    for net in b.nets { if net.copper && !(net.name in poured) { wanted.push(net.name); } }
} else if type_of(wanted) != "array" { wanted = [wanted]; }

// `read_text` wants a path inside the project: the board's name, or with its folders.
let height = ();
let tail = "";
let folders = b.path;
folders.replace("\\", "/");
folders = folders.split("/");
while folders.len() > 0 && height == () {
    tail = if tail == "" { folders.pop() } else { `${folders.pop()}/${tail}` };
    try { height = heights(read_text(tail), b.layers); break; } catch { }
}
let found = [];
let open = [];
let beside = #{};
let farther = #{};
let checked = 0;
let length = 0.0;
for i in 0..b.layers.len() {
    let layer = b.layers[i];
    let near = [];
    for j in [i - 1, i + 1] {
        if j >= 0 && j < b.layers.len() && b.layers[j] in planes { near.push(b.layers[j]); }
    }
    if near.len() == 2 && height != () {
        let up = height[layer] - height[near[0]];
        let down = height[near[1]] - height[layer];
        if up > 1.5 * down { farther[layer] = near.remove(0); }
        else if down > 1.5 * up { farther[layer] = near.remove(1); }
    }
    beside[layer] = near;
    if wanted.len() == 0 { break; }
    let by_net = #{};
    for t in b.shapes(#{ source: "track", layer: layer, net: wanted }) {
        let s = t.occupied.segments;
        if s == () || s.len() != 4 { continue; }
        let piece = #{ a: middle(s[2].to, s[3].to), b: middle(s[0].to, s[1].to), via: () };
        if s[0].kind == "arc" { piece.via = middle(s[0].mid, s[2].mid); }
        if t.net in by_net { by_net[t.net].push(piece); } else { by_net[t.net] = [piece]; }
    }
    for net in by_net.keys() {
        let pieces = by_net[net];
        if near.len() == 0 {
            let sum = 0.0;
            for p in pieces { sum += between(p.a, p.b); }
            open.push(#{ net: net, layer: layer, lengthMm: short(sum) });
            continue;
        }
        // Join the pieces into lines between pads, vias, and branches.
        let ends = #{};
        for (p, n) in pieces {
            for end in [key(p.a), key(p.b)] {
                if end in ends { ends[end].push(n); } else { ends[end] = [n]; }
            }
        }
        let used = [];
        used.pad(pieces.len(), false);
        for pass in 0..2 {
            for n in 0..pieces.len() {
                if used[n] { continue; }
                let first = ends[key(pieces[n].a)].len() == 2;
                let second = ends[key(pieces[n].b)].len() == 2;
                // Start at an end of a line. What the second pass finds is a ring.
                if pass == 0 && first && second { continue; }
                let line = [];
                let at = if first && !second { pieces[n].b } else { pieces[n].a };
                let current = n;
                line.push(at);
                loop {
                    used[current] = true;
                    let p = pieces[current];
                    let next = if key(p.a) == key(at) { p.b } else { p.a };
                    if p.via != () { line.push(p.via); }
                    line.push(next);
                    at = next;
                    let onward = ends[key(at)];
                    if onward.len() != 2 { break; }
                    current = if onward[0] == current { onward[1] } else { onward[0] };
                    if used[current] { break; }
                }
                // Walk along the line and note where the plane is missing.
                checked += 1;
                let last = ();
                let keep = -1;
                let gap = 0.0;
                let bare = [];
                let start = line[0];
                for k in 1..line.len() {
                    let from = line[k - 1];
                    let to = line[k];
                    let size = between(from, to);
                    length += size;
                    let count = (size / STEP).ceiling().to_int();
                    if count == 0 { continue; }
                    for m in 0..(count + 1) {
                        if m == 0 && k > 1 { continue; }
                        let f = m.to_float() / count;
                        let x = from[0] + (to[0] - from[0]) * f;
                        let y = from[1] + (to[1] - from[1]) * f;
                        let reference = -1;
                        for l in near {
                            let hit = planes[l].net_at(x, y, STEP, keep);
                            if hit >= 0 { reference = hit; if hit == keep { break; } }
                        }
                        if reference < 0 { gap += size / count; bare.push([x, y]); continue; }
                        if gap > 0.0 || (keep >= 0 && reference != keep) {
                            let here = [x, y];
                            let origin = last ?? start;
                            found.push(#{ net: net, layer: layer, from: origin, to: here, gap: gap, before: keep, after: reference, starts: last == (), along: [origin] + bare + [here] });
                        }
                        last = [x, y];
                        keep = reference;
                        gap = 0.0;
                        bare = [];
                    }
                }
                if gap > 0.0 {
                    let origin = last ?? start;
                    found.push(#{ net: net, layer: layer, from: origin, to: at, gap: gap, before: keep, after: -1, starts: last == (), along: [origin] + bare });
                }
            }
        }
    }
}

// How far around each gap is.
let stitches = #{};
let result = [];
for g in found {
    let row = #{
        net: g.net,
        layer: g.layer,
        plane: beside[g.layer],
        at: middle(g.from, g.to).map(|v| (v * 100.0).round() / 100.0),
        gapMm: short(g.gap),
        status: "failed",
        weight: 0.0,
    };
    if g.after < 0 || g.starts {
        // At a pad or via: the return current changes there anyway.
        if g.gap <= detour { continue; }
        row.finding = "no plane up to the end of the track";
        row.weight = g.gap;
    } else if g.before != g.after {
        row.finding = `reference changes from ${names[g.before]} to ${names[g.after]}`;
        row.weight = 100.0 + g.gap;
    } else {
        let best = -1.0;
        let sheets = [];
        for l in beside[g.layer] { sheets.push(planes[l]); }
        let vias = [];
        if sheets.len() == 2 {
            if !(names[g.before] in stitches) { stitches[names[g.before]] = holes(b, names[g.before]); }
            vias = stitches[names[g.before]];
        }
        // Look close by first: most ways are short.
        let wide = 2.0;
        loop {
            if wide > reach { wide = reach; }
            best = way(sheets, vias, g.from, g.to, g.before, wide, STEP, CELL);
            if best >= 0.0 || wide >= reach { break; }
            wide *= 2.5;
        }
        if best < 0.0 {
            row.finding = `no way around the gap within ${reach} mm`;
            row.weight = 1000.0 + g.gap;
        } else {
            let extra = best - between(g.from, g.to);
            if extra <= detour { continue; }
            row.detourMm = short(extra);
            row.finding = `the return current goes ${short(extra)} mm around`;
            row.weight = extra;
        }
    }
    let r = 0.6 + g.gap / 2.0;
    let mid = middle(g.from, g.to);
    let cut = [];
    for s in b.shapes(#{
        layer: beside[g.layer], source: ["track", "via", "pad", "keepout", "zone"], blocks: true,
        window: #{ xMin: mid[0] - r, xMax: mid[0] + r, yMin: mid[1] - r, yMax: mid[1] + r },
    }) {
        if s.net != () && (s.net in names) && s.source != "track" { continue; }
        let text = if s.ref != () { `${s.ref}.${s.pad ?? "?"}` } else { `${s.source} ${s.net ?? ""}` };
        text.trim();
        if !(text in cut) && cut.len() < 5 { cut.push(text); }
    }
    row.near = cut;
    let other = farther[g.layer];
    let below = if other == () { -1 } else { planes[other].net_along(g.along, g.starts, g.after < 0, detour, STEP, CELL) };
    if below >= 0 {
        row.status = "warning";
        row.alsoOver = other;
        row.finding += `, but ${other} (${names[below]}) on the other side is whole there`;
    } else {
        row.weight += 10000.0;
    }
    result.push(row);
}
result.sort(|a, b| if a.weight < b.weight { 1 } else if a.weight > b.weight { -1 } else { 0 });
let total = result.len();
let warnings = result.filter(|row| row.status == "warning").len();
let by_net = #{};
for row in result { by_net[row.net] = (by_net[row.net] ?? 0) + 1; }
if total > limit { result = result.extract(0, limit); }

let shares = #{};
for layer in planes.keys() { shares[layer] = #{ nets: planes[layer].nets, share: (planes[layer].share * 100.0).round() / 100.0 }; }
if (ARGS.picture ?? false) && result.len() > 0 {
    let worst = result[0];
    let r = 6.0;
    let img = b.picture(#{
        layer: [worst.layer] + worst.plane, labels: true, highlight: worst.net,
        window: #{ xMin: worst.at[0] - r, xMax: worst.at[0] + r, yMin: worst.at[1] - r, yMax: worst.at[1] + r },
    });
    img.circle(worst.at, 1.0, #{ color: "red", width: "4px" });
    emit(img);
}
let worst = [];
for row in result { row.remove("weight"); worst.push(row); }
#{ planes: shares, nets: wanted.len(), lines: checked, lengthMm: short(length), findings: total, warnings: warnings, byNet: by_net, worst: worst, withoutPlane: open, stackup: if height == () { "missing: both neighbours of a layer count" } else { "used" } }
