# Geometry

`Geometry` reads a `.kicad_pcb` file and returns board-space outlines in millimetres on the board file's axes: X grows to the right and Y grows downward, as in pcbnew. A report's `up` is decreasing Y (−Y), the same as `docs/user-guide/geometry.md`. It does not call `kicad-cli` and it does not write KiCad files. The s-expression reader is the one in `crates/kicad`. The parser does not depend on the CLI. `dump`, `is-occupied`, and `find-symbol` are consumers of the same shapes. `export 2d` reads the same shapes when it frames one footprint.

Footprint graphics are stored in the footprint's local coordinates. A footprint on `B.Cu` is not mirrored again: a saved `.kicad_pcb` already has the flip baked into its saved pad coordinates, so only the footprint's rotation and position are applied (the kicad crate passes `mirror: false`, pinned by `back_pad_keeps_the_saved_x_and_silk_does_not_block`). Pad outlines are built at the pad, then transformed with the footprint. An arc stays an arc: three points still define it after that transform.

## Outlines

A blocking shape has two closed areas. Neither is a centreline.

- `occupied` is the whole footprint of the object. A track is a stadium of its copper width. A via is the disk of its copper size. A hole is a circle. A round-rect pad is lines plus corner arcs from `roundrect_rratio` (`radius = ratio * min(width, height)`). A courtyard is the interior of its outline, grown by half the stroke width.
- `clearance` is `occupied` grown by a clearance. The band between them is empty space where another object must not be placed. `clearanceMm` is that distance. An outward offset keeps arcs as arcs: the radius grows by the clearance, and a sharp corner gains an arc of that radius.

Clearance numbers come from the sibling `.kicad_pro`:

- Copper (pad, track, via, filled zone) uses the net class `clearance` in `net_settings`. A net that matches no pattern uses the `Default` class, then `board.design_settings.rules.min_clearance`.
- A hole uses `min_hole_clearance`.
- `Edge.Cuts`, when it forms a closed board outline, uses `min_copper_edge_clearance` inward. The safe interior is the inset polygon. A point in that band, or outside the board, is blocked by the edge.
- A courtyard already is the keep-out for another footprint, so its `clearanceMm` is 0 and `clearance` equals `occupied`. Its pads still carry copper clearance.
- A keepout polygon whose flags disallow tracks, vias, pads, copper pour, or footprints is blocking and is not grown further. A keepout with only `allowed` is omitted unless `--all`.

`--board` without a project looks for `<stem>.kicad_pro` beside the board. Missing clearance rules are an error.

Graphics that block nothing (silk, fab, mask, paste, user drawings, text) appear only with `--all`. They have `occupied` and no clearance. Text is the font box, not glyph outlines. 3D models are never emitted.

`*.Cu` and `*.Mask` expand to the copper or mask layers declared on the board. A via from `F.Cu` to `B.Cu` is drawn on every copper layer between them. A drill is also a single shape on the logical layer `drill`.

An unknown pad shape, or a primitive that would otherwise be skipped, fails the parse and names the object.

## `geometry dump`

`pcbcraft geometry dump` writes every blocking shape on the board. `pcbcraft geometry dump 0-50x0-40` keeps shapes whose clearance bounds meet the closed window. A negative number is written with its sign, so `-10--5x0-40` is x from -10 to -5. Each outline is then cut to the window, grown by that shape's own clearance plus 1 µm. A path of more than 32 segments (a zone fill and its clearance, in practice) is clipped with Sutherland-Hodgman, its arcs flattened to 0.5 µm, and may gain edges along the window border. Circles and paths of 32 segments or fewer are returned whole, including points outside the window. A small window on a copper pour therefore returns only the part of the `filled_polygon` near the window. A dump without a window is never clipped.

`--all` adds the non-blocking graphics. `--detailed` adds `points` beside `segments` on every outline: strings `"XxY"`, for example `["0.1x5.5"]`. `--detailed-precision` is the step in millimetres and defaults to `0.01`. Coordinates are rounded to that step and trailing zeros are dropped. An arc is sampled so the polyline stays within one step of the curve. A closed outline does not repeat its first point. The occupancy test does not use these samples.

