# General review — pcbcraft

- **Date:** 2026-12-21
- **Scope:** whole workspace (~50k lines Rust, working tree of branch `review-2026-12-02-fixes` including the uncommitted scripting, overlay and `Outcome` work), reviewed for maintainability, architecture, clean code, performance, and usability for people and AI agents.
- **Method:** four code-reading passes (domain + application core, validators, adapters, CLI/MCP/scripts), plus a hands-on session in which the MCP tools were used the way an agent would use them, on copies of two real boards: test board A (6 layers, 82 nets, parts on both faces) and test board B (larger, partly routed, no schematic). `kicad-cli` 10.0.8.
- **Baseline:** `cargo clippy --workspace --all-targets`: 0 warnings. `cargo test --workspace --lib --bins`: 525 passed, 0 failed, 5 ignored. No project file was changed by the review.
- **Evidence labels:** *measured* means the behaviour was reproduced with the binary. *read* means it follows from the code at the quoted lines and was not run. *not verified* is said where it applies.
- **Coverage gaps** are listed at the end. They are real: about a third of the validators and adapters was only skimmed.

## Summary

The structure is in good shape and does not need rework. The layering holds, the command registry serves three front ends through one path, clippy is clean, and the fixes of the 2026-12-02 review are in place. Nothing below asks for a redesign.

What is worth changing falls into three groups:

1. **Eight wrong results**, five of them reproduced on a real board. The worst: `ERCValidator` passes any schematic, and `net dump` loses pins on 52 of 82 nets.
2. **The MCP replies are sized for a file, not for a model's context.** A yes/no question (`geometry_is_occupied` with default arguments) returned 9 MB. This is the single biggest obstacle for an agent, and most of the fix is defaults.
3. **Shared scratch files in the long-lived server**, which contradict what `ARCHITECTURE.md` promises.

Severity: **critical** = a wrong answer that looks right; **major** = wrong or unusable in a common case, or a recurring cost; **minor** = edge case or local debt.

---

## 1. Wrong results

### W1. `ERCValidator` passes every schematic
- **Severity:** critical. *Measured.*
- **Location:** `crates/kicad/src/erc.rs:5-9`
- **What happens:** `parse_report` reads a top-level `violations` array and returns an empty list when there is none. A KiCad ERC report has no such key; its violations are under `sheets[].violations`. On test board A, `kicad-cli sch erc` reports 77 violations (12 errors); `tests_single_run ERCValidator` prints `✓ ERCValidator … OK (1 tests, 1 assertions)`. The only unit test feeds a hand-written top-level `violations`, so it passes.
- **Fix:** for `erc`, iterate `sheets[]` and carry the sheet `path` into each violation. Return an error when neither `violations` nor `sheets` is present, so a format change fails loudly. Replace the test input with a trimmed real report from KiCad 10.

### W2. `DRCValidator` ignores unrouted nets, and fails on a board without a schematic
- **Severity:** critical. *Read; second half measured.*
- **Location:** `crates/kicad/src/erc.rs:7`, `crates/application/src/validate/drc.rs:24`, `crates/kicad/src/fabrication.rs:294-314`
- **What happens:** a DRC report has `violations`, `unconnected_items`, and `schematic_parity`. Only the first is read, so unrouted connections never reach the test: KiCad's report for test board B has 84 `unconnected_items`, and a board whose only problem is that array passes. Separately, ERC and DRC both call `fab.design(path)`, a full `kicad-cli sch export netlist` run whose result nothing reads; on a board-only project DRC fails with "kicad-cli sch export netlist … failed" before it runs.
- **Fix:** parse all three arrays with the same item parser; pass `--schematic-parity` to `pcb drc` so the third one is filled. Drop the `design()` call from both validators (one kicad-cli run less per test, and DRC works without a schematic).

### W3. `net dump` loses pins: 52 of 82 nets differ from KiCad's netlist
- **Severity:** critical. *Measured against `kicad-cli sch export netlist`.*
- **Location:** `crates/application/src/net/dump.rs:12-26` and `:90`; `crates/domain/src/net/direct.rs:9` and `:21-28`
- **Two causes:**
  1. `pins_of` rebuilds the pin list from `net.connections` after `use_direct_links` has replaced them with copper joins. A pin with no join disappears from `pins`: every single-pin net is empty, a net tied only through a pour reports `"pins": []`, and the unrouted pin an agent is looking for is the one that is missing.
  2. A pad counts as reached only when a track end or via lies within `PAD_SNAP_MM = 0.05` of the pad **centre**. `/ADC_EMF_A` reaches `U4.42` through a via inside the pad, 0.32 mm from its centre, and the dump prints only `R17.2 ---- R16.1`. Via-in-pad and tracks that stop at the pad edge are normal on fine-pitch parts.
- **Fix:** keep the schematic pins on `CopperNet` (`pins: Vec<Pin>`, filled where the star is built) and print those. For attachment, test the node against the pad's copper outline on that layer (`Outline::contains`, with the pad shapes `TrackLayout` can carry) instead of the distance to its centre. Add an `unrouted` list to the JSON: pins of the net that no join reaches. Convert only the requested net; `use_direct_links` currently walks all of them for one name.
- **Test:** the existing test joins all pins at pad centres, so it cannot see either cause. Add a net with one unjoined pin and one via-in-pad.

