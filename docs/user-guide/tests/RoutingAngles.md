# RoutingAngles

[Tests](../tests.md)

A routed bend is the turn away from a straight line where two tracks of the same net meet on the same layer. A straight run is 0°. A 45° corner is 45°. A right angle is 90°. Folding back is 180°.

Comparisons allow 0.5°, so a corner that lands just past 45° or 90° stays in that band.

- From `min` through `max`: pass. The defaults are `0deg` and `45deg`.
- Above `max`, up to `minError`: warning. The default is `90deg`, so a right angle warns.
- Above `minError`: fail.

An arc track is a smooth turn and passes whatever its sweep when its radius is at least `arcMinRadius`. Without `arcMinRadius`, it needs twice its own track width, or 0.5 mm when the file gives no width. A tighter arc is one bend of its own sweep. Where an arc meets a segment, that joint counts only when the tangent does not continue the segment. Tracks on different layers do not meet. A via does let the search for the symbols at the two ends change layer.

Only a bend in the open counts. These pass at any angle:

- A joint that a pad, a via, or a pour of the same net covers. The bend is not there on the board.
- A branch, where three or more tracks meet, with at least 45° between two neighbours. Tracks that are drawn in steps of 45° meet like that. A narrower wedge between two of them still fails, because acid stays in it.

`pcbcraft tests init type RoutingAngles angles` writes the file and adds it to `quick` and `pcb`. `tests init defaults` does not create it.

```json
{
  "type": "RoutingAngles",
  "spec": {
    "project": "../../board.kicad_pro",
    "min": "0deg",
    "max": "45deg",
    "minError": "90deg",
    "arcMinRadius": "0.5mm",
    "nets": {
      "GND": { "max": "90deg", "minError": "120deg" }
    }
  }
}
```

`min`, `max`, `minError`, and `arcMinRadius` may be omitted. A bare number of degrees is accepted, and so is `45°`. `arcMinRadius` is millimetres, a bare number or with `mm`. `nets` maps a net name to its own `min`, `max`, `minError`, and `arcMinRadius`. A field left out of a net uses the value from the top of the spec. A net name that is not on the board is a mistake in the file: the run stops before any test, with exit code 2 and the closest names.

One subtest per net that has a bend outside the pass band. The name is only the net, `RoutingAngles.GND`, so a skip is `RoutingAngles.GND`. The line's status is the worst bend on that net. Each such bend is one detail line: the angle, the layer, the corner in millimetres, the symbols reached by walking the copper both ways, including through a via, and the largest angle that passes on that net. `90deg on F.Cu at 12.70,8.40 between R1 and U3, passes up to 45deg`. An end with no symbol is `(none)`. At most 25 bends are printed per net, then a count of the rest.

A net whose bends all pass has no line. When nothing is worth reporting, the file is one passing line and the report gives the number of bends. A board with no bends passes.
