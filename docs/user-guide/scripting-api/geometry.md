# Geometry

[Scripting API](README.md)

These functions take an [`Outline`](Outline.md) exactly as `geometry_dump`, `geometry_find_symbol` with `outlines: true`, and `geometry_is_occupied` with `nearby: true` print it, for example `shape.occupied`. The outlines of a [`Shape`](Shape.md) have the same form, and a `Shape` has its centre and window ready as `.at` and `.window`.

## bounds

`bounds(outline)` returns the bounding window as `#{ xMin, xMax, yMin, yMax }` in millimetres, the same keys as the `window` of a dump. An arc counts with its whole bulge.

## centre

`centre(outline)` returns the middle of that window as a [`Point`](Point.md), `[x, y]`. For a pad or a via, that is its centre.

```rhai
let dump = geometry_dump(#{ layer: ["F.Cu"] });
let pads = dump.layers["F.Cu"].filter(|shape| shape.source == "pad" && shape.net == "GND");
for pad in pads {
    print(`${pad.ref}.${pad.pad} at ${centre(pad.occupied)}`);
}
```
