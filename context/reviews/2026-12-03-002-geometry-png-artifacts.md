# Review — `geometry dump --format png` rendering artifacts

- **Date:** 2026-12-03
- **Scope:** `crates/render/src/geometry_png.rs`, with the shape data it gets from `application::geometry::dump_view` and `domain::geometry::sample_outline`.
- **Trigger:** on `longfred-v1b` the PNG shows many black "worm" dots that KiCad does not show, and dotted rings around round pads and vias.
- **Method:** ran `pcbcraft geometry dump` (JSON and PNG) on `longfred-hardware/boards/longfred-v1b` and compared the area around J12 (X 48–75, Y 42–61 mm) with the KiCad F.Cu view of the same area. Counted outline vertices per source and layer from the JSON. Built a patched copy of the renderer outside the repo (separate `CARGO_TARGET_DIR`) to confirm each cause by removing it. **No project files were modified.** The before/after pictures are in `2026-12-03-002-geometry-png/`.

## Verdict

The **geometry is correct**: pads, tracks, vias, holes and zone cut-outs sit where KiCad has them (J12 pins 1–3, the BAT_CELL polygon track, the arc of four GND vias, the BAT_NTC/BAT_N/BAT_CELL pads of J2 all match). The **rendering is not**. Every dot in the picture is drawn on purpose: `geometry_png` puts a 3 px black dot on **every vertex of every outline** (`vertices()` + `push_dot()`, lines 69–80). On real boards most of those vertices are not corners. They are polyline steps of zone fills and the internal corners of track stadiums. The result is ~89 000 dots on this board, and they hide the geometry they were meant to explain.

![before / after](2026-12-03-002-geometry-png/j12-before-after.png)

*Left: current renderer. Right: the same renderer with vertex dots off and circles drawn exactly (findings R1 + R3).*

![area before / after](2026-12-03-002-geometry-png/area-before-after.png)

## Where the dots come from (longfred-v1b, whole board)

| Source | Shapes | Dots (vertices) | Share |
|---|---:|---:|---:|
| Zone fills (F.Cu 13, B.Cu 5, In1 1, In2 1) | 20 | 60 454 | 68 % |
| Tracks | 2 095 | 14 665 | 16 % |
| Pads | 1 042 | 8 954 | 10 % |
| Courtyards | 214 | 3 118 | 3 % |
| Vias (centre dot, ×4 layers) | 1 688 | 1 688 | 2 % |
| Holes, edge, graphics | — | ~560 | <1 % |
| **Total** | | **~89 400** | |

In the 27 × 19 mm area from the screenshot there are 11 193 dots: zone 7 622, track 1 935, pad 969, courtyard 370, via 224.

## Findings

### R1. Vertex dots on every outline produce the "worms"
- **Severity:** major (the picture is misleading and hard to read)
- **Location:** `crates/render/src/geometry_png.rs:69-80` (`vertices`, `push_dot`, `paint_dots`); described as intended in `context/plans/003-geometry.md:36` ("outline vertices") and pinned by the test `vertex_dots_are_dark_and_shapes_beyond_the_picture_draw_nothing`.
- **Why:** a vertex in this model is usually not a corner:
  - **Tracks.** Each track segment is a closed stadium with 7 vertices: 4 corners and 2 cap mid-points (the start is repeated). At every joint of a routed track, the cap tip and the corners of one segment lie *inside* the next segment. That gives a cluster of about 6 dots in the middle of solid copper at every bend and every segment split. These are the "worms" along red and green tracks and inside pads (for example, 6 dots from BAT_NTC track segments lie inside J2 pad 3).
  - **Pads.** A rounded rectangle has an arc at each corner, giving 13 vertices. Every pad gets a ring of 8–12 dots around its corners.
  - **Arc mid-points.** `vertices()` emits the `mid` of each arc as well. That point exists only to define the arc and is not a feature of the board.
  - **Circles.** Vias and round pads get a dot at the centre. That dot merges with the drill and makes small vias look solid black.
- **Fix:** do not draw vertex dots by default. If marking vertices is still wanted, draw them only with `--detailed`, and only at real corners (direction change > ~20°, never arc `mid`, never zone fills). Update the plan and the test accordingly.