### W4. `is-occupied` reports a point outside the board as free
- **Severity:** major. *Measured.*
- **Location:** `crates/application/src/geometry/dump.rs:149-158` (`selected`)
- **What happens:** shapes are selected by bounding-box overlap with the query square. The board outline blocks everything outside it, but its box is the board, so a square that lies wholly outside selects nothing. On a board spanning x 13.1–33.2, y 13.0–21.8: `(100, 100)`, `(5, 17)` and `(12, 12)` with `--size 1` all return `occupied: false` with four `limitedByWindow` directions. KiCad boards sit mid-page, so a board-relative coordinate, the likeliest agent mistake, is answered with "free".
- **Fix:** keep inward shapes whatever the window: `window.is_none_or(|w| shape.inward || board.shape_meets(*index, w))`. `clipped` already keeps them whole. Add a fixture test far outside the outline; the current one sits within reach of it.

### W5. JLCPCBDFM `body-spacing` compares parts on opposite faces
- **Severity:** major. *Measured.*
- **Location:** `crates/application/src/validate/jlcpcb_dfm/bodies.rs:51-83` and `:91-131`
- **What happens:** `bodies()` groups `*.Fab` and courtyard shapes by reference and drops the layer; every pair is then measured. On test board A the check fails with 106 findings; the 25 printed are all `X overlaps Y`, among them `D6 overlaps C6`, `Q1 overlaps C6`, and `D8 overlaps R10`, where `get-distance-between` shows the first part on the back and the second on the front.
- **Fix:** store the face on `Body` (from the layer prefix of the shapes chosen) and skip pairs on different faces.

### W6. One bezier anywhere on the board fails every geometry command
- **Severity:** major. *Measured.*
- **Location:** `crates/kicad/src/geometry/graphics.rs:133-135`
- **What happens:** `"fp_curve" | "gr_curve" => bail!("unsupported curve primitive on {layer}")` runs before any layer filter. A single `gr_curve` added on `F.SilkS` to the fixture board makes `geometry dump`, `find-symbol`, and every validator that loads the board fail with `unsupported curve primitive on F.SilkS`. Logos and DXF splines bring beziers in.
- **Fix:** flatten the cubic from its four control points into 16–32 line pieces and feed them to the existing paths. If strictness is wanted, bail only on `Edge.Cuts` and copper, and name the footprint and start point.

### W7. Components of a sheet used more than once collapse to one instance
- **Severity:** major for hierarchical designs, none for flat ones. *Read; not verified on a board, no hierarchical fixture exists.*
- **Location:** `crates/kicad/src/net/schematic.rs:80` (`component_from`), `crates/kicad/src/net/load.rs:57`
- **What happens:** `component_from` takes the reference from the `Reference` property. KiCad stores per-instance references under `(instances …)`, and `placed_from` in the same file already reads them. `NetGraph.components` therefore holds one channel of a four-channel sheet, and `Attributes`, the electrical validators, and `components sync` skip the rest without an error.
- **Fix:** build components from the `Design.symbols` that `parse_design` already returns and `load_graph` discards; they are per instance and resolved by KiCad. Bump `PARSER_VERSION`. Add a two-instance fixture first to confirm.

### W8. Neighbour positions collapse to a courtyard corner
- **Severity:** minor. *Measured.*
- **Location:** `crates/application/src/geometry/distance.rs:396` (`shape_gap`), `crates/domain/src/geometry/separation.rs:20-24`
- **What happens:** when one outline contains the other, `filled_separation` returns `at: anchor(a)`, the path start of the first outline. `distance_between` works around it for the queried pair; `neighbours` does not. In `get-distance-between C6 C16`, vias and tracks of seven different nets are all listed `0.00 mm … at 16.92, 16.46`, a corner of C6's courtyard, and three `GND via` lines under C16 are identical, so they cannot be told apart or located.
- **Fix:** for a contained neighbour, report the neighbour's own centre (or the `boundary_gap` point, as the pair path does). Best done inside `filled_separation`, which removes both workarounds.

---

## 2. The agent-facing contract

### A1. Replies are too large for a context window
- **Severity:** major. *Measured on test board A, a 20 × 9 mm board.*

| Call (defaults unless noted) | Reply |
|---|---|
| `geometry_dump` | 12.4 MB |
| `geometry_is_occupied` x, y | 9.1 MB |
| `geometry_is_occupied` with `size: 2` | 470 kB; the client refused it |
| `geometry_find_symbol U4` (QFN-60) | 168 kB |
| `geometry_find_symbol R1` (0402) | 9 kB, about 600 lines |
| `geometry_get_distance_between C6 C16` | about 600 lines |

Three causes, each with a cheap fix:

1. **`is-occupied` ships the neighbourhood by default.** The answer is `occupied` and `free` (424 bytes). `nearby` is the other 99.99 %. Make `nearby` opt-in (`nearby: true`), and add what the answer lacks: `blockedBy`, the list of shapes that contain the point, one entry per layer (`layer`, `source`, `ref`, `pad`, `net`). Today the cause of `occupied: true` can only be inferred from a `free` entry with `mm: 0.0`, and only for one layer.
2. **JSON is pretty-printed with one number per line.** The same dump is 3.7 MB compact. Over MCP (and in the script bridge) emit compact JSON; keep pretty for a terminal. A custom formatter that keeps `[x, y]` on one line would serve both.
3. **Nothing stops an oversized reply.** In `Outcome::deliver(Frontend::Mcp)`, refuse stdout above a budget (200 kB is generous) with an error that names the size and the ways to narrow: `window`, `layer`, `net`, `output: "file.json"`, or `script_run`.

