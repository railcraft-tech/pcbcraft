# What was left open

Status: in work since 2026-12-30. See [Phases](#phases) for what is done.

The plans before this one ended with lists of things for later. The user asked for all of them, except for two that are refused now. pcbcraft still does not depend on Python, and nothing under the GPL becomes a part of it.

## Points

### Group 1: panels

From the first panel of a real board, the decoder of 30 × 16 mm (R-26 to R-30 of [plan 017](017-before-the-order.md)).

| # | Point | Decision | |
|---|---|---|---|
| R-28 | A via of ground on a panel "touches" the poured ground | A `gr_poly` on copper that has a net is copper of this net, on any board | A |
| R-26 | Tabs only on one side | `tab_sides` also takes `top`, `bottom`, `left`, `right`, and several of them, and `tab_at` places a tab by hand. A tab holds a copy only when something is on its other side, so one side is allowed and named in the notes | A |
| R-27 | Only the nearest part to a tab is named | All parts closer than 3 mm, ceramic capacitors first, because they are what cracks | A |
| R-29 | A tab of 4 mm passes in silence | A limit of the fabricator in `PanelLimits` | A |
| R-30 | "in the way: a hole at the edge" | Which one, where, and the widest tab that fits | A |

### Group 2: single functions

| # | Point | Decision | |
|---|---|---|---|
| L-Z5 | A USB pair with 160 Ω, and `EMCValidator` is silent | `pair-impedance`: the pairs whose names or connectors say what they are (USB 90 Ω, Ethernet 100 Ω, HDMI 100 Ω, CAN and RS-485 only when the test names them), or that the test names. The number comes from the use case behind `b.impedance`. Without a stackup in the file, or without a solver, the line is a warning that says so, never a pass | B |
| L-Y26 | The loop of a converter is not looked at | `converter-loop`: input and output capacitors of a converter, how far the loop goes, and whether a small ceramic is there. Which pins these are follows from the nets around the inductor and from the names of the pins | B |
| L-Z2 | Copper under a metal nut | The field **`Metal-Diameter`** of a part, in millimetres, on both sides or `front 8, back 6`. `JLCPCBDFM` stays about the factory, so this is a test type of its own, `MetalClearance`, for copper of another net, tracks, and vias under it | B |
| D-14 | Wider supply tracks | `d.widen(#{ net, to })`: as wide as the rules allow, piece by piece, and the places where it stayed narrow, with what is in the way | me |
| D-7 | Why is there no place for a via? | `d.why_no_via(at, #{ net })`: the nearest places that are almost legal, what limits each, and how much is missing | me |
| | 190 footprints of KiCad cannot be read | Pads with an arc in their own shape, and trapezoid pads | me |

### Group 3: large functions

| # | Point | Decision | |
|---|---|---|---|
| L-X13 | Models that stand a metre away | The test `Models3D`: a file that is missing, a model that is far from the pads of its part, one that is sunk into the board or floats above it | C |
| L-X16 | Clearance against a case | `b.clearance_3d(#{ step, at, parts })`: the distance of parts, pads, and pins to solids from a file | C |
| L-Z4 | Two boards that are plugged together | A file that says which connector meets which, and how the boards lie. The test `BoardStack` checks that the pins that meet have nets that belong together, that the connectors lie on each other, and where the ground is far from a signal | B |
| D-20 | Variants of KiCad 10 | `--variant` for the exports, `CplRotation`, `PartAvailability`, and pictures; `schematic().variants`; `d.set(ref, #{ variant, dnp, … })` in a draft of a schematic | A |
| D-17 | Inductance from a pad to ground | `b.inductance(from, net)`, and a table for a whole part. Straight pieces of copper with the known formulas for partial inductances, over a plane as a mirror. No program is needed | B |
| D-6 | Place and route in one loop | `d.improve(#{ … })`: takes a net that stays open, moves small parts beside the place that is too narrow, takes the tracks there away, routes again, and keeps what is better by a number that the answer shows | me |

### Group 4: what waited for use

| Point | Decision | |
|---|---|---|
| Turned copies in a panel | `turn: 180` for every second row or column | A |
| Different boards in one panel | `panel make` takes more than one project. Refused with a reason when layers, stackup, or thickness differ | A |
| Panels in `pcbcraft.yaml` | `panels:` with a name, like `scripts:` | A |
| A test of logic that stays with the project | The test type `Logic`: a testbench beside the project, run by GHDL | C |
| Is a test of logic any good? | `mutate: true`: swaps lines on a part, one after the other, and lists the swaps that the test did not notice | C |
| Texts on a board that is open in KiCad | The bridge has to know texts. It is a program of its own, in a repository of its own | me |
| An order of a panel | Only a person can place it | the user |

### Refused

Decided by the user on 2026-12-30.

| # | Point | Why |
|---|---|---|
| L-Y30 | The description of a part against its nets | Free text cannot be checked without guessing |
| L-Y42 | Change the type of a pin of a symbol | KiCad's symbol editor does it. `d.refresh_symbol` brings it to the sheets |

## Solids without a reader for STEP

Plan 017 put `Models3D` and the case off, because both needed a reader for STEP. They do not: `kicad-cli pcb export glb` reads the models, turns them into triangles, and names each node after its part. Tried with KiCad 10.0.9: `--no-board-body --component-filter "J17"` gives one part in half a second, and a scratch board with one footprint whose model is the file of a case gives the case. So KiCad reads the solids, and pcbcraft reads GLB: a JSON text and a list of numbers.

## Phases

Work is divided between three agents and me. Each has a branch from `open-points`, and I read and merge them. After each group the program and the skills are installed, so that others can try them.

| Phase | What | Done |
|---|---|---|
| 1 | Panels | |
| 2 | Single functions | |
| 3 | Large functions | |
| 4 | What waited for use | |
| 5 | All suites, trials on copies of real boards, review | |

## Decisions on the way

Written down as they are made, each worker under a heading of their own.

### Panels and variants (A)

### Converters, pairs, and stacks of boards (B)

**`pair-impedance` (L-Z5).**

- A pair that the test names fails, a guessed one only warns. No name says whether USB runs with 480 or with 12 Mbit/s, and the fields of a board from the factory are ±10 % themselves.
- A pair is guessed by the name of its net, by its sheet, or by a connector: its footprint says USB, HDMI, RJ45, or type C, and either the names of the pins or those of the nets make a pair. A bus with a slow name (CAN, RS-485) on an RJ45 is not guessed.
- A guessed pair counts from a length on: 15 mm for USB, a sixth of its edge of 500 ps, 3 mm for HDMI and SuperSpeed, 25 mm for Ethernet. What is shorter is named in a note.
- The number is the mean along the line. First come the cuts with the most track, at most 8. A line that looks wrong is then calculated up to 90 % of its length before it is reported: two of the demo boards of KiCad looked wrong by the first 8 cuts (80.6 and 104.2 Ω) and are right as a whole (82.0 and 97.7 Ω).
- Four cuts are calculated at once, also for `b.impedance`, because each run of Elmer keeps one processor busy. The check is work that starts when its line is asked for, so a skipped line costs nothing.
- Without Elmer it warns with the reason, also for a pair that the test names. The same when Elmer crashes or a minute is over.

| Board | Pairs | Result | Time |
|---|---|---|---|
| longfred-v1b, 6 layers | `USB_A`, `USB_DP`/`USB_DN` | 91.5 and 82.1 Ω, right | 2.7 s |
| its encoder board on 2026-12-29, 2 layers, no stackup | `USB_A` | 169 Ω, and no stackup: the case of the report | 5.7 s |
| the same board today, 4 layers | `USB_A` | 97.0 Ω, right | 1.9 s |
| plux22-decoder, its programming board | USB of 5 to 11 mm | too short | 0 s |
| CM5_MINIMA_3 (demo) | 4 Ethernet, 4 HDMI, 2 USB | 98 to 100, 98 to 100, 87 and 91 Ω, right | 10.7 s |
| tiny_tapeout, One-Air-Max, RoyalBlue54L (demos) | 1 USB each | 83 to 98 Ω, right | 1 to 4 s |
| StickHub (demo), 2 layers | upstream port of a USB hub | 125 Ω, true: 0.15 mm wide with 1.5 mm to the ground | 9 s |
| jetson-agx-thor-baseboard (demo, pads rewritten) | 40 USB, most of them SuperSpeed | 83 to 96 Ω, right | 44 s |

On the Jetson board the first version took 9 minutes and calculated nothing: a cut across a large pour asked at each crossing whether it is inside. Now it asks once for a cut, the pairs are prepared side by side, and a pair that is not prepared within half of the minute is named as not calculated. That makes `b.impedance` faster on every board with pours.

Measured while three other builds ran on the same 16 processors. jetson-agx-thor-baseboard and vme-wren cannot be read at all, because pcbcraft does not know `gr_arc` and `gr_rect` in a pad.

**`converter-loop` (L-Y26).**

- It only warns. What a converter is follows from names, and a wrong guess must not fail a build.
- The nets around the inductor do not tell a buck from a boost, the names of the pins do: a chip fed from the far end of the inductor steps up, one fed from elsewhere steps down. Both boards of dcc-hardware have no names of pins in the board file, so they are read from the schematic as well.
- Not judged, but named: transistors outside of the chip, an inductor to ground, and names that fit both ways.
- The way is straight from pad edge to pad edge, as in `cap-loops`. So it is never too long, and a detour of the track is not seen.
- A missing small capacitor is only reported when the nearest one is farther than 3 mm there and back. On the Jetson board two converters have 22 µF at 2.5 mm and no 100 nF, which is what their datasheet draws. The inductance is the one of the package, not of the value. For the same reason small means up to 1 µF, as in `decoupling`, and not 100 nF.
- A capacitor below 10 nF does not count: without this rule 47 pF for the radio at `U1` of longfred-v1b hid that the next one is 4.3 mm away.

| Board | Converters | Result |
|---|---|---|
| longfred-v1b on 2026-12-29 | charger U3, boost U9, buck in U1 | U3: 5.5 mm from PMID through 22 µF, U9: 4.2 mm from VOUT through 22 µF, no small one, no place for a snubber: all three points of the report |
| longfred-v1b today | the same | 1.8, 1.8, and 4.3 mm, right. The places for the snubbers are found |
| plux22-decoder, its programming board | 2 bucks; 1 boost with a diode, 1 buck | 1.0 to 3.5 mm, right |
| CM5_MINIMA_3, One-Air-Max, RoyalBlue54L (demos) | 4 bucks, 1 buck-boost charger | 0.9 to 3.2 mm, right |
| jetson-agx-thor-baseboard, vme-wren (demos, pads rewritten) | 16 bucks, 4 of them in one chip | 0.8 to 4.8 mm, nothing to report |
| pic_programmer (demo) | 1 boost with a diode | 32 mm through an axial 22 µF: true |
| 12 other demos | none | nothing said, also not about filters with an inductor |

**`MetalClearance` (L-Z2).**

- It is a test type and not a line of `JLCPCBDFM`: no factory has a limit for it, and a board for PCBWay needs it too. `PadMask` stands beside `JLCPCBDFM` for the same reason.
- A pour of ground under metal that is not connected is no finding. Most boards that were tried have one there, and the case is ground on most devices. A second ground is one, and so is every other net.
- Head and nut are one piece of metal, so the pad on one side gives its net to both.
- What is closer than 0.2 mm to the edge only warns: M3 has 0.1 to 0.2 mm of play in its hole.
- Nothing is guessed. The note names the holes without the field, which are the footprints `MountingHole` and those that are nothing but a hole of at least 1.6 mm with one pad.
- The metal is round. The frame of the switch at `H3` is 7.9 × 13.2 mm, so its field says 7.9 and the corners are not looked at.

| Board, with the field added to a copy | Result |
|---|---|
| longfred-v1b before the ring of ground, `H3` with `front 7.9, back 11` | 8 nets under the nut, 1 under the frame: the case of the report |
| longfred-v1b on 2026-12-29 and today, `H3` | right, on GND |
| the same boards, `H1` with 6 mm | a via of `/EPD_RST` 2.82 mm from the middle of the hole, 0.18 mm under the head: true, when the head has 6 mm |
| plux22-programming-board, CM5_MINIMA_3, ecc83, pic_programmer, RoyalBlue54L, tiny_tapeout, vme-wren: 32 holes with the usual head | nothing to report |
| jetson-agx-thor-baseboard, 13 holes with the usual head | 5 warnings for copper 0.00 to 0.13 mm beside the head |
| all boards without the field | nothing said beside the note |

### Solids and logic (C)

### Drafts and the router (me)
