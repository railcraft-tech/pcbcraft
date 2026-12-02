# General review — pcbcraft

- **Date:** 2026-12-02
- **Scope:** whole workspace (~37k lines Rust; crates `domain`, `application`, `kicad`, `suppliers`, `render`, `cli`) reviewed for functionality, bugs, correctness of PCB operations, electrical/EMC domain correctness, code quality (DRY / clean code / separation of concerns), and performance.
- **Method:** five parallel review passes (geometry, electrical/EMC validators, DFM/fab/suppliers, architecture, performance). Geometry findings marked *verified empirically* were confirmed by running the actual parser/geometry functions against crafted inputs in a throwaway crate. JLCPCB thresholds were checked against the live jlcpcb.com capabilities page on 2026-12-02. The three top findings (G1, D2, E2) were independently re-confirmed in source. `cargo test --workspace`: 303 passed, 0 failed, 1 ignored. No project files were modified by the review.

## Executive summary

The architecture is genuinely good: hexagonal layering is enforced (domain does zero I/O; application consumes 13 real port traits; adapters depend upward), the CLI/MCP unification via a single command registry is elegant, the geometry cache is crash-safe and correctly keyed, the JLCPCB DFM tables track the *current* capabilities page with unusual fidelity, and the electrical interval math (dividers, tolerances, unit parsing) is provably correct. The test suite (303 tests, fast, behavioral names) is a strong base.

The debt clusters in four places:

1. **Geometry edge cases** — a handful of confirmed shape-extraction bugs (rotated `fp_rect`, arc–arc separation, multi-layer keepouts, 2-segment board outlines) that corrupt `is-occupied` / `get-distance-between` results on real boards.
2. **EMC heuristics** — several rules are wired to produce false positives on normal boards (ground islands per layer, 2-layer crosstalk defaults) or false negatives on exactly the problem they claim to catch (any-net via near a decoupling cap, `is_power` missing `VIN`/`AVDD`).
3. **Performance** — the MCP server rebuilds the whole board model from disk on every tool call, validators re-parse the board per validator, and several O(n²) loops sit in DFM/EMC hot paths.
4. **Code quality** — god files (`emc.rs` 2.7k lines), duplicated geometry math in validators, and hand-written MCP schemas with no drift guard.

Severity legend: **critical** = wrong results shipped to the user/fab; **major** = wrong results in common configurations, or systemic maintainability/perf cost; **minor** = edge cases, over/under-strict rules, local debt; **nit** = cosmetic.

Prioritized action plan at the end.

---

## 1. Geometry correctness

### G1. `fp_rect`/`gr_rect` ignores footprint rotation at non-right angles
- **Severity:** critical
- **Location:** `crates/kicad/src/geometry/mod.rs:775-802` (uses `rect_corners` at :781)
- **Justification:** The branch maps only the two diagonal corners through `place.map_point` and then rebuilds an axis-aligned rectangle from the mapped diagonal. Correct at 0/90/180/270°; at any other angle the shape is wrong — not even the bounding box. *Verified empirically:* a 4×2 `fp_rect` courtyard on a footprint `(at 0 0 45)` fails `contains()` at the true rotated long-axis point (1.343, −1.343). `fp_rect` is the most common courtyard primitive, so any footprint placed at 45° gets a wrong courtyard, corrupting `get-distance-between`, `is-occupied`, and the keep-out area. The geometry plan requires footprint graphics to transform with the footprint.
- **Fix:** build all four corners in local coordinates first, then map each:
  ```rust
  let outline = polygon(&[start, Point::new(end.x, start.y), end, Point::new(start.x, end.y)]
      .map(|p| place.map_point(p)));
  ```

### G2. `arc_arc` reports a false 0 mm gap when arc circles overlap but the arcs do not touch
- **Severity:** critical
- **Location:** `crates/domain/src/geometry/separation.rs:393-409` (formula at :402)
- **Justification:** `let gap = (apart - ra - rb).max(0.0)` is the external-tangency formula. When the two circles overlap (`apart < ra + rb`) it clamps to 0 even if the arcs themselves are far apart; the nested-circle case (`|ra − rb| − apart`) is not handled at all. *Verified empirically:* two 0.3-rad arcs facing each other across a 1.0 mm gap (r=2 circles, centres 3 apart) return `boundary_gap = 0.0000`; a nested case under-reports 0.975 vs 1.0. Realistic on boards: the concave side of a curved track has a large circle enclosing nearby pads/round-rect corner arcs, so objects near the inside of an arc track can be reported as touching/overlapping. `contains_other`/`filled_separation` inherit the error.
- **Fix:** (a) compute circle–circle intersections (`circle_circle` already exists) and return 0 only if an intersection lies on *both* arcs; (b) otherwise evaluate both radial candidates per arc (external `cb − dir·rb` and internal `cb + dir·rb`), check `on_arc` for each pairing, and return the actual `distance(on_a, on_b)` instead of the clamped formula.

### G3. A closed board outline of exactly two Edge.Cuts segments is never recognised
- **Severity:** major
- **Location:** `crates/kicad/src/geometry/mod.rs:1006`
- **Justification:** `let closed = chain.len() >= 3 && dist(end, start) < 1e-4;` — a D-shaped board (line + 180° arc), a lens (two arcs), or a circle drawn as two arcs forms a 2-segment loop treated as open strokes: no inset board outline exists, so points outside the board are reported free. *Verified empirically:* D-shaped board → point (−3, 10) outside the board is `blocked = false`. Spec: "A point in that band, or outside the board, is blocked by the edge."
- **Fix:** accept 2-segment loops when at least one segment is an arc (two straight lines cannot close):
  `chain.len() >= 3 || (chain.len() == 2 && chain.iter().any(|(_, _, mid)| mid.is_some()))`.

### G4. Multi-layer keepout zones collapse to a single `F.Cu` shape
- **Severity:** major
- **Location:** `crates/kicad/src/geometry/mod.rs:693` (`zone_shapes`)
- **Justification:** `child_atom(expr, "layer").unwrap_or("F.Cu")` — KiCad writes rule areas spanning several layers as `(layers "F.Cu" "B.Cu")` (or `*.Cu`); there is then no `(layer …)` child, so the keepout lands once, on `F.Cu`. *Verified empirically.* `is-occupied --layer B.Cu` misses the keepout entirely, and `get-distance-between` groups it on the wrong side. Keepouts spanning all copper layers are the common case.
- **Fix:** when `layer` is absent, read the `layers` token list (reuse `layer_tokens` + `*.Cu` expansion via `listed_copper`) and emit one keepout shape per layer. Apply the same fallback to the zone `filled_polygon` default at :715-717.

### G5. Edge.Cuts circle is grown by half its stroke width; other edge primitives are not
- **Severity:** minor
- **Location:** `crates/kicad/src/geometry/mod.rs:834-845` (`radius += width / 2.0` at :843)
- **Justification:** A circular board outline goes through the generic graphic path, so `occupied` becomes radius + stroke/2 (*verified:* `(gr_circle … (stroke (width 0.1)))` → radius 25.05 for a 25 mm circle). Closed polygon/rect/arc-chain outlines use the centreline, which matches how the board is cut. A round board is reported 0.05 mm larger than reality and the safe inset shifts with it.
- **Fix:** skip the `width/2` growth when `layer == "Edge.Cuts"` (an `if !edge` guard).

### G6. Legacy `(width …)` graphics (KiCad ≤5) parse as width 0
- **Severity:** minor
- **Location:** `crates/kicad/src/geometry/mod.rs:1434-1437` (`stroke_width`)
- **Justification:** `let stroke = child(expr, "stroke")?;` short-circuits, so the `(width …)` fallback is only reached when a `(stroke)` node exists *without* width — the opposite of the legacy layout `(gr_line … (width 0.3))`. *Verified:* such a line parses with `width = None` → zero-width stadium. Old boards lose all stroke widths (courtyard growth, copper graphics, edge-chaining stadium widths).
- **Fix:** `child(expr, "stroke").and_then(|s| child_number(s, "width")).or_else(|| child_number(expr, "width"))`.

### G7. `(arc …)` entries inside `(pts …)` are silently dropped
- **Severity:** minor
- **Location:** `crates/kicad/src/geometry/mod.rs:1415-1432` (`pts_of`)
- **Justification:** KiCad 7+ polygons (`gr_poly`, zone outlines/keepouts) may contain `(arc (start…)(mid…)(end…))` among `xy` points. `pts_of` keeps only `xy`, so the arc span becomes a straight chord with a missing vertex. *Verified.* The geometry plan promises fail-fast on unsupported primitives; this one is silently wrong instead — worst on Edge.Cuts polygons and keepouts.
- **Fix:** support the arc entries (the outline type already supports `Curve::Arc`), or `bail!` naming the object per the fail-fast rule.

