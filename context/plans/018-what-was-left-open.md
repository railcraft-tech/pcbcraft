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

**`b.inductance` (D-17).**

- No program and no new library. A pad, its tracks, vias, and pours become straight pieces of copper with the formulas of Grover and of Hoer and Love. Each has its image in the nearest plane of the net, and parallel ways share the current so that the voltage around each loop is zero. The pieces are the ones that `b.current` estimates with.
- The current is a fast one, above some 10 MHz, so the thickness of the copper does not count and planes have no inductance of their own. Everything taken for granted is in `leftOut`, also gaps in the plane when a tenth of the way or more lies over them, and planes of another net that are closer.
- Without `through` the current takes all fitted capacitors between the two nets, because the question is what the pin sees. A capacitor, diode, or resistor that joins the nets and is asked about itself is the way.
- There is no table for a whole board as asked for: `b.inductance("U1", "GND")` has all pads of a part, and three lines of script make the table that one wants. A board has a thousand pads that nobody asks about.
- A track inside of a pour or a pad of its own net does not count, because the copper would be there twice. Where the formulas do not hold, for two pieces that cross, a loop with almost no inductance would carry any current; it carries none.
- The squares of the pours are small at the pad and grow with the distance. With even ones the answer changed by up to 40 % with the size of the window.
- `converter-loop` is still judged by its millimetres, which are known before anything is routed and which cannot be too long. The line also says the nanohenries now, by the same code, when copper joins the pins. A loop with a separate diode has two ways and gets no number.

| Compared with | Case | There | Here |
|---|---|---|---|
| Hammerstad and Jensen | each millimetre of a track over a plane, 0.1 to 1 mm wide | | within 6 % |
| the wall of a hole with its image | via to a plane | | within 6 % |
| Elmer, `b.impedance` | each millimetre of a track of 0.35 mm on four layers | | within 5 % |
| openEMS, own models, 0.5 mm above a plane | track of 1 mm and a via | 0.76 nH | 0.73 nH |
| | track of 3 mm and a via | 1.87 nH | 1.73 nH |
| | the same around a corner | 2.26 nH | 2.03 nH |
| | loop of a capacitor | 1.00 nH | 1.09 nH |
| four times as many squares | 16 pads with pours on three boards | | 11 within 5 %, all within 18 % |
| an older script for the plux22-decoder, which says 20 to 30 % of itself | ground pads of D101, D102, and C501, before and after the new layout | 0.93 → 0.77, 1.42 → 1.11, 0.21 → 0.54 nH | 0.93 → 0.78, 1.48 → 1.10, 0.10 → 0.44 nH |

All parts of longfred-v1b, plux22-decoder, StickHub, pic_programmer, ecc83, One-Air-Max, and RoyalBlue54L were asked: 1360 pads with 0.002 to 70 nH and none without an answer or a reason. A pad takes 0.05 to 0.3 s, and 0.5 s beside the pours of longfred-v1b with 20 000 sides. `converter-loop` takes 0.2 to 1 s more for a board. For that the cells of a pour are now cut from the sides in their row only, with the same result: 0.85 s became 0.07 s, and `b.current` and `b.heat` use it too.

**Time of `EMCValidator` on the two large demos.** One check took nearly all of it: `return-path` looked for a place for a new via beside each via without ground, one after the other, 50 ms each (562 on the Jetson board, 1906 on vme-wren). They are now looked for side by side, with the same findings. Whole command, release build, while three others were building:

| Board | Before | After |
|---|---|---|
| jetson-agx-thor-baseboard | 57 s, 30 s of it Elmer for `pair-impedance` | 50 s, 16 s without `pair-impedance` |
| vme-wren | 53 s | 20 s |

`esd-path` takes 5 s on the Jetson board, and every other check at most 0.1 s.

### Solids and logic (C)

**How KiCad reads solids** (KiCad 10.0.9)

- The plan wanted to export the board of the user and to find a part by the name of its node. The names are not unique, and one unreadable model makes the whole run fail. So a small board of our own has every file once. This is also faster: the 231 parts of a real board share 49 files.
- kicad-cli says that a model is missing, with exit code 0 and in the language of the user. For a file that it cannot read it says nothing in some cases. So a model is judged by whether it is in the result.
- Its triangles are up to 0.07 mm off a round face, for a small part as for a large one. At five times the size it is 0.014 mm. A few files cannot be made larger (one of the potentiometers of KiCad's library), and the packed ones stay as they are whatever the board says, so both are read as they are.
- KiCad 10 has no `.wrl` files any more. Its 3D view takes the `.step` beside them, its export does not, so the endings are tried here.
- Several runs at once need a folder each: kicad-cli writes to one fixed name in the folder of the result first, and two runs in one folder mixed up their parts.
- Those 49 files take 13 s the first time, with four programs at once, and 0.4 s from the cache.

**The limits of `Models3D`** come from the models of KiCad's demo boards (3700, of which 2400 can be read here, because the others lie on somebody's own disk), of the two real boards, and of three older states of one of them.

