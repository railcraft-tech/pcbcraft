# FootprintSync

[Tests](../tests.md)

A board has its own copy of every footprint. When the footprint is corrected in the library, the board keeps the old one until somebody updates it. KiCad's DRC has a warning for that (`lib_footprint_mismatch`), but on most boards it comes a hundred times for moved texts, and the one mirrored connector drowns in it. This test tells the two apart.

`pcbcraft tests init type FootprintSync footprints` writes the file and adds it to `quick` and `pcb`.

```json
{
  "type": "FootprintSync",
  "spec": {
    "project": "../../board.kicad_pro",
    "ignore": ["J14"]
  }
}
```

`ignore` lists parts whose footprint was changed on the board on purpose. A name that is not on the board warns.

A part is compared in its own frame, so its place, angle, and side do not matter. Differences below 0.005 mm are rounding.

- `pads` fails when a pad has another number, place, angle, size, custom shape, hole, or side than in the library, or when one is missing or extra.
- `drawings` warns about what does not decide whether the part fits: lines and texts, the corners of a pad, and its solder mask and paste. The reference and the value are left out, because everybody moves them. So are the zones of a footprint, the 3D model, and the fields.

Parts with the same footprint and the same difference are one finding. When all pads lie the same wrong way, the finding says how:

```text
J6: 6 pads differ from lib:SW_5way, all mirrored: pad 1 is at -5.90,3.25 instead of 5.90,3.25, pad 2 is at -5.90,-0.45 instead of 5.90,-0.45, pad 3 is at -5.90,-3.25 instead of 5.90,-3.25 and 3 more; pcbcraft kicad update-pcb --refresh J6 --apply takes the footprint of the library
```

These places are in the footprint, as the footprint editor shows them; the finding also has the place on the board. The command at the end takes the footprint of the library again. Look first which of the two is right: a part that was already soldered may prove the board, not the library. [`pcbcraft footprint compare`](../parts.md#compare-a-footprint-with-its-original) compares the footprint of the library with the one it was made from.

The libraries are those that KiCad's tables name for the project. A library that is not installed on this computer is no mistake of the board: the parts are counted in a note under the first line, also when it passes, and when nothing could be compared, both lines are skipped. A footprint that its library does not have any more warns, and so does a library of the project (`${KIPRJMOD}`) whose folder is missing. A footprint without a library, drawn on the board itself, is left out.
