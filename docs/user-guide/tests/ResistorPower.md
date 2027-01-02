# ResistorPower

[Tests](../tests.md)

A resistor whose two pins sit on declared rails. The used power is `Vmax² / Rmin`: the widest gap between the two rail windows, and the low end of the catalog tolerance. It fails when that power is above `rating / powerHeadroom`. `powerHeadroom` defaults to 2 and must be at least 1.

Run `pcbcraft components sync` first. The card must carry resistance, tolerance, and a power rating. `DNP` parts are skipped. A resistor that does not touch two declared rails is not a line. A resistor under 0.1 Ω between two rails is a link, not a load: its line is skipped with a hint to check its current rating instead.

`pcbcraft tests init type ResistorPower power` writes a skeleton with an empty `rails` object. Name at least one rail. Both `min` and `max` are strings with a unit.

```json
{
  "type": "ResistorPower",
  "spec": {
    "project": "../../board.kicad_pro",
    "rails": {
      "+3V3": { "min": "3.0V", "max": "3.6V" },
      "GND": { "min": "0V", "max": "0V" }
    },
    "powerHeadroom": 2,
    "headrooms": { "R602": 1.3 }
  }
}
```

`headrooms` is for single parts, by reference. The part is still judged, and its line says which headroom it has. A reference that the design does not have is a mistake in the file.

The line starts with the reference, so a skip is `ResistorPower.R1`. No resistor between the declared rails fails the file.

A rail that names no net of the design is a mistake in the file: the run stops before any test, with exit code 2 and the closest names. KiCad writes a local net as `/VBAT`, and a rail written `VBAT` would otherwise match nothing.