`--layer F.Cu,F.CrtYd` keeps only shapes on those layers, the same filter as `is-occupied`: `Edge.Cuts` and drills are always kept. `--format` is `json` or `png`. The default is `json`, printed to stdout. `--output` writes that JSON to a file instead. `-` stays on stdout. `png` draws the same shapes the JSON would list: occupied areas, clearance halos, and `--detailed` samples. Outline vertices are not marked: most of them are polyline steps of zone fills and the inner corners of track outlines, not corners of the board. Each layer is painted opaque into its own buffer, so its shapes merge, and the merged area gets a thin rim in a darker shade of the layer colour; that rim follows round and straight edges alike. Zones and the rest of a layer are two such buffers, the zones at 60 % of the layer opacity. Layers are laid over each other in board order: back non-copper, `B.Cu` (85 %), inner copper from the deepest up (50 %), `F.Cu` (85 %), front non-copper (70 %), drills. Clearance halos of each layer go under it at 27 %. Circles are drawn exactly and arcs are flattened to 0.1 px. `Edge.Cuts`, courtyards, and keepouts are stroked last at their real width, at least 1 px. `F.Cu` is red, `B.Cu` is green, inner layers each have their own colour, silk is ochre, mask is teal, courtyards are magenta (front) and cyan (back), drills are black, and the board edge is yellow. `--detailed` samples are dots at least 4 px apart. The picture uses pcbnew axes, so Y grows downward in the image as it does in the file, with a 1 mm margin; shapes are selected against the window grown by that margin, so the margin shows the board as it is. The scale is the largest that keeps the longer side within 4096 px, up to 200 px/mm. Without `--output` the file is `pcb-geometry.png`. `-` is rejected for PNG.

## `geometry is-occupied`

`pcbcraft geometry is-occupied --x 0 --y 10` builds a square window centred on the point. The side defaults to 10 mm (`--size`). The shapes are the same blocking set as `dump` without `--all`.

The point is occupied when it lies in any `clearance` area (or, for the board edge, outside the safe inset). Free space is measured along pcbnew axes, where Y grows downward: left is decreasing X, right increasing X, up decreasing Y (−Y), down increasing Y. A direction that steps further into a blocking area is `0`. Otherwise the distance is the first entry into a blocking area, capped by the window. If the ray hits nothing inside the window, the distance is the distance to the window edge and `limitedByWindow` is true.

The JSON carries the verdict, the four distances with the layer and source that stopped them, and `nearby`, which is the `dump` value for that square. `--detailed` fills `points` inside `nearby` only.

`is-occupied` prints JSON to stdout. `dump` does too, unless `--format png` or `--output` says otherwise. Both resolve the project the same way as the other commands.

## `geometry find-symbol`

`pcbcraft geometry find-symbol J1` keeps the shapes whose reference is `J1`: pads, courtyard, holes, and graphics of that footprint. A name that matches nothing is the error `no symbol 'J1'`.

The JSON matches `dump`: `unit`, `window`, and `layers`, plus `reference`. `window` is the occupied outline of those shapes. The clearance halo is not part of the window.

## `geometry get-distance-between`

`pcbcraft geometry get-distance-between R1 R2` reports the distance between two footprints and what surrounds each. The two references must differ; naming the same one twice is an error, as is a reference that matches nothing (`no symbol 'R9'`, the same error as `find-symbol`).

A symbol's edge is the set of its `Courtyard` shapes, both faces and open strokes included. A footprint with no courtyard falls back to one rectangle, the occupied window of the shapes whose `blocks` is set, so silk, fab and text never grow it. `outline` reports `courtyard` or `bbox` per symbol. The centre is the middle of that measured window; board files keep no footprint origin, so there is nothing else it can be, and it differs from the anchor pcbnew shows.

`edge-to-edge` is the smallest `filled_separation` over the cross product of the two outline sets. A gap at or below 0.005 mm counts as contact: the report then says `0.00 mm`, sets `overlapping`, and adds `overlap_depth`, the shortest distance one symbol must move to come clear. `boundary_gap` cannot answer that question, because two crossing boundaries are zero apart, so it reads zero for every partial overlap; the contact point does come from `boundary_gap`, since `filled_separation` returns the first outline's path start under containment. `centre-centre` is the distance between the two centres, with `dx` and `dy` signed from the first symbol to the second.

`--neighbours-dist` is the radius, 2 mm by default, parsed like `--around-space`: `2` and `2mm` both mean 2 mm, another unit is an error. Zero is allowed and lists only what touches. Every shape whose `blocks` is set counts, and a window prefilter keeps the exact separation off the rest. A closed board outline contains every footprint, so `Edge` shapes and anything with `inward` or `inset` are measured from their boundary instead of as filled areas.

One object is one entry. Shapes key on the footprint reference, on net and layer for a zone or a track, on the outline centre for a via and its drill, once for the whole board edge, and on layer and index for a keepout. The entry keeps the smallest gap and names the source of the shape that won it, so a part whose pad is nearer than its courtyard reads `pad`. Entries are ordered by kind, then by gap, then by name.