Two defaults that follow from the same measurements:

- **`find-symbol`** should answer the question an agent has first: position, rotation, face, footprint name, courtyard box, and a pad table (`pad`, `net`, `layer`, centre, size). Put the full outlines behind `outlines: true`. The header fields are in `board.footprints` already.
- **`get-distance-between`** prints every via twice, once under `same side` and once under `opposite side` (documented, but on a 6-layer board that is 90 duplicated lines per part). Add a `both sides` group for through objects, and default the neighbour list to footprints; copper on request (`neighbours: "all"`).

### A2. Names: nothing lists them, and a wrong one fails without a hint or fails silently
- **Severity:** major. *Measured.*
- **Location:** `crates/domain/src/geometry/mod.rs:30`, `crates/application/src/net/dump.rs:8`, `crates/application/src/geometry/dump.rs:62-66`, `crates/cli/src/commands/tests_cmd.rs:83-105`
- **What happens:**
  - No tool lists the footprints or the nets of a board. The only route is the 12 MB dump or a script over it.
  - `net_dump gnd` → `no net 'gnd'` (the net is `GND`). `geometry_find_symbol u99` → `no symbol 'u99'`. `tests_run` → `no test group 'x'`. None names a candidate, though the candidates are in scope at each site. `script.rs:55` already does it right: `no script 'x'. Known: …`.
  - `geometry dump --net GNDD` and `--layer F.Cuu` succeed and return the bare outline. The agent concludes the net has no copper.
- **Fix:** one helper, `unknown(kind, wanted, candidates)`, that tries a case-insensitive and a leading-`/` match and otherwise appends the nearest few names; use it at all four sites and make an unknown `net` or `layer` filter an error. Add the two list commands (see F1).

### A3. Many MCP arguments have no description; geometry tools never state units or axes
- **Severity:** major. *Read; visible in the live tool list.*
- **Location:** `crates/cli/src/commands/mod.rs:163-181`, `:282-292`, `:387-436`
- **What happens:** `geometry_is_occupied` has `"x": {"type": "number"}, "y": {"type": "number"}` and nothing more. `geometry_dump.all` and `.detailed` are bare booleans, though the clap doc comments hold the words. `export_cpl` has ten bare properties out of twelve (`local`, `db`, `corrections`, `update` are understandable only from `export.rs`). No geometry tool says "millimetres, board-file coordinates, Y down"; that is only in the skill. `board` and `input` appear side by side with no hint of the difference.
- **Fix:** write the descriptions, put the coordinate sentence into the four geometry tool descriptions, and add one assertion to `every_tool_schema_matches_its_argument_struct`: every property has a non-empty `description`. The guard that stops field drift then stops this too.

### A4. Test results an agent cannot act on
- **Severity:** major. *Read; ERC/DRC and RoutingAngles output measured.*
- **ERC/DRC lines drop the items and positions.** `report_line` (`validate/erc.rs:55-66`) prints `"{severity}: {description}"`; the parsed `items` (object, x, y) and `kind` are never printed, and the list is uncapped. Fix: print `kind`, then one indented line per item with `at x,y`; sort errors first; cap like DFM.
- **A failed EMC line can hide the failing finding.** `Line::from_findings` (`validate/validator.rs:45-58`) takes the worst status but keeps the first 12 details in push order. In `return_path` clock vias fail and others warn, so a line can read failed and show twelve warnings. Fix: stable-sort by severity before capping, as `line_from_sites` does for DFM.
- **EMC details carry no position**, though the model has it (`return_path.rs:76`, `crosstalk.rs:175`, `board_edge.rs:89`, `via_stitching.rs:79`). A net with six vias prints six identical lines. Fix: append `at x,y` and the layer, in DFM's format.
- **The scheduler prints only the outermost error context** (`scheduler.rs:161`, `:189`: `err.to_string()`). A malformed board fails with the whole detail being `board s-expression`. Fix: `format!("{err:#}")`.
- **A name in a spec that matches nothing is ignored.** A rail written `VBAT` when the net is `/VBAT` (`electrical/mod.rs:686-691`) skips every part on it and the test passes. The same holds for per-net angle overrides, per-part minimums, and `allowOverhang`. Fix: one failing line per unmatched name, with the nearest net (the helper of A2).
- **Smaller:** RoutingAngles prints `135deg F.Cu at 36.38 28.10 (none) (none)` with two unlabelled columns, no limit, and no cap. Durations show `0.00s` for 12 of 16 validators because the work happens in `validator.run()` before the timer starts. `hole hole inside C1.1` stutters.