### G8. `Separation::at` is not the gap midpoint for circle and arc endpoints
- **Severity:** nit
- **Location:** `crates/domain/src/geometry/separation.rs:197-203` (`circle_circle`), :238-263 (`point_arc`)
- **Justification:** User guide: "`at` is the midpoint of the gap, not a point on either edge." `circle_circle` returns the midpoint of the *centres* (*verified:* r=3 and r=1 circles 10 mm apart → `at = (5,0)` instead of (6,0)); `point_arc` returns a point *on* the arc. Inconsistent with `segment_segment`/`segment_arc`, which do return midpoints.
- **Fix:** return the midpoint between the two radial boundary points in `circle_circle`; in `point_arc` return the midpoint between the query point and `on`.

### G9. Plan document contradicts the implementation (and itself) on axes, mirroring, and windowed dumps
- **Severity:** minor (docs)
- **Location:** `context/plans/003-geometry.md:3, 5, 32, 42`
- **Justification:** Line 3 says "Y up, same axes as pcbnew" — pcbnew is Y-down; the code and the user guide use Y-down with "up" = −Y (pinned by a unit test). Line 42 says the opposite of `docs/user-guide/geometry.md:3`. Line 5 claims B.Cu footprints are mirrored before rotation — the code deliberately does not mirror (`mirror: false`, kicad `geometry/mod.rs:299-305`) because `.kicad_pcb` stores the flip baked into pad coordinates (correct, tested at `back_pad_keeps_the_saved_x`). Line 32 claims dumps return whole polygons — `dump_json` clips polygons above 32 segments to the window (tested). Future work done against the plan will re-introduce sign/mirror bugs.
- **Fix:** update the plan to Y-down / up=−Y, "flip is baked into saved coordinates", and "windowed dumps clip large polygons".

### G10. Allowed-only keepouts never appear, even with `--all`
- **Severity:** nit
- **Location:** `crates/kicad/src/geometry/mod.rs:687-707` (`zone_shapes`)
- **Justification:** Spec: "A keepout with only `allowed` is omitted unless `--all`." The parser creates a shape only when `keepout_blocks` is true, so a non-blocking keepout is never in the shape set and `--all` cannot surface it.
- **Fix:** also emit the keepout polygon with `blocks: false` when no flag is `not_allowed`.

### G11. Zone fills on non-copper layers get copper semantics
- **Severity:** minor
- **Location:** `crates/kicad/src/geometry/mod.rs:708-730`
- **Justification:** every `filled_polygon` becomes `Source::Zone, blocks: true, ClearanceClass::Copper`. KiCad 7+ allows zones on silk/fab/mask layers; such fills would block placement and receive a net-class clearance halo, though silk blocks nothing per the spec.
- **Fix:** gate `blocks`/`Copper` on the polygon's layer ending in `.Cu`, else emit a non-blocking `Graphic`.

### G12. Pad drill `(offset …)` is ignored
- **Severity:** minor
- **Location:** `crates/kicad/src/geometry/mod.rs:437-459`, `drill_outline` :575
- **Justification:** KiCad pads can carry `(drill … (offset x y))`, shifting the copper shape relative to the hole (common on THT connectors with asymmetric pads). Both outlines are placed at the pad `at`, so one of them is misplaced by the offset.
- **Fix:** read `(offset …)` inside `(drill)` and translate the copper outline by it (KiCad semantics: the shape is offset, not the hole) before `place_pad`.

### G13. Smaller geometry observations (no individual action required)
- `trapezoid` pads abort the whole parse — spec-compliant fail-fast but a real-board compatibility cliff; a friendlier message would help.
- Hidden footprint properties (`hide yes`) still emit silk text boxes (non-blocking, cosmetic).
- `Place.mirror` is dead code.
- `text_box` ignores text rotation.
- `fp_arc` on a courtyard layer becomes a stroked ring rather than joining the courtyard loop, so a courtyard drawn as lines + corner arcs never closes into a filled area.

**What works well:** arcs are genuinely kept as arcs through footprint transforms and clearance offsetting (including corner arcs on grown polygons); the KiCad rotation sign convention (−θ bridging Y-down CCW-on-screen) is applied consistently and the subtle "pad angle is absolute, subtract footprint rotation" rule is right and tested; arc tracks are proper ring sectors; the board-edge inset with rounded corners, cutout parity, and inward `point_blocked` logic are correct and well covered; `overlap_depth` is a sensible SAT-based MTV with honest documentation of its concave limits; the cache is crash-safe (atomic renames, keyed on board bytes + rules + version) with corruption fuzz tests; neighbour grouping matches the spec closely.

---

## 2. Electrical / EMC validators

### E1. Ground-island count treats each layer's ground pour as a separate island — false FAIL on normal multilayer boards
- **Severity:** major
- **Location:** `crates/application/src/validate/emc.rs:1894-1920` (used at :772-778)
- **Justification:** `island_count` unions ground zones only when on the *same layer* with *bounding boxes* meeting. Zones on different layers are never merged and stitching vias are ignored. A standard 4-layer board with F.Cu + B.Cu fills plus two inner planes yields 4 "islands" > `max_islands: 3` → `Failed`, even though the ground is one solid stitched net. Conversely, two same-layer zones whose bboxes overlap but whose copper is disconnected count as one (false negative). Electrically, islands are a per-net connectivity property across the whole stackup.
- **Fix:** union zones across layers when a ground via falls inside both zones' outlines; or compute islands per layer and report only the worst layer, using `contains()` on actual outlines rather than bbox contact.

### E2. Decoupling via-proximity check accepts a via on *any* net
- **Severity:** major
- **Location:** `crates/application/src/validate/emc.rs:845-862`
- **Justification (re-confirmed in source):** the 4+-layer branch computes `model.vias.iter().map(|via| dist(via.at, cap.center)).fold(f64::MAX, f64::min)` — every via on the board, regardless of net. The EMC point of the rule is that the decoupling loop needs a *ground* (ideally also rail) via next to the cap to reach the planes; a nearby signal via satisfies the check today, silently missing exactly what the rule claims to catch, on the only board class (4+ layers) where it runs.
- **Fix:** filter to vias whose net is ground or equals the rail being checked; ideally measure from the cap's ground pad rather than its centre.

### E3. `is_power` / `is_ground` miss common rail names → checks silently skip them; substring matching creates false rails
- **Severity:** major
- **Location:** `crates/application/src/validate/emc.rs:2050-2066` (consumed by `rails_of` :1988, `board_edge` :1058, `stackup` :1348)
- **Justification:** the allowlist (`+…`, `VCC*`, `VDD*`, `VBUS*`, `VBAT*`, `PP*`, substrings `3V3`, `3.3V`, `5V`, `1V8`, `1V2`) does **not** match `VIN`, `AVDD`/`AVCC` (prefix match requires the name to *start* with VDD/VCC), `12V`, `24V`, `2V5`, `1.8V`/`2.5V` (dot spellings), `VEE`. An MCU powered from `AVDD` or a regulator input `VIN` gets **no decoupling check at all** (empty rail list → `continue`), and such planes don't count in the `stackup` plane test. Symmetrically, `contains("5V")` makes signal nets like `5V_EN` "rails" → hard `Failed` "no decoupling capacitor on 5V_EN". Mirror issue in `is_ground`: `VSS` matches only exactly, so `AVSS`/`VSSA`/`VSS_1` are not ground — a cap from `VDDA` to `AVSS` fails the "has a ground pad" requirement.
- **Fix:** tokenize net names (as `net_has_token` already does) and match tokens: ground {GND, AGND, PGND, DGND, VSS, VSSA, AVSS, 0V}; power {VCC, VDD, AVDD, AVCC, VIN, VBUS, VBAT, VEE} plus a voltage-token pattern (`\d+V\d*`, `\d+(\.\d+)?V`). Reject names where a voltage token co-occurs with EN/SHDN/PG tokens, or require the voltage token to be the whole first token.