### R2. Zone fills are polylines, so arcs become rows of dots ("shapes around round pins")
- **Severity:** major (this is what the user asked about specifically)
- **Location:** same loop. The data comes from `crates/kicad/src/geometry/zones.rs:38-60` (`filled_polygon` → `Outline::Path` with line segments only).
- **Why:** KiCad stores zone fills as fractured polylines and approximates every arc with short chords. The median edge length on this board is **0.067 mm on F.Cu/B.Cu and 0.119 mm on In1/In2**. At 20 px/mm that is **1.3 px and 2.4 px** between vertices, and each dot is 3 px wide. Every round clearance cut-out around a via, round pad or track end therefore becomes a beaded black ring. Straight edges have only two vertices, so the clearance around a track shows up as two dotted arcs "( )" at the ends with nothing along the sides. Zone fills alone contribute 60 454 dots (68 %). They also contain 953 zero-length edges (the fracture bridges), which add duplicate dots.
- **Fix (what the user wants):** mark edges with **lines, not dots**. Stroke each outline (or better, each layer's merged copper, see R5) with a 1 px line in a darker shade of the layer colour. KiCad's polyline chords are within ~0.005 mm (0.1 px) of the true arc, so a stroked polyline already *looks* like a smooth arc around round pads and a straight line along straight edges. No arc re-fitting is needed for the PNG.

### R3. Circles and arcs are drawn as visible polygons (octagonal holes)
- **Severity:** minor (cosmetic, but clearly visible on THT parts)
- **Location:** `geometry_png.rs:10` (`CURVE_TOLERANCE_MM = 0.05`) and `paint_outline` (`sample_outline(outline, CURVE_TOLERANCE_MM)`); `sample_circle`/`chord_step` in `crates/domain/src/geometry/mod.rs:1039-1059`.
- **Why:** a 0.05 mm chord error is a full pixel at 20 px/mm. With `chord_step`, that gives:

  | Radius | Sides |
  |---|---|
  | Via drill r = 0.15 mm (305 holes) | 4: a square |
  | Via pad r = 0.3 mm | 6 |
  | THT drill r = 0.5 mm | 7 |
  | J12 drill r = 1.6 mm | 13 |

  J12's 13-sided holes are the "octagons" in the screenshot.
- **Fix:** draw `Outline::Circle` with `PathBuilder::push_circle` (exact Béziers). Sample arcs at a tolerance in **pixels**, for example `0.1 / frame.scale` mm, rather than a fixed 0.05 mm. Verified in the patched build: the holes and rings come out round, as the right half of the pictures shows.

### R4. The window margin shows white "holes" for items that were not selected
- **Severity:** minor
- **Location:** `geometry_png.rs:85-100` (`frame` adds `MARGIN_MM = 1.0` on each side) together with `application/src/geometry/dump.rs:133-143` (`selected` keeps shapes whose bounding box meets the *window*, not the window plus margin).
- **Why:** zones always meet the window, so they are drawn into the 1 mm margin with their cut-outs. A via that sits only in the margin is filtered out, so its clearance hole in every zone shows as a **white disc**. Verified: in `dump 54-66x45-56`, the CHG_INT via at (53.5, 49.1) renders pure white (255,255,255). In a whole-board render the same via is correct.
- **Fix:** select shapes against the padded frame window, or clip drawing to the window and paint the margin as a neutral frame.

### R5. Copper layers are stacked with per-shape alpha, so inner planes cover the outer layers
- **Severity:** minor (readability; not what KiCad shows)
- **Location:** `geometry_png.rs:36-67` (one `sort_by_key(paint_rank)` over all layers; each shape filled separately at alpha 210, and each clearance halo at alpha 70); `layer_color` maps every inner layer to the same brown (110,60,30).
- **Why:**
  - Zones are painted in file order: F.Cu, B.Cu, In1.Cu, In2.Cu. The full In2.Cu +3V3 plane comes last at 82 % opacity, so the F.Cu and B.Cu GND pours show through only as faint reddish smudges. That explains why the PNG is brown almost everywhere while the KiCad F.Cu view is not.
  - In1.Cu and In2.Cu share one colour, so they cannot be told apart.
  - Each shape is blended on its own, so places where same-net tracks and pads overlap are darker than single copper. Track joints show as darker blotches.
  - The 4 copper layers of a via are painted 4 times.
- **Fix:**
  - Render each layer into its own pixmap at full opacity, which merges the shapes of that layer. Then composite the layers once each with a fixed alpha, in board order: inner layers at the back, then B.Cu, then F.Cu.
  - Give inner layers distinct colours.
  - Add `--layer` to `geometry dump`. `is-occupied` already has it. That would allow a picture of F.Cu only, matching the KiCad view.

### R6. Courtyards look like tracks
- **Severity:** nit
- **Location:** `layer_color` (no case for `F.CrtYd`/`B.CrtYd`, so they fall to grey (100,100,100)); stroke width `0.2 * scale` = 4 px in `paint_outline`.
- **Why:** a 0.05 mm courtyard line is drawn as a 0.2 mm grey line, which is a typical track width. In the screenshot the grey courtyards read as a third routing layer. `003-geometry.md` lists colours for copper, silk, mask, drills and edge, but not for courtyards.
- **Fix:** give courtyards their KiCad-like colour (magenta for F, cyan for B), use a thin 1 px stroke, and document the colour.

### R7. Stroked outlines are never closed
- **Severity:** nit
- **Location:** `paint_outline`: `if fill { path.close(); }`.
- **Why:**
  - `sample_circle` does not repeat its first point, so a stroked circle (6 circular courtyards on this board) misses its last chord.
  - Paths that return to their start get butt caps instead of a join at the start corner, which leaves a 2 px notch on courtyards and on Edge.Cuts.
- **Fix:** always `close()` outlines. They are closed areas in the model.

### R8. Scale is capped at 20 px/mm, so a small window cannot zoom in
- **Severity:** nit
- **Location:** `frame`: `scale = PIXELS_PER_MM.min(MAX_SIDE / span)`.
- **Why:** a 10 mm window still comes out at 20 px/mm (about 240 px), so the user has to enlarge it in an image viewer. The screenshot is at 330 % and blurred. At that density a 3 px dot covers 0.15 mm, which is the clearance itself.
- **Fix:** scale up for small windows, for example `scale = (MAX_SIDE / span).min(MAX_PX_PER_MM)` with a cap around 200 px/mm, or add a `--px-per-mm` option.

### R9. `--detailed` adds one circle per sample to a single path
- **Severity:** nit (performance)
- **Location:** `geometry_png.rs:75-79`.
- **Why:** the default precision is 0.01 mm, which is 0.2 px. On a whole board with ~89 k vertices across 0.05–0.12 mm edges, that is millions of 1.5 px circles that merge into a 3 px black line. Once R2 is done, this mode adds nothing over a stroked outline and costs a lot.
- **Fix:** with `--detailed`, keep sample dots only when the spacing is ≥ ~4 px, or draw the samples as a stroked polyline.

## Suggested order

1. **R1 + R2** together: drop vertex dots by default and stroke outlines instead. This removes all the reported artifacts. Update `003-geometry.md` and the `vertex_dots_are_dark…` test.
2. **R3**: exact circles and a pixel-based arc tolerance. Small change, and the round holes look right.
3. **R5**: per-layer compositing and `--layer` on `dump`. This is the change that makes the PNG comparable with the KiCad view.
4. R4, R6, R7, R8, R9 as cleanups.

## How the experiment was run

A copy of the working tree (outside the repo, built with its own `CARGO_TARGET_DIR`) with three edits to `geometry_png.rs`:

- the vertex-dot loop disabled;
- `Outline::Circle` drawn with `push_circle`;
- arcs sampled at `0.1 / frame.scale` mm, and every outline closed.

Commands, run from the board directory:

```
pcbcraft geometry dump 48-75x42-61 --format png --output before.png
<patched>/pcbcraft geometry dump 48-75x42-61 --format png --output after.png
```

`target/debug/pcbcraft` (the binary that `~/.local/bin/pcbcraft` links to) was not rebuilt or changed.

## Status (2026-12-03, applied)

All findings are fixed in the working tree:

| Finding | Fix |
|---|---|
| R1 | Vertex dots removed. With `--detailed`, sample dots are kept but spaced ≥ 4 px apart. |
| R2 | Each layer is painted opaque into its own buffer. The merged area gets a 1–2 px darker rim, computed from the coverage mask (`outline_edges`). Cut-outs around round pads come out as round lines, straight edges as straight lines. Seams between shapes of the same layer are not drawn. |
| R3 | `Outline::Circle` is drawn with `push_circle`. Arcs are flattened to 0.1 px (`CURVE_TOLERANCE_PX`). |
| R4 | The PNG selects shapes against `window.grown(PICTURE_MARGIN_MM)` (`cli/commands/geometry.rs`). The render crate exports `PICTURE_MARGIN_MM`. |
| R5 | Layers are composited in board order, each at its own opacity. Zones are a separate pass at 60 % of the layer opacity, so tracks inside a pour stay visible. Each inner layer has its own colour. `geometry dump` gained `--layer` (CLI and MCP `layer`), shared with `is-occupied` through `DumpOptions::layers`. |
| R6 | Courtyards are magenta (F) and cyan (B), stroked at their real 0.05 mm width with a 1 px minimum. |
| R7 | Every outline is closed before it is stroked. |
| R8 | Scale is `min(4096 / span, 200)` px/mm, so small windows are enlarged. |
| R9 | Covered by R1. |

Performance:

- The new pipeline makes several full-image passes. A whole-board render in the unoptimised debug build took 104 s.
- `Cargo.toml` now sets `opt-level = 3` for `pcbcraft-render`, `tiny-skia`, `png` and their deflate/crc dependencies in the dev profile.
- With that, a whole-board render takes 4.5 s in debug (11 s before the change) and 2.5 s in release.

Tests:

- The render tests use a 20 px/mm frame (`test_frame`) to keep the suite fast.
- New tests cover: no marks at corners and a darker rim; overlapping shapes of one layer merge without a seam; an inner plane stays under front copper; circles are round and small windows are enlarged; `--detailed` dot spacing.
- `cargo test --workspace` passes and `cargo clippy --workspace --all-targets` is clean.

Results on longfred-v1b:

![after, all layers](2026-12-03-002-geometry-png/area-after-fix.png)
![after, --layer F.Cu](2026-12-03-002-geometry-png/area-after-fix-fcu.png)

Not done: `docs/user-guide/images/left-corner.png` still shows the old style and should be regenerated from its board.