### A5. Small contract inconsistencies
- **Severity:** minor. *Read.*
- **Points have two shapes and two spellings.** The dump prints `[x, y]` and `center`; `is-occupied` and `get-distance-between` print `{x, y}` and `centre`; marks accept only `[x, y]` and `centre`. The scripting guide already works around it (`[gap.edgeAt.x, gap.edgeAt.y]`). Fix: accept both forms in `point_from_json` and both spellings in the two circle readers; use `[x, y]` for new fields.
- **`export_drawing.side` is `side` or `back`; `export_2d.side` is `front` or `back`.** `export_drawing {side: "front"}` fails. Fix: accept `front` in `Side::parse`, add an `enum` to both schemas.
- **`output: "inline"` on a PDF or zip over MCP** returns success, no file, and a note that tells a non-existent script to save it (`output.rs:90-98`). Fix: fail with "cannot be returned inline; pass output as a path".
- **`dist/.skills/pcbcraft/SKILL.md:36`** refers to a YAML file that is not in the repository. Replace it with the `transformations:` example from `exporting.md`.
- **A script error inside a script function reports the caller's line** (`script/mod.rs:303-341`; a test pins this). Print the inner position first, then `called from line N`.

### A6. A cancelled MCP call keeps running
- **Severity:** minor. *Read.*
- **Location:** `crates/cli/src/commands/mcp.rs:58-77`
- **What happens:** `call_tool` never reads the request's cancellation token, and `spawn_blocking` cannot be aborted, so a cancelled `script_run` runs to its deadline (300 s by default) and keeps writing files.
- **Fix:** an `Arc<AtomicBool>` on `script::Request`, checked in `on_progress` beside the deadline, set from `context.ct.cancelled()`.

---

## 3. The long-lived server

### R1. Scratch files named by process id are shared between parallel calls
- **Severity:** major. *Read; the collision was not reproduced.*
- **Location:** `crates/kicad/src/fabrication.rs:275`, `:296`, `:318`; `crates/kicad/src/net/load.rs:43`
- **What happens:** ERC, DRC, the netlist export, and the net graph write to `temp_dir()/pcbcraft-{kind}-{pid}/…`. In the MCP server the pid is constant, and calls run in parallel on blocking threads. Two `tests_single_run` calls can read each other's half-written report. Worse, two `net_dump` calls on two worktrees can store one project's netlist under the other's hashes, and that graph is then served from `.pcbcraft` until the files change. The directories are never removed. `ARCHITECTURE.md` says "Parallel MCP calls never share files".
- **Fix:** move a small scratch type (pid + `AtomicU64` counter, removed on drop) into `kicad`; `board_setup/probe.rs:161-171` already has the counter and can use the same type.

### R2. Geometry cache: two cold calls race on one temp file, and a failed cache write fails the query
- **Severity:** major. *Read; three parallel calls on a cold cache did not reproduce it.*
- **Location:** `crates/kicad/src/geometry/cache.rs:152-165`, `crates/kicad/src/memo.rs:62-75`
- **What happens:** `Memo::get_or_build` releases the lock before building, so two calls after a save in pcbnew both parse the board and both write `.name.bin.<pid>.tmp`, then both rename it; the second rename fails and `write_cache(...)?` turns that into a failed tool call. For the same reason a read-only checkout or a full disk fails every geometry command, although the board was parsed.
- **Fix:** build under a per-key lock (single flight, which also removes the double parse); add the counter to the temp name; treat a cache write failure as a note, not an error.

### R3. `components sync` is all-or-nothing
- **Severity:** major. *Read.*
- **Location:** `crates/suppliers/src/lcsc.rs:56-77`, `crates/application/src/parts/sync.rs:67-74`, `crates/suppliers/src/http.rs:36-47`
- **What happens:** parts are fetched one request at a time and stored only after all succeed. One delisted or mistyped number among 200 means the database is never written and every retry refetches the other 199. A timeout or reset is not retried (only HTTP 429/5xx is).
- **Fix:** `fetch` returns the records plus a list of `(id, reason)`; `sync_components` stores what it has and reports the rest with exit code 1 ("fetched 199; not found: C123"). Retry transport errors with the existing backoff.

### R4. `board setup` edits the project before it has checked the edit
- **Severity:** minor. *Read.*
- **Location:** `crates/kicad/src/board_setup/mod.rs:116-141`, `board_setup/probe.rs:36-47`
- **What happens:** the three files are written in place, then probed with a DRC run, then restored on failure. A kill during the probe leaves unchecked files. The probe already copies the files to a scratch directory, so the real ones need not change first.
- **Fix:** hand the new texts to the probe, and replace the real files by temp-and-rename only on success; the backup and restore path can go. Before writing, check for KiCad's lock file beside the board and say so: today the command prints "raised …" and an open KiCad overwrites it on the next save.

### R5. `kicad-cli` has no deadline, and a missing binary gives no hint
- **Severity:** minor. *Read.*
- **Location:** `crates/kicad/src/command.rs:18-32`
- **Fix:** wait with a generous deadline and kill on expiry; on `NotFound` add "install KiCad or set KICAD_CLI".

---

## 4. Maintainability and architecture

Only what pays for itself.

### M1. Adding a validator touches seven places, and two can be forgotten silently
- **Location:** `validate/init.rs:14-40` (`scaffold_body`, `_ => return None`), `validate/scheduler.rs:89-106` (`KNOWN_TYPES`), `cli/src/commands/tests_cmd.rs:398-406` (`groups_for_type`)
- **Fix:** add `fn scaffold(&self, project: &str) -> Value` and `fn group(&self) -> Group` to `ValidatorInterface`; derive the known-type list from `validators()`; one test that every scaffold validates against its own schema. A new validator is then one file plus its docs page.