### E4. Crosstalk defaults fire on virtually every 2-layer board
- **Severity:** major
- **Location:** `crates/application/src/validate/emc.rs:450-458, 1148-1196, 1803-1805`
- **Justification:** threshold spacing = `spacing_factor (3.0) × dielectric height`; the 2-layer default height is 1.6 mm, so any two parallel same-layer tracks of different nets with ≥5 mm overlap and edge gap < **4.8 mm** are flagged — essentially every routed bus on a 2-layer board, degrading the check to noise. The s ≥ 3h guideline is right when h is a thin prepreg (4-layer: 0.6 mm — sensible); on 1.6 mm two-layer boards accepted practice is **3W** (≈2W edge-to-edge, ~0.5 mm for 0.25 mm traces), not 3h.
- **Fix:** for 2-layer boards (or whenever 3·h exceeds a few trace widths) use `min(spacing_factor*h, 3.0*max(left.width, right.width))`, or cap the assumed h at ~0.4 mm for this rule; keep 3h for multilayer.

### E5. io-filtering: unreachable "no filter on the board" branch prints `f64::MAX` as a distance; rule has no electrical gating
- **Severity:** major (display bug is minor; FP/FN risk of the rule is the real issue)
- **Location:** `crates/application/src/validate/emc.rs:874-895`
- **Justification:** `fold(f64::MAX, f64::min)` with zero filter parts leaves `nearest == f64::MAX`, and `f64::MAX.is_finite()` is `true`, so the "no filter part on the board" branch is unreachable and the finding prints "nearest filter is 17976931…0 mm away". The rule itself is purely geometric: *any* ferrite/TVS within 25 mm of the connector passes with no check that it is electrically in series/shunt with the connector's nets (a ferrite on an unrelated rail "protects" a raw USB connector — FN), while an internal debug header warns (FP). Also, the ground-pin-ratio sub-check counts pads per copper layer (THT pads are emitted once per layer, `kicad/src/geometry/mod.rs:419-436`), inflating THT pin counts; a standard USB-A/micro-B (1 GND + 3 signals, shield on a non-"GND" net) always trips `needed = max(2, …)`.
- **Fix:** fold from `f64::INFINITY` or use `min_by`/`Option`. Gate the distance rule on the filter sharing a net with the connector (pad nets are available on both parts). Deduplicate pads by (reference, pad number); lower `min_ground_pins` to 1 or exempt connectors with ≤4 pins.

### E6. Clock length limit of λ/10 at the fundamental is not the accepted criterion and almost never fires
- **Severity:** minor
- **Location:** `crates/application/src/validate/emc.rs:1814-1821`
- **Justification:** with `frequencyMHz` set, the limit is λ/10 of the *fundamental* (hardcoded εr=4.4, inconsistent with configurable `epsilonR` elsewhere). For a 16 MHz crystal that is ~890 mm — never trips — yet a 16 MHz CMOS clock with 1 ns edges has harmonics to ~350 MHz; accepted guidance keys the limit to **rise time** (ℓ ≈ tr/(2·tpd) ≈ 80 mm for 1 ns) or λ/20 of the highest significant harmonic. The 100 mm default (frequency unset) is the more useful screen.
- **Fix:** accept optional `riseTimeNs` and use `limit = min(maxLengthMm, riseTime-based length)`; if only frequency is given, use λ/20 at ~5× the fundamental; reuse the configurable εr.

### E7. Decoupling check is per-rail, not per-power-pin, and never looks at capacitor value
- **Severity:** minor (documented-screen limitation, but a silent false negative)
- **Location:** `crates/application/src/validate/emc.rs:782-868`
- **Justification:** per IC and rail only the single closest "C" part is tested. A 100-pin MCU with eight VDD pins and one lone 10 µF bulk cap within 5 mm of *any* VDD/GND pad passes. Standard practice is one HF cap (~100 nF) per power pin within a few mm. The thresholds (warn 5 / fail 8 / missing 10 mm) are lenient but defensible for a screen; the per-IC-single-cap logic is the gap, on precisely the dense ICs that need decoupling most.
- **Fix:** iterate per rail *pad* (or pad cluster), requiring a cap within `warn_mm` of each power pad; optionally warn when no qualifying cap on the rail is ≤ 1 µF; cheap improvement: ≥1 cap per 2 power pins.

### E8. `pair_names` treats `+`/`-` suffixed power nets as differential pairs
- **Severity:** minor
- **Location:** `crates/application/src/validate/emc.rs:2019-2030` (used by `diff_pair_skew` :1296)
- **Justification:** the bare `("+","-")` fallback makes `BAT+`/`BAT-`, `VOUT+`/`VOUT-`, `SPK+`/`SPK-` "pairs" checked at the generic 50 ps limit (≈9 mm at 5.5 ps/mm). Battery/speaker wiring routinely differs by far more → recurring warnings on nets where skew is meaningless. (Protocol-specific limits — 5/25/50 ps — are reasonable screens.)
- **Fix:** drop the bare `+/-` pattern, or require a known diff-pair token (D, DP, LVDS, CAN, RS485, MIC, …) alongside it. Keep `_P/_N`, `_DP/_DM`, `_D+/_D-`.

### E9. `switching-copper` token "SW" collides with push-button nets
- **Severity:** minor
- **Location:** `crates/application/src/validate/emc.rs:356-364` with `net_has_token` :2068-2083
- **Justification:** `net_has_token` matches a token followed by a digit, so `SW1`, `SW2` — conventional push-button nets — match the converter switch-node token. A button net routed to a far corner easily exceeds 25 mm² of trace copper → warning (>100 mm² → Failed) about "switching copper" on a DC net. (The rule itself matches buck-converter layout guidance and is configurable — good.)
- **Fix:** require `SW` matches to look like a converter node (exact token `SW`/`LX`/`PH`, or `SW_` plus NODE/BUCK/BOOST), or exclude nets also carrying `BTN`/`KEY` tokens; at minimum document the override.

### E10. Board-edge and perimeter-ring checks use bounding boxes — wrong on non-rectangular boards
- **Severity:** minor
- **Location:** `crates/application/src/validate/emc.rs:637-641, 1748-1763, 1941-1986`
- **Justification:** the "outline" is the union bbox of Edge.Cuts. `copper_edge_gap` measures to the bbox, so on an L-shaped board a trace hugging the inner notch edge is never flagged (FN), while `ring_coverage` samples bbox-perimeter points that aren't on the board in the notch → spurious coverage warning (FP). `ring_coverage` also tests ground presence against the zone's *bbox* (`windows_meet`), so one large pour whose bbox spans the board makes the check pass unconditionally — near-vacuous. The 1×h edge-clearance default is lenient vs the usual 3H (traces) / 20H (planes); at 4-layer default h=0.2 mm it effectively never fires.
- **Fix:** keep the actual chained Edge.Cuts outline (it exists at parse time) and measure point-to-outline distance; sample the real perimeter; test ring coverage with `contains()` against zone outlines; consider defaulting edge clearance to 3×h.

### E11. RKM-style component values (`4k7`, `4R7`, `1n5`) are unreadable → CatalogValue fails them
- **Severity:** minor
- **Location:** `crates/domain/src/parts/units.rs:29-41, 64+` (`split_unit`), surfaced at `crates/application/src/validate/electrical/mod.rs:131-138`
- **Justification:** only suffix multipliers (`10k`, `100nF`) are recognized, not IEC 60062 RKM infix notation (`4k7`, `0R05`, `1n5`) that KiCad users commonly put in Value. Such boards get a Failed "value cannot be read" line for every passive — a failure, not a skip. (The rest of the unit parser handles the nasty cases — `M`/`m` mega-vs-milli, `µ/μ`, `±0.25pF`, `1/16W` — correctly, with tests.)
- **Fix:** detect `digits (R|k|m|M|n|p|u) digits` and rewrite to `digits.digits` + suffix before parsing (`4k7` → `4.7k`, `0R05` → `0.05`).

### E12. `parse_seconds` rejects `µs` and bare numbers
- **Severity:** nit
- **Location:** `crates/application/src/validate/electrical/mod.rs:772-794`
- **Justification:** unlike `parse_quantity` (which normalizes `µ`→`u`), `parse_seconds` only strips ASCII suffixes; a TimeConstant bound written `"1µs"` errors "unrecognized time" even though resistance/capacitance fields accept `µ`.
- **Fix:** apply the same `µ/μ → u` replacement before suffix matching.

