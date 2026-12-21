# Outline

[Scripting API](README.md)

A shape's area, as `geometry_dump`, `geometry_find_symbol` with `outlines: true`, and `geometry_is_occupied` with `nearby: true` print it under `occupied` and `clearance`. [`bounds`](geometry.md#bounds) and [`centre`](geometry.md#centre) read it as it is. Coordinates are [`Point`](Point.md)s in millimetres. `points` from `detailed: true` may be present, and is ignored when an outline is read back.

| `kind` | Keys |
|---|---|
| `circle` | `center` (a Point), `radius` (millimetres) |
| `filled` | `start` (a Point), `segments`: each `#{ kind: "line", to }` or `#{ kind: "arc", to, mid }`, where an arc runs through `mid` |

```rhai
let r1 = geometry_find_symbol(#{ reference: "R1", outlines: true });
let pad = r1.layers["F.Cu"][0].occupied;
if pad.kind == "circle" { print(pad.radius) } else { print(pad.segments.len()) }
```