### M2. Three pieces of logic sit in the composition root
- `LiveStock` and `StockMemo` (`tests_cmd.rs:526-581`) implement the `PartStock` port over the supplier catalogs. Move them to `suppliers`.
- `groups_for_type` is a rule about validators. It goes with M1.
- `WHOLE_BOARD_MARGIN` (`export.rs:286`) is a KiCad camera constant; `ARCHITECTURE.md` says those live next to `render_frame`.

### M3. `domain/src/geometry/mod.rs` (2239 lines) has three clean seams
- Offsetting, `:1414-1754`, into `offset.rs`; its only entry point is `offset_outline`.
- Clearance rules, `:306-391` and the glob at `:1165-1199`, into `clearance.rs`.
- Camera, `:476-558` (`RenderFrame`, `render_frame`, `KICAD_*`), into the existing `frame.rs` beside `PixelFrame`.
- Delete in the same pass: `distance_pts` (alias of `distance`), `signed_sweep_public`, `_angle` under `allow(dead_code)`, and `shape_meets_window`, whose only caller is a test.
- Worth doing when the file is next touched, not as a task of its own.

### M4. A misplaced doc comment in the uncommitted diff
- `application/src/geometry/dump.rs:231`: the doc line of `symbol_view` now sits on `outline_from_json`.

### Not recommended
- Splitting `tests_cmd.rs` (non-test code ends at line 637), `commands/mod.rs` (the registry is data), or `distance.rs`.
- Generating the MCP schemas with schemars: the congruence test plus the description assertion of A3 gives the same guarantee for less.
- Slimming the script allowlist in `api.rs`: `Registrar` is about 90 lines and the embedded pages are a real guarantee.

---

## 5. Performance

No algorithmic work is needed now. Release-build timings on test board A, warm disk cache:

| Command | Time |
|---|---|
| `geometry dump` (12 MB of JSON) | 0.41 s |
| `geometry is-occupied` (default) | 0.41 s |
| `geometry is-occupied --size 1` | 0.05 s |
| `geometry get-distance-between` | 0.20 s |
| `net dump` | 0.11 s |
| `tests single-run JLCPCBDFM` | 1.5 s |
| `geometry dump --format png` (whole board) | 3.4 s |

- The time of `dump` and `is-occupied` is serialisation of the reply; A1 removes it.
- ERC and DRC each pay for one unused `kicad-cli` netlist export (W2).
- The PNG is the one slow path. It renders 4096 px on the long side for any board; a `max_px` argument (the MCP shrink to 2048 px happens afterwards anyway) would halve it for agents. Not measured further.
- **Local setup, not code:** `~/.local/bin/pcbcraft` is a symlink to `target/debug/pcbcraft`, so the MCP server on this machine runs the unoptimised build: 5.5 s for the same dump and 7.7 s for DFM. A `make install` target that builds `--release` would stop this from happening by accident.

---

## 6. What would make layout easier for an agent working in pcbnew

Written from the session above: what I had to work around, in the order I would want it.