### E13. RoutingAngles flags smooth arcs the same as sharp corners
- **Severity:** minor
- **Location:** `crates/application/src/validate/routing_angles.rs:361-378` (`arc_bend`)
- **Justification:** a single rounded 90° arc (KiCad's rounded-corner routing — the *recommended* way to turn, no discontinuity, no acid trap) gets the same limits as a sharp 90° corner → Warning on every rounded right-angle turn. The straight-corner math (deviation-from-straight, pass ≤45°, warn ≤90°) is correct and tested; the arc case conflates total heading change with a sharp bend.
- **Fix:** exempt arcs whose radius exceeds ~2× track width, or give arcs their own much looser default band.

### E14. ResistorPower on 0 Ω links between distinct rails produces astronomical failures
- **Severity:** nit
- **Location:** `crates/domain/src/electrical/network.rs` (`worst_power`, `low.max(1e-15)`), driven from `electrical/mod.rs:179-238`
- **Justification:** a 0 Ω jumper between two declared rails whose spans are not identical computes P = V²/1e-15 W → guaranteed fail, though the rails are one node through the jumper and the real limit is the resistor's current rating. (The interval math itself — `worst_delta`, corner-exact `divider_span`, `tau_span`, series/parallel spans — was verified correct, including the monotonicity argument making the 16-corner divider enumeration exact.)
- **Fix:** skip (or emit an informational line for) resistors below ~0.1 Ω between rails, suggesting a current-rating check instead.

### E15. Return-path check cannot know which planes a via transitions between
- **Severity:** minor (inherent model limitation — flag so it isn't trusted beyond its accuracy)
- **Location:** `crates/application/src/validate/emc.rs:1094-1146`
- **Justification:** requiring a ground via within `max(1 mm, 2h)` of *every* signal via matches high-speed guidance only for vias whose reference plane changes. The model has no layer-span/reference-plane information, so on a 4-layer board with a solid ground plane under both signal layers, vias that keep their reference still warn. Severity is Warning except clock nets (Failed) — a defensible screen, but noisy.
- **Fix:** use the via layer span (available in the via s-expr `(layers …)`) plus the stackup plane classification already computed in `stackup()` to require a return via only when the two signal layers reference different planes; or downgrade the clock case to Warning when a qualifying ground plane exists adjacent.

**What works well:** the domain math layer is solid — `divider_span` uses correct superposition with provably exact corner enumeration; `worst_power` combines worst-case voltage with low-band resistance correctly; unit parsing handles mega-vs-milli, `µ`, absolute pF tolerances, and `1/16W` fractions with tests. Geometry units are consistently mm (no nm trap). Every EMC threshold is configurable per check; detail output is capped; `harmonic-limits` correctly refuses built-in regulatory numbers, requires a citation, and prints "not a compliance determination"; `cavity_mhz` is the textbook formula. `net_names`, `enumeration`, `attributes` are simple and correct, with careful handling of KiCad auto-names. RoutingAngles' trigonometry checks out, including arc tangent directions.

---

## 3. DFM, fabrication, suppliers

### D1. Generated `.kicad_dru` NPTH rules can never match — `Pad_Type == 'NPTH'`
- **Severity:** major
- **Location:** `crates/kicad/src/board_setup.rs:759-775`
- **Justification:** the rules emit `(condition "A.Type == 'Pad' && A.Pad_Type == 'NPTH'")`. In KiCad's rule expression language the `Pad_Type` values are `'Through-hole'`, `'SMD'`, `'Connector'`, `'NPTH, mechanical'` — there is no `'NPTH'`, so both NPTH rules silently match nothing. The `probe()` canary only verifies the rules file *loads*, not that conditions fire.
- **Fix:** use `A.Pad_Type == 'NPTH, mechanical'` (verify against the targeted KiCad version; stable since KiCad 6). Extend the probe to assert one representative condition-bearing rule fires on a synthetic violation.

### D2. The "slot length ≥ 2× width" DFM rule is a no-op
- **Severity:** major
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:822-832` (`slot_line`)
- **Justification (re-confirmed in source):** the violation is pushed as `Site { distance: length / hole.drill, … }` — a dimensionless ratio — into a band whose `fail_below` is the slot *width* floor in mm (0.5). A violating slot (0.6 mm wide, 1.0 mm long → ratio 1.67) has 1.67 > 0.5 → Passed. The complaint label still lands in `details` of a *passing* subtest, doubly confusing. JLCPCB's page (confirmed 2026-12-02) requires plated slot length ≥ 2× width.
- **Fix:** evaluate the ratio against its own band — collect these sites separately and fail when `length + 1e-6 < 2.0 * drill` (per-site limit; simplest is a dedicated status computation).

### D3. Two large zones are never clearance-checked against each other
- **Severity:** major
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:271-274, 317-319` (`copper_hits`)
- **Justification:** zones with span > 8 mm are pulled out of the grid into `large`. The large-zone pass skips `if index == zone || large.contains(&index)`, so a pair of large same-layer zones (the classic case: GND pour next to a power pour on a 2-layer board) is never compared — different-net pour-to-pour spacing below 0.10 mm goes undetected.
- **Fix:** in the large-zone loop also compare boundary segments of large-zone pairs (same layer, different net) using the existing `zone_grid` segment buckets; skip or symmetrize the contains-inside shortcut for zone pairs.

### D4. `LcscCatalog::fetch` hardcodes the in-stock filter — out-of-stock parts reported as nonexistent
- **Severity:** major
- **Location:** `crates/suppliers/src/lcsc.rs:35-49`; consumer `crates/cli/src/commands/tests_cmd.rs:232-233, 547-560`
- **Justification:** `fetch()` calls `search_raw(id, true, false, 5)`, ignoring `self.in_stock`/`self.basic_only` and forcing `presaleType: "stock"`. Via `LiveStock`, a real part with stock 0 is filtered out of the response and `fetch` bails with `"LCSC has no part {id}"` — the availability test fails with a factually wrong reason ("no part" instead of "stock 0 below N"), misleading the user into thinking the part number is invalid. `pageSize: 5` also risks the exact code not appearing among fuzzy hits.
- **Fix:** pass `in_stock = false` in `fetch()` (stock judgement belongs to the caller; `judge()` already handles `Some(0)`), honor `self.basic_only` or document why not, keep the exact `componentCode` equality filter; consider a larger page size or a code-specific parameter.

### D5. BOM grouping merges rows with different values, then the comma rewrite erases the values
- **Severity:** minor
- **Location:** `crates/kicad/src/fabrication.rs:95-99` (`--group-by Footprint,LCSC Part #`) + `crates/application/src/export/bom.rs:24-37`
- **Justification:** grouping only by Footprint + LCSC merges parts differing in Value when LCSC is equal (notably: both empty). kicad-cli joins values into `"100n, 1u"`, and `rewrite_comments` detects the comma and replaces the whole Comment with the footprint name — the row ends up with no value information. Not orderable anyway (no LCSC #), but the exported BOM is factually wrong.
- **Fix:** add `Value` to `--group-by` (`Footprint,Value,LCSC Part #`); then `rewrite_comments` only triggers for genuinely comma-containing single values.

### D6. Fab drill export does not pin Excellon units
- **Severity:** minor
- **Location:** `crates/kicad/src/fabrication.rs:139-149` (`export_drill_split`)
- **Justification:** the gerber-package drill export passes only `--excellon-separate-th`; kicad-cli's `--excellon-units` default is `in` (worth re-verifying for the pinned kicad-cli version), while the sibling `export_excellon` explicitly passes `mm`. JLCPCB's CAM reads the header so inch files usually import, but the inconsistency is a foot-gun; zeros format is also left to default here while pinned in `export_excellon`.
- **Fix:** pass `--excellon-units mm` (and the validated zeros format) in `export_drill_split` too.

### D7. `pad_to_mask_clearance` (mask expansion) raised to the mask-to-copper clearance value
- **Severity:** minor
- **Location:** `crates/kicad/src/board_setup.rs:668-676` (`edit_board`)
- **Justification:** `limits.mask_to_copper_mm` (0.09, JLC's mask-to-trace clearance) is used both for `solder_mask_to_copper_clearance` in `.kicad_pro` (correct) *and* as a floor for `pad_to_mask_clearance` in the board file. The latter is the global mask *expansion* — a different quantity; enlarging every opening by +0.09 mm makes mask-to-trace and mask-dam violations *more* likely on fine-pitch parts, working against the DFM goal.
- **Fix:** leave `pad_to_mask_clearance` alone, or key it off a dedicated `mask_expansion_mm` profile field (~0.05 mm for JLC), separate from `to_copper_mm`.

### D8. `innerCopperOz` spec field is accepted but ignored
- **Severity:** minor
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:100-101` (`let _inner_oz = …`)
- **Justification:** the schema advertises `innerCopperOz`, but `fab::limits` never receives it — inner-layer track bands are chosen from outer copper weight only. A 2 oz-inner board gets the 1 oz 0.09 mm floor on inner layers (JLC multilayer 2 oz is 0.15 mm).
- **Fix:** thread `inner_oz` into `fab::limits` and select inner-layer floors separately, or drop the field from the schema until implemented.

### D9. `annular()` over-reports the ring for circle pads offset from the hole
- **Severity:** minor
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:1354-1358`
- **Justification:** for `Outline::Circle`, `reach = distance(center, hole.center).max(radius)` — for a pad offset by `d` the nearest copper boundary is `radius − d`, not `radius`; if the hole is outside the pad the expression returns `d`, which is meaningless. The path branch (`boundary_gap`) is correct. Bites exactly on asymmetric/offset pads, where the annular check matters most.
- **Fix:** for circles compute `radius − d` when `d < radius`, and treat `d ≥ radius` as ring 0 / breakout.

### D10. Capability-modeling gaps against the current JLCPCB page
- **Severity:** minor
- **Location:** `crates/domain/src/fab.rs:512` (copper_to_edge 0.20), :530 (plated_slot 0.50), :490-495 (via limits); `jlcpcb_dfm.rs` generally
- **Justification (verified against the live page 2026-12-02):** (a) copper-to-edge is 0.2 mm for routed edges but **0.4 mm for V-cut edges** — the profile has a single 0.2 value, so v-scored panels are under-checked; (b) multilayer plated slot minimum is 0.35 mm — the profile uses 0.5 everywhere (over-strict, fails fabricable boards); (c) 1-layer boards share the 2-layer row (JLC lists 0.3 mm min drill, NPTH-only vias — edge case); (d) castellated/half-hole rules (≥0.5 mm hole, ≥1 mm from edge, min board 10×10 mm) are absent entirely.
- **Fix:** add an edge-type-aware copper-to-edge warning (or document the limitation), add multilayer rows for plated slots, consider a castellation check keyed off pads intersecting Edge.Cuts.

### D11. SVG path parsing treats relative commands as absolute (EasyEDA converter)
- **Severity:** minor
- **Location:** `crates/domain/src/easyeda/arc.rs:34-39`, `crates/domain/src/easyeda/convert.rs:722` (`to_ascii_uppercase()`)
- **Justification:** a lowercase `m`, `l`, `a` in an EasyEDA path is a *relative* command; both parsers fold it into the absolute form, producing wrong coordinates. EasyEDA classic normally emits absolute commands, so latent — but it corrupts geometry silently rather than failing.
- **Fix:** implement relative semantics (track cursor), or bail with "unsupported relative path command" when a lowercase command is seen.

### D12. LCSC search: single page, first-tier price, no currency, no rate limiting
- **Severity:** minor
- **Location:** `crates/suppliers/src/lcsc.rs:104-144, 214-217`
- **Justification:** `currentPage` is always 1 (max 50 rows); `search()` then client-side filters by package, which can empty results even though later pages match. `price` takes `componentPrices[0].productPrice` — the lowest-quantity tier — with no currency read (USD today; an assumption worth a comment). No backoff/rate limiting; `fetch()` loops serially per part on every availability run.
- **Fix:** paginate when a package filter is active (or push package into `componentSpecificationList`, which `request_body` already supports); record the price tier quantity or pick qty-1 explicitly; add a small inter-request delay / retry-on-429.

### D13. Dead expression in CPL export wiring
- **Severity:** nit
- **Location:** `crates/cli/src/commands/export.rs:145` — `bom_text.as_deref().or(args.bom.as_ref().and_then(|_| None))`
- **Justification:** the `.or(…)` arm is always `None`; reads as if a fallback load of `args.bom` was intended but does nothing.
- **Fix:** reduce to `bom_text.as_deref()`.

### D14. Security review of downloaded content — no exploitable issues; one cheap hardening
- **Severity:** nit
- **Location:** `crates/suppliers/src/lcsc.rs:384-444` (`sanitize_token`)
- **Justification:** traced in full: EasyEDA footprint names are whitelisted to `[A-Za-z0-9_.+-]` (no traversal); LCSC extras names come from the URL's last path segment — `..` survives `sanitize_token` in theory (dots allowed) but is a bare filename under `extra/`, so `fs::write` fails with EISDIR rather than escaping; datasheet image links are confined to `images/` with `..`/`/` rejection; downloaded bytes are magic-checked (PDF/JPEG/ZIP/SVG/STEP/OBJ) and nothing downloaded is executed; the corrections CSV is validated before caching; blocking `ureq` I/O is wrapped in `spawn_blocking` in the MCP server.
- **Fix:** explicitly reject `"."`/`".."` in `sanitize_token` as cheap hardening.

**What works well:** the DFM tables in `fab.rs` track the current JLCPCB capabilities page with unusual fidelity (track/space per layer count and copper weight including heavy-copper rows, via 0.15/0.25 with warn bands, annular, hole-to-hole, hole-to-copper, mask dams by color and weight, silk limits — all match the page fetched during review). The CPL pipeline is a careful port of kicad-jlcpcb-tools: bottom-angle mirroring and correction order are property-tested against the reference formula, Python-regex quirks are handled, equivalent-angle text preserved. The EasyEDA converter's field indices and 10 mil → 0.254 mm handling check out, with Y-flip and rotation negation consistent and unit-tested. `board_setup`'s raise-only edits with backup + kicad-cli probe + rollback is genuinely robust defensive design.

---

## 4. Architecture, clean code, DRY

### A1. Validator-layer geometry math duplicates `domain::geometry`
- **Severity:** major
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:1531` (`segment_gap`) duplicates `crates/domain/src/geometry/separation.rs:309` (`segment_segment`); point distance exists three times (`domain/geometry/mod.rs:1660`, `jlcpcb_dfm.rs:1558`, `emc.rs:2152`); `jlcpcb_dfm.rs` also carries generic helpers (`cells`, `interior`, `span`, `board_box`) that are geometry, not DFM.
- **Justification:** the domain crate owns a carefully tested separation module, yet the two heaviest validators re-derive cruder versions. Divergence is a correctness risk (degenerate-segment handling already differs between the copies), and DFM/EMC results feed fab decisions.
- **Fix:** promote `segment_segment`/`distance` (and a windowed-cell-scan helper) to `pub` in `domain::geometry`, delete the application-layer copies, and add a CI grep forbidding `fn dist`/`fn distance_points` outside domain.

### A2. Shared report-building helpers copy-pasted across validators
- **Severity:** major
- **Location:** `worse(TestStatus, TestStatus)` in `emc.rs:1583`, `jlcpcb_dfm.rs:1471`, `routing_angles.rs:214`; `pass(name)` in `emc.rs:1563` and `jlcpcb_dfm.rs:1447`; detail-capping (`DETAIL_CAP`, `emc.rs:1549-1551`) vs site-capping in `jlcpcb_dfm.rs:1420`.
- **Justification:** three identical severity-merge functions encode the `TestStatus` ordering invariant in three places; the "report N worst, truncate with `… and N more`" pattern is re-implemented per validator with slightly different shapes. Every new validator (14 registered in `validator.rs:71`) copies this again.
- **Fix:** give `TestStatus` an `Ord` impl (or `max_severity`) in `validator.rs`, add a small `LineBuilder` (name, status accumulation, capped detail list, pass/fail constructors), and port emc/dfm/routing_angles to it.

### A3. God file: `emc.rs` (2713 lines) with a 90-line dispatch duplicating its own registry
- **Severity:** major
- **Location:** `crates/application/src/validate/emc.rs` — `CHECKS` table at :27 lists 15 check names; `run_check` at :206-292 repeats all 15 in identical match arms.
- **Justification:** ~2340 non-test lines containing 15 independent checks, each with `*Settings` + `Default` + a check function, plus a private board `Model` (:588-723). The check name exists in two parallel lists; adding a check touches both and the compiler can't catch a missed arm (falls to `bail!("unknown EMC check")` at runtime).
- **Fix:** turn `emc.rs` into `emc/mod.rs` (Model, registry, `run_check`) plus one file per check, each exporting `Settings`, `schema()`, `run(model, &Settings) -> Line`. Extend `CheckDef` with `run: fn(&Model, &Value) -> Result<Line>` (same pattern as the CLI `Tool` registry in `cli/src/commands/mod.rs:23`) so the match disappears; a generic `parse_and<T: DeserializeOwned>` handles deserialization+context once.

### A4. Hand-written MCP tool schemas duplicate the arg structs with no drift guard
- **Severity:** major
- **Location:** `crates/cli/src/commands/mod.rs:36-386` (24 hand-built JSON schemas) vs `crates/cli/src/commands/args.rs` (the `Deserialize` structs); defaults restated in prose and in clap attributes.
- **Justification:** every field name, type, default, and description exists at least twice. `deny_unknown_fields` catches schema-only properties at call time, but a struct field *missing* from a schema with `additionalProperties: false` is silently unreachable from MCP. Existing tests check a few hand-picked properties (`mod.rs:586-677`); nothing enforces congruence for all 24 tools. This is the public AI-facing contract of the product.
- **Fix:** derive the schemas (`schemars::JsonSchema` on the arg structs, build the registry from them), or add one table-driven congruence test: for each tool, construct a value with every schema property and assert it deserializes; reflect struct fields via a serialized default and assert each appears in the schema.

### A5. God files: KiCad board parser and board_setup text editor; duplicated S-expr helpers
- **Severity:** major (maintainability)
- **Location:** `crates/kicad/src/geometry/mod.rs` (1519 non-test lines: s-expr board parser, shape building for pads/vias/zones/tracks/graphics, edge chaining, ~20 generic SExpr accessors at :1375-1443); `crates/kicad/src/board_setup.rs` (1565 non-test lines: profile application, a bespoke JSON *text* editor at :1158-1335, bespoke s-expr edits, kicad-cli probe at :153, `Backup` at :1517). Duplicates: `child` at `geometry/mod.rs:1375` vs `board_setup.rs:1497`; `layer_thickness` at `geometry/mod.rs:1219` vs `board_setup.rs:1501`.
- **Justification:** both files mix ≥4 responsibilities each. The hand-rolled JSON/S-expr span editing is a deliberate, well-defended choice (preserve KiCad's formatting, probe + restore-on-failure), but 400+ lines of bespoke tokenizer in the same file as profile policy makes both harder to trust and test. The accessor duplication shows the missing shared layer.
- **Fix:** extract `kicad/src/sexp_util.rs` (`child`, `child_atom`, `child_number`, `xy_child`, `at_pair`, `layer_thickness`, …) used by geometry, board_setup, and net. Split `geometry/mod.rs` into `pads.rs`, `tracks.rs`, `zones.rs`, `edges.rs`, `graphics.rs`. Split `board_setup.rs` into `json_edit.rs` (unit-testable in isolation), `sexp_edit.rs`, `profile.rs`, `probe.rs`.

### A6. `partial_cmp().unwrap()` on computed distances can panic on NaN
- **Severity:** minor
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:454, 691, 1136, 1191, 1421` (`sites.sort_by(|l, r| l.distance.partial_cmp(&r.distance).unwrap())`)
- **Justification:** distances come from geometry parsed out of user `.kicad_pcb` files; a degenerate shape producing NaN would panic the validator instead of reporting an error. Library crates should have no user-data-reachable panics.
- **Fix:** use `f64::total_cmp` in all five sites; consider clippy `unwrap_used` deny for `crates/application` with targeted allows.

### A7. Distant unwrap guards encode invariants across function boundaries
- **Severity:** minor
- **Location:** `crates/application/src/validate/electrical/mod.rs:212, 343-346, 416-419, 475, 531-532` — twelve `part.nominal.unwrap()`/`part.tolerance.unwrap()` guarded only by `ready(part)` (:650); `kicad/src/geometry/mod.rs:439` `drill_outline(expr).expect("drill")` guarded by `drill_size` (:473) parsing the same expression with duplicated logic.
- **Justification:** the guards are currently correct, but the invariant lives far from the unwraps and is restated per call site; editing `ready` or `drill_size` alone reintroduces panics on arbitrary user projects.
- **Fix:** make `ready` return a `ReadyPart { nominal: f64, tolerance: Tolerance, … }` ("parse, don't validate"); have `drill_outline` build from `drill_size`'s result so the two parses can't diverge.

### A8. Inconsistent, stringly-typed output-format and profile selectors
- **Severity:** minor
- **Location:** `crates/cli/src/geometry_cmd.rs:68` (`["json","png"]`, default json), :139 (`["human","json"]`, default human), `crates/cli/src/commands/args.rs:213` (`["text","yaml"]`), `args.rs:267` (`profile: String`)
- **Justification:** three vocabularies for "machine vs human output" across one tool surface, with varying defaults; `String` comparisons (`args.format.as_deref() == Some("yaml")`, `parts.rs:32`) scatter the valid-value list; `BoardSetupArgs.profile` is validated by hand inside `board::setup` though clap has an enum-shaped subcommand.
- **Fix:** one `enum OutputFormat { Human, Json, Yaml, Png }` (clap `ValueEnum` + serde) with per-command allowed subsets; standardize on `human`/`json`; make `profile` a serde enum so MCP gets the same validation as clap.

### A9. Small copy-paste clusters in the CLI crate
- **Severity:** minor
- **Location:** `crates/cli/src/main.rs:266-272` and :284-290 (identical "read stdin if not a terminal" blocks); `crates/cli/src/commands/output.rs:60` vs `crates/kicad/src/board_setup.rs:1553` (near-identical `scratch` temp-dir helpers); `crates/cli/src/commands/mod.rs:388-520` (24 near-identical 3-line wrappers around `invoke`); `geometry_cmd.rs` lives beside `commands/` while every other command lives inside it.
- **Justification:** individually trivial, but these are exactly where a new command gets wired, so the pattern propagates.
- **Fix:** `fn piped_stdin() -> Result<Option<String>>` in main.rs; share `scratch`; replace the 24 wrappers with a generic constructor or macro; move `geometry_cmd.rs` under `commands/`.

### A10. `domain` is "pure utilities" more than "domain model"; config and supplier-format logic live there
- **Severity:** minor
- **Location:** `crates/domain/src/config.rs` (pcbcraft.yaml parsing/rewriting — application configuration incl. test-group management); `crates/domain/src/easyeda/convert.rs` (966 lines of EasyEDA→KiCad conversion); `crates/domain/src/cpl/db.rs` (port of kicad-jlcpcb-tools corrections CSV, with a remote `CORRECTIONS_URL` constant).
- **Justification:** the crate's real rule is "pure functions, no I/O", which it honors; but pcbcraft.yaml structure is an application concern, EasyEDA/JLCPCB formats are adapter knowledge, and a remote URL constant in domain is a smell. Blurs where new code should go.
- **Fix:** no urgent move; if touched, relocate `config.rs` to `application` (verify no domain consumers), treat `easyeda`/`cpl::db` as pure format libraries under a `formats` module or separate crate. Document the layering rule in README/CLAUDE.md.

### A11. Mixed-language code documentation and panic messages
- **Severity:** nit
- **Location:** `crates/domain/src/cpl/{db.rs, placement.rs, mod.rs, local.rs, table.rs, correct.rs}` — module docs/comments in Polish (e.g. `db.rs:1-15`), `expect("sprawdzone")` at `table.rs:232-238`; the rest of the workspace is English.
- **Justification:** inconsistent language raises the contributor bar; the Polish `expect` text can surface in a panic message.
- **Fix:** translate the `cpl` module docs and expect messages to English (the GPLv3 release and user guide are English).

### A12. Testing strategy: strong unit base, thin integration layer, drift-prone seams untested
- **Severity:** minor
- **Location:** workspace-wide — 303 passing tests, all in `#[cfg(test)]`; one integration test file (`crates/cli/tests/mcp.rs`, 1 test); one board fixture (`crates/kicad/src/geometry/binary_sample.kicad_pcb`); `render` has 2 tests for 375+ lines; `cli/src/junit.rs` (390 lines, CI-facing) untested end-to-end.
- **Justification:** the unit suite is excellent (fast, behavioral names, in-memory port fakes). Missing exactly the seams found elsewhere in this review: (a) no test pins MCP schemas to arg structs (A4); (b) the geometry pipeline (kicad parse → domain separation → DFM/EMC lines) is never exercised end-to-end on a realistic board, so cross-module regressions have no tripwire; (c) `board_setup`'s span editor is tested only through high-level apply paths. Per-area gap lists appear at the end of sections 1–3.
- **Fix:** add 2-3 small real `.kicad_pcb` fixtures and snapshot `geometry dump` JSON and `tests single-run JLCPCBDFM` output; add the schema-congruence test (A4); unit-test `json_edit`/`sexp_edit` directly once extracted (A5).

### A13. Clippy hygiene
- **Severity:** nit
- **Location:** ~30 warnings workspace-wide: 2× "too many arguments (8/7)", 1× (10/7) (the `printer.summary(...)`-style signatures), elidable lifetimes, one "if with identical blocks" (worth manual inspection — occasionally a real bug), derivable impl.
- **Justification:** low count for 37k lines; the too-many-arguments ones correlate with the report plumbing that A2's `LineBuilder` would fix.
- **Fix:** `cargo clippy --fix` for the mechanical ones; inspect the identical-if warning manually; bundle parameter-heavy signatures into structs; consider `-D warnings` in CI.

**Overall architecture assessment:** the hexagonal intent is not just declared — it is enforced. `domain` depends only on parsing/serde libraries and does zero I/O; `application` depends only on `domain` and defines 13 real port traits consumed as `&dyn Trait` and implemented in `kicad`/`suppliers` — true dependency inversion, adapters depending *upward*. `cli` is the composition root. The CLI/MCP unification (one function per command returning `CommandOutput`, shared clap+serde arg structs, a single tool registry verified by a real stdio MCP test) is elegant. Error context quality is high (`kicad/src/command.rs` includes failing command line + stderr); non-test unwraps are rare (domain 16, application 22, kicad 5, suppliers/render 0) and almost all guarded.

---

## 5. Performance

### P1. MCP server rebuilds the whole `BoardGeometry` from disk on every tool call
- **Severity:** major (fixed per-query latency in the product's primary loop)
- **Location:** `crates/cli/src/commands/mcp.rs` (stateless `struct Server;`), `crates/cli/src/geometry_cmd.rs:339-353` (`load_named`), `crates/kicad/src/geometry/cache.rs:14-32`
- **Justification:** the MCP server is persistent, but every `geometry_*` call reads the `.kicad_pro`, re-parses clearance rules, reads the **entire** `.kicad_pcb` to SHA-256 it (`file_hash`, cache.rs:118-124), then decodes the full binary cache — `Reader::shape()` allocates ~6 `String` clones per shape (binary.rs:332-394). For n ≈ 30–50k shapes that is 10⁵–10⁶ heap allocations plus hashing a multi-MB file per query — a fixed ~100–300 ms tax on every `is_occupied`/`dump`/`get_distance_between` even when nothing changed. An AI session issuing hundreds of queries pays it hundreds of times.
- **Fix:** hold an in-process memo in the MCP server (`Mutex<HashMap<PathBuf, (hash, Arc<BoardGeometry>)>>`): recompute (or short-circuit via `(mtime, size)`) the hash and reuse the parsed `Arc<BoardGeometry>` when it matches. Steady-state MCP cost becomes purely the query math. **This plus P2 is the single highest-impact change in this review (~50 lines).**

### P2. Validators bypass both caches and re-parse the board once per validator type
- **Severity:** major (multi-second overhead per `tests run`)
- **Location:** `crates/kicad/src/fabrication.rs:60-75` (`impl BoardSource for KiCad`); callers `jlcpcb_dfm.rs:89`, `emc.rs:198`, `routing_angles.rs:107`
- **Justification:** `BoardSource::load` does `fs::read_to_string` + `parse_board` directly — never touching the binary geometry cache the geometry commands use. The scheduler (`scheduler.rs:146-196`, single-threaded by design) calls `validator.run` per test file, so a suite with DFM + EMC + RoutingAngles parses the same multi-MB s-expression file **three times** (RoutingAngles via a separate `parse_tracks` full parse).
- **Fix:** memoize inside `KiCad` (`RefCell<HashMap<PathBuf, Arc<BoardGeometry>>>` keyed on resolved path + mtime) or route `BoardSource::load` through `geometry::load_cached`; share one parsed model across all validators in a run (`TestContext` is the natural carrier).

### P3. No cached bounding boxes: every window/box test re-walks outline segments
- **Severity:** major (multiplies into every query and validator below)
- **Location:** `crates/domain/src/geometry/mod.rs:867-911` (`outline_bounds`), used by `shape_meets_window` (:339-342), `selected` (`application/geometry/dump.rs:133-141`), `neighbours` (`distance.rs:440`), inside DFM inner loops (`jlcpcb_dfm.rs:635-641, 985-988`)
- **Justification:** `Bounds` is recomputed from scratch per call — O(segments), with arc-extreme math per arc. A zone fill with 10–20k segments has its bbox recomputed on *every* window test, making a single `is_occupied` O(total segments on the board) rather than O(shapes); in `hole_copper_lines` the recomputation sits inside an O(holes × shapes) loop.
- **Fix:** compute each shape's occupied/clearance `Window` once in `parse_board`/`apply_clearance`, store it on `Shape` (and in the binary cache), and have `shape_meets_window`/`window_gap` read stored boxes — broad-phase becomes O(1). A grid/R-tree over those boxes in `BoardGeometry` is the natural follow-up; cached boxes are the prerequisite and the bigger win.

### P4. `filled_separation` evaluates the O(m·k) path–path distance up to three times per call
- **Severity:** major (3× constant factor on the most-called geometry primitive)
- **Location:** `crates/domain/src/geometry/separation.rs:16-24, 173-186`
- **Justification:** for two `Path` outlines, `filled_separation` calls `contains_other(a,b)` → `boundary_gap(a,b)`, then `contains_other(b,a)` → `boundary_gap(b,a)`, then `boundary_gap(a,b)` again. `boundary_gap(Path, Path)` is an exhaustive all-pairs curve loop (:266-281). This primitive is the inner loop of `neighbours()`, `copper_hits::consider`, `hole_copper_lines`, `silk_pad_line`, `hole_spacing_line`, `body_spacing_line`.
- **Fix:** compute `boundary_gap(a,b)` once (it is symmetric), then decide containment with the two point-in-outline tests plus that single gap value — same results, one-third of the work.

### P5. `hole_copper_lines`: 5 rules × holes × all shapes, with per-pair bbox recomputation
- **Severity:** major
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:566-679`
- **Justification:** for each of 5 rules, for every hole (`holes(board)` re-filters all shapes each time), the inner loop visits **every** board shape: `outline_window(&shape.occupied)` (O(segments), see P3) then `filled_separation` for survivors. With h≈2,000 holes and n≈20,000 shapes: 5 × 2,000 × 20,000 = 2×10⁸ iterations before any exact math; each big zone's window recomputed 10,000× per rule.
- **Fix:** reuse the 1 mm grid already built in `copper_hits` (index copper shapes once, query the hole's cell neighbourhood within `SEARCH`), hoist `outline_window(hole)` out of the inner loop, and compute all 5 rules in one pass over (hole, nearby-shape) pairs.

### P6. `annular()` scans the whole board per hole
- **Severity:** major
- **Location:** `crates/application/src/validate/jlcpcb_dfm.rs:1348-1374`, called per hole from `annular_line` (:458) and `npth_annular_line` (:766)
- **Justification:** each call iterates `board.shapes` doing `owns_hole` string comparisons — O(h × n) string compares, ~4×10⁷ for h=2k, n=20k, run twice.
- **Fix:** build a `HashMap<(reference, pad), Vec<&Shape>>` of copper pad shapes once per report; look the hole's owner up in O(1).

### P7. EMC `crosstalk`: O(t²) track-pair loop allocating a `String` key per pair — and a correctness side effect
- **Severity:** major on track-heavy boards
- **Location:** `crates/application/src/validate/emc.rs:1148-1195`
- **Justification:** nested loop over all outer-layer track segments; for every distinct-net same-layer pair it allocates `format!("{}|{}|{}", …)` and inserts into a `BTreeSet<String>` *before* any geometry test. t=10k outer segments → 5×10⁷ pair visits with string allocation + ordered-set insertion ≈ tens of seconds. **Correctness side effect:** because `seen.insert` happens before `coupled()`, only the *first* segment pair of each net pair is ever measured — later, closer segment pairs are skipped.
- **Fix:** bucket tracks by layer and a coarse grid; compare only neighbouring cells; key `seen` on interned indices (`(u32, u32, u16)`); run `coupled` before the dedup so the worst pair is found.

### P8. `routing_angles::bends`: O(T²) endpoint matching
- **Severity:** major on large boards
- **Location:** `crates/application/src/validate/routing_angles.rs:271-311`
- **Justification:** all pairs of track-piece endpoints are compared with `same_point`. 10k segments → 20k tips → 2×10⁸ iterations; 30k segments ≈ 2×10⁹ — seconds to tens of seconds for what is a join-on-coordinate.
- **Fix:** group tips in a `HashMap<(i64,i64), Vec<usize>>` keyed on nanometre-rounded coordinates (`nanometres()` already exists in distance.rs); compare only tips sharing a bucket (plus 8 neighbours if tolerance exceeds the quantum). O(T) expected.

### P9. EMC `ground_pour_gap`: grid sampling with full point-in-polygon per sample
- **Severity:** minor-to-major depending on zone complexity
- **Location:** `crates/application/src/validate/emc.rs:1765-1801`
- **Justification:** samples a 2 mm grid over each ground pour's bbox; each sample calls `contains()`, which runs `distance_to_path` (full O(segments) pass, domain mod.rs:1075-1077) and then the ray cast (second full pass). 100×100 mm board → 2,500 samples × 2 passes × 10–20k zone segments ≈ 10⁸ segment ops per pour; then a linear via scan per inside sample.
- **Fix:** bucket zone segments by grid row and answer each row of samples with one scanline-parity sweep (or at least drop the `distance_to_path` pre-check for sampling); put ground vias in a grid for the nearest-via lookup.

### P10. Supplier HTTP: one request per part, new TLS connection per request
- **Severity:** major for `PartAvailability` runs with real BOMs
- **Location:** `crates/suppliers/src/http.rs:13-16, 37-38` (fresh `ureq::AgentBuilder::new().build()` per call), `crates/suppliers/src/lcsc.rs:35-49`, `crates/cli/src/commands/tests_cmd.rs:547-561`, `pcbway.rs:13`
- **Justification:** every stock lookup is a separate full search POST, and because the `ureq::Agent` (owner of the connection pool) is rebuilt per call, every request pays DNS + TCP + TLS handshake. The scheduler runs lookups sequentially. 50 parts ≈ 50 sequential handshakes + searches — easily 30–60 s wall time.
- **Fix:** one `ureq::Agent` per process (`OnceLock`) so keep-alive reuses connections; dedupe part ids before lookup; optionally a small thread pool for a few concurrent lookups.

### P11. Smaller allocation/loop nits
- **Severity:** nit each
- `jlcpcb_dfm.rs:281,318`: `large.contains(&index)` is a `Vec` linear scan inside hot loops — use a `HashSet`/bool vec. `seen: HashMap<(usize,usize),()>` at :279 is redundant (`near` is sorted+deduped and `other > index` guarantees uniqueness).
- `jlcpcb_dfm.rs:985-988` (`silk_pad_line`): `outline_window(&silk.occupied)` recomputed inside the pad loop — hoist; precompute pad windows once.
- `jlcpcb_dfm.rs:849-876` (`hole_spacing_line`): O(h²) `filled_separation` with no bbox pre-filter; a `window_gap` guard or grid drops ~4.5M calls (h=3k) to near-linear.
- `emc.rs:664-673` (`Model::new`): via dedup via `vias.iter().any(...)` — O(v²); use a `HashSet` of nm-rounded centres.
- `kicad/src/net/cache.rs:164-167`: the `connections` statement is re-`prepare`d inside the per-net loop — prepare once (or `prepare_cached`).
- `render/geometry_png.rs:71-80`: `paint_dot` builds and fills a tiny-skia path per vertex of every shape — batch dots into one path or skip above a vertex-count threshold.
- `cache.rs:118-124`: freshness always reads + hashes the full board file; an `(mtime, size)` fast path would skip hashing in the common unchanged case (keep the hash as authority when mtime differs).

**What works well:** the disk-level geometry cache is well designed (SHA-256 of board + clearance rules + `CACHE_VERSION`, atomic tmp writes, corrupt caches rebuild silently; binary format interns strings and bounds allocations against corrupt counts). The net graph cache (SQLite keyed on source hashes + parser version) skips `kicad-cli` when fresh. Window pre-filtering exists in the hottest query path (`neighbours()` box test before exact separation; `dump_json` Sutherland–Hodgman clipping above 32 segments). `copper_hits` already builds a 1 mm spatial hash grid with special handling for large zones — the model the other checks should copy. `occupied.rs:direction_json` has a correct early-out. The renderer is a straightforward vector fill with a 4096 px cap.

---

## Prioritized action plan

1. **Fix the confirmed wrong-result bugs** (small, high value): G1 (rotated `fp_rect`), G2 (`arc_arc` gap), D1 (NPTH rule string), D2 (slot-ratio band), D3 (large-zone pairs), D4 (LCSC in-stock filter), E2 (via net filter), E5 (`f64::MAX` fold), P7's dedup-before-measure side effect. Each is a localized change with an obvious test.
2. **Shared board model** (P1 + P2): one `Arc<BoardGeometry>` keyed on (path, content-hash) used by both the MCP dispatch and `BoardSource`. ~50 lines; removes the largest fixed cost in the product's main loop. Then P3 (cached per-shape bounding boxes) as the second perf step.
3. **Net-name heuristics overhaul** (E3, E8, E9) + table tests for `is_power`/`is_ground`/`net_has_token` — the cheapest way to cut EMC false positives/negatives across several checks at once. Alongside: E4 (2-layer crosstalk default) and E1 (cross-layer island union).
4. **Decompose `emc.rs` into `emc/` with registry-driven dispatch** (A3), extracting the shared validator toolkit (A2) and moving duplicated geometry math into `domain::geometry` (A1) as part of the same pass.
5. **Eliminate MCP schema drift** (A4) — schemars-derive or the congruence test; this is the public AI-facing contract.
6. **Fixture-board integration tests** (A12) + panic-proofing (A6/A7, `total_cmp`, typed guards) — the tripwire protecting everything above. Then the remaining minors (G3-G12, D5-D12, E6-E15, A8-A11, P4-P6, P8-P11) opportunistically, each with the test named in its section.

---

## Status: fixes applied (2026-12-02)

All findings above were applied in the working tree (not committed). `cargo test --workspace`: 462 passed, 0 failed, 3 ignored (two of the ignored run the installed kicad-cli and pass with `cargo test -p pcbcraft-kicad installed_kicad -- --ignored`). `cargo clippy --workspace --all-targets`: 0 warnings.

Where the fix differs from the proposal, or found more:

- **G2** — the exact gap for the facing-arcs example is 4·cos(0.15) − 3 ≈ 0.955 mm (the arcs bend towards each other), not 1.0. Also fixed: `segment_arc` never detected a segment crossing an arc.
- **G8** — `point_segment` had the same non-midpoint `at` and was fixed too.
- **G13** — also fixed: `fp_text` sized its box from the keyword (`reference`) instead of the text.
- **A1** — the DFM `segment_gap` parallel bug never surfaced in practice (a neighbouring edge of a closed outline always gave the right value); the shared `segment_distance` is exact anyway.
- **D1** — verified against KiCad 10.0.8: valid `Pad_Type` values are `Through-hole`, `SMD`, `Edge connector`, `NPTH, mechanical`. The probe now also checks that an NPTH-conditioned canary rule fires.
- **D6** — kicad-cli 10 already defaults to mm/decimal; the flags pin it. Also fixed: split drills now follow the gerbers' aux-origin plot setting (`--drill-origin plot`).
- **D10a** — KiCad does not mark V-cut edges, so `vCut: true` is a spec option (copper-to-edge 0.4 mm).
- **D12** — the price tier is the lowest `startNumber`, and its quantity is now stored as `PartRecord.price_quantity` (a `price_quantity` column added to the components database, migrated in place) and shown as `priceQuantity` by `components show`.
- **E3/E9** — net-name heuristics now match whole tokens; see the EMC user guide for the exact rules.
- **E6** — `frequencyMHz` no longer replaces `maxLengthMm`; the limit is the smallest of the three.
- **E13** — without `arcMinRadius`, an arc needs 2× its own track width (`TrackPiece.width` was added).
- **E15** — no upstream change was needed: the via layer span is rebuilt from the per-layer via shapes.
- **New, found while fixing:** the EMC settings expected `frequencyMhz`, while the schema and docs say `frequencyMHz`, so the documented example failed to load. Both spellings are now accepted.
- **P1/P2/P3/P11** — an in-process memo (`crates/kicad/src/memo.rs`) shares one `Arc<BoardGeometry>` per board between MCP calls and validators. `BoardSource` returns `Arc`s. The disk cache skips hashing when size, modification time and rules match. `BoardGeometry::shape_window` caches per-shape boxes. Also fixed: `routing_angles::symbol()` was roughly cubic; it now uses a spatial index.
- **A10** — `config.rs` moved to `crates/application`; the layering rule is in `CLAUDE.md`.
- **A12** — `crates/cli/tests/fixture_board.rs` runs the geometry commands, JLCPCB DFM and repeated MCP calls on `tests/fixtures/two-resistors`.
- **Geometry cache** — `CACHE_VERSION` is now 5, so caches built by the old parser are rebuilt.
