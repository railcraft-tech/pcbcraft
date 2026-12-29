# ThermalVias

[Tests](../tests.md)

The large pad under a QFN, a QFP, or a similar chip gives its heat to a plane through vias. A pad that only touches the pour on its own layer is connected, so ERC and DRC pass, and the chip gets hot.

`pcbcraft tests init type ThermalVias thermal-vias` writes the file and adds it to `quick` and `pcb`.

```json
{
  "type": "ThermalVias",
  "spec": {
    "project": "../../board.kicad_pro",
    "failVias": 1,
    "warnVias": 4,
    "minAreaMm2": 4,
    "ignore": []
  }
}
```

| Setting | Default | Meaning |
| --- | --- | --- |
| `failVias` | 1 | Fewer vias than this fail |
| `warnVias` | 4 | Fewer vias than this warn |
| `minAreaMm2` | 4 | A smaller pad is not checked |
| `ignore` | none | Parts that stay cool, or give their heat away in another way |

A pad is checked when it is an SMD pad in the middle of at least four other pads, more than three times larger than each of them, and its net has a pour on another layer. That is ground on most chips, and a supply or a switched net on some. The tab of a connector or of a transistor lies beside the pins, so it is not checked.

A via counts when it touches the pad, belongs to its net, and touches a pour of the net on another layer. Plated holes of the footprint count too. A pour that is not filled yet is taken for one that reaches the via.

The test has one line, and its note gives the number of vias for every pad that was checked:

```text
vias to a pour on another layer: U1 pad 101: 0, U3 pad 25: 9
U1 pad 101 (11.3 mm² on GND) has no via to a pour on another layer, needs 4
```

How many vias a chip needs is in its datasheet. How warm it gets is a calculation: see [fields](../fields.md).
