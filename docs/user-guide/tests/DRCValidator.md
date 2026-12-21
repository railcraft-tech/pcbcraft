# DRCValidator

[Tests](../tests.md)

KiCad design rules check, with zones refilled first. Every list of the KiCad report counts: rule violations, unrouted connections (`unconnected_items`), and, when the schematic sits next to the board, differences between the board and the schematic (`schematic_parity`). An error fails the file. Warnings make the line a warning, and the file still passes. Exclusions set in KiCad are counted, not listed.

Each finding is one detail: the severity, KiCad's check name, its text, and below it each object KiCad names with its position, errors first. At most 25 are printed. When there are more, a first line counts each check, the checks take turns in the list, and the last line counts the rest. The texts are in the language KiCad runs in.

`pcbcraft tests init defaults` writes `drc-test.json`. The spec is only the project. The path is relative to the JSON file.

```json
{
  "type": "DRCValidator",
  "spec": { "project": "../../board.kicad_pro" }
}
```

The file is one line, named after the test file. A skip for `drc-test.json` is `DRCValidator.drc-test`.
