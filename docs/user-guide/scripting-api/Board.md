# Board

[Scripting API](README.md)

The board as it was when the script opened it. Open it once, keep it in a variable, and ask it with methods. A save in KiCad in the middle of the run does not change its answers, while each tool call reads the file as it is at that moment.

The methods give the same answers as the tools they are named after, with less to write: points are `[x, y]` numbers, a window is a map, and one name does where a tool wants a list. Use a tool function when you need an argument that names files, `format: "human"`, or something a `Board` does not have.

```rhai
let b = board();
let r1 = b.part("R1");
let sig = b.rules("SIG");
print(`R1 is ${r1.value} at ${r1.at}, SIG keeps ${sig.clearanceMm} mm`);
for pad in b.pads("SIG") {
    print(`${pad.ref}.${pad.pad} on ${pad.layers} at ${pad.at}`);
}
let ok = b.check(#{ net: "SIG", layer: "F.Cu", track: [[20, 20], [22, 20]] }).ok;
```

A failing method throws the same map as a tool, a [`ToolError`](ToolError.md), with `tool` set to the member, for example `Board.check`.

A `Board` only reads. It never changes the KiCad files.

## board

`board()` opens the board of the project directory. `board(path)` opens another one, from a `.kicad_pro`, `.kicad_sch`, or `.kicad_pcb` file, relative to the project directory. Copying a `Board` or opening the same file again costs next to nothing.

## What is on the board

### .path

The `.kicad_pcb` file, as an absolute path.

### .layers

The copper layers from front to back, for example `["F.Cu", "In1.Cu", "B.Cu"]`.

### .outline

The box of the board outline: `#{ xMin, xMax, yMin, yMax }` in millimetres, or `()` on a board without one.

### .parts

Every footprint as a map with `ref`, `value`, `footprint`, `side`, `at`, `rotation`, `courtyard`, and `pads`, the number of its pads. The same list as `footprints` of `board_summary`.

### .nets

Every net with pads: `name`, `pads`, the number of its pads, and `copper`, whether it has a track, via, or pour.

### .part(reference)

One footprint, as `geometry_find_symbol` returns it: `at`, `rotation`, `side`, `courtyard`, `window`, and its `pads` as rows with `pad`, `net`, `layers`, `at`, and `size`. Its outlines are `b.shapes(#{ ref: "U1" })`.

### .pad(reference, number)

One pad as such a row, with `ref`: `b.pad("U1", 24).at`. The number can be text, as in `"A5"`.

### .pads(net)

Every pad of a net as such rows, sorted by part and number.

### .shapes(filter)

The shapes that match every key of the filter, as an array of [`Shape`](Shape.md). `b.shapes()` returns all of them.

| Key | Keeps |
|---|---|
| `source` | `pad`, `track`, `via`, `zone`, `keepout`, `courtyard`, `hole`, `edge`, or `graphic` |
| `layer` | Shapes on this layer. Holes are on a layer named `drill` |
| `net` | Shapes of this net |
| `ref` | Shapes of this footprint |
| `window` | Shapes whose area or clearance reaches into it, by their boxes. A map as `.outline` returns it, or text as `geometry_dump` takes it |
| `blocks` | `true` keeps what blocks new copper or parts, `false` keeps silkscreen, fab, mask, and paste |

`source`, `layer`, `net`, and `ref` take one name or an array. A name the board does not have is an error. Unlike `geometry_dump`, the result has only what matches: the board outline and the holes are not added, and the outlines are not cut to the window.

The filter runs before anything is copied, so this is the fast way to go through a whole layer or net:

```rhai
let b = board();
let width = 0.0;
for track in b.shapes(#{ source: "track", net: "SIG" }) {
    if track.width > width { width = track.width; }
}
```

## Questions

### .rules(net)

What the net has to keep to: its classes, clearance, track width, and via size. The same as `board_rules`.

### .check(args)

Whether a new via or track may go somewhere on the board as it is. For several pieces that must also fit each other, use a [`Draft`](Draft.md). The keys of `geometry_check`, with points as numbers: `#{ net: "SIG", via: [20, 20] }` or `#{ net: "SIG", layer: "F.Cu", track: [[20, 20], [22, 20]], width: 0.2 }`.

### .find_free(args)

The nearest places where a via or a part fits. The keys of `geometry_find_free`: `#{ near: [20, 20], net: "SIG" }` or `#{ near: [20, 20], size: [3, 2], side: "back", ignore: "R1" }`.

### .escape(reference, pad)

Whether a pad can be left at all by copper of its net, by the rules of `.check`, and if not, what is in the way. Ask before you route a dense part: no router finds a way out of a closed pad, and the answer says what to move. It takes some milliseconds for each pad.

```rhai
let b = board();
let sizes = #{ width: 0.25, via: #{ diameter: 0.6, drill: 0.3 } };
let one = b.escape("R1", 1, sizes);
if one.ok {
    print(`R1.1: tracks leave on ${one.layers}, a via fits at ${one.via?.at}`);
} else {
    for place in one.blocked {
        let things = place.violations.map(|v| `${v.source} of ${v.net} ${v.ref} ${v.pad}`);
        print(`${place.kind} at ${place.at}: ${place.missingMm} mm missing, ${things}`);
    }
}
let part = b.escape("R1", sizes);          // every pad, those that are closed first
part.pads.filter(|pad| !pad.ok).map(|pad| pad.pad)
```

