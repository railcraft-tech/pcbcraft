# Point

[Scripting API](README.md)

A board position in millimetres, as an array `[x, y]`. X grows to the right and Y grows downward, as in pcbnew and the board file. This is the form `geometry_dump` prints, and what [`centre`](geometry.md#centre) returns. Where a point is read, a map `#{ x, y }` works too: that is how `geometry_is_occupied` and `geometry_get_distance_between` print points, so `gap.edgeAt` can be passed as it is.

On a sheet of a [schematic](Schematic.md#places-and-names), a point is in steps of 1.27 mm from its upper left corner.

| Item | Meaning |
|---|---|
| `[0]` | X in millimetres |
| `[1]` | Y in millimetres, downward |

```rhai
let p = [12.5, 30.0];
let dx = p[0] - 10.0;
```
