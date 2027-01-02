# Geometry

Coordinates are millimetres in the board file. Y grows downward, so `up` in a report is the decreasing-Y direction.

A footprint reference, net, or layer that is not on the board is an error naming the closest ones: `no footprint 'u4'; did you mean 'U4'?`.

### How old the answer is

pcbcraft reads the saved file. When pcbnew has the board open, every command that reads it warns on stderr: `board.kicad_pcb: saved 2026-12-22 14:02:11, 3 min ago; KiCad has it open, or left ~board.kicad_pcb.lck behind in a crash. Edits not saved there are not in this answer`. The sign is the lock file KiCad keeps beside an open board. A crashed KiCad leaves it behind, and it names only a computer and a user, so nobody can tell the two apart from it. Over MCP the first part comes with every answer. The exports, `net dump`, and the tests do the same, for the schematic too where they read it. stdout stays plain JSON, so do not mix the two with `2>&1` before a parser.

### What is on the board

`pcbcraft board summary` prints the board in one small JSON reply: the `outline` window, `copperLayers`, every footprint under `footprints` (`ref`, `value`, `footprint`, `side`, the anchor `at`, `rotation` in degrees, the `courtyard` window, and the number of `pads`), and every net under `nets` (`name`, the number of `pads`, and whether it has `copper`: tracks, vias, or a pour). `board` is the file read, `savedSecondsAgo` how long ago it was saved, and `openInKicad` whether it has the lock file of an open board. pcbcraft reads the saved file, so changes in an open pcbnew count only after a save.

### What is left to route

`pcbcraft board unrouted` lists the connections KiCad still reports as missing. `unrouted` is the total. `nets` has the nets with the most missing first, and each `missing` pair has `from`, `to` (`source`, `ref`, `pad`, `layers`, `at`), and `distanceMm`, shortest first. Zones are refilled first and count as connections. So does a shape that is drawn on a copper layer and has a net; its `source` is `graphic`. `at` of a zone or of such a shape is a corner of its outline, not the nearest copper, so a pair with one has no distance and comes last. It runs a DRC, so it takes several seconds and needs `kicad-cli`. Within one script or one MCP server, asking again is immediate until the board, `.kicad_pro`, or `.kicad_dru` changes.

### May I put this here