Sides come from the layer prefix. `F.` is the front, `B.` is the back, a drill or the board edge is both, and anything else on copper is inner. A merged object takes the side of every shape that reached it, so a through-hole part is `both`. `same side` and `opposite side` are relative to `symbol_face` of the symbol; a `both` object appears in each, and the two lists are therefore not disjoint. Inner copper belongs to neither face and forms a third group, which the human report omits when the board has no inner copper.

`--format` is `human` or `json` and defaults to `human`, the first geometry command that prints for a person. `dump` already spends `--format` on `json`/`png` and `--output` on a file, so this command reuses `--format` rather than giving `--output` a second meaning. The JSON rounds every length to a nanometre and carries `unit`, the two symbols, `edgeToEdgeMm`, `edgeAt`, `overlapping`, `overlapMm`, `centreToCentreMm`, `dxMm`, `dyMm`, `neighboursDistMm`, and `neighbours` keyed by reference with `sameSide`, `oppositeSide` and `innerLayers`.

## `export 2d`

`pcbcraft export 2d` renders an orthographic view through `kicad-cli pcb render`, without perspective, as a square PNG. `--side` is `front` or `back` and defaults to `front`. KiCad receives that as `--side top` or `--side bottom`. `--width` is the image side in pixels and defaults to 1024. The file is `<stem>-2d.png`, or `<stem>-back-2d.png` for the back. With `--symbol J1` it is `<stem>-J1-2d.png`. `-o` sets the path.

`--symbol J1 --around-space 2mm` frames a square around that footprint. The same lookup as `find-symbol` supplies the occupied window. The margin is added on every side. The square side is the longer side after that expansion, and the centre stays the centre of the symbol. `2` and `2mm` both mean 2 mm. Another unit is an error. `--around-space` without `--symbol` is an error. A symbol without a margin uses 5 mm. The face comes from that footprint: a `B.CrtYd` courtyard selects the back, and so does a footprint whose layers are only `B.*`. Pads on both copper sides stay on the front unless the courtyard says otherwise. `--side` does not override that choice.

KiCad has no millimetre crop, so the camera is aimed instead, always explicitly. `--pivot` is the offset from the board centre to the square centre, in centimetres, on 3D axes: X as on the board, Y up, so the pivot Y is the board offset negated. `--zoom` is `max(board width, board height) / (0.96 × square side)`: measured on KiCad 10, zoom 1 makes the board's longer side span 0.96 of the requested image height. The scale stays linear from zoom 0.4 up, so the zoom never goes below 0.4. KiCad writes an image a few percent smaller than requested, for example 368 px for 400, with the camera centre at its centre. The board centre comes from `Edge.Cuts`, or from every shape when the outline is missing. Without `--symbol` the command renders the whole board, with a margin of 4 % of its longer side. The picture's mapping from board millimetres to pixels is a `PixelFrame`, built from the camera and the size of the PNG KiCad wrote. `the_render_frame_matches_the_board_kicad_draws`, an `#[ignore]` test that needs `kicad-cli`, checks it against the pixels KiCad paints.

## Cache

Geometry is always built for the whole board, then `dump`, `is-occupied`, and `find-symbol` filter that result. The filter is the same one as a direct parse: a window keeps shapes whose occupied or clearance bounds meet it, and `--all` is what adds the non-blocking graphics. `--detailed` samples `points` at print time, so the cache does not store them.

The cache lives next to the project:

- `.pcbcraft/geometry/{name}.bin` is the full-board dump, including silk and the other non-blocking graphics, with exact `segments`. It is the compact binary form in `crates/kicad/src/geometry/binary.rs`, read straight back into the domain types.
- `.pcbcraft/geometry/{name}-hash` is the SHA-256 hex digest of the `.kicad_pcb` bytes, followed by the cache version and the clearance rules, since the cache stores the halos those rules produced.

`{name}` is the pcb file name. Any character that is not an ASCII letter, digit, `.`, `_`, or `-` becomes `-`, so `My Board.kicad_pcb` is `My-Board.kicad_pcb`.

A command reads the hash file first. When it equals the current file hash and the cache decodes, the board is not parsed again. A different hash, a missing file, or bytes that do not decode cause a fresh parse. The cache is replaced first, then the hash file, so a crash cannot leave a new hash pointing at a half-written dump. Clearance still comes from the `.kicad_pro` at the moment the cache is built.
