# CatalogValue

[Tests](../tests.md)

The schematic value of each `R`, `C`, and `L` must fall inside the LCSC card: nominal ± the catalog tolerance. Run `pcbcraft components sync` first. A part with no LCSC number, no card in `.pcbcraft/components.sqlite3`, no catalog value, or no tolerance fails on its own line. The line has everything that is wrong: a missing tolerance hides no spare part with another value. A value can have more in it than the number: `1uF 50V` and `4k7 1%` are read. A [spare part](../parts.md#spare-parts) in the field `LCSC-Fallback` has to fit the value in the same way, because one with another value would be ordered without anybody noticing. `DNP` parts are skipped. A reference such as `RN2` is not a two-terminal part and is ignored. A bare resistor value such as `22` is ohms.

`pcbcraft tests init type CatalogValue values` writes the file. The spec is only the project.

```json
{
  "type": "CatalogValue",
  "spec": { "project": "../../board.kicad_pro" }
}
```

One line per part, named by its reference. A board with no such parts fails. A skip is `CatalogValue.R12`.
