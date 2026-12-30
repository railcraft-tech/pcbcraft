# Models3D

[Tests](../tests.md)

Every 3D model of the board is there and lies where its part is. A wrong one spoils the picture of the board, the file for the case, and every check in space. KiCad's DRC does not look at models at all, and an export only prints a line about a file that is missing.

`pcbcraft tests init type Models3D models` writes the file and adds it to `pcb`.

```json
{
  "type": "Models3D",
  "spec": {
    "project": "../../board.kicad_pro",
    "ignore": ["J7"]
  }
}
```

With `cases` it also checks a case, see below. `ignore` lists parts that are not judged, such as a display that stands above the board on purpose. A name that is not on the board is a mistake in the file.

- `files` fails for a file that is not there, or in which KiCad finds no solids. Names are resolved as KiCad does it: `${KICAD10_3DMODEL_DIR}`, `${KIPRJMOD}`, the variables of KiCad's settings and of the project, and files in the board itself. When a `.wrl` is missing, a `.step` of the same name is taken, as in KiCad's 3D view. One finding names all parts that use the file.
- `position` fails for a model whose middle is beside the part by more than a quarter of the size of the model. The middle of the part is that of its pads, its courtyard, or the body on `F.Fab`, whichever is closest, so a connector with all pins at one end passes. The finding says how far the offset in the footprint is wrong, with x to the right and y up as in KiCad.
- `height` fails for a model that is more than 0.2 mm above the board or in it. For a part that is less than 0.8 mm high it is a quarter of its height, but at least 0.1 mm. Pins in their holes, a connector in a cutout, and what lies beyond the edge of the board are not in the board.

All models of a part are judged together, because two of them can be the halves of one part. For `position` it is enough that one of them fits alone, such as a socket with a long module in it. Hidden ones are left out, and so is a part without a model.

The limits come from KiCad's demo boards and from real ones. There a good model is at most an eighth of its size beside its part, and at most 0.15 mm too low. A few parts are in between on purpose; put them in `ignore`.

## Cases

```json
{
  "type": "Models3D",
  "spec": {
    "project": "../../board.kicad_pro",
    "cases": [
      {
        "step": "../../case/case.step",
        "at": [0, 0, -1.6],
        "clearanceMm": 0.5,
        "pinLengthMm": 1.5,
        "ignore": ["J1", "SW1"]
      }
    ]
  }
}
```

Each file is a line of its own, `case` and its name. It fails for a part or a pin that goes into a solid of the file or is closer to one than `clearanceMm`, which is 0 by default. The bare board may lie on the case, so it only fails when it goes into it. `ignore` lists the parts that stick out of the case, and `parts` limits the check to a few. Parts that are marked "do not populate" count like the others.

A part without a 3D model cannot be measured. A note names such parts, and a part that `parts` names warns. Another note names the parts whose pins under the board are not in the model, as long as `pinLengthMm` is not set.

`at`, `turn`, and `pinLengthMm` are `at`, `turn`, and `pin_length` of [`b.clearance_3d`](../scripting-api/Board.md#clearance_3dargs), which also shows how far everything is apart. The path is relative to the JSON file. The places are those of the board file, so a board that is moved on its page has to take the case along.

## How it is measured

KiCad reads the models, so this test needs `kicad-cli`. A board with 50 different files takes about 10 seconds the first time. What was read is kept for the next run.
