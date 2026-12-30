# MetalClearance

[Tests](../tests.md)

No track, via, pad, or pour of another net lies under a nut, a washer, the head of a screw, or the metal frame of a switch. Only solder mask would be between them. A screw that is tightened rubs through it, and then the signal is on the case. No board file draws the metal, so neither KiCad's DRC nor the fab sees it.

The part says how wide its metal is, in the field `Metal-Diameter`, in millimetres:

| Field | Meaning |
| --- | --- |
| `7` | 7 mm on both sides of the board |
| `front 6, back 7` | a head on the front, a washer on the back |
| `back 11` | only on the back |

`front` and `back` are the sides of the board, also for a part on the back. Write the width of the metal and not the size of the thread:

| Screw | Hole | Pan head | Nut, over its corners | Washer |
| --- | --- | --- | --- | --- |
| M2 | 2.2 | 4 | 4.6 | 5 |
| M2.5 | 2.7 | 5 | 5.8 | 6 |
| M3 | 3.2 | 6 | 6.4 | 7 |
| M4 | 4.3 | 8 | 8.1 | 9 |

For metal that is not round, take the width of the circle that fits into it.

A part with a symbol gets the field there, and the board gets it with *Tools > Update PCB from Schematic* or [`pcbcraft kicad update-pcb`](../kicad.md). A hole that is only on the board gets it in the properties of its footprint in KiCad.

`pcbcraft tests init type MetalClearance metal` writes the file and adds it to `quick` and `pcb`.

```json
{
  "type": "MetalClearance",
  "spec": {
    "project": "../../board.kicad_pro",
    "warnMm": 0.2
  }
}
```

One line per part with the field, so a skip is `MetalClearance.H3`. Its note says what the metal is connected to:

```text
✗ MetalClearance.H3
  metal of 7.9 mm on the front and 11 mm on the back, not connected, over GND
  4 tracks, 2 vias of /ENC_A under the metal on the back: 3.88 mm from the middle, and the metal reaches 5.50 mm
```

- Copper under the metal fails. Copper that is closer than `warnMm` to its edge warns, because a screw is not always in the middle of its hole.
- The metal has the net of the pads of its own part that it touches. The screw joins both sides, so a pad on the back counts for the front too. When it touches pads with different nets, it joins them, and that fails.
- Metal that touches no pad of its part may lie over ground, because the case is ground on most devices. When it lies over two grounds, the second one fails: the metal would join them.
- The middle of the metal is the hole. A connector with two equal screw holes has the metal at both. A part without a hole of at least 1.6 mm has it at its anchor.
- Copper without a net, such as a logo, is no finding.
- A field that cannot be read fails, and one that is no wider than the hole warns.

A hole without the field is not guessed about: a nylon screw needs nothing, and nobody sees on the board which one it is. The line `other-holes` names the holes that do not have it, and a board where no part has it passes with the same note.