### F1. A board inventory in one small reply
`board summary`: the board box and origin (with the aux and grid origin, so pcbnew's displayed coordinates can be converted), layer count, and two tables.
- Footprints: reference, value, footprint, face, anchor position, rotation, courtyard box, pad count, locked.
- Nets: name, class, pin count, routed or not.

Today there is no way to learn what is on the board without a multi-megabyte dump. This is the first call of every session, and it also provides the candidates for the name hints of A2.

### F2. What is left to route
`net status` (or `unrouted` on `net dump`): the pin pairs still not joined, with the straight-line distance and both positions, per net and as a total. This is the loop condition of a routing session. KiCad's `unconnected_items` already has it (W2), and the join graph of W3 has it once pads attach by shape.

### F3. Net-aware probes that answer "may I put this here?"
`is-occupied` answers for a point and treats all copper alike. When routing net X, copper of X does not block, and the question is about a shape, not a point.
- `net: "GND"` on `is-occupied`: shapes of that net do not count.
- `geometry check`, with a candidate via (`at`, diameter, drill, net) or track (`from`, `to`, width, layer, net): returns the violations, each with the other object, the gap, the required clearance, and the position. The clearance rules and `filled_separation` are already there.
- `geometry find-free`: the nearest spots to a point where a `w × h` courtyard fits on a face, or a via of a given size on given layers. One call instead of a scan of probes.
- Several points in one `is-occupied` call.

### F4. Pictures an agent can read coordinates from
The PNGs are good, but they carry no names and no scale.
- `labels: true`: the reference at each courtyard centre.
- `grid: 1`: millimetre ticks with numbers along the edges.
- Return the frame as text beside the image: window, pixels per millimetre, which corner is the origin. The `PixelFrame` exists; it is just not in the reply.
- `highlight: ["/USB_P"]`: one net in a contrasting colour, the rest dimmed.

### F5. Only what changed
`tests run --baseline FILE` (and `--save-baseline`): report the failures that are new since the baseline and the ones that went away. After each edit the question is "did I break something", and a dense board starts with several hundred known DFM findings that bury the answer. A `tests run --failed-only` and a per-check `limit` would complement it.

### F6. Knowing which board the answer is about
pcbcraft reads the file on disk; pcbnew holds unsaved changes. Put the board file and its save time on every geometry and net reply (the distance report already prints the name), and when KiCad's lock file is present add a note: "open in KiCad; this is the state saved at 14:02:11". It costs nothing and prevents reasoning about a board that has moved on.

### F7. The rule that applies to a net
`board rules --net /USB_P [--layer In1.Cu]`: the class, track width, clearance, via size, and differential-pair width and gap, after patterns and priorities. `board_net_classes_list` gives the patterns and leaves the resolution to the reader. In the same vein, `net dump` could print the routed length per layer and the via count, which pair matching and the EMC length rules need; `TrackLayout` has the pieces.

### F8. Defaults sized for a model
Covered by A1 to A3, repeated here because it decides whether the tools get used at all: a small answer first, detail on request, names matched forgivingly, units in every description.

---

## Plan

In order. Each step is independent of the later ones.

1. **ERC and DRC** (W1, W2, the ERC/DRC part of A4): `sheets[]`, the three DRC arrays, items with positions, no `design()` call. Test with trimmed real reports.
2. **`net dump`** (W3): pins from the schematic, attach by pad shape, `unrouted` list. Test with a via-in-pad and an unjoined pin. Then compare against `kicad-cli` netlists of the two boards, as this review did.
3. **`is-occupied`** (W4 and A1.1): inward shapes always selected; `nearby` opt-in; `blockedBy`.
4. **Reply size** (rest of A1): compact JSON over MCP, the size guard in `deliver`, `find-symbol` summary, `both sides` group and footprint-only neighbours.
5. **Names** (A2, the spec-name part of A4, F1): the `unknown` helper at every lookup, errors for unknown filters, `board summary`.
6. **Remaining wrong results** (W5, W6, W8), each a local change with a test; W7 after a two-instance fixture confirms it.
7. **Server hygiene** (R1, R2): the shared scratch type, single-flight memo, best-effort cache write. Then make the sentence in `ARCHITECTURE.md` true.
8. **Schema descriptions and the assertion** (A3), with A5.
9. **Test output** (rest of A4) and **M1** together, since both touch `ValidatorInterface` and `Line`.
10. **R3, R4, R5, A6, M2, M4** as they come up; **M3** when the geometry file is next opened.
11. **F2 to F7** by need; F2 and F3 are the ones that change what an agent can do.

---

## Not covered

- **Validators:** the rule bodies of `jlcpcb_dfm/{copper,holes,marking}.rs`, `spatial/`, `routing_angles.rs` after line 330, and the EMC checks (`decoupling`, `ground_plane`, `io_filtering`, `esd_path`, `diff_pair_skew`, `stackup`, `cavity`, `harmonic_limits`, `inductor_leakage`, `switching_copper`, `clock_routing`) were read for message format only. No physics review this time.
- **One observation left open:** JLCPCBDFM `same-net-spacing` reported 733 gaps of 0.005–0.010 mm on test board A (for example `via–track B.Cu 0.005 mm`). These may be joints that miss by a rounding step and sit just above `CONTACT = 0.005`, or real slivers. Worth an hour with the PNG export before trusting that check on a dense board.
- **Domain and application:** `fab.rs`, `cpl/`, `easyeda/`, `drawing/`, `parts/`, `net_class.rs`, `board/net_classes.rs`, most of `export/`, and the ports other than `drawing_renderer`.
- **Adapters:** `board_setup/json_edit.rs`, most of `board_setup/profile.rs`, `footprint_lib.rs`, `rotation_db.rs`, `dxf.rs`, `excellon.rs`, `geometry/{pads,tracks,edges,outline}.rs`. KiCad 8/9 format differences in pads and vias were not checked.
- **CLI:** `board.rs`, `skills.rs`, `junit.rs`, `printer.rs`, `show_part.rs`, most of `parts.rs`, and the integration tests.
- **Docs and skills:** the `emc` and `lcsc` skills, `reference.md`, ten of the pages under `docs/user-guide/tests/`, and most scripting-api pages were not compared with the code.
- **Not exercised:** supplier calls (`parts_*`, `components_sync`), `board setup` writes, `export_*` other than `export_2d`, and `tests run` with a test directory.

---

## Status: fixes applied (2026-12-21)

Plan steps 1 to 10 were applied in the working tree (not committed), with F1 from step 5. F2 to F7 are feature proposals and were not started. `cargo test --workspace`: 563 passed, 0 failed, 6 ignored. `cargo clippy --workspace --all-targets`: 0 warnings. The workspace was run through `cargo fmt`.

Checked again on the copy of test board A, release build:

- **W1/W2:** ERC now fails with KiCad's 12 errors and lists each object with its position. DRC runs on a board with no schematic (test board B) and reads `unconnected_items`; `--schematic-parity` is passed when the schematic is there.
- **W3:** `net dump` pins match `kicad-cli sch export netlist` on all 82 nets (52 differed). `unjoined` is left on 10 nets, every one of which has a pour, which is not a join.
- **W5:** `body-spacing` lists 47 pairs instead of 106, all on one face.
- **A1:** `is-occupied` 9.1 MB → 1.8 kB, `find-symbol U4` 168 kB → 13 kB, `board summary` 18 kB compact over MCP, `get-distance-between` about 600 → 90 lines.

Where the fix differs from the proposal, or found more:

- **W3:** attaching by pad outline was not enough. Two more joins KiCad makes were missing: a track end on a via's ring rather than its centre, and a via whose ring overlaps a pad while its centre is outside it. Both are handled, as is a track that ends on the middle of another (a T). The net cache now stores pins, not the star (`PARSER_VERSION` 3).
- **W7:** done as option (a), instances in `component_from`, filtered to the project's own `(instances (project …))` entry, since the netlist symbols lack the BOM and position flags. Not checked on a real hierarchical board.
- **W8:** fixed inside `filled_separation`: under containment `at` is the middle of the inner outline.
- **A1:** `find-symbol` and `board summary` needed the footprint's value, anchor, rotation, and face, so `FootprintName` gained them (geometry cache format 2, `CACHE_VERSION` 6).
- **A2:** `geometry dump` and `is-occupied` refuse an unknown `layer` or `net`. The suggestion helper is `domain::names::unknown`, also used for tests, test groups, rails, RoutingAngles nets, PartAvailability parts, and `allowOverhang` (a warning).
- **A3:** every MCP argument now has a description, and `every_tool_argument_is_described` keeps it so.
- **A5:** points are read as `[x, y]` or `{x, y}`, circles as `center` or `centre`; the drawing face is `front` (`side` still accepted).
- **A6:** cancel works through a thread-local flag that `script::run` hands to its thread; tokio gained the `macros` feature for `select!`.
- **R1:** `kicad::scratch::ScratchDir` replaced the CLI's copy and every pid-named directory in `kicad`.
- **R4:** the probe takes the edited texts and writes them to its own scratch copy; real files are replaced by temp-and-rename only after it passes. `board setup` and `net-classes` note an open KiCad (`~name.kicad_pcb.lck` / `~name.kicad_pro.lck`).
- **M1:** `scaffold` and `groups` are on `ValidatorInterface`; `KNOWN_TYPES` is gone.
- **M3:** `geometry/mod.rs` went from 2239 to about 1770 lines (`offset.rs`, `clearance.rs`, camera in `frame.rs`). `shape_meets_window` stays: the kicad crate's tests use it.
- **Performance:** `make install` builds the release binary into `$(PREFIX)/bin` (default `~/.local`). `~/.local/bin/pcbcraft` was left pointing at the debug build; replacing the symlink is the user's call.
- A running MCP server keeps the old binary until it is restarted.

### Second pass (2026-12-21)

A check of the applied fixes found these gaps, now closed. 566 tests passed, 6 ignored; the two of those that run the installed `kicad-cli` through the `board setup` probe passed as well. Clippy: 0 warnings.

- **ERC/DRC cap (A4):** the first 25 errors could all be of one check. On test board B they hid all 84 `unconnected_items`. A first line now counts every check, and the checks take turns in the list.
- **W3:** a straight track that runs over a pad without ending there was not joined to it. `unjoined` is now left on 9 nets of test board A; pins still match on all 82.
- **R5:** the `board setup` probe ran `kicad-cli` past the new deadline and hint. It now goes through `command::output`.
- **`same-net-spacing`:** 733 findings on test board A became 138. The rest of the gaps were filled by a third shape of the same net. Those left, such as two GND vias 0.010 mm apart at 21.30,14.80, are open in the file.
- **S-expressions:** `\n`, `\t`, and `\r` in quoted text were read as the letters n, t, and r. This came up in the review pass but was left out of the findings above.
- **W7:** checked on two hierarchical KiCad demos, `complex_hierarchy` (68 components) and `multichannel` (114). Both match KiCad's netlist.

### Third pass: DFM, CPL, and F2/F3 (2026-12-22)

The DFM rule bodies, the CPL and BOM export, and the net-class resolution were read and run on four boards. 582 tests passed, 5 ignored. Clippy: 0 warnings.

**Would have reached the fab**

- **BOM without part numbers.** `export bom` read only the field `LCSC Part #`. Many projects use `LCSC`. On test board A 1 row of the BOM had a number, now 29 do. The four known field names are read, and parts with no number are named in a note.
- **CPL on another origin than the gerbers.** On a board that plots from the drill/place origin (test board A does), the gerbers and drills used it and the positions did not. They now do. A part that is in only one of the BOM and the CPL is a warning.

**Wrong DFM results**

- `body-to-edge` had top and bottom swapped, so `rails: ["bottom"]` relaxed the top edge.
- A mounting hole was reported against itself (`J15 to J15 0.000 mm`). A non-plated pad no larger than its hole has no copper.
- The hole-to-copper lines counted copper of the hole's own net. KiCad does not.
- A via beside a pad hole was not checked at all. On test board B that hid a via inside the hole of `J16.5`.
- `Package_TO_SOT_SMD:TO-252` was taken for a SOT because of its library name.
- A board with no closed outline passed every line.
- Hole findings had no position.

**Net classes**

- Patterns were matched as wildcards only. KiCad 10 also tries them as anchored regular expressions, checked with `kicad-cli sch export netlist`. `netclass_assignments` were ignored, and a class with no clearance took the board minimum instead of the next class. All clearances depend on this.

**New: F2 and F3**

- `board unrouted`, `geometry check`, and `geometry find-free`, in the CLI, MCP, and scripts.
- `geometry check` was compared with KiCad's DRC on 176 random vias and tracks on two boards. 163 agree. In the other 13 the new copper lies on copper of another net: `check` reports it and KiCad does not. In 6 of them KiCad's report shows the item renamed to the net it landed on; the other 7 are not in the report. No candidate that KiCad rejects was accepted.
- `check` and `find-free` do not read `.kicad_dru` rules. Their reply says when a project has some.

**Not covered:** the physics of the EMC checks, the EasyEDA converter, part downloads, and F4 to F7. By decision, position corrections live only in `corrections.yaml`.

### Fourth pass: F4, F5, and a standing comparison with KiCad (2026-12-22)

593 tests passed, 11 ignored. Ten of the ignored ones run `kicad-cli` and pass with `make test-kicad`; the other only prints a sample report. Clippy: 0 warnings.

- **`make test-kicad`** compares pcbcraft with the installed `kicad-cli` on a synthetic board, `crates/cli/tests/fixtures/crosscheck`: pins and net classes, the BOM and positions, `board unrouted`, ERC, and `geometry check` on 165 places. It is not part of CI, which has no KiCad. One of the 165 is a track wholly off the board: `check` refuses it and KiCad's DRC says nothing.
- **F5:** `tests run` and `tests single-run` take `--save-baseline` and `--baseline`. On a dense board with 2587 DFM findings a second run reports 0 new and exits 0.
- **F4:** `--labels`, `--grid`, and `--highlight` on `geometry dump` and `export 2d`. Over MCP each picture comes with its scale and the millimetres it spans. With both faces in view, labels of parts opposite each other overlap.

### Fifth pass: F6 and F7 (2026-12-22)

- **F6:** every answer from a KiCad file names the file and its last save over MCP, and warns in both front ends when an editor has it open. It is a note beside the data, in its own MCP block, so the JSON of every tool stays as it was.
- **F7:** `board rules --net` gives each length with the class it comes from, the matching patterns, and the board minimums. `--layer` was left out: net classes do not differ by layer, only `.kicad_dru` rules do, and pcbcraft does not read those.
- `net dump` prints the routed length by layer and the via count. It has not been compared with the lengths pcbnew shows.

**Still open:** the parts listed as not covered above.

### Sixth pass: EMC physics, EasyEDA converter, part downloads (2026-12-22)

683 tests passed, 12 ignored. Eleven of the ignored ones run the installed KiCad and pass with `make test-kicad`; the other only prints a sample report. Clippy: 0 warnings. This closes the list of parts not covered above.

The EMC checks were read against the usual layout rules and run on six boards before and after. The converter was run on 33 EasyEDA drawings, and the footprints of 12 parts were checked with KiCad's DRC and renderer. The catalog search, `download-model`, and `download-datasheet` were tried on the live services.

**Would have reached the fab**

- **Mirrored footprints.** `parts download-model` turned the y axis over. The y of an EasyEDA drawing points down, as in KiCad, so every footprint came out as the mirror image of its part, with the pins of an SOIC running clockwise. The raw drawings, the code, and renders with pin 1 marks agree on this. Footprints downloaded before have to be downloaded again; `parts.md` and the skills say so.
- **3D models beside their pads.** The model was placed by a stored origin that is out of date in 3 of 33 drawings. The outline drawn for the model is right in all of them and is used now.
- **Courtyards KiCad calls malformed.** The body was drawn twice on the courtyard, which gave one part 5 DRC errors. The body is on `F.Fab` now, and the courtyard is one box 0.25 mm around the pads and the body.

**Wrong EMC results**

| Check | Findings before | After |
|---|---|---|
| `clock-routing` | 379 | 57 |
| `return-path` | 269 | 243 |
| `board-edge` | 136 | 122 |
| `io-filtering` | 78 | 40 |
| `crosstalk` | 73 | 48 |
| `decoupling` | 20 | 14 |
| All checks | 966 | 535 |

- The dielectric height was a guess from the number of layers. It comes from the stackup of the board now, for each side.
- The sheet path counted as part of the net name, so every net on a sheet called `3V3 buck` was a supply. The library name counted as part of the footprint name, so every part of a library with `usb` in its name was a USB connector.
- A TVS or a ferrite in a plain `SOT-23-6` or `0603` was not recognised. The value of the part tells it now.
- Plated pads did not join ground pours on two layers. One board had 38 ground islands and has 15.
- `ground-plane` said that there was no ground zone when the zones were only not filled. It names the zones with no copper now.
- `clock-routing` wrote one line per track segment, and warned about the connector the clock goes to.
- `crosstalk` reported ground, supplies, and the two halves of a differential pair, and measured the gap at the ends of the tracks instead of where they run side by side. Two equal runs were reported at either place by chance, which a baseline takes for a new finding.
- `io-filtering` counted supply and unconnected pins as signals.
- `diff-pair-skew` used the delay of an outer layer on inner layers as well (`innerPsPerMm`, 7 ps/mm by default).
- `cavity-resonance` gave frequencies for boards with no two neighbouring planes.

**Part search and downloads**

- `SOT-23` accepted `SOT-23-6`. Another lead count is another package now. Of several accepted packages only the first was searched for.
- A capacitance range was 1 pF wider on each side than asked.
- One attribute without a value hid the whole part. Preferred parts were called extended.
- Files that EasyEDA sends compressed are unpacked, and a drawing over 10 MB is read whole.
- A photo that could not be fetched lost the datasheet. It is a warning now.
- EasyEDA answers HTTP 403 after about 35 requests in a short time. The message says to wait.

**Read and left as they are:** the λ/20 distances, the critical length of a clock, the 3H and 3W rules, the inductor distances, and the arithmetic of the harmonic limits.

**Not verified:** 3D models turned about x or y, and pads at angles other than 90° steps. No drawing in the sample has either.
