# Shape

[Scripting API](README.md)

One pad, track, via, pour, or other shape, from [`Board.shapes`](Board.md#shapesfilter). It is a light reference into the board: reading `.net` or `.at` is cheap, and the outlines become maps only when the script asks for them. A pour can have thousands of edges, so read `.occupied` only where you need it.

```rhai
let b = board();
let img = b.picture(#{ layer: "F.Cu" });
for pad in b.shapes(#{ source: "pad", net: "SIG", layer: "F.Cu" }) {
    img.outline(pad.occupied, #{ color: "yellow", width: "3px" });
    img.label(pad.at, `${pad.ref}.${pad.pad}`);
}
img
```

A `Shape` that is emitted, or passed to a tool inside a map, becomes the map of `.to_map()`. A script cannot change a `Shape`. A value a shape does not have is `()`.

## Members

### .source

`pad`, `track`, `via`, `zone`, `keepout`, `courtyard`, `hole`, `edge`, or `graphic`.

A `graphic` is what somebody drew: a line, a polygon, or a text, on any layer. In KiCad a line or a shape on a copper layer can have a net. Then `.net` has it, and the shape counts as copper of this net everywhere: tracks of the net may touch it and end in it, and copper of other nets keeps its clearance.

### .layer

The layer it is on, for example `F.Cu`. A pad or via that goes through the board has one shape on every copper layer.

### .ref

The footprint it belongs to, or `()`.

### .pad

The pad number as text, or `()`.

### .net

The net name, or `()`.

### .id

KiCad's id of a track, a via, a text, or a line of the board, or `()`. All shapes of a via have the same one. It is the same on [`d.as_board()`](Draft.md#as_board). [`d.unroute(#{ ids: [...] })`](Draft.md#unroutewhat) takes away exactly these tracks and vias, and [`d.erase`](Draft.md#eraseids) these texts and lines. What a draft adds has no id.

### .ends

Where a line starts and ends, as two [`Point`](Point.md)s, or `()`. Tracks have them, also those that a draft adds, and so do the lines and arcs that somebody drew, on any layer: a `graphic`, or an `edge` of an outline that is not closed. An area has none.

```rhai
for track in board().shapes(#{ source: "track", net: "SIG" }) {
    print(`${track.id} on ${track.layer} from ${track.ends[0]} to ${track.ends[1]}`);
}
```

### .segments

The pieces of a closed outline of the board or of a cutout, one after the other, or `()`. Each is `#{ kind: "line", from, to }` or `#{ kind: "arc", from, to, mid }`, where an arc runs through `mid`. KiCad has them as lines and arcs on `Edge.Cuts`, and they are one shape here. A circle comes as two arcs.

```rhai
for edge in board().shapes(#{ source: "edge" }) {
    for piece in edge.segments ?? [] {
        print(`${piece.kind} from ${piece.from} to ${piece.to}`);
    }
}
```

### .width

The width of a track in millimetres, or `()`.

### .blocks

Whether it blocks new copper or parts. Silkscreen, fab, mask, and paste do not.

### .clearanceMm

The clearance around it in millimetres, or `()` when it does not block.

### .at

The centre of its box as a [`Point`](Point.md). For a round or rectangular pad and for a via that is its centre.

### .window

The box around its area: `#{ xMin, xMax, yMin, yMax }` in millimetres.

### .occupied

Its area as an [`Outline`](Outline.md), for `img.outline`, `bounds`, and `centre`.

### .clearance

Its area grown by the clearance, or `()` when it does not block. For the board outline it is the area that copper has to stay inside.

### .to_map()

The shape as a map, with the keys of `geometry_dump` and its `layer`.

### .to_string()

One line such as `pad R1.2 SIG F.Cu at 21.000,20.000`. `print(shape)` shows it.