A pad can be left when a track from it gets to open space, or when a through via fits beside it, or in it with `via_in_pad: true`, and a track gets from the via to open space on another layer. Open space begins `distance` away from the pad. Copper of the net on the way counts too when it goes on beyond that distance, has all other pads of the net, or can be left itself. Copper that is joined to the pad already, such as a short track with a via, counts as a part of the pad. Pours of other nets do not block, because KiCad refills them. What lies farther away than `distance` is not looked at, so a pad that can be left is not always one that can be routed.

| Option | Meaning |
|---|---|
| `width`, `via` | The track width, and `#{ diameter, drill }` of the via. Without them those of the net class |
| `via_in_pad` | `true` when the hole of the via may be in a pad of the net. Ask first: such vias have to be filled and capped. The default is `false`, as in `d.route` |
| `layers` | The layer or layers that tracks may use. The default is all of them |
| `distance` | How far a way has to get, 1 mm by default. A larger one looks at more and takes longer |

The answer about one pad has:

| Key | Meaning |
|---|---|
| `ref`, `pad`, `net`, `at`, `width` | The pad, and the width of the track that was asked about |
| `ok` | It can be left, or it is connected already |
| `connected` | Tracks, vias, or pours as they were last filled join it with another pad of the net |
| `layers`, `track` | The layers on which a track leaves it, and the shortest one, as `d.track` takes it. `()` when copper of the net is there already |
| `via`, `viaInPad`, `viaTrack`, `viaLayers` | The nearest via that leads on, as `d.via` takes it, whether its hole is in a pad, the track from the pad to it or `()`, and the layers on which a track leaves the via |
| `viaInPadHelps` | The pad is closed, but a via in a pad of the net would open it. Ask again with `via_in_pad: true` to get that via |
| `blocked` | For a closed pad the narrowest place of the best way out by track and of the best one by via, the one with the least missing first |

A place in `blocked` has:

| Key | Meaning |
|---|---|
| `way` | The way it is on: `track`, or `via` for the way to a via and on from it |
| `kind`, `layer`, `at` | What does not fit there, a `track` on a layer or a `via` |
| `missingMm` | How much farther away the worst object would have to be. In a gap both sides are that much too close |
| `fitsWidth` | The width of a track that would fit through, or `()`. It is mostly right to 0.01 mm, but where narrow places lie side by side it can be 0.1 mm off, so ask again with that `width` before you count on it |
| `violations` | The objects there, as `.check` lists them, the worst first |
| `fixed` | The part's own pads, the board edge, or a rule area close it, so moving other things does not help. The best way on which something can move is then another entry |

`b.escape("U1")` asks for every pad of a part. The answer has `ok`, `closed`, the number of pads that cannot be left, `alone`, the number of pads that need no connection because they have no net or are the only one of it, and `pads` with the answers, without the exact tracks and vias.

On `d.as_board()` it says whether a pad is still open with a draft on the board, for example after a part has moved.

### .nearest(net, point)

The nearest pads, tracks, vias, and pours of a net, as an array with the nearest first. Each has `source`, `net`, `layers`, `ref` and `pad` for a pad, `id` for a track or via of the board, `distanceMm` from the point to its copper, and `at`, the place where a track from the point would end: on the middle line of a track, in the middle of a pad or via, and a little inside the edge of a pour.

`b.nearest("GND", [20, 20], #{ layer: "F.Cu", source: "via", count: 3 })` takes one layer or kind, or an array of them. Without `count` it returns up to five.

```rhai
let b = board();
let near = b.nearest("SIG", [21, 24], #{ source: ["pad", "track"], count: 1 })[0];
b.check(#{ net: "SIG", layer: near.layers[0], width: 0.25, track: [[21, 24], near.at] }).ok
```

### .is_occupied(point)

What is at a point and how far the free space reaches, as `geometry_is_occupied` returns it. `b.is_occupied(point, #{ layer: "F.Cu", size: 20 })` takes its other keys.

### .distance(from, to)

The distance between two footprints and what is around them, as `geometry_get_distance_between` returns it. `b.distance("R1", "R2", #{ neighbours_dist: 5 })` takes its other keys.

### .picture(args)

The geometry picture as an [`Image`](Image.md), with the keys of `geometry_dump`: `b.picture(#{ window: b.part("U1").window, layer: "F.Cu", labels: true })`. It is drawn at the size a reply has, up to 2048 px, or `width` pixels wide. For a larger file use `geometry_dump(#{ format: "png" })`.

### .unrouted()

The connections that are still missing, as `board_unrouted` returns them. It needs `kicad-cli` and takes seconds the first time. The answer is kept in the `Board`. When the board was saved after the script opened it, the first call is an error, because KiCad would answer about another board.

## Proposals

### .draft(items)

Start a [`Draft`](Draft.md): the board with proposed tracks, vias, and moved parts on it, which see each other. The `Board` itself stays as it is.

`b.draft(items)` starts with changes that are known already: the list that `items()` of another draft gave, for example read from a file. They keep their numbers and are all added, also one that no longer fits, so ask `summary()` what it breaks. This is how a draft goes on in another script, or on another copy of the board:

```rhai
let d = board().draft();
d.via(#{ net: "SIG", at: [19.175, 18], diameter: 0.6, drill: 0.3 });
write_text("route.json", #{ items: d.items() }.to_json());
let again = board().draft(parse_json(read_text("route.json")).items);
again.summary().ok
```
