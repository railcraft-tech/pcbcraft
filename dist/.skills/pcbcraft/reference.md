# pcbcraft reference

## Alternative spec

```yaml
items:
  - name: R12
    supplier: lcsc
    parameters:
      category: resistor
      package: "0805"
      resistance: { min: "9.9k", max: "10.1k" }
      tolerance: { min: "0.1%", max: "1%" }
      power: { min: "0.0625W", max: "0.25W" }
      dielectric: ["X7R", "X5R"]
  - name: U1
    supplier: pcbway
    parameters:
      mpn: ["STM32F103C8T6"]
      manufacturer: ["STMicroelectronics", "ST"]
      package: ["LQFP-48"]
      description: ["Cortex-M3"]
```

An LCSC electrical parameter is a `min`/`max` pair or a list. A bare number is rejected. PCBWay `mpn` is a list of strings.

## Catalog search

`pcbcraft parts search --supplier jlcpcb --query resistor params.json`

```json
{
  "package": "0805",
  "manufacturer": "UNI-ROYAL(Uniroyal Elec)",
  "Resistance": "10kΩ",
  "Tolerance": ["±1%", "±5%"]
}
```

`package` and `manufacturer` filter those fields. Every other key is a product attribute, spelled the way the catalog prints it. A bare number is rejected. The same object is the `attributes` argument of `parts_search`.

## Datasheet

`pcbcraft parts download-datasheet --supplier lcsc C55266 --output-dir=datasheets/C55266`

Writes `datasheet.md`, `datasheet.pdf`, `images/`, and `extra/` in that directory. `supplier` is `lcsc`. The same fields are the `parts_download_datasheet` arguments. The first run creates `~/.pcbcraft/venv/download-datasheet` and installs `pymupdf==2.1`.

## Geometry distance

`pcbcraft geometry get-distance-between R1 R2 --format json` returns:

```json
{
  "unit": "mm",
  "a": { "ref": "R1", "face": "front", "side": "front", "outline": "courtyard",
         "window": {"xMin": 18.875, "xMax": 21.125, "yMin": 19.275, "yMax": 20.725},
         "centre": {"x": 20.0, "y": 20.0} },
  "b": { "ref": "R2", "...": "same shape" },
  "edgeToEdgeMm": 1.75,
  "edgeAt": {"x": 22.0, "y": 20.7},
  "overlapping": false,
  "overlapMm": null,
  "centreToCentreMm": 4.0,
  "dxMm": 4.0,
  "dyMm": 0.0,
  "neighboursDistMm": 2.0,
  "neighbours": {
    "R1": {
      "sameSide": [
        { "name": "C4", "source": "courtyard", "layer": "F.CrtYd", "side": "front",
          "ref": "C4", "gapMm": 1.25, "at": {"x": 20.7, "y": 18.65},
          "overlapping": false, "pairMember": false }
      ],
      "oppositeSide": [],
      "innerLayers": []
    },
    "R2": { "...": "same shape" }
  }
}
```

`outline` is `courtyard` or `bbox`. `side` on a neighbour is `front`, `back`, `both`, or `inner`; a `both` object is repeated in `sameSide` and `oppositeSide`, so the two lists are not disjoint. `overlapMm` is `null` unless `overlapping`, and is then how far one symbol must move to come clear. `at` is the midpoint of the gap. `centre` is the middle of the measured outline, not the footprint anchor. `pad` and `net` appear on a neighbour when the winning shape carries them.

## Report JSON

`pcbcraft tests run --format json` prints `ok`, `summary`, `tests`, and `findings`. A finding has `test`, `subtest`, `file`, `severity` (`error` or `warning`), and `message`, and where the test knows them `net`, `otherNet`, `ref`, `pad`, `otherRef`, `sameSide`, `layer`, `at` ([x, y] in mm), `value`, `limit`, `unit`, and `repair`.

Without `--format json` it prints a text summary. A validator `Report` contains:

- `symbols`: reference, value, footprint, library, properties
- `nets`: name and pins (`reference`, `pin`)
- `violations`: `check` (`erc` or `drc`), `severity` (`error`, `warning`, `exclusion`), `kind`, `description`, `items`
