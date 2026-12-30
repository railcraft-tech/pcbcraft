# What was left open

Status: done on 2026-12-30, see [Phases](#phases).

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
| D-20 | Variants of KiCad 10 | `--variant` for the exports, `CplRotation`, `PartAvailability`, and pictures; `schematic().variants`; `d.set(ref, #{ variant, dnp, … })` in a draft of a schematic | me, planned for A |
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
| 1 | Panels | 2026-12-30, installed |
| 2 | Single functions | 2026-12-30, installed |
| 3 | Large functions | 2026-12-30, installed |
| 4 | What waited for use | 2026-12-30, installed. The order of a panel is left to the user, and texts on an open board wait for version 0.2.0 of the bridge |
| 5 | All suites, trials on copies of real boards, review | 2026-12-30 |

## Decisions on the way

Written down as they are made, each worker under a heading of their own.

### Panels (A)

**R-28, the net of drawn copper.** A line or a shape of the board on a copper layer can have a net in KiCad. Two demo projects have such shapes, and KiCad counts them as connected: its DRC names one as the end of a missing connection. So this is not about panels. Decided:

- The reader gives the net to the shape, and `Shape::is_area_of_net` means pours and drawn shapes together. It is asked for planes, for ground in `EMCValidator`, for the heat of a pad, for what a track can end in, and for the gaps in `JLCPCBDFM`. The code that fills pours, or goes through them because they are filled again, still asks for `Zone`: a drawn shape stays where it is.
- Copper without solder mask is `(layers "F.Cu" "F.Mask")`. The reader knew only `(layer …)` and lost such a shape. Now it is on both layers. The margin of the mask is not added.
- Shapes in a footprint have no net in the file, so nothing changes for a net tie.

| Board | `JLCPCBDFM` before | after |
|---|---|---|
| Decoder, 2 x 2 | 972 errors of `inner-via-hole-to-copper` | none, like the board itself |
| `RoyalBlue54L-NFC-Antenna`, a demo of KiCad | 4 errors of `via-hole-to-copper` | none |
| `One-Air-Max`, a demo of KiCad | 11 errors of `pth-to-copper` | 7 |

**R-26, sides of a tab.** `tab_sides` is a list now, and one word still does. Decided:

- A tab between two boards is one bridge with a row of holes at each end, so it stands on a place that **both** sides have. `left` alone therefore gives the boards at the left rail a tab, and none between two boards. The other reading, a tab at the left of every board that ends at the right of its neighbour, was not taken: it would put a tab on the side that the person has just excluded.
- So what hangs on what is asked of the panel as it was built: boards and rails that are joined by tabs are one group, and more than one group is refused. The message names the pieces, `3 pieces: the frame with B1, B3; B2; B4`.
- A side that was asked for and has no tab is said, and so are boards that are held at one side only.
- `tab_at` replaces the search, so it does not go together with `tab_sides`. Its numbers are places on the board, as the answer gives them.
- `auto` never chooses one side by itself.

**R-27, parts near a tab.** The note names every part that is too near, once, with the tab that is nearest to it, and `tabs.onEachBoard` lists them for each tab as `tooNear`. Too near is what the search already goes by: 3 mm, and 5 mm for a ceramic capacitor. A capacitor counts as ceramic when its footprint does not name another kind, by the same rule as in `converter-loop`. Before, every reference with a `C` counted.

The list showed that the search was blind behind a connector. It compared places by the worst part alone, and on the decoder J1 is 0.3 mm from every place of its side, so all places were equal and the middle won, 0.59 mm from C603, a 1206. Now the lacks of all parts are added up, as squares, so that one part that nearly touches weighs more than several at half the distance. The same side now gets its tab of 4 mm at 103, with no ceramic capacitor closer than 5 mm.

**R-29, the width of a tab.** `PanelLimits.tab_mm`, reported in `fabricator.breaks`. Read on 2026-12-30:

| Fabricator | Least | Source |
|---|---|---|
| JLCPCB | 5 mm with holes, 4 mm without | [PCB capabilities](https://jlcpcb.com/capabilities/pcb-capabilities): "The minimum width of breakaway tab is 4mm." and "For breakaway with mouse-bites, the minimum width is 5mm." |
| PCBWay | 2 mm | [Panel requirements for assembly](https://www.pcbway.com/pcb_prototype/Panel_Requirements_for_Assembly.html): "Tab width has to be at least 2mm" |

Tabs of pcbcraft always have holes, so 5 mm holds at JLCPCB. It is a line in the answer and no refusal: a panel of 4 mm tabs can be the only one that a board allows, and then a person asks the factory.

**R-30, what is in the way.** A refusal names the things at each side, first those that close most places, with the place of a pad or a via: `a via of GND (100.45, 102.35)`. Then it names flags that hold all boards. Each was built before it is named, so the hint is no guess: other sides at the same width, and the widest narrower tab at the same sides, in steps of 0.5 mm down to 2 mm. Only when neither holds are both changed.

With names the decoder showed that the refusal itself was wrong. A row of holes passes between two vias at 105.1, and the search went in steps of 0.5 mm. Now it looks again in steps of 0.1 mm where the long steps find nothing, and **the decoder gets the tabs of 5 mm that it was refused**, without a word about flags. KiCad's DRC finds nothing new in this panel, and `JLCPCBDFM` nothing that the board does not have.

To look at more places, the search had to become faster. The edges of a pour are sorted into a grid now (`EdgeGrid`):

| Demo of KiCad | Search without the grid | with it |
|---|---|---|
| `video`, three tabs for each long side | 30 s | 0.4 s |
| `royalblue54L_feather`, refused | 12 s | 0.4 s |
| `tiny_tapeout` | 2.9 s | 0.1 s |

The hints of a refusal took 0.1 to 1.7 s on these boards. `stickhub` stays refused and says that nothing down to 2 mm helps. `royalblue54L_feather` is told that 2 mm would fit, and that JLCPCB asks for 5.

**Turned copies.** The flag is `--outside right`: the side that looks out of the panel at both ends. Decided:

- It names the wish and not the way. Which half is turned follows from it: for the right side the first column, for the left one the last. `turn: 180` with rows or columns would have needed a second word for which one starts, and the usual wish would have been a guess. The side across from it is "face each other".
- **Half of the boards are turned, and not every second one**, as the plan had it. With two columns this is the same. With more, every second one shows the same side at both ends only when their number is even, and connectors that reach over the edge meet each other in the gaps between. A side that alone can have tabs holds two columns either way, and never more.
- Sides and places stay those of the board. In the middle left meets left, so one tab there needs two places on the board, as far from the middle of the side on both ends. The search looks for such pairs. With two columns left and right no longer meet, and each side looks for its own place.
- A refusal tries `--outside` as well, and names it first, because it keeps the sides that somebody asked for. `auto` turns nothing by itself.
- Only 180°. A turn by 90° would need rows and columns of different sizes, and nobody asked for it.

The text of the board is turned once, and the copies are made of it like all others. What KiCad does with angles was measured: a board with one of each kind of item was plotted alone and in a panel, and the plots compared line by line. Found that way: KiCad draws a text of a part so that it can be read, so in a turned copy each gets `unlocked` and the angle that it is drawn with. The same holds for dimensions, whose text KiCad also moves. A text box in a part counts its angle from the part, and all others from the board. A dimension in a part has places of the board, which **a copy that is not turned had wrong as well**: all copies had them at the first board.

Compared were the lines, flashes, and areas of 12 layers of a copy that is turned and one that is not, for seven demos of KiCad: `ecc83` (1,900 for each copy), `interf_u` (5,800), `pic_programmer` (9,800), `CM5_MINIMA_3` (25,200), `One-Air-Max` (32,900), `video` (37,500), and `tinytapeout-demo` (38,800). Everything is there but some pours. KiCad fills those again before a panel is made, so they are others than in the files of these demos, and they are the same in both copies. Letters differ by up to 3 nm and the ends of arcs by up to 70.

The case of the report works: the decoder, 2 x 2, `--outside right --tab-sides right`, has four tabs of 5 mm at 103.5, all at the frame. KiCad's DRC finds nothing new. All 179 parts are in the CPL of each copy at their place, on the same face, and with 180° more in the turned ones. `JLCPCBDFM` finds four times what it finds on the board. And `interf_u`, whose courtyards overlap when its copies stand beside each other, has nothing new with `--outside right`.

**Texts with variables.** Found on the way to different boards in one panel, where `${REVISION}` can only be that of one of them. It was wrong with one board as well: `${PROJECTNAME}` and `${FILENAME}` printed the name of the panel on the silkscreen, and `${R1:VALUE}` printed `<Unknown reference: R1>`. Now the copies get the values of their board. Tried with 13 variables, plotted from the board and from its panel. On the demos of KiCad and on our own boards only one text has such a variable, the `${REVISION}` of the Jetson board.

**Different boards in one panel.** `panel make main.kicad_pro relay.kicad_pro --rows relay:3`. Decided:

- The copies of one board stay together, as a block in a window of its own, and all blocks are in one frame with a strip between them. A tab needs something to stand on, and beside a board of another size there is not always one. PCBWay asks for the same: "we suggest add tab routes between boards instead of V-scoring". So there are only tabs, and only a frame. Of all ways to break the blocks into rows the one with the smallest area is taken.
- **The copies are numbered through the whole panel**, so what a copy is called says its board as well. `B3/GND` and `R1_B3` never meet another one, and nothing has to be refused because of names. A second mark for the board, such as `relay.R1_B3`, would only have made the designators longer. `copies` in the answer has the table.
- One way to say for which board something is: `relay:3`, `relay:left`, `relay:left=104.5`. Without a name it is for all.
- Refused are other numbers of layers, a thickness of the board, the copper, or the insulation that differs by more than 5 %, a permittivity by more than 15 %, and other values in Board Setup that hold for the whole file, such as `pad_to_mask_clearance`. In a panel they would change one of the boards in silence. A colour or a finish that differs is a note. Embedded files of one name with different contents are refused too.
- **Each board is measured by its own rules.** The project of a panel can only have one set, that of the first board. So `panel make` lets `kicad-cli` check the panel once for each board, with its project and custom rules, and takes from each run what is about this board. KiCad's own window measures all of them by the rules of the first, and the documentation says so.
- The BOM is made from the schematic of each board, and rows with the same part become one. The corrections are those of each project.

What the fabricators say, read on 2026-12-30:

| Fabricator | Designs | Cost |
|---|---|---|
| JLCPCB | [Up to 10](https://jlcpcb.com/help/article/instructions-for-ordering): "the number of designs in the panelized Gerber file should be no more than 10" | [Extra](https://jlcpcb.com/help/article/in-what-cases-will-there-be-charged-extra): "If there is more than 1 design in your file, an extra cost will be applied." How many are free differs from page to page |
| PCBWay | No number found | [Extra](https://www.pcbway.com/blog/Engineering_Technical/Why_is_there_additional_cost_for_panel_PCBs_.html), and "if something wrong with just one kind board, the entire board has to be scrapped" |

So `PanelLimits.boards` is 10 for JLCPCB and unknown for PCBWay, and `fabricator.cost` is said for both. A turned copy is no design of its own.

Tried with KiCad 10.0.9:

| Panel | Result |
|---|---|
| The decoder and its programming board | Refused: 6 and 4 copper layers |
| `ecc83-pp` and `microwave` | Refused: `pad_to_mask_clearance` is 0 and 0.2 |
| `ecc83-pp` twice and `interf_u` twice, one turned | Every line and flash of the Gerbers of each board is there, each part in the CPL at its place, each value in the BOM, and the DRC finds nothing new |
| `complex_hierarchy`, `interf_u` twice, and `pic_programmer` | 174 x 429 mm, nothing new in the DRC, 179 parts in the CPL. One DRC of the panel takes 10 s. The three run at the same time, which took 26 s in all instead of 34 |

**`panels:` in `pcbcraft.yaml`.** `panel make order` makes the panel `order`. Decided:

- The name goes where a project goes, so CLI, MCP, and scripts need no new flag. An input that ends with `.kicad_…` is a file, and everything else is a name. A name that is a path is refused when the file is read.
- `application/src/config.rs` knows the keys and refuses a wrong one with the one that was meant. The values are read by the struct of the command, the same one that reads the flags and the arguments of MCP, so there is no second list of what `cut` or `rails` can be. A test holds the keys against the fields of this struct. A wrong value is therefore found when its panel is made, and not by every other command that reads `pcbcraft.yaml`.
- A flag replaces the key. So nothing in the flags has a default any more that clap fills in: it would replace the file with a value that nobody gave.
- `dry_run` is no key. It is about one call.
- The file of the panel is called by its name, `panel/order-panel.kicad_pcb`. Two panels of one board would otherwise write over each other.

**`CplRotation` on a panel.** The plan asked that it is right for a turned copy. It never ran on a panel, turned or not: a panel has no schematic, and the message was that of `kicad-cli`. It is not built, because it could only repeat what it says about the board. It holds the footprint against the drawing of EasyEDA at the angle of the CPL, and in a turned copy both have 180° more. That they do is tested on the panel itself: on `crosscheck`, `interf_u`, and the decoder with its 179 parts for each copy. Instead, every test that needs the schematic of a panel now names the project of the board.
**Review of the panels** (an agent that had not seen the work, 11 findings, all right). `fcf19e1` on `main` has these faults.

| # | Finding | Now |
|---|---|---|
| 1 | `x` and `y` of `corrections.yaml` went the wrong way on turned copies in the CPL | The project of the panel names the turned copies in `PANEL_TURNED`, and the correction is turned with them. A panel from before has to be made again |
| 2 | With several boards, the corrections of one board were used for another, and nobody said which board a file is for | Each file holds for its own board, and notes name the board |
| 3 | V-cuts drawn on several boards on different layers: only those of the first one got into the outline | They have to be on one layer, or the panel is refused with the boards named |
| 4 | A variable in the text of a part took the value of the project, where KiCad takes that of the part or the title block | The order of KiCad: part, title block, board, project |
| 5 | A barcode in a part stood at the first copy for all copies | It is moved and turned, and a child of a footprint that has places and is not known is an error, so that this cannot come back in silence |
| 6 | Of three boards, the second and the third were not compared | Every pair is |
| 7 | Plated edges, castellated pads, edge connectors, and impedance control that differ were not said | A note names them |
| 8 | A suggested flag had no name of the board, so it was for all of them | `relay:left` |
| 9 | `rows: 2,relay:3` with commas worked as a flag and not in YAML | Both are read the same way |
| 10 | `export pos` and `gerbers` did not say which boards do not have the variant | They do |
| 11 | An error in the rules of a board did not say in which file | It names the project |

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

**`BoardStack`, two boards that are plugged together (L-Z4).** The file is short because the boards know most of it. Connectors with the same name and the same pads on both boards meet, and their places say how the other board lies. What a person has to say is only asked for when the boards do not say it:

- **How the boards lie.** Every pair of connectors gives four ways, by the turns of its footprints, each with the other board turned over or not. The way is taken in which most connectors and pins lie on each other, then the one in which the nets fit, then the one in which equal numbers are closest. An offset in the file would have been one more number that is wrong after a board was moved.
- **The side of a header says little.** On the main board and the encoder board four of five headers are on the back of both, and the boards still face the same way: the pins are soldered from the other side. So only an SMD connector decides alone. When the sides and the pins disagree and nothing else speaks for one of them, the test asks for `faces` and does not run. That is the mistake with pin 1 over pin 2, or a header that goes through a board, and no file says which.
- **Names.** Certain mistakes fail: a supply on a ground, two voltages, a net that is at another pin of the other board. Two names that only differ warn until `nets` has them. A name that KiCad made up is not judged. `TX` meets `RX` or `TX`, because some name the line and some the pin.
- **A module is a list of pins.** Its names say what a pin can do, so a signal on a pin with another name is no finding. Supplies and grounds are judged, and two nets that would be right the other way round. A ground and a signal that changed places in both directions are a list that is turned.
- **Room between the boards** belongs here: it takes the pose of the other board, which nobody else has, and `solids::Between` measures it. It is only done with `standoffMm`, because no file says how high a pair of headers is.
- **Not done:** the impedance across the connector. `EMCValidator` judges the pair on each board, and the connector itself is in no file. Boards on a cable are not covered either.

Tried on copies:

| Boards | What it says |
|---|---|
| main board and encoder board of today, 5 connectors | passes; one connector is 5 µm off; 6.6 mm of standoff is enough, at 2.6 mm U10 goes 0.12 mm into J19 |
| the same two before the repair (`e2e0f08`, `904753d`) | the ground is 16.44 mm from the USB-A socket: the finding Z4 of the feedback |
| main board of today with the old encoder board | J17 is 0.60 mm beside J17 |
| older main board with its encoder board, and the toggle board | pass; the toggle board has no name for its ground |
| PluX22 decoder and its programming board | `VDC` meets `DEC_PLUS`: right, it wants `nets`. Told that both fronts are inside, it says that J1 is mirrored |
| RoyalBlue54L Feather as a carrier, with J2 of the module listed from the wrong end | 4 failures and 6 warnings, all about J2 |

False alarms with modules: every part with at least 8 named pins of nine boards (256 parts, seven of the boards are KiCad demos) was taken as a module on its own board, where all is right. The first rules gave 228 findings and the final ones 32, none on the 200 pins of the Compute Module 5. What is left are pairs that are swapped on purpose (PCIe, SuperSpeed), a supply pin of a chip that may be tied to ground, supplies whose names say nothing, and pins of a VME connector that are called after their row.

**`P3V3` is a supply.** `net::roles` knew `3V3`, `V3V3`, and `PP3V3`, but not `P3V3` and `N12V`, which vme-wren uses throughout. This changes `EMCValidator` there: 9 more findings about decoupling, about 600 fewer about vias of supplies that were taken for signals, and the stackup passes now, because its supply planes are known. The CM5 board has the same findings as before. So has the Jetson board, but `pair-impedance` could not be compared there: Elmer ran out of time in the second run, while others were building.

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
- vme-wren and jetson-agx-thor could not be read when the limits were made, because of rectangles and arcs in their custom pads. Now they can, and the limits stay. On vme-wren (1508 footprints, 164 models packed into the board) every model that is there lies on its part, and two files are missing that KiCad 10 no longer has, for four chips. On jetson-agx-thor nothing can be judged but that: all its models are on the disk of its author, behind the variable `ANT3DMDL`.

**`b.clearance_3d`**

- The keys are `step`, `at`, `turn`, `parts`, `to`, `ignore`, `board`, `pin_length`, `within`, and `limit`. The report had only `step`, `parts`, and `pin_length`: without a place for the file the case and the board would need the same zero, which is only so when the case was drawn around a STEP file from KiCad.
- Every solid of the file is measured on its own. A part that stands on the bottom has the distance 0, and that would hide how close it is to the lid.
- `pin_length` counts from the other side of the board, because that is what a ruler shows. A pin is as thick as its hole, which is a little too much. It is used only when the model has nothing under the board, and the answer names the parts for which it would have been needed.
- A STEP file of the real board from KiCad, put at `[0, 0, -thickness]`, has the same distances to other parts as the parts on the board themselves: 19.942 and 44.490 mm on the front, and 82.685 instead of 82.682 mm for a part on the back, which KiCad draws 0.1 mm lower.
- All 231 parts of that board against each other take 1.9 s in a build for debugging, the whole board against a case of three solids 1.3 s, once the models are read.
- A test with a limit is part of `Models3D` as `cases`, because it was little work and needs the same models. Parts have to keep the distance. The board only has to stay out of the case, since it lies on it.
- Not done: STL files. KiCad finds no solids in them, and the error says which files it reads. FreeCAD and every CAD program that makes them writes STEP too.

**The test type `Logic`**

- It is the use case behind `ghdl run` with other clothes, not a second one: the same `connect`, the same checks of the nets, the same judgement of what GHDL prints. What works on the command line is copied into the file.
- `schematic` is a map of the parts, as in `Simulation`, and `benches` are the tests, each a line of its own. `high`, `wire`, `settle`, `top`, `time`, and `option` have the names that they have in `ghdl run`.
- The schematic is read from its files, not from KiCad's netlist as `Simulation` does. The netlist would need `kicad-cli`, and a second way to find the connections could disagree with the first. For this `Basis` was divided: `Sheets` answers questions about parts and nets, and `Basis` adds the libraries that a draft needs.
- An assertion with the severity `warning` warns, but only one in a file of the project: the libraries of VHDL warn of every level that is not known at the start.
- A test needs parts of the schematic. VHDL that knows nothing of the board would pass whatever happens to it, and `pcbcraft ghdl run` has an exit code already.
- Tried on KiCad's demo interf_u, an ISA card with a '245, a '688, and a '541: addresses, both directions of the bus, and the strobes, in 0.1 s with the models of the skill.

**Is a test of logic any good? `mutate`**

Mistakes that are made, because people make them and ERC is silent:

| Mistake | Where |
|---|---|
| Two lines swapped on one part | Pins whose nets, or whose own names, differ only in their numbers or in an inversion: D0 and D5, 1A and 2A, Q and ~Q. All pairs, not only neighbours: a test with 55 and AA finds each swap of neighbours and none of D0 and D2 |
| Two controls swapped on one part | Inputs that are no line of a bus: enable and direction, read and write |
| The same input of two equal parts exchanged | Two chip selects |
| A pin open | Every pin with a net but the supplies |
| A pull-up or pull-down missing | Every one that `connect` found |
| An input tied to the wrong supply | Active low taken for active high |

Not made, because one of these finds them too: a bus in reverse order or shifted by one (pairs), one label twice (the open pin and the pair), a short between two nets (a matter of the board, and DRC finds it), a pull-up that pulls down (the missing one).

Mistakes that change nothing are told apart in two ways:

- By the connections alone: when the parts with their nets, and the pulls, are the same as before, nothing is tried. This finds equal pull-ups in parallel, two pins on one net, and an address pin exchanged between two equal chips on one bus. A net that no other pin of the board is on, and that the test does not name, counts as no net. Without this the unused outputs of a '138 were most of what nobody noticed.
- By the model: pcbcraft does not know what a chip does, but GHDL does. For a mistake that the test did not notice, the part runs once as it is and once with the mistake, beside each other, with 20,000 random steps on its nets. A difference means that the test has a gap. No difference means that the pins are equal, but only for a swap, and only when each pin alone had an effect often enough: an input that is inverted changes something, an output was seen high and low. This finds the inputs of a gate. In all other cases nobody knows, and the answer says so (`unsure`).

Checked with the 17 models of the skill, with every pair of pins swapped on each: the pins that are called equal are those that are equal by the datasheet, the inputs of a '08, the two low enables of a '138 and of a '541, each pair of a '688, and clock and inhibit of a '165. One more is equal only for a model: input and enable of a regulator.

What was decided:

- An unnoticed mistake is a warning, and there is no key to make it a failure. It says that a test is weak, not that the board is wrong, and a mistake that no test can notice, such as a pull-up that only matters while a controller starts, would keep the test red for ever. `--baseline` shows those that are new.
- `unsure` is a note, not a warning, because an equal pin would warn for ever as well. It has to be read, though: see the flash below.
- It is off by default, also in the test type. A good test needs it once, and again when the board changes.
- When a test has more than one bench, one of them is enough to notice a mistake.
- At most 1000 mistakes, eight at once, and no new one after 30 s. The kinds take turns, so a limit leaves out some of each. How many of all were tried is always in the answer.

| Tried on | Mistakes | Noticed | Time | What the rest says |
|---|---|---|---|---|
| The example of the skill, '138 and '245 | 99 | 96, and 3 change nothing | 2 s | With 55 and AA in place of one bit at a time 72 are noticed. The 24 others are the swaps of two lines with the same level |
| interf_u: '245, '688, '541 | 224 | 191 | 3.5 s | 32 swaps of address lines or jumpers at the comparator. The test tried one setting of the jumpers. With four it notices 223, and the last one is a spare input whose output is not connected |
| Copy of the DCC decoder: flash and two amplifiers | 38 | 35 | 0.7 s | `unsure`: the lines IO2 and IO3 of the flash, swapped or open. The test only asks for the ID, which uses neither. Random levels never send the command for four lines, so the comparison cannot know |
| vme-wren: 32 data lines through two 16-bit transceivers | 561 | 560 | 7 s | The pull-up R99 at the enable, which only matters before the FPGA is ready |
| The same with a test that asserts nothing | 561 | 68 | 15 s | The longest case. The 68 are nets that float or have two drivers |

The times are those of a build for debugging, on 16 cores. Most of the time is GHDL.

Found on the way: on vme-wren the transceiver IC17 connects `VMEF.D8` to `VMEPX.D7`, `D9` to `D6`, and so on, while IC25 goes straight. KiCad's netlist and the board say the same. The lines end at an FPGA, which can put them back in order, so it may be on purpose.

### Variants of KiCad 10 (me)

**How KiCad has them** (10.0.9, tried on the board of `make test-kicad`)

- A sheet has only what is not as usual, for each page: `(variant (name "Lite") (dnp yes) (field …))` in the `(path …)` of a symbol. The box of a sheet can have one too, and it holds for all parts below. The project file has the list with descriptions, but KiCad also knows a variant that only a symbol names.
- In sheets from before the release (version below 20260306) `in_bom` of a variant means the opposite.
- `kicad-cli --variant` takes a name that it does not know, also one in other capital letters, for the usual board, and says nothing. So pcbcraft asks first.
- The netlist has every part with its variants, and whole sheets that are left out are worked out in it. But it does not say that a variant puts a sheet back that is usually left out, and nothing about `on_board` in a variant.
- `in_pos_files` does nothing on a sheet: KiCad cannot load a file with it there, and ignores it in a variant of the sheet.
- KiCad drops differences that are none when it saves a board.
- A variant can name another `Footprint`. KiCad writes it into the BOM and leaves the board as it is.
- A value for a field that the symbol does not have is ignored.

**Decided**

- The netlist has one reader now, `kicad::netlist`. There were two, one for XML and one for s-expressions. The net graph took the marks of a part from it at first. The review showed that this is wrong for a sheet that only a variant fits, so the marks come from the sheets now, see below.
- KiCad leaves the parts that are kept off the board out of the s-expression format, and only out of that. The one reader took that format for everything at first, so such parts were missing in `net` and in the check of a draft. The comparison with KiCad's demos found it. Now `Netlist::of` reads the XML, which has all parts, and `Netlist::for_board` serves `kicad update-pcb`. Both are the same tree in KiCad, so all that comes after the parser is shared.
- A test type does not know what a variant is. The scheduler gives it the net graph of the variant. A type that looks at copper refuses the key, because the copper is the same.
- `PartAvailability` asks only for parts that somebody orders: fitted, and in the bill of materials. Without this rule a variant would make no difference to it.
- `d.variant(name)` makes a variant, and `set` takes only names that are there, so that a slip of the pen makes none. It is called like `d.sheet(name)` and `d.group(name)`, which also find what is there already.
- The draft does not write the project file: a KiCad that has the project open writes its own over it when it is closed. So a new variant exists only where a part differs, and `apply` refuses one without a part instead of losing it.
- Reference and footprint cannot differ. The board has one footprint for all variants, and KiCad brings no other one to it.
- A change of the usual state takes away differences that are none any more, as KiCad does when it saves.
- `kicad update-pcb` carries the list and the differences to the board, as KiCad does. A variant that only the board has stays, with a note: it can be somebody's work, or the old name of another one, and only a person knows which.
- `Logic` and `s.circuit` see the usual way. Nobody asked for more yet.
- `Schematic::fitting` is the one place that knows whether a part is fitted. Before, three pieces of code knew it, each a little differently. It was compared with KiCad's BOM and position files on 32 random projects with sheets inside sheets and variants of parts and sheets: no difference.
- Another footprint in a variant is not mended silently, because it is a mistake in the schematic: `kicad update-pcb` names it.
- The net graph is kept in one JSON file that is written beside and renamed. It was a SQLite database, and several programs at once broke it: 29 of 120 calls failed, and in 2 of 10 rounds the file stayed broken. Now none of 120 fail. A table was never asked for a part of it, so nothing is lost.

**Review** (an agent that had not seen the work, 11 findings, all right)

| # | Finding | Now |
|---|---|---|
| 1 | A variant that puts a left-out sheet back changed nothing in tests and on the board | `Schematic::fitting` |
| 2 | Calls at the same time broke the cache of the nets | One file, replaced as a whole |
| 3 | `Logic` passed with a chip that is not fitted | Such a part is on no net, `notFitted` names it |
| 4 | A draft that takes the last difference from a variant deleted it without a word | `unusedVariants`, and `apply` refuses |
| 5 | A control character in a value made the netlist unreadable | It is read as U+FFFD |
| 6 | A mistake that keeps GHDL from ending made `mutate` fail | It counts as noticed |
| 7 | `update-pcb` and the exports asked for each other when a variant changes only `on_board` | The list of the board gets the variant |
| 8 | `update-pcb` never said `upToDate` after KiCad had saved the board | Only differences are compared |
| 9 | `PartAvailability` asked for parts of a sheet that is left out in the variant | As 1 |
| 10 | Another footprint in a variant | A note in `update-pcb` |
| 11 | `on_board` of a variant was lost | As 1 |

`make test-kicad` makes a variant with a script, leaves out a sheet in another one, brings both to the board, and compares the BOM and the CPL of all three ways with those of `kicad-cli`.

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
**Review of the router, the solids, and the EMC tests** (an agent that had not seen the work, 12 findings, all right). `fcf19e1` on `main` has these faults.

| # | Finding | Now |
|---|---|---|
| 1 | `d.improve` took away the second way of a supply and did not say so | A step is judged by the length of each net too, and tried again with the nets kept that became shorter. `shorter` names what is left of that |
| 2 | `d.improve` left tracks narrower than they were | They get their width back where there is room |
| 3 | `d.widen` left ends that only just touch, an error in KiCad | All pieces are drawn, their joints are measured, and those that are bad take back half of the new width until none is. A piece alone does not show it, because its neighbour gets wider as well |
| 4 | `MetalClearance` passed when the metal joins two pads of its own part | It fails and names both nets |
| 5 | The cases of `Models3D` passed for parts that nobody measured | A note names them, and a part that the test names warns |
| 6 | Of a file with two boards, only the first one was measured in space | All of them |
| 7 | `pair-impedance` passed after 5 of 71 mm | It says of how much, and warns below half |
| 8 | `MIC_USB_DP` lost the limits of USB, because of the word `MIC` | The last word that says something counts: `USB_MIC_P` is a microphone |
| 9 | `d.improve` took 9.5 GB on a dense board | Trials run side by side only as far as an estimate of 3 GB goes: 5.5 GB, in the same time |
| 10 | `find_free` took 8 s in place of 1 s for 26 calls when nothing is free | What is near is looked up once: 1.5 s |
| 11 | `d.improve` did not say which nets have less track | `shorter`, also of `route` and `autoroute` |
| 12 | `position` failed for a socket with a long module in it | It is enough that one of the models fits alone |

### Trials (me)

- `Logic` and `mutate` on `interf_u`, a demo of KiCad: an ISA card with a comparator for its address, two buffers, and a memory with 17 address lines. The models of the skill and 90 lines of VHDL were enough, and the test passed at once in 0.1 s. Of 424 mistakes it noticed 193. It was right about the others: the test asks for one base address only, so swapped lines with equal levels in that address stay hidden, and swapped address lines of a memory change nothing. All 424 took 24 s, and 36 s in a second run, on a computer that four builds kept busy. A larger board will reach the limit of 30 s, and the answer says then how many were tried.
- The nets of three real boards are the same with the program before the variants and after them.
