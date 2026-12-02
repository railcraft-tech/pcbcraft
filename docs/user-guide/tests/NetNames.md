# NetNames

[Tests](../tests.md)

Every schematic net must have a name. A label, a power symbol, or a hierarchical label counts. KiCad's automatic name `Net-(D2-K)` does not: those wires are joined and nobody named them.

A pin that touches nothing is `unconnected-(…)`. That is not a net waiting for a label, so it passes. An empty name fails.

`pcbcraft tests init type NetNames net-names` writes the file and adds it to `schematics` and `quick`. `tests init defaults` does not create it. The spec is only the project. The names come from the netlist, so the project needs a board file as well as the schematic.

```json
{
  "type": "NetNames",
  "spec": { "project": "../../board.kicad_pro" }
}
```

Each net is its own subtest, named by that net: `NetNames.GND` passes, `NetNames.Net-(D2-K)` fails. The pins of an unnamed net are printed under that line, as `D2.1 R8.1`. A skip is `NetNames.GND` or `NetNames.Net-(D2-K)`.

`unconnected-(…)` pins are left out. A board with no other nets is one passing line, and the report says so.
