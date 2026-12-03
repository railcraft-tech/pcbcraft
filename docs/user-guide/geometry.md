# Geometry

Coordinates are millimetres in the board file. Y grows downward, so `up` in a report is the decreasing-Y direction.

### Checking for free space at given coordinates

`pcbcraft geometry is-occupied --x 12.5 --y 8` says whether that point sits inside a blocking shape. `occupied` is true or false. `free.left`, `right`, `up`, and `down` are the millimetres to the next blocker, or to the edge of the square when `limitedByWindow` is true. Each hit names the `layer`, `source`, `ref`, `pad`, and `net`. The square side defaults to 10 mm (`--size`). The reply also includes the shapes inside that square. `--layer F.Cu` counts only those layers. The board edge and drills always count. Omit `--layer` to count every layer: copper when checking a track, every layer when checking whether a part fits.

### Finding a symbol

`pcbcraft geometry find-symbol J1` returns that footprint only. `window` is `xMin`, `xMax`, `yMin`, `yMax`. Under each layer, a shape has `source`, `ref`, `pad`, `net`, `width`, the occupied outline, and its clearance.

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
    /SDA       1.18 mm  via          at 21.12, 20.00
  opposite side
    Q1         0.00 mm  courtyard    at 18.88, 19.30
  inner layers
    GND        0.78 mm  zone In1.Cu  at 21.10, 21.11
```

`edge-to-edge` is the smallest gap between the two outlines. `centre-centre` is the distance between their centres, with `dx` and `dy` signed from the first symbol to the second; Y grows downward, so a positive `dy` means the second symbol sits lower on screen. The centre is the middle of the measured outline, not the footprint anchor pcbnew shows in its properties dialog, so the two numbers differ for an asymmetric footprint.

A symbol's edge is its courtyard. A footprint with no courtyard falls back to the bounding box of the shapes that occupy space, so silk and fab drawings never grow it; `outline` names which rule applied to each symbol. When one symbol is measured by its courtyard and the other by a box, the report says so, because the gap then mixes two notions of edge.

Overlapping outlines report `0.00 mm` and `overlapping by N mm`, which is how far one symbol must move to come clear. Two parts on opposite faces often overlap in plan view without touching, which is why the side grouping matters.

`--neighbours-dist` sets the radius, `2mm` by default, measured from the nearest edge of each object. Everything that occupies space counts: footprints, pads, vias, tracks, zones, drills, keepouts, and the board edge. One object is one entry, so a via and its drill, a pour split into several polygons, and all the segments of one net on one layer each collapse into a single line naming the closest of them. The entry's kind is whichever shape won, so a part whose pad is nearer than its courtyard reads `pad` — this is why `R2` above is 1.57 mm away as a neighbour while the headline courtyard gap is 1.75 mm.

Neighbours are grouped by side. `same side` and `opposite side` are relative to the symbol's own face. An object reaching both faces, such as a through-hole pad, a drill, a via, or the board edge, appears in both groups, so do not add the two lists together. Inner copper belongs to neither face and gets its own `inner layers` group, which is omitted on a two-layer board.

`--format json` prints the same numbers for a script or a model. Lengths are `edgeToEdgeMm`, `overlapMm` (`null` unless overlapping), `centreToCentreMm`, `dxMm`, `dyMm`, and a `gapMm` per neighbour. `at` is the midpoint of the gap, not a point on either edge.

### Dumping the whole board

`pcbcraft geometry dump` prints blocking outlines for the whole board. A window such as `10-30x0-20` limits it. `--layer F.Cu` keeps only that layer; several layers are comma-separated, and the board edge and drills are always kept. `--format png` draws the same view. The picture adds 1 mm of margin around the window.


### PNG export

This is how `pcbcraft` sees your board. In case geometry would incorrectly report `is-occupied` you can all the time make an export and inspect, especially before creating an issue on this project.

```text
pcbcraft geometry dump 22-37x24.3-39.3 board.kicad_pro --format png --output corner.png
```

That window is the top-left 15 mm of the outline: x from 22 to 37, y from 24.3 to 39.3.

Each layer is drawn as one merged area with a thin dark rim, so round pads and cut-outs have round edges and straight ones stay straight. The layers lie in board order: back layers, `B.Cu`, inner copper from the deepest up, `F.Cu`, then the front layers. Zones are lighter than tracks and pads of the same layer, so routing inside a pour stays visible. Faint halos show the clearance around blocking copper and drills. Courtyards are thin magenta (front) and cyan (back) lines, and the board edge is yellow. A small window is enlarged up to 200 px/mm; the longer side is at most 4096 px. To compare with one layer in pcbnew, add `--layer F.Cu`. `--detailed` marks the sampled points with dots at least 4 px apart.

![Top-left 15 mm of the outline](images/left-corner.png)
