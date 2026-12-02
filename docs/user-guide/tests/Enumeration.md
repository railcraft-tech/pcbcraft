# Enumeration

[Tests](../tests.md)

Every placed schematic symbol must have a numbered reference. A reference is numbered when, after trimming, it is not empty, it contains no `?`, and it contains a digit. `R1`, `SW10`, and `#PWR057` pass. `R?`, `#PWR?`, `R`, and an empty reference fail.

Power symbols count. Symbols inside `lib_symbols` do not: those references are the library prefix. A hierarchical sheet is not a symbol. Each KiCad instance reference is checked. When a symbol has no instance reference, the `Reference` property is used.

Two symbols may share `R1`. A gap such as `R1` then `R3` is not a failure. Duplicate references stay with ERC.

`pcbcraft tests init type Enumeration enumeration` writes the file and adds it to `schematics` and `quick`. `tests init defaults` does not create it. The spec is only the project.

```json
{
  "type": "Enumeration",
  "spec": { "project": "../../board.kicad_pro" }
}
```

Each unnumbered symbol is a failing subtest. The name starts with the reference, then the value, the sheet file, and the first eight hex digits of the uuid: `R? 10k mcp-buttons.kicad_sch 00fe1dd8`. The instance path is printed under that line when the symbol has one. A skip of `Enumeration.R?` covers every line with that reference. The full name is a skip id too.

When every symbol is numbered, the file is one passing line and the report gives the count. A schematic with no placed symbols passes. A missing schematic file fails the line.