- Position: the report proposed 0.2 mm from the middle of the pads. That would report 77 good parts, because a connector or a module has its pins at one end. The middle is compared with that of the pads, the courtyard, and the body on `F.Fab`, and the closest one counts. Then every good model is at most 0.12 of its own size beside its part, and the wrong ones start at 0.31. The limit is 0.25 of the size.
- Height: the lowest point says nothing about a part with pins. So 16 by 16 places under the part are looked at, just below the surface, and those in a hole, a cutout, or beside the board do not count. Of a part without holes nothing may be there. A toggle switch that goes through the board has 0.125 of its area there, a sunk body all of it; the limit for parts with holes is 0.25.
- State e2e0f08 of the real board has the 7 models that were a metre away (1143 and 1206 mm), 5 that are 0.5 to 1.4 mm beside their part, and 4 that are half in the board. The test finds these 16 and nothing else. On the boards as they are now it finds one thing: the balls of two WLP-9 chips are 0.26 mm in the board. Of the demo boards only the CM5 board has a finding: a module that is drawn as two footprints, one of which has the models of both.
- Two demo boards (vme-wren and jetson-agx-thor) cannot be judged, because pcbcraft cannot read the rectangles and arcs in their custom pads.

**`b.clearance_3d`**

- The keys are `step`, `at`, `turn`, `parts`, `to`, `ignore`, `board`, `pin_length`, `within`, and `limit`. The report had only `step`, `parts`, and `pin_length`: without a place for the file the case and the board would need the same zero, which is only so when the case was drawn around a STEP file from KiCad.
- Every solid of the file is measured on its own. A part that stands on the bottom has the distance 0, and that would hide how close it is to the lid.
- `pin_length` counts from the other side of the board, because that is what a ruler shows. A pin is as thick as its hole, which is a little too much. It is used only when the model has nothing under the board, and the answer names the parts for which it would have been needed.
- A STEP file of the real board from KiCad, put at `[0, 0, -thickness]`, has the same distances to other parts as the parts on the board themselves: 19.942 and 44.490 mm on the front, and 82.685 instead of 82.682 mm for a part on the back, which KiCad draws 0.1 mm lower.
- All 231 parts of that board against each other take 1.9 s in a build for debugging, the whole board against a case of three solids 1.3 s, once the models are read.
- A test with a limit is part of `Models3D` as `cases`, because it was little work and needs the same models. Parts have to keep the distance. The board only has to stay out of the case, since it lies on it.
- Not done: STL files. KiCad finds no solids in them, and the error says which files it reads. FreeCAD and every CAD program that makes them writes STEP too.

### Drafts and the router (me)

- There is no `d.why_no_via`. The question is asked where a place is looked for, so `geometry find-free` answers it itself: `almost`, on the command line, over MCP, and in scripts, for the board and for a draft (`d.as_board()`). Without being asked it is there only when nothing is free, so that a good answer stays short.
- `d.improve` is a loop around the router, not a part of it: `route/improve.rs` takes copper and parts out of the way and calls the same `connect_all` as `route` and `autoroute`. Four steps are tried at a time, and the best of them counts, so the result does not depend on which is ready first. The first version stopped when no step left less open. On the trial board one net stayed open then, because its way cut a pour and nothing was "in the way". Now it clears places along the way in that case, and may leave another net open instead when nothing helps.
- Measured on a copy of longfred-v1b (231 parts, six layers, all tracks taken away): `autoroute` left five connections open after 110 s, and two after 90 s more. `improve` came from five to none in 85 s, with one capacitor moved by 0.5 mm. KiCad finds no error in it.
- `d.improve` takes no wishes as `arrange` does. `within` bounds how far a part goes, and `stay` names those that must not. Wishes can follow when somebody misses them.
- `d.widen` tries the widths with the same check that new tracks get, instead of working them out from the gaps. Rule areas and custom rules that ask for a width need no code of their own that way. It holds a track to the width of a soldered pad beside that pad, which no rule of KiCad asks for. It does not change the width in a via, because KiCad warns of a track that ends beside the middle of one.
- `d.fix_corners` did not say that it had changed the draft, so `verified` in the summary was still that of an older `d.verify`. It says `added` now.
- Texts and lines on a board that is open in KiCad need two new edits of the bridge, `print` and `restyle`. They are on the branch `texts` of its repository, as version 0.2.0, which is not released yet. pcbcraft still names 0.1.0 in `kicad-client/release`, because the checksums of a release are known only after it. It asks the bridge for its version and refuses texts with an older one, so nothing breaks until then. After the release: copy its `SHA256SUMS`, change `VERSION`.
- KiCad does not turn over what the same commit has changed before: a part came back with its old text. So the bridge has the part turned over first, and works out where the text is to be on the other side.
- Tried with KiCad 10.0.9 in a window that nobody sees: all 1610 texts of a copy of longfred-v1b, moved, turned, resized, and hidden or shown at once, were as asked for, and came back as they were. `make test-kicad-window` does the same on the board of the tests.
- Found on the way: KiCad gives a keepout of a footprint the settings that the *project* has for new zones, not its own defaults, when the part comes back through the API. `kicad::geometry::snags` compares with KiCad's defaults, so with other defaults in the project a move is not refused before. `apply` finds it afterwards and undoes it. To say it before, the snags would have to know the project, which `parse_board` does not get. Left as it is.
- All 15,472 footprints of KiCad 10.0.9 can be read now. The shapes of trapezoid pads, and of arcs, rectangles, and curves in pads of their own shape, are those of a plot by KiCad. A test with the installed KiCad reads the libraries.