`pcbcraft geometry check --net GND --via 20.5,17` checks a via that is not on the board yet. `pcbcraft geometry check --net SDA --layer F.Cu --track 10,20 --track 15,20 --track 15,25` checks a track through those corners. `--diameter`, `--drill`, and `--width` default to the net class. `ok` is the answer. `violations` has one entry per rule and object: `rule` (`clearance`, `hole-clearance`, `hole-to-hole`, `board-edge`, `keepout`, `disallow`, `via-diameter`, `via-drill`, `annular-ring`, `track-width`, `connection-width`), `gapMm`, `requiredMm`, `at`, and what is in the way, with the `id` of a track or via. `customRule` names the [custom rule](#custom-rules) that asked for it. `connects` is the copper of the same net it would touch. A pour of another net is refilled around new copper, so it is listed under `cutsPours` and is not a violation. The needed clearance is the larger of the two nets' classes. A custom rule that fits holds instead of the classes. A clearance set on a pad or its footprint holds instead of both, also when it is smaller, but never below the minimum of the board. A slot without plating keeps copper as far away as the board edge does. `connection-width` means that the new copper meets copper of its own net by less than the least connection width of the board, for example a via that only touches the rim of its pad. `narrowGaps` lists gaps to copper of the same net that are too narrow to be etched, less than the least clearance of the board, or than 0.1 mm without one. No rule of KiCad is about them, so they do not count against `ok`.

`pcbcraft geometry find-free --near 20,17 --net GND` returns the nearest places where such a via passes the same check. `--size 2.4x1.2 --side back` looks for a part instead: a box of that size, its courtyard, must clear the courtyards, pads, holes, and keepouts of that face and stay inside the board. Tracks and vias do not make a place less free, because they can be routed again: `crosses` lists, for each place, the `source` and `net` of those on that face in the box. An empty list means that nothing has to be routed again. `coversPrint` lists the texts and lines of the silkscreen in the box, which the part would hide. They do not make a place less free either. The box has no pads, so for a part that is on the board already ask a script for [`find_place`](scripting-api/Board.md#find_placereference-args): it takes the part with its own pads and nets, and counts tracks and vias like everything else. `--ignore C6` leaves out a part that is being moved. `--radius` (5 mm), `--step` (0.1 mm), and `--count` (5) bound the search.

When no place is free for a via, `almost` says why: the three places at which least is missing, those nearer to the point before others that are about as good. Each has `at`, `distanceMm`, `missingMm`, and `inTheWay`, a list like `violations` in which `missingMm` says how much farther away each thing would have to be. So a track that is 0.04 mm too near can be told from a pad in the middle of the place. `--almost 5` asks for that many, also beside free places, and `--almost 0` for none. Places outside of the board, and those in a rule area against vias, are not named.

These commands do not look for openings of the solder mask, such as a logo, under a new via; run `DRCValidator` for the final word.

### Custom rules

`customRules` is true when the project has a `.kicad_dru` file with rules. pcbcraft reads it for `geometry check`, `find-free`, `board rules`, and every check and route of a [draft](scripting-api/Draft.md). As in KiCad, the last rule that fits wins, also over the net classes and the minimums of the board, and also when it asks for less.

| Read | What |
|---|---|
| Constraints | `disallow` for tracks, vias, pads, and holes; `clearance`, `hole_clearance`, `hole_to_hole`, `edge_clearance`; `connection_width`; `track_width`, `via_diameter`, `hole_size`, `annular_width` with `min`, `opt`, and `max` |
| Layers | `(layer F.Cu)`, `(layer outer)`, `(layer inner)` |
| Conditions | `NetName`, `NetClass`, `Layer`, `Type`, `Pad_Type`, `Pad_Number`, `Reference`, `Width`, and `Via_Type` of `A` and `B`, `hasNetclass`, `hasExactNetclass`, `memberOfFootprint`, `existsOnLayer`, `inDiffPair`, `isCoupledDiffPair`, `intersectsCourtyard` and its front and back forms, `intersectsArea` and `enclosedByArea` with the name of a zone or rule area, also with wildcards, joined with `&&`, `\|\|`, `!`, and brackets |

- `Pad_Type` has KiCad's names. A pad of the type `connect` is an `'Edge connector'`, so a rule for `'SMD'` pads is not for it.
- A violation of such a rule has its name in `customRule`. `disallow` has no gap. A size above a `max` is a rule of its own, such as `track-width-max`, with `atMostMm` instead of `requiredMm`.
- `forbidden` says what a rule does not allow anywhere: `what`, a `track` with its `layers` or a `via`, and the `rule`. A `find-free` for a via that is forbidden has an empty `free`.
- `unreadRules` names each rule about this net that pcbcraft cannot follow, with its `constraint` and `why`: a constraint that only KiCad's DRC checks, such as `length` or `skew`, a condition that it cannot tell, such as `memberOfGroup`, or a mistake in the rule. The answer does not cover those. They count all the same: [`d.verify()`](scripting-api/Draft.md#verify) and `kicad apply` ask KiCad's DRC, which knows every rule. Without `unreadRules`, there are none for this net.
- For some mistakes, such as a length without its unit, KiCad leaves out the whole file. pcbcraft names the mistake and goes on with the other rules. It does not look for mistakes in a constraint that it does not measure.

### Checking for free space at given coordinates

`pcbcraft geometry is-occupied --x 12.5 --y 8` says whether that point sits inside a blocking shape. `occupied` is true or false, and `blockedBy` lists what blocks it: one entry per object and layer, with `layer`, `source`, `ref`, `pad`, and `net`. A shape blocks with its clearance, so a point just beside a pad is blocked by that pad. A point outside the board outline is blocked by the edge. `free.left`, `right`, `up`, and `down` are the millimetres to the next blocker, or to the edge of the square when `limitedByWindow` is true. Each hit names the `layer`, `source`, `ref`, `pad`, and `net`. The square side defaults to 10 mm (`--size`). `--nearby` adds the shapes inside that square under `nearby`; they are most of the reply. `--layer F.Cu` counts only those layers. The board edge and drills always count. Omit `--layer` to count every layer: copper when checking a track, every layer when checking whether a part fits.

### Finding a symbol

`pcbcraft geometry find-symbol J1` returns that footprint only: `footprint`, `value`, the anchor `at`, `rotation` in degrees as pcbnew shows it, `side` (`front` or `back`), the `courtyard` window, and the `window` around the part, without its texts. `pads` has one row per pad number: `pad`, `net`, `layers`, the centre `at`, and the `size` of its copper's bounding box. `--outlines` adds every shape under `layers`; a shape has `source`, `ref`, `pad`, `net`, `width`, the occupied outline, and its clearance.

### Distance between two symbols

`pcbcraft geometry get-distance-between R1 R2` reports how far apart two footprints are, and what sits around each of them.

```text
R1 <-> R2   board.kicad_pcb

Distance
  edge-to-edge        1.75 mm   at 22.00, 20.70
  centre-centre       4.00 mm   dx 4.00  dy 0.00
  outline          courtyard / courtyard
  side             R1 front, R2 front

Neighbours within 2.00 mm

R1  front  courtyard 18.88-21.13 x 19.27-20.73
  same side
    C4         1.25 mm  courtyard    at 20.70, 18.65
    R2         1.57 mm  pad          at 21.91, 20.40  (pair)
  opposite side
    Q1         0.00 mm  courtyard    at 18.88, 19.30
  both sides
    (none)
  inner layers
    (none)
```

`edge-to-edge` is the smallest gap between the two outlines. `centre-centre` is the distance between their centres, with `dx` and `dy` signed from the first symbol to the second; Y grows downward, so a positive `dy` means the second symbol sits lower on screen. The centre is the middle of the measured outline, not the footprint anchor pcbnew shows in its properties dialog, so the two numbers differ for an asymmetric footprint.

A symbol's edge is its courtyard. A footprint with no courtyard falls back to the bounding box of the shapes that occupy space, so silk and fab drawings never grow it; `outline` names which rule applied to each symbol. When one symbol is measured by its courtyard and the other by a box, the report says so, because the gap then mixes two notions of edge.

Overlapping outlines report `0.00 mm` and `overlapping by N mm`, which is how far one symbol must move to come clear. Two parts on opposite faces often overlap in plan view without touching, which is why the side grouping matters.

`--neighbours-dist` sets the radius, `2mm` by default, measured from the nearest edge of each object. By default the list holds what decides where a part fits: footprints, keepouts, and the board edge. `--all-objects` adds everything else that occupies space: vias, tracks, zones, and free drills. One object is one entry, so a via and its drill, a pour split into several polygons, and all the segments of one net on one layer each collapse into a single line naming the closest of them. The entry's kind is whichever shape won, so a part whose pad is nearer than its courtyard reads `pad` — this is why `R2` above is 1.57 mm away as a neighbour while the headline courtyard gap is 1.75 mm.

Neighbours are grouped by side. `same side` and `opposite side` are relative to the symbol's own face. An object reaching both faces, such as a through-hole part, a drill, a via, or the board edge, is listed once under `both sides`. Inner copper belongs to neither face and gets its own `inner layers` group, which is omitted on a two-layer board. When one object holds the symbol, such as a pour around it or a via inside its courtyard, `at` is the middle of the inner one.

`--format json` prints the same numbers for a script or a model. Lengths are `edgeToEdgeMm`, `overlapMm` (`null` unless overlapping), `centreToCentreMm`, `dxMm`, `dyMm`, and a `gapMm` per neighbour. The groups are `sameSide`, `oppositeSide`, `bothSides`, and `innerLayers`. `at` is the midpoint of the gap, not a point on either edge.

### Dumping the whole board

`pcbcraft geometry dump` prints blocking outlines for the whole board. A window such as `10-30x0-20` limits it. `--layer F.Cu` keeps only that layer; several layers are comma-separated, and the board edge and drills are always kept. `--net GND` keeps only that net; several nets are comma-separated, and the board edge is always kept. A layer or net the board does not have is an error naming the closest ones. `--format png` draws the same view. The picture adds 1 mm of margin around the window. `--mark '{"kind":"marker","at":[20,20],"text":"1"}'` draws a mark on the PNG in board millimetres; repeat it for more. The kinds and style keys are in [Mark](scripting-api/Mark.md) and [Style](scripting-api/Style.md), and `export 2d` takes `--mark` too.


### Reading a picture

`--labels`, `--grid MM`, and `--highlight NET` make a PNG readable on its own; `export 2d` takes them too. `--labels` puts each part's reference on its courtyard, dark for the front and teal for the back, and only for the faces the picture shows. With both faces in view the labels of parts opposite each other overlap; `--layer F.Cu` or `--layer B.Cu` leaves one face. `--grid 1` draws a line every millimetre with its coordinate along the top and left edge. `--highlight /USB_P` fades the picture and draws that net in blue; several nets are comma-separated. `--color net` gives each net a colour in place of each layer, names the twelve nets with most copper below the picture, and leaves clearances out; use it with one `--layer`. `--width 1600` sets the width of the picture in pixels, up to 4096. A tall or a small window can come out narrower: no side is longer than 4096 pixels, and a millimetre has at most 200.

Over MCP, every picture comes with a line that says what it shows, for example `2048×999 px, 92.48 px/mm; x 12.10 to 34.24 mm from left to right, y 12.00 to 22.80 mm from top to bottom`. A view from the back runs from the larger X to the smaller one.

### PNG export

This is how `pcbcraft` sees your board. In case geometry would incorrectly report `is-occupied` you can all the time make an export and inspect, especially before creating an issue on this project.

```text
pcbcraft geometry dump 22-37x24.3-39.3 board.kicad_pro --format png --output corner.png
```

That window is the top-left 15 mm of the outline: x from 22 to 37, y from 24.3 to 39.3.

Each layer is drawn as one merged area with a thin dark rim, so round pads and cut-outs have round edges and straight ones stay straight. The layers lie in board order: back layers, `B.Cu`, inner copper from the deepest up, `F.Cu`, then the front layers. Zones are lighter than tracks and pads of the same layer, so routing inside a pour stays visible. Faint halos show the clearance around blocking copper and drills. Courtyards are thin magenta (front) and cyan (back) lines, and the board edge is yellow. A small window is enlarged up to 200 px/mm; the longer side is at most 4096 px. To compare with one layer in pcbnew, add `--layer F.Cu`. `--detailed` marks the sampled points with dots at least 4 px apart.

![Top-left 15 mm of the outline](images/left-corner.png)
