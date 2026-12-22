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

### .is_occupied(point)

What is at a point and how far the free space reaches, as `geometry_is_occupied` returns it. `b.is_occupied(point, #{ layer: "F.Cu", size: 20 })` takes its other keys.

### .distance(from, to)

The distance between two footprints and what is around them, as `geometry_get_distance_between` returns it. `b.distance("R1", "R2", #{ neighbours_dist: 5 })` takes its other keys.

### .picture(args)

The geometry picture as an [`Image`](Image.md), with the keys of `geometry_dump`: `b.picture(#{ window: b.part("U1").window, layer: "F.Cu", labels: true })`. It is drawn at the size a reply has, up to 2048 px. For a larger file use `geometry_dump(#{ format: "png" })`.

### .unrouted()

The connections that are still missing, as `board_unrouted` returns them. It needs `kicad-cli` and takes seconds the first time. The answer is kept in the `Board`. When the board was saved after the script opened it, the first call is an error, because KiCad would answer about another board.

## Proposals

### .draft()

Start a [`Draft`](Draft.md): the board with proposed tracks, vias, and moved parts on it, which see each other. The `Board` itself stays as it is.
