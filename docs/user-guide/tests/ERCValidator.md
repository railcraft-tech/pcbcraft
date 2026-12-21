# ERCValidator

[Tests](../tests.md)

KiCad electrical rules check over every sheet. An error fails the file. Warnings make the line a warning, and the file still passes. Exclusions set in KiCad are counted, not listed.

Each finding is one detail: the severity, KiCad's check name, its text (with its sheet when it is not the root), and below it each object KiCad names with its position, errors first. At most 25 are printed. When there are more, a first line counts each check, the checks take turns in the list, and the last line counts the rest.

`pcbcraft tests init defaults` writes `erc-test.json`. The spec is only the project. The path is relative to the JSON file.

```json
{
  "type": "ERCValidator",
  "spec": { "project": "../../board.kicad_pro" }
}
```

The file is one line, named after the test file. A skip for `erc-test.json` is `ERCValidator.erc-test`.
